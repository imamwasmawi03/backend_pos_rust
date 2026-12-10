use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI32, Ordering};

use chrono::{FixedOffset, NaiveDate, TimeZone, Utc};
use entity::{
    audit_logs, cash_transactions, customers, order_items, orders, return_items, returns,
    store_products, stores, users,
};
use rust_decimal::Decimal;
use sea_orm::{
    prelude::DateTimeWithTimeZone, sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait,
    Condition, DatabaseConnection, DatabaseTransaction, EntityTrait, ExprTrait, JoinType, Order,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, TransactionTrait,
};

use crate::dtos::{dto_loyalty, dto_return};
use crate::repositories::cash_repository::CashRepository;
use crate::repositories::loyalty_repository::{LedgerDirection, LedgerEntry, LoyaltyRepository};

/// Ringkasan point yang disesuaikan saat retur disetujui.
#[derive(Debug, Default, Clone)]
pub struct PointReversal {
    /// Point EARN yang benar-benar dibatalkan (setelah dibatasi saldo).
    pub reversed_earn: Decimal,
    /// Point REDEEM yang dikembalikan ke member.
    pub restored_redeem: Decimal,
    /// Saldo akhir member (opsional).
    pub balance_after: Option<Decimal>,
}

/// Error transisi status yang dikenali service.
pub const INVALID_STATUS_MSG: &str = "Return is not in a status that allows this action";
pub const NOT_FOUND_MSG: &str = "Return not found";

/// Modul audit untuk retur.
pub const AUDIT_MODULE: &str = "RETURN";

// ==================== AUDIT LOG ====================

/// Satu baris audit log yang akan dicatat.
pub struct AuditEntry<'a> {
    pub module: &'a str,
    pub action: &'a str,
    pub entity_type: &'a str,
    pub entity_id: Option<i32>,
    pub store_id: Option<i32>,
    pub user_id: i32,
    pub description: Option<String>,
    pub metadata: Option<serde_json::Value>,
}

/// Catat audit log di transaksi yang sedang berjalan (append-only).
pub async fn insert_audit(
    txn: &DatabaseTransaction,
    entry: AuditEntry<'_>,
    now: DateTimeWithTimeZone,
) -> Result<(), String> {
    audit_logs::ActiveModel {
        module: ActiveValue::Set(entry.module.to_string()),
        action: ActiveValue::Set(entry.action.to_string()),
        entity_type: ActiveValue::Set(entry.entity_type.to_string()),
        entity_id: ActiveValue::Set(entry.entity_id),
        store_id: ActiveValue::Set(entry.store_id),
        user_id: ActiveValue::Set(entry.user_id),
        description: ActiveValue::Set(entry.description),
        metadata: ActiveValue::Set(entry.metadata),
        created_at: ActiveValue::Set(now),
        ..Default::default()
    }
    .insert(txn)
    .await
    .map_err(|e| e.to_string())?;

    Ok(())
}

/// ID user untuk `stock_movements.created_by` selama proses retur.
///
/// Kolom tersebut NOT NULL di skema lama; migrasi stock tidak diubah agar
/// perubahan retur tetap terisolasi. Nilai ini hanya dipakai jalur retur.
static STOCK_MOVEMENT_ACTOR: AtomicI32 = AtomicI32::new(0);

/// Tetapkan user pembuat stock movement retur selama proses berjalan.
pub struct ActorGuard;

impl Drop for ActorGuard {
    fn drop(&mut self) {
        STOCK_MOVEMENT_ACTOR.store(0, Ordering::SeqCst);
    }
}

pub fn set_actor(user_id: i32) -> ActorGuard {
    STOCK_MOVEMENT_ACTOR.store(user_id, Ordering::SeqCst);
    ActorGuard
}

fn current_actor() -> i32 {
    STOCK_MOVEMENT_ACTOR.load(Ordering::SeqCst)
}

// ==================== REPOSITORY ====================

pub struct ReturnRepository;

impl ReturnRepository {
    // ==================== INVOICE LOOKUP ====================

    /// Cari invoice (order) berdasarkan nomor invoice atau ID order.
    pub async fn find_invoice(
        db: &DatabaseConnection,
        invoice_number: &str,
    ) -> Result<Option<orders::Model>, String> {
        let invoice = invoice_number.trim();

        if invoice.is_empty() {
            return Ok(None);
        }

        if let Some(order) = orders::Entity::find()
            .filter(orders::Column::OrderNumber.eq(invoice))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(Some(order));
        }

        if let Ok(order_id) = invoice.parse::<i32>() {
            return orders::Entity::find_by_id(order_id)
                .one(db)
                .await
                .map_err(|e| e.to_string());
        }

        Ok(None)
    }

    /// Qty yang sudah diretur (PENDING + APPROVED) per baris invoice.
    ///
    /// REJECTED tidak dihitung karena tidak mengubah stok/kas.
    pub async fn returned_qty_map<C: sea_orm::ConnectionTrait>(
        conn: &C,
        order_id: i32,
    ) -> Result<HashMap<i32, i32>, String> {
        // PostgreSQL mengembalikan SUM(integer) sebagai BIGINT (INT8).
        let rows: Vec<(i32, Option<i64>)> = return_items::Entity::find()
            .select_only()
            .column(return_items::Column::OrderItemId)
            .column_as(Expr::col(return_items::Column::Qty).sum(), "total_qty")
            .join(
                JoinType::InnerJoin,
                return_items::Entity::belongs_to(returns::Entity)
                    .from(return_items::Column::ReturnId)
                    .to(returns::Column::Id)
                    .into(),
            )
            .filter(returns::Column::OrderId.eq(order_id))
            .filter(returns::Column::Status.is_in([
                dto_return::RETURN_STATUS_PENDING,
                dto_return::RETURN_STATUS_APPROVED,
            ]))
            .group_by(return_items::Column::OrderItemId)
            .into_tuple::<(i32, Option<i64>)>()
            .all(conn)
            .await
            .map_err(|e| e.to_string())?;

        Ok(rows
            .into_iter()
            .map(|(item_id, qty)| (item_id, qty.unwrap_or(0) as i32))
            .collect())
    }

    async fn invoice_items<C: sea_orm::ConnectionTrait>(
        conn: &C,
        order_id: i32,
    ) -> Result<Vec<order_items::Model>, String> {
        order_items::Entity::find()
            .filter(order_items::Column::OrderId.eq(order_id))
            .order_by_asc(order_items::Column::Id)
            .all(conn)
            .await
            .map_err(|e| e.to_string())
    }

    /// Detail invoice + sisa qty yang masih bisa diretur + riwayat retur.
    pub async fn invoice_lookup(
        db: &DatabaseConnection,
        order: &orders::Model,
    ) -> Result<dto_return::InvoiceLookup, String> {
        let store_name = Self::store_name(db, order.store_id).await?;
        let items = Self::invoice_items(db, order.id).await?;
        let returned = Self::returned_qty_map(db, order.id).await?;

        let mut refundable_total = Decimal::ZERO;
        let items = items
            .into_iter()
            .map(|item| {
                let returned_qty = *returned.get(&item.id).unwrap_or(&0);
                let returnable_qty = positive(item.qty - returned_qty);
                let price = item.price.unwrap_or(Decimal::ZERO);
                refundable_total += price * Decimal::from(returnable_qty);

                dto_return::InvoiceReturnableItem {
                    order_item_id: item.id,
                    product_id: item.product_id,
                    product_name: item.product_name,
                    price,
                    qty: item.qty,
                    subtotal: item.subtotal.unwrap_or(Decimal::ZERO),
                    returned_qty,
                    returnable_qty,
                }
            })
            .collect();

        let customer_name = match order.shipping_name.trim() {
            "" => None,
            name => Some(name.to_string()),
        };

        let returns = Self::list_for_order(db, order.id).await?;

        Ok(dto_return::InvoiceLookup {
            order: dto_return::InvoiceLookupOrder {
                id: order.id,
                order_number: order.order_number.clone(),
                store_id: order.store_id,
                store_name,
                status: order.status.clone(),
                payment_status: order.payment_status.clone(),
                payment_method_id: order.payment_method_id.clone(),
                total: order.total.unwrap_or(Decimal::ZERO),
                customer_name,
                created_at: order.created_at.map(|v| v.to_rfc3339()),
            },
            items,
            returns,
            refundable_amount: refundable_total,
        })
    }

    // ==================== CREATE (PENDING) ====================

    /// Buat dokumen retur berstatus `PENDING`.
    ///
    /// Tidak mengubah stok maupun kas: perubahan hanya terjadi setelah
    /// persetujuan manager.
    pub async fn create(
        db: &DatabaseConnection,
        order: &orders::Model,
        payload: &dto_return::CreateReturnDto,
        created_by: i32,
        reason: &str,
        return_number: &str,
    ) -> Result<i32, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result =
            Self::create_txn(&txn, order, payload, created_by, reason, return_number).await;

        match result {
            Ok(id) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(id)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    async fn create_txn(
        txn: &DatabaseTransaction,
        order: &orders::Model,
        payload: &dto_return::CreateReturnDto,
        created_by: i32,
        reason: &str,
        return_number: &str,
    ) -> Result<i32, String> {
        // Kunci invoice agar dua pengajuan bersamaan tidak melebihi qty invoice.
        let order = orders::Entity::find_by_id(order.id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Invoice {} not found", order.order_number))?;

        if order.status.eq_ignore_ascii_case("CANCELLED") {
            return Err("Invoice is cancelled and cannot be returned".to_string());
        }

        // Gabungkan qty per baris invoice bila produk yang sama dikirim berulang.
        let mut requested: HashMap<i32, (i32, String, Option<String>)> = HashMap::new();
        for item in &payload.items {
            let entry = requested
                .entry(item.order_item_id)
                .or_insert_with(|| (0, item.condition.trim().to_uppercase(), None));
            entry.0 += item.qty;
            entry.2 = Self::clean(item.notes.as_deref()).or(entry.2.take());
        }

        let invoice_items = Self::invoice_items(txn, order.id).await?;
        let items_by_id: HashMap<i32, &order_items::Model> =
            invoice_items.iter().map(|item| (item.id, item)).collect();
        let returned = Self::returned_qty_map(txn, order.id).await?;

        let now = Utc::now().fixed_offset();
        let mut total = Decimal::ZERO;

        for (order_item_id, (qty, _, _)) in &requested {
            let invoice_item = items_by_id.get(order_item_id).ok_or_else(|| {
                format!(
                    "Invoice item {} does not belong to invoice {}",
                    order_item_id, order.order_number
                )
            })?;

            let already = *returned.get(order_item_id).unwrap_or(&0);
            let returnable = invoice_item.qty - already;
            if *qty > returnable {
                return Err(format!(
                    "Return quantity for {} exceeds the returnable quantity ({} available)",
                    invoice_item.product_name, returnable
                ));
            }

            total += invoice_item.price.unwrap_or(Decimal::ZERO) * Decimal::from(*qty);
        }

        let return_id = returns::ActiveModel {
            return_number: ActiveValue::Set(return_number.to_string()),
            store_id: ActiveValue::Set(order.store_id),
            order_id: ActiveValue::Set(order.id),
            order_number: ActiveValue::Set(order.order_number.clone()),
            status: ActiveValue::Set(dto_return::RETURN_STATUS_PENDING.to_string()),
            total_amount: ActiveValue::Set(total),
            refund_amount: ActiveValue::Set(Decimal::ZERO),
            refund_method_id: ActiveValue::Set(None),
            reason: ActiveValue::Set(reason.to_string()),
            notes: ActiveValue::Set(Self::clean(payload.notes.as_deref())),
            created_by: ActiveValue::Set(created_by),
            approved_by: ActiveValue::Set(None),
            approved_at: ActiveValue::Set(None),
            rejection_reason: ActiveValue::Set(None),
            cash_session_id: ActiveValue::Set(None),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|e| e.to_string())?
        .id;

        for (order_item_id, (qty, condition, notes)) in &requested {
            let invoice_item = items_by_id
                .get(order_item_id)
                .copied()
                .ok_or_else(|| "Invoice item missing".to_string())?;
            let price = invoice_item.price.unwrap_or(Decimal::ZERO);

            return_items::ActiveModel {
                return_id: ActiveValue::Set(return_id),
                order_item_id: ActiveValue::Set(invoice_item.id),
                product_id: ActiveValue::Set(invoice_item.product_id),
                product_name: ActiveValue::Set(invoice_item.product_name.clone()),
                price: ActiveValue::Set(price),
                qty: ActiveValue::Set(*qty),
                subtotal: ActiveValue::Set(price * Decimal::from(*qty)),
                condition: ActiveValue::Set(condition.clone()),
                notes: ActiveValue::Set(notes.clone()),
                created_at: ActiveValue::Set(now),
                ..Default::default()
            }
            .insert(txn)
            .await
            .map_err(|e| e.to_string())?;
        }

        insert_audit(
            txn,
            AuditEntry {
                module: AUDIT_MODULE,
                action: "CREATE",
                entity_type: "RETURN",
                entity_id: Some(return_id),
                store_id: Some(order.store_id),
                user_id: created_by,
                description: Some(format!(
                    "Return {} created for invoice {} (PENDING)",
                    return_number, order.order_number
                )),
                metadata: Some(serde_json::json!({
                    "return_number": return_number,
                    "order_id": order.id,
                    "invoice_number": order.order_number,
                    "status": dto_return::RETURN_STATUS_PENDING,
                    "total_amount": total.to_string(),
                    "item_count": requested.len(),
                })),
            },
            now,
        )
        .await?;

        Ok(return_id)
    }

    // ==================== APPROVE ====================

    /// Setujui retur: stok disesuaikan per kondisi + refund tunai bila perlu.
    ///
    /// Semua perubahan (status, stok, stock movement, REFUND kas, audit log)
    /// terjadi dalam satu transaksi database.
    #[allow(clippy::too_many_arguments)]
    pub async fn approve(
        db: &DatabaseConnection,
        return_id: i32,
        approved_by: i32,
        refund_amount: Decimal,
        refund_method_id: &str,
        is_cash_refund: bool,
        notes: Option<&str>,
    ) -> Result<(), String> {
        let _actor = set_actor(approved_by);
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = Self::approve_txn(
            &txn,
            return_id,
            approved_by,
            refund_amount,
            refund_method_id,
            is_cash_refund,
            notes,
        )
        .await;

        match result {
            Ok(()) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(())
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn approve_txn(
        txn: &DatabaseTransaction,
        return_id: i32,
        approved_by: i32,
        refund_amount: Decimal,
        refund_method_id: &str,
        is_cash_refund: bool,
        notes: Option<&str>,
    ) -> Result<(), String> {
        let ret = returns::Entity::find_by_id(return_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NOT_FOUND_MSG.to_string())?;

        if ret.status != dto_return::RETURN_STATUS_PENDING {
            return Err(INVALID_STATUS_MSG.to_string());
        }

        let items = return_items::Entity::find()
            .filter(return_items::Column::ReturnId.eq(return_id))
            .order_by_asc(return_items::Column::Id)
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;

        if items.is_empty() {
            return Err("Return has no items".to_string());
        }

        let now = Utc::now().fixed_offset();
        // Kunci baris stok sesuai urutan id agar dua approval paralel dengan
        // produk yang sama tidak deadlock.
        let mut product_ids: Vec<i32> = items.iter().map(|item| item.product_id).collect();
        product_ids.sort_unstable();
        product_ids.dedup();

        for product_id in &product_ids {
            store_products::Entity::find()
                .filter(store_products::Column::StoreId.eq(ret.store_id))
                .filter(store_products::Column::ProductId.eq(*product_id))
                .lock_exclusive()
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| {
                    format!(
                        "Product {} is not assigned to this store; cannot restore stock",
                        product_id
                    )
                })?;
        }

        // 1. Sesuaikan stok sesuai kondisi barang.
        for item in &items {
            Self::apply_stock_change(txn, ret.store_id, item, now).await?;
        }

        // 2. Refund tunai dicatat sebagai REFUND pada sesi kas kasir.
        let mut cash_session_id = None;
        if is_cash_refund && refund_amount > Decimal::ZERO {
            let (_transaction_id, session_id) = CashRepository::record_refund(
                txn,
                ret.store_id,
                ret.created_by,
                refund_amount,
                ret.id,
                &ret.return_number,
                ret.cash_session_id,
            )
            .await?;
            cash_session_id = Some(session_id);
        }

        // 3. Simpan hasil persetujuan.
        let mut active: returns::ActiveModel = ret.into();
        active.status = ActiveValue::Set(dto_return::RETURN_STATUS_APPROVED.to_string());
        active.refund_amount = ActiveValue::Set(refund_amount);
        active.refund_method_id = ActiveValue::Set(Some(refund_method_id.to_string()));
        active.approved_by = ActiveValue::Set(Some(approved_by));
        active.approved_at = ActiveValue::Set(Some(now));
        active.cash_session_id = ActiveValue::Set(cash_session_id);
        active.updated_at = ActiveValue::Set(now);
        if let Some(note) = Self::clean(notes) {
            active.notes = ActiveValue::Set(Some(note));
        }

        let updated = active.update(txn).await.map_err(|e| e.to_string())?;

        // 3b. Sesuaikan point member secara proporsional terhadap nilai refund.
        //
        // Aturan:
        // - Point EARN yang didapat direfund sebanding `refund / order.total`.
        //   Refund penuh membatalkan seluruh point transaksi.
        // - Bila yang dibatalkan > point yang masih tersimpan (sudah dipakai),
        //   selisihnya dicatat sebagai REVERSAL yang dibukukan sebagian saja
        //   dan ditandai "shortfall" di audit log. Saldo tidak pernah negatif
        //   dan retur uang/stok tetap selesai.
        // - Point REDEEM yang dipakai juga dikembalikan sebanding refund.
        let points_snapshot =
            Self::reverse_member_points(txn, &updated, &items, refund_amount, approved_by).await?;

        // Simpan snapshot point pada dokumen retur (audit & struk).
        let updated = if points_snapshot.reversed_earn > Decimal::ZERO
            || points_snapshot.restored_redeem > Decimal::ZERO
        {
            let mut active: returns::ActiveModel = updated.into();
            active.points_reversed = ActiveValue::Set(Some(points_snapshot.reversed_earn));
            active.redeem_reversed = ActiveValue::Set(Some(points_snapshot.restored_redeem));
            active.update(txn).await.map_err(|e| e.to_string())?
        } else {
            updated
        };

        insert_audit(
            txn,
            AuditEntry {
                module: AUDIT_MODULE,
                action: "APPROVE",
                entity_type: "RETURN",
                entity_id: Some(updated.id),
                store_id: Some(updated.store_id),
                user_id: approved_by,
                description: Some(format!(
                    "Return {} approved with refund {} via {}",
                    updated.return_number, refund_amount, refund_method_id
                )),
                metadata: Some(serde_json::json!({
                    "return_number": updated.return_number,
                    "order_id": updated.order_id,
                    "invoice_number": updated.order_number,
                    "status": updated.status,
                    "total_amount": updated.total_amount.to_string(),
                    "refund_amount": refund_amount.to_string(),
                    "refund_method_id": refund_method_id,
                    "cash_session_id": cash_session_id,
                    "points_reversed": points_snapshot.reversed_earn.to_string(),
                    "redeem_reversed": points_snapshot.restored_redeem.to_string(),
                    "points_balance_after": points_snapshot.balance_after.map(|b| b.to_string()),
                    "items": items.iter().map(|item| serde_json::json!({
                        "product_id": item.product_id,
                        "qty": item.qty,
                        "condition": item.condition,
                    })).collect::<Vec<_>>(),
                })),
            },
            now,
        )
        .await?;

        Ok(())
    }

    /// Sesuaikan point member saat retur disetujui.
    ///
    /// Mengembalikan snapshot point yang dicatat pada dokumen retur.
    async fn reverse_member_points(
        txn: &DatabaseTransaction,
        ret: &returns::Model,
        _items: &[return_items::Model],
        refund_amount: Decimal,
        approved_by: i32,
    ) -> Result<PointReversal, String> {
        let mut snapshot = PointReversal::default();

        let order = orders::Entity::find_by_id(ret.order_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Invoice not found while reversing points".to_string())?;

        // Tanpa pelanggan/member tidak ada point yang perlu disesuaikan.
        let customer_id = match order.customer_id {
            Some(id) => id,
            None => return Ok(snapshot),
        };

        let customer = customers::Entity::find_by_id(customer_id)
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Member not found while reversing points".to_string())?;

        let owner_id = customer
            .owner_id
            .ok_or_else(|| "Member has no owner while reversing points".to_string())?;

        // Bagian dari nilai order yang dikembalikan (0..=1).
        //
        // Basis pembanding harus "gross" (jumlah subtotal item sebelum
        // diskon), karena `return.total_amount` juga dihitung dari subtotal
        // item. Memakai `order.total` (setelah diskon) membuat rasio terlalu
        // besar: diskon member membuat point terpotong berlebih, dan retur
        // penuh bisa melewati 100%.
        let invoice_gross: Decimal = order_items::Entity::find()
            .filter(order_items::Column::OrderId.eq(order.id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?
            .iter()
            .map(|item| item.subtotal.unwrap_or(Decimal::ZERO))
            .sum();

        let base = if invoice_gross > Decimal::ZERO {
            invoice_gross
        } else {
            order.total.unwrap_or(Decimal::ZERO)
        };

        let ratio = if base > Decimal::ZERO {
            (refund_amount / base).min(Decimal::ONE).max(Decimal::ZERO)
        } else {
            Decimal::ONE
        };

        if ratio <= Decimal::ZERO {
            return Ok(snapshot);
        }

        // ---- 1. Batalkan EARN sebanding refund ----
        let earned_total = order.points_earned.unwrap_or(Decimal::ZERO);
        let already_reversed = LoyaltyRepository::reversed_earn_for_order(txn, order.id)
            .await
            .map_err(|e| e.to_string())?;

        // Target kumulatif: seluruh point refund penuh, prorata untuk partial.
        let target_reversed = if ratio >= Decimal::ONE {
            earned_total
        } else {
            (earned_total * ratio).floor()
        };

        let earn_to_reverse = (target_reversed - already_reversed).max(Decimal::ZERO);

        if earn_to_reverse > Decimal::ZERO {
            let outcome = LoyaltyRepository::record(
                txn,
                LedgerEntry {
                    owner_id,
                    customer_id,
                    store_id: Some(ret.store_id),
                    transaction_type: dto_loyalty::POINT_TYPE_REVERSAL,
                    direction: LedgerDirection::Debit,
                    points: earn_to_reverse,
                    reference_type: Some(dto_loyalty::REFERENCE_RETURN),
                    reference_id: Some(ret.id),
                    order_id: Some(order.id),
                    order_number: Some(ret.order_number.as_str()),
                    description: Some(format!(
                        "Reverse {} earned points for return {}",
                        earn_to_reverse, ret.return_number
                    )),
                    created_by: Some(approved_by),
                    expires_at: None,
                },
            )
            .await
            .map_err(|e| format!("Failed to reverse earned points: {e}"))?;

            snapshot.reversed_earn = outcome.balance_before - outcome.balance_after;

            if outcome.shortfall > Decimal::ZERO {
                // Saldo tidak menutupi pembatalan: tandai selisihnya secara
                // eksplisit di audit agar dapat ditinjau manual.
                LoyaltyRepository::insert_audit(
                    txn,
                    crate::repositories::loyalty_repository::AuditLogEntry {
                        module: crate::repositories::loyalty_repository::AUDIT_MODULE,
                        action: "REVERSAL_SHORTFALL",
                        entity_type: "RETURN",
                        entity_id: Some(ret.id),
                        store_id: Some(ret.store_id),
                        user_id: approved_by,
                        description: Some(format!(
                            "Return {} could only reverse {} of {} earned points (balance insufficient)",
                            ret.return_number,
                            outcome.balance_before - outcome.balance_after,
                            earn_to_reverse
                        )),
                        metadata: Some(serde_json::json!({
                            "customer_id": customer_id,
                            "order_id": order.id,
                            "order_number": order.order_number,
                            "requested": earn_to_reverse.to_string(),
                            "booked": (outcome.balance_before - outcome.balance_after).to_string(),
                            "shortfall": outcome.shortfall.to_string(),
                            "balance_before": outcome.balance_before.to_string(),
                            "balance_after": outcome.balance_after.to_string(),
                        })),
                    },
                )
                .await
                .map_err(|e| format!("Failed to record point reversal audit: {e}"))?;
            }
        }

        // ---- 2. Kembalikan REDEEM sebanding refund ----
        let redeemed_total = order.points_redeemed.unwrap_or(Decimal::ZERO);
        let already_refunded =
            LoyaltyRepository::redeem_refunded_for_order(txn, order.id, Some(ret.id))
                .await
                .map_err(|e| e.to_string())?;

        let target_refunded = if ratio >= Decimal::ONE {
            redeemed_total
        } else {
            (redeemed_total * ratio).floor()
        };

        let redeem_to_restore = (target_refunded - already_refunded).max(Decimal::ZERO);

        if redeem_to_restore > Decimal::ZERO {
            let outcome = LoyaltyRepository::record(
                txn,
                LedgerEntry {
                    owner_id,
                    customer_id,
                    store_id: Some(ret.store_id),
                    transaction_type: dto_loyalty::POINT_TYPE_ADJUSTMENT,
                    direction: LedgerDirection::Credit,
                    points: redeem_to_restore,
                    reference_type: Some(dto_loyalty::REFERENCE_RETURN),
                    reference_id: Some(ret.id),
                    order_id: Some(order.id),
                    order_number: Some(ret.order_number.as_str()),
                    description: Some(format!(
                        "Restore {} redeemed points for return {}",
                        redeem_to_restore, ret.return_number
                    )),
                    created_by: Some(approved_by),
                    expires_at: None,
                },
            )
            .await
            .map_err(|e| format!("Failed to restore redeemed points: {e}"))?;

            snapshot.restored_redeem = outcome.balance_after - outcome.balance_before;
        }

        snapshot.balance_after = Some(
            LoyaltyRepository::get_customer(txn, customer_id)
                .await
                .map_err(|e| e.to_string())?
                .and_then(|c| c.points)
                .unwrap_or(Decimal::ZERO),
        );

        Ok(snapshot)
    }

    /// Tambahkan qty retur ke kolom stok sesuai kondisi.
    ///
    /// - `RESTOCK`    -> `stock` (tersedia untuk dijual).
    /// - `QUARANTINE` -> `quarantine_stock` (menunggu pemeriksaan).
    /// - `DAMAGED`    -> `damaged_stock` (rusak, tidak dijual).
    ///
    /// Stock movement mencatat alasan (`RETURN`, `RETURN_QUARANTINE`,
    /// `RETURN_DAMAGED`) sehingga stok tersedia hanya bertambah untuk barang
    /// yang benar-benar layak jual.
    async fn apply_stock_change(
        txn: &DatabaseTransaction,
        store_id: i32,
        item: &return_items::Model,
        now: DateTimeWithTimeZone,
    ) -> Result<(), String> {
        let column = match item.condition.as_str() {
            "RESTOCK" => store_products::Column::Stock,
            "QUARANTINE" => store_products::Column::QuarantineStock,
            "DAMAGED" => store_products::Column::DamagedStock,
            other => return Err(format!("Unknown item condition: {}", other)),
        };

        store_products::Entity::update_many()
            .col_expr(column, Expr::col(column).add(item.qty))
            .col_expr(store_products::Column::UpdatedAt, Expr::value(Some(now)))
            .filter(store_products::Column::StoreId.eq(store_id))
            .filter(store_products::Column::ProductId.eq(item.product_id))
            .exec(txn)
            .await
            .map_err(|e| e.to_string())?;

        let (kind, reference_type) = match item.condition.as_str() {
            "RESTOCK" => ("IN", "RETURN"),
            "QUARANTINE" => ("OUT", "RETURN_QUARANTINE"),
            _ => ("OUT", "RETURN_DAMAGED"),
        };

        entity::stock_movements::ActiveModel {
            store_id: ActiveValue::Set(store_id),
            product_id: ActiveValue::Set(item.product_id),
            r#type: ActiveValue::Set(kind.to_string()),
            quantity: ActiveValue::Set(item.qty),
            reference_type: ActiveValue::Set(reference_type.to_string()),
            reference_id: ActiveValue::Set(item.return_id),
            notes: ActiveValue::Set(format!("Return {} ({})", item.return_id, item.condition)),
            created_by: ActiveValue::Set(current_actor()),
            created_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    // ==================== REJECT ====================

    pub async fn reject(
        db: &DatabaseConnection,
        return_id: i32,
        rejected_by: i32,
        rejection_reason: &str,
    ) -> Result<(), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = Self::reject_txn(&txn, return_id, rejected_by, rejection_reason).await;

        match result {
            Ok(()) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(())
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    async fn reject_txn(
        txn: &DatabaseTransaction,
        return_id: i32,
        rejected_by: i32,
        rejection_reason: &str,
    ) -> Result<(), String> {
        let ret = returns::Entity::find_by_id(return_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NOT_FOUND_MSG.to_string())?;

        if ret.status != dto_return::RETURN_STATUS_PENDING {
            return Err(INVALID_STATUS_MSG.to_string());
        }

        let now = Utc::now().fixed_offset();

        let mut active: returns::ActiveModel = ret.into();
        active.status = ActiveValue::Set(dto_return::RETURN_STATUS_REJECTED.to_string());
        active.approved_by = ActiveValue::Set(Some(rejected_by));
        active.approved_at = ActiveValue::Set(Some(now));
        active.rejection_reason = ActiveValue::Set(Some(rejection_reason.to_string()));
        active.updated_at = ActiveValue::Set(now);

        let updated = active.update(txn).await.map_err(|e| e.to_string())?;

        insert_audit(
            txn,
            AuditEntry {
                module: AUDIT_MODULE,
                action: "REJECT",
                entity_type: "RETURN",
                entity_id: Some(updated.id),
                store_id: Some(updated.store_id),
                user_id: rejected_by,
                description: Some(format!(
                    "Return {} rejected: {}",
                    updated.return_number, rejection_reason
                )),
                metadata: Some(serde_json::json!({
                    "return_number": updated.return_number,
                    "order_id": updated.order_id,
                    "invoice_number": updated.order_number,
                    "status": updated.status,
                })),
            },
            now,
        )
        .await?;

        Ok(())
    }

    // ==================== GET / LIST ====================

    pub async fn get_model(
        db: &DatabaseConnection,
        return_id: i32,
    ) -> Result<Option<returns::Model>, String> {
        returns::Entity::find_by_id(return_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_by_id(
        db: &DatabaseConnection,
        return_id: i32,
    ) -> Result<Option<dto_return::SalesReturn>, String> {
        match Self::get_model(db, return_id).await? {
            None => Ok(None),
            Some(model) => Ok(Self::to_dtos(db, vec![model]).await?.pop()),
        }
    }

    pub async fn list_for_order(
        db: &DatabaseConnection,
        order_id: i32,
    ) -> Result<Vec<dto_return::SalesReturn>, String> {
        let models = returns::Entity::find()
            .filter(returns::Column::OrderId.eq(order_id))
            .order_by_desc(returns::Column::CreatedAt)
            .order_by_desc(returns::Column::Id)
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        Self::to_dtos(db, models).await
    }

    pub async fn list(
        db: &DatabaseConnection,
        params: &dto_return::ReturnQueryParams,
        allowed_store_ids: Option<&[i32]>,
        only_creator_id: Option<i32>,
    ) -> Result<(Vec<dto_return::SalesReturn>, usize, usize), String> {
        let mut query = returns::Entity::find();

        if let Some(store_id) = params.store_id {
            query = query.filter(returns::Column::StoreId.eq(store_id));
        }

        // Batas kepemilikan: `None` = tanpa batas, `Some(list)` = toko tsb.
        if let Some(ids) = allowed_store_ids {
            query = query.filter(returns::Column::StoreId.is_in(ids.to_vec()));
        }

        // Kasir hanya melihat pengajuan yang ia buat sendiri.
        if let Some(creator_id) = only_creator_id {
            query = query.filter(returns::Column::CreatedBy.eq(creator_id));
        }

        if let Some(status) = params.status.as_deref() {
            let status = status.trim();
            if !status.is_empty() {
                query = query.filter(returns::Column::Status.eq(status.to_uppercase()));
            }
        }

        let search = params.search.trim();
        if !search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(returns::Column::ReturnNumber.contains(search))
                    .add(returns::Column::OrderNumber.contains(search)),
            );
        }

        if let Some(start) = params.start_date {
            query = query.filter(returns::Column::CreatedAt.gte(day_start(start)));
        }

        if let Some(end) = params.end_date {
            query = query.filter(returns::Column::CreatedAt.lt(day_end(end)));
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("asc") {
            Order::Asc
        } else {
            Order::Desc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "return_number" => query.order_by(returns::Column::ReturnNumber, direction.clone()),
            "total_amount" => query.order_by(returns::Column::TotalAmount, direction.clone()),
            "refund_amount" => query.order_by(returns::Column::RefundAmount, direction.clone()),
            "status" => query.order_by(returns::Column::Status, direction.clone()),
            _ => query.order_by(returns::Column::CreatedAt, direction),
        };
        query = query.order_by_desc(returns::Column::Id);

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let data = Self::to_dtos(db, models).await?;

        Ok((data, total_items, total_pages))
    }

    // ==================== HELPERS ====================

    async fn to_dtos(
        db: &DatabaseConnection,
        models: Vec<returns::Model>,
    ) -> Result<Vec<dto_return::SalesReturn>, String> {
        if models.is_empty() {
            return Ok(Vec::new());
        }

        // Ambil data pendukung sekaligus agar tidak N+1.
        let return_ids: Vec<i32> = models.iter().map(|m| m.id).collect();

        let store_ids: Vec<i32> = models
            .iter()
            .map(|m| m.store_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        let user_ids: Vec<i32> = models
            .iter()
            .flat_map(|m| [Some(m.created_by), m.approved_by])
            .flatten()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        let order_ids: Vec<i32> = models
            .iter()
            .map(|m| m.order_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        let item_rows = return_items::Entity::find()
            .filter(return_items::Column::ReturnId.is_in(return_ids.clone()))
            .order_by_asc(return_items::Column::Id)
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let mut items_by_return: HashMap<i32, Vec<return_items::Model>> = HashMap::new();
        for item in item_rows {
            items_by_return
                .entry(item.return_id)
                .or_default()
                .push(item);
        }

        let original = order_items::Entity::find()
            .filter(order_items::Column::OrderId.is_in(order_ids.clone()))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;
        let invoice_qty: HashMap<i32, i32> = original
            .into_iter()
            .map(|item| (item.id, item.qty))
            .collect();

        let mut returned_by_order: HashMap<i32, HashMap<i32, i32>> = HashMap::new();
        for order_id in order_ids {
            returned_by_order.insert(order_id, Self::returned_qty_map(db, order_id).await?);
        }

        let store_names: HashMap<i32, String> = stores::Entity::find()
            .filter(stores::Column::Id.is_in(store_ids))
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|store| (store.id, store.name_store))
            .collect();

        let user_names = Self::user_names(db, user_ids).await;

        let cash_refunds: HashMap<i32, cash_transactions::Model> =
            cash_transactions::Entity::find()
                .filter(cash_transactions::Column::ReferenceType.eq("RETURN"))
                .filter(cash_transactions::Column::ReferenceId.is_in(return_ids))
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|tx| (tx.reference_id.unwrap_or(0), tx))
                .collect();

        let mut result = Vec::with_capacity(models.len());
        for model in models {
            let returned_map = returned_by_order
                .get(&model.order_id)
                .cloned()
                .unwrap_or_default();

            let items = items_by_return
                .remove(&model.id)
                .unwrap_or_default()
                .into_iter()
                .map(|item| {
                    let invoice_q = *invoice_qty.get(&item.order_item_id).unwrap_or(&0);
                    let returned_total = *returned_map.get(&item.order_item_id).unwrap_or(&0);

                    dto_return::ReturnItem {
                        id: item.id,
                        return_id: item.return_id,
                        order_item_id: item.order_item_id,
                        product_id: item.product_id,
                        product_name: item.product_name,
                        price: item.price,
                        qty: item.qty,
                        subtotal: item.subtotal,
                        condition: item.condition,
                        notes: item.notes,
                        invoice_qty: invoice_q,
                        returned_before_qty: positive(returned_total - item.qty),
                        returnable_qty: positive(invoice_q - returned_total),
                    }
                })
                .collect();

            let cash_refund = if model.refund_method_id.as_deref() == Some("CASH") {
                cash_refunds
                    .get(&model.id)
                    .map(|tx| dto_return::CashRefundRecord {
                        cash_transaction_id: Some(tx.id),
                        session_id: Some(tx.session_id),
                        amount: tx.amount,
                    })
            } else {
                None
            };

            result.push(dto_return::SalesReturn {
                id: model.id,
                return_number: model.return_number,
                store_id: model.store_id,
                store_name: store_names
                    .get(&model.store_id)
                    .cloned()
                    .unwrap_or_else(|| format!("Store #{}", model.store_id)),
                order_id: model.order_id,
                order_number: model.order_number,
                status: model.status,
                total_amount: model.total_amount,
                refund_amount: model.refund_amount,
                refund_method_id: model.refund_method_id,
                reason: model.reason,
                notes: model.notes,
                created_by: model.created_by,
                created_by_name: user_names.get(&model.created_by).cloned(),
                approved_by: model.approved_by,
                approved_by_name: model
                    .approved_by
                    .and_then(|id| user_names.get(&id).cloned()),
                approved_at: model.approved_at.map(|v| v.to_rfc3339()),
                rejection_reason: model.rejection_reason,
                cash_refund,
                points_reversed: model.points_reversed.unwrap_or(Decimal::ZERO),
                redeem_reversed: model.redeem_reversed.unwrap_or(Decimal::ZERO),
                created_at: model.created_at.to_rfc3339(),
                updated_at: model.updated_at.to_rfc3339(),
                items,
            });
        }

        Ok(result)
    }

    pub async fn user_names(db: &DatabaseConnection, user_ids: Vec<i32>) -> HashMap<i32, String> {
        if user_ids.is_empty() {
            return HashMap::new();
        }

        users::Entity::find()
            .filter(users::Column::Id.is_in(user_ids))
            .all(db)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|user| (user.id, user.full_name))
            .collect()
    }

    pub async fn store_name(db: &DatabaseConnection, store_id: i32) -> Result<String, String> {
        stores::Entity::find_by_id(store_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .map(|store| store.name_store)
            .ok_or_else(|| "Store not found".to_string())
    }

    pub fn clean(value: Option<&str>) -> Option<String> {
        value
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    }
}

// ==================== AUDIT LOG QUERIES ====================

pub struct AuditRepository;

impl AuditRepository {
    pub async fn list(
        db: &DatabaseConnection,
        params: &dto_return::AuditLogQueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_return::AuditLog>, usize, usize), String> {
        let mut query = audit_logs::Entity::find();

        if let Some(module) = params.module.as_deref() {
            let module = module.trim();
            if !module.is_empty() {
                query = query.filter(audit_logs::Column::Module.eq(module.to_uppercase()));
            }
        }

        if let Some(action) = params.action.as_deref() {
            let action = action.trim();
            if !action.is_empty() {
                query = query.filter(audit_logs::Column::Action.eq(action.to_uppercase()));
            }
        }

        if let Some(entity_type) = params.entity_type.as_deref() {
            let entity_type = entity_type.trim();
            if !entity_type.is_empty() {
                query = query.filter(audit_logs::Column::EntityType.eq(entity_type.to_uppercase()));
            }
        }

        if let Some(entity_id) = params.entity_id {
            query = query.filter(audit_logs::Column::EntityId.eq(entity_id));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(audit_logs::Column::StoreId.eq(store_id));
        }

        if let Some(ids) = allowed_store_ids {
            query = query.filter(audit_logs::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(user_id) = params.user_id {
            query = query.filter(audit_logs::Column::UserId.eq(user_id));
        }

        if let Some(start) = params.start_date {
            query = query.filter(audit_logs::Column::CreatedAt.gte(day_start(start)));
        }

        if let Some(end) = params.end_date {
            query = query.filter(audit_logs::Column::CreatedAt.lt(day_end(end)));
        }

        query = query
            .order_by_desc(audit_logs::Column::CreatedAt)
            .order_by_desc(audit_logs::Column::Id);

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let user_ids: Vec<i32> = models.iter().map(|m| m.user_id).collect();
        let user_names = ReturnRepository::user_names(db, user_ids).await;

        let data = models
            .into_iter()
            .map(|m| dto_return::AuditLog {
                id: m.id,
                module: m.module,
                action: m.action,
                entity_type: m.entity_type,
                entity_id: m.entity_id,
                store_id: m.store_id,
                user_id: m.user_id,
                user_name: user_names.get(&m.user_id).cloned(),
                description: m.description,
                metadata: m.metadata,
                created_at: m.created_at.to_rfc3339(),
            })
            .collect();

        Ok((data, total_items, total_pages))
    }
}

// ==================== DATE HELPERS ====================

pub fn day_start(day: NaiveDate) -> DateTimeWithTimeZone {
    FixedOffset::east_opt(0)
        .and_then(|offset| {
            day.and_hms_opt(0, 0, 0)
                .map(|dt| offset.from_local_datetime(&dt))
        })
        .and_then(|dt| dt.single())
        .map(|dt| dt.fixed_offset())
        .unwrap_or_else(|| Utc::now().fixed_offset())
}

pub fn day_end(day: NaiveDate) -> DateTimeWithTimeZone {
    day.succ_opt()
        .map(day_start)
        .unwrap_or_else(|| Utc::now().into())
}

/// Nilai non-negatif (menggantikan `i32::max` agar tidak ambigu).
pub fn positive(value: i32) -> i32 {
    if value < 0 {
        0
    } else {
        value
    }
}

/// Nomor retur unik: `RTR-YYYYMMDD-XXXXXX`.
pub fn build_return_number(now: DateTimeWithTimeZone) -> String {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    format!(
        "RTR-{}-{}",
        now.format("%Y%m%d"),
        suffix[..6].to_uppercase()
    )
}

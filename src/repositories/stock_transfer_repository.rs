use std::collections::{HashMap, HashSet};

use chrono::{DateTime, FixedOffset, Utc};
use entity::{
    products, stock_movements, stock_transfer_items, stock_transfers, store_products, stores,
};
use sea_orm::{
    prelude::DateTimeWithTimeZone, sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait,
    Condition, DatabaseConnection, DatabaseTransaction, EntityTrait, ExprTrait, JoinType, Order,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, TransactionTrait,
};

use crate::dtos::dto_stock_transfer;

/// Pesan error khusus yang dipetakan service ke status HTTP tertentu.
pub const NOT_FOUND_MSG: &str = "Stock transfer not found";
pub const PRODUCT_NOT_FOUND_MSG: &str = "Product not found in source store";
pub const INVALID_STATUS_MSG: &str = "Stock transfer is not in a state that allows this action";
pub const NO_RECEIVABLE_ITEMS_MSG: &str = "Nothing to receive: all items already received";
pub const ITEM_NOT_FOUND_MSG: &str = "Transfer item not found";
pub const RECEIVE_OVERFLOW_MSG: &str = "Received quantity exceeds sent quantity";

pub const STATUS_PENDING: &str = "PENDING";
pub const STATUS_IN_TRANSIT: &str = "IN_TRANSIT";
pub const STATUS_RECEIVED: &str = "RECEIVED";
pub const STATUS_CANCELLED: &str = "CANCELLED";

/// Satu baris stock_movements yang dipakai untuk transfer.
struct TransferMovement<'a> {
    store_id: i32,
    product_id: i32,
    /// `OUT` (stok keluar dari toko asal) atau `IN` (masuk ke toko tujuan).
    kind: &'a str,
    quantity: i32,
    notes: String,
    created_by: i32,
    transfer_id: i32,
}

pub struct StockTransferRepository;

impl StockTransferRepository {
    // ==================== CREATE ====================

    /// Membuat dokumen transfer berstatus `PENDING` beserta itemnya.
    ///
    /// `product_ids` harus sudah divalidasi pemilik toko asal oleh service.
    pub async fn create(
        db: &DatabaseConnection,
        payload: &dto_stock_transfer::CreateStockTransferDto,
        created_by: i32,
        reference_number: &str,
        items: &[(i32, i32)],
    ) -> Result<i32, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let now: DateTimeWithTimeZone = Utc::now().into();

        let transfer = stock_transfers::ActiveModel {
            from_store_id: ActiveValue::Set(payload.from_store_id),
            to_store_id: ActiveValue::Set(payload.to_store_id),
            status: ActiveValue::Set(STATUS_PENDING.into()),
            reference_number: ActiveValue::Set(reference_number.into()),
            notes: ActiveValue::Set(payload.notes.clone()),
            created_by: ActiveValue::Set(created_by),
            approved_by: ActiveValue::Set(None),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        }
        .insert(&txn)
        .await
        .map_err(|e| e.to_string())?;

        for (product_id, quantity) in items {
            stock_transfer_items::ActiveModel {
                transfer_id: ActiveValue::Set(transfer.id),
                product_id: ActiveValue::Set(*product_id),
                quantity: ActiveValue::Set(*quantity),
                received_quantity: ActiveValue::Set(0),
                created_at: ActiveValue::Set(Some(now)),
                updated_at: ActiveValue::Set(Some(now)),
                ..Default::default()
            }
            .insert(&txn)
            .await
            .map_err(|e| e.to_string())?;
        }

        txn.commit().await.map_err(|e| e.to_string())?;
        Ok(transfer.id)
    }

    // ==================== SEND (PENDING -> IN_TRANSIT) ====================

    /// Kurangi stok toko asal untuk seluruh item lalu tandai `IN_TRANSIT`.
    ///
    /// Seluruh item dalam satu transaksi: bila satu produk kurang stok atau
    /// tidak ada di toko asal, tidak ada perubahan yang tersimpan.
    pub async fn send(
        db: &DatabaseConnection,
        transfer_id: i32,
        created_by: i32,
    ) -> Result<(), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let now: DateTimeWithTimeZone = Utc::now().into();

        let result = Self::send_txn(&txn, transfer_id, created_by, now).await;

        match result {
            Ok(()) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(())
            }
            Err(e) => {
                txn.rollback().await.map_err(|e| e.to_string())?;
                Err(e)
            }
        }
    }

    async fn send_txn(
        txn: &DatabaseTransaction,
        transfer_id: i32,
        created_by: i32,
        now: DateTimeWithTimeZone,
    ) -> Result<(), String> {
        // Kunci dokumen supaya dua request "kirim" tidak jalan bersamaan.
        let transfer = stock_transfers::Entity::find_by_id(transfer_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NOT_FOUND_MSG.to_string())?;

        if transfer.status != STATUS_PENDING {
            return Err(INVALID_STATUS_MSG.into());
        }

        let items = stock_transfer_items::Entity::find()
            .filter(stock_transfer_items::Column::TransferId.eq(transfer_id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;

        for item in &items {
            // Kunci baris stok toko asal agar pengurangan tidak balapan.
            let stock = store_products::Entity::find()
                .filter(store_products::Column::StoreId.eq(transfer.from_store_id))
                .filter(store_products::Column::ProductId.eq(item.product_id))
                .filter(store_products::Column::IsActive.eq(true))
                .lock_exclusive()
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| PRODUCT_NOT_FOUND_MSG.to_string())?;

            if stock.stock < item.quantity {
                return Err(format!(
                    "Insufficient stock for product {} (available {}, requested {})",
                    item.product_id, stock.stock, item.quantity
                ));
            }

            // Gunakan ekspresi SQL agar pengurangan atomik pada level database.
            store_products::Entity::update_many()
                .col_expr(
                    store_products::Column::Stock,
                    Expr::col(store_products::Column::Stock).sub(item.quantity),
                )
                .col_expr(store_products::Column::UpdatedAt, Expr::value(now))
                .filter(store_products::Column::StoreId.eq(transfer.from_store_id))
                .filter(store_products::Column::ProductId.eq(item.product_id))
                .exec(txn)
                .await
                .map_err(|e| e.to_string())?;

            Self::insert_movement(
                txn,
                TransferMovement {
                    store_id: transfer.from_store_id,
                    product_id: item.product_id,
                    kind: "OUT",
                    quantity: item.quantity,
                    notes: format!("Transfer stock {} (out)", transfer.reference_number),
                    created_by,
                    transfer_id,
                },
                now,
            )
            .await?;
        }

        let mut model: stock_transfers::ActiveModel = transfer.into();
        model.status = ActiveValue::Set(STATUS_IN_TRANSIT.into());
        model.updated_at = ActiveValue::Set(Some(now));
        model.update(txn).await.map_err(|e| e.to_string())?;

        Ok(())
    }

    // ==================== RECEIVE (IN_TRANSIT -> RECEIVED) ====================

    /// Tambah stok toko tujuan sesuai `received_quantity`.
    ///
    /// `received` berisi pasangan `(product_id, received_quantity)`; item yang
    /// tidak disebutkan dianggap diterima penuh.
    pub async fn receive(
        db: &DatabaseConnection,
        transfer_id: i32,
        received: &[(i32, i32)],
        notes: Option<&str>,
        received_by: i32,
    ) -> Result<(), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let now: DateTimeWithTimeZone = Utc::now().into();

        let result = Self::receive_txn(&txn, transfer_id, received, notes, received_by, now).await;

        match result {
            Ok(()) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(())
            }
            Err(e) => {
                txn.rollback().await.map_err(|e| e.to_string())?;
                Err(e)
            }
        }
    }

    async fn receive_txn(
        txn: &DatabaseTransaction,
        transfer_id: i32,
        received: &[(i32, i32)],
        notes: Option<&str>,
        received_by: i32,
        now: DateTimeWithTimeZone,
    ) -> Result<(), String> {
        let transfer = stock_transfers::Entity::find_by_id(transfer_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NOT_FOUND_MSG.to_string())?;

        if transfer.status != STATUS_IN_TRANSIT {
            return Err(INVALID_STATUS_MSG.into());
        }

        let items = stock_transfer_items::Entity::find()
            .filter(stock_transfer_items::Column::TransferId.eq(transfer_id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;

        let mut overrides: HashMap<i32, i32> = HashMap::new();
        for (product_id, quantity) in received {
            if !items.iter().any(|i| i.product_id == *product_id) {
                return Err(ITEM_NOT_FOUND_MSG.into());
            }
            if overrides.insert(*product_id, *quantity).is_some() {
                return Err(format!("Product {} is listed more than once", product_id));
            }
        }

        let mut pending = 0;

        for item in &items {
            let to_receive = match overrides.get(&item.product_id) {
                Some(q) => *q,
                None => std::cmp::max(item.quantity - item.received_quantity, 0),
            };

            if to_receive == 0 {
                continue;
            }
            if to_receive < 0 {
                return Err(RECEIVE_OVERFLOW_MSG.into());
            }
            if item.received_quantity + to_receive > item.quantity {
                return Err(RECEIVE_OVERFLOW_MSG.into());
            }

            // Tambah stok tujuan: upsert bila produk belum pernah dijual di
            // toko tujuan (baris store_products belum ada).
            let existing = store_products::Entity::find()
                .filter(store_products::Column::StoreId.eq(transfer.to_store_id))
                .filter(store_products::Column::ProductId.eq(item.product_id))
                .lock_exclusive()
                .one(txn)
                .await
                .map_err(|e| e.to_string())?;

            match existing {
                Some(row) => {
                    store_products::Entity::update_many()
                        .col_expr(
                            store_products::Column::Stock,
                            Expr::col(store_products::Column::Stock).add(to_receive),
                        )
                        .col_expr(store_products::Column::UpdatedAt, Expr::value(now))
                        .filter(store_products::Column::Id.eq(row.id))
                        .exec(txn)
                        .await
                        .map_err(|e| e.to_string())?;
                }
                None => {
                    store_products::ActiveModel {
                        store_id: ActiveValue::Set(transfer.to_store_id),
                        product_id: ActiveValue::Set(item.product_id),
                        stock: ActiveValue::Set(to_receive),
                        min_stock: ActiveValue::Set(0),
                        is_active: ActiveValue::Set(true),
                        updated_at: ActiveValue::Set(Some(now)),
                        ..Default::default()
                    }
                    .insert(txn)
                    .await
                    .map_err(|e| e.to_string())?;
                }
            }

            stock_transfer_items::Entity::update_many()
                .col_expr(
                    stock_transfer_items::Column::ReceivedQuantity,
                    Expr::col(stock_transfer_items::Column::ReceivedQuantity).add(to_receive),
                )
                .col_expr(stock_transfer_items::Column::UpdatedAt, Expr::value(now))
                .filter(stock_transfer_items::Column::Id.eq(item.id))
                .exec(txn)
                .await
                .map_err(|e| e.to_string())?;

            pending += 1;

            Self::insert_movement(
                txn,
                TransferMovement {
                    store_id: transfer.to_store_id,
                    product_id: item.product_id,
                    kind: "IN",
                    quantity: to_receive,
                    notes: format!("Transfer stock {} (in)", transfer.reference_number),
                    created_by: received_by,
                    transfer_id,
                },
                now,
            )
            .await?;
        }

        if pending == 0 {
            return Err(NO_RECEIVABLE_ITEMS_MSG.into());
        }

        let mut model: stock_transfers::ActiveModel = transfer.into();
        model.status = ActiveValue::Set(STATUS_RECEIVED.into());
        model.approved_by = ActiveValue::Set(Some(received_by));
        model.updated_at = ActiveValue::Set(Some(now));
        model.notes = ActiveValue::Set(Self::merge_notes(model.notes.unwrap(), notes));
        model.update(txn).await.map_err(|e| e.to_string())?;

        Ok(())
    }

    // ==================== CANCEL (PENDING/CANCELLED) ====================

    /// Batalkan dokumen yang belum dikirim; stok tidak berubah.
    pub async fn cancel(db: &DatabaseConnection, transfer_id: i32) -> Result<(), String> {
        let transfer = stock_transfers::Entity::find_by_id(transfer_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NOT_FOUND_MSG.to_string())?;

        if transfer.status != STATUS_PENDING {
            return Err(INVALID_STATUS_MSG.into());
        }

        let now: DateTimeWithTimeZone = Utc::now().into();

        stock_transfers::Entity::update_many()
            .col_expr(
                stock_transfers::Column::Status,
                Expr::value(STATUS_CANCELLED),
            )
            .col_expr(stock_transfers::Column::UpdatedAt, Expr::value(now))
            .filter(stock_transfers::Column::Id.eq(transfer_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(())
    }

    // ==================== REFERENCE NUMBER ====================

    /// Ganti nomor sementara menjadi nomor final berbasis ID dokumen.
    pub async fn rename_reference(
        db: &DatabaseConnection,
        transfer_id: i32,
        reference_number: &str,
    ) -> Result<(), String> {
        stock_transfers::Entity::update_many()
            .col_expr(
                stock_transfers::Column::ReferenceNumber,
                Expr::value(reference_number),
            )
            .filter(stock_transfers::Column::Id.eq(transfer_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(())
    }

    // ==================== GET ONE ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        transfer_id: i32,
    ) -> Result<Option<dto_stock_transfer::StockTransfer>, String> {
        let transfers = Self::load_transfers(db, vec![transfer_id]).await?;
        Ok(transfers.into_iter().next())
    }

    // ==================== GET ALL (PAGINATION) ====================

    pub async fn get_all(
        db: &DatabaseConnection,
        params: &dto_stock_transfer::StockTransferQueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_stock_transfer::StockTransfer>, usize, usize), String> {
        let mut query = stock_transfers::Entity::find();

        if !params.search.is_empty() {
            query = query.filter(stock_transfers::Column::ReferenceNumber.contains(&params.search));
        }

        if let Some(status) = params.status.as_deref() {
            let status = status.to_ascii_uppercase();
            if ![
                STATUS_PENDING,
                STATUS_IN_TRANSIT,
                STATUS_RECEIVED,
                STATUS_CANCELLED,
            ]
            .contains(&status.as_str())
            {
                return Err("Invalid status filter".into());
            }
            query = query.filter(stock_transfers::Column::Status.eq(status));
        }

        if let Some(from_store_id) = params.from_store_id {
            query = query.filter(stock_transfers::Column::FromStoreId.eq(from_store_id));
        }

        if let Some(to_store_id) = params.to_store_id {
            query = query.filter(stock_transfers::Column::ToStoreId.eq(to_store_id));
        }

        // Dokumen terlihat bila salah satu sisinya ada dalam lingkup user.
        if let Some(ids) = allowed_store_ids {
            query = query.filter(
                Condition::any()
                    .add(stock_transfers::Column::FromStoreId.is_in(ids.to_vec()))
                    .add(stock_transfers::Column::ToStoreId.is_in(ids.to_vec())),
            );
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            Order::Desc
        } else {
            Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "reference_number" => {
                query.order_by(stock_transfers::Column::ReferenceNumber, direction)
            }
            "status" => query.order_by(stock_transfers::Column::Status, direction),
            "updated_at" => query.order_by(stock_transfers::Column::UpdatedAt, direction),
            "created_at" => query.order_by(stock_transfers::Column::CreatedAt, direction),
            _ => query.order_by(stock_transfers::Column::Id, direction),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1) as u64;
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let rows = paginator
            .fetch_page(current_page.saturating_sub(1))
            .await
            .map_err(|e| e.to_string())?;

        let ids = rows.iter().map(|r| r.id).collect::<Vec<_>>();
        let transfers = Self::load_transfers(db, ids).await?;

        Ok((transfers, total_items, total_pages))
    }

    // ==================== HELPERS ====================

    /// Muat dokumen lengkap (nama toko + item + nama produk) tanpa query N+1.
    async fn load_transfers(
        db: &DatabaseConnection,
        ids: Vec<i32>,
    ) -> Result<Vec<dto_stock_transfer::StockTransfer>, String> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        let transfers = stock_transfers::Entity::find()
            .filter(stock_transfers::Column::Id.is_in(ids.clone()))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let store_ids: HashSet<i32> = transfers
            .iter()
            .flat_map(|t| [t.from_store_id, t.to_store_id])
            .collect();

        let store_names: HashMap<i32, String> = stores::Entity::find()
            .filter(stores::Column::Id.is_in(store_ids.into_iter().collect::<Vec<_>>()))
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|s| (s.id, s.name_store))
            .collect();

        let item_rows = stock_transfer_items::Entity::find()
            .select_also(products::Entity)
            .join(
                JoinType::LeftJoin,
                stock_transfer_items::Entity::belongs_to(products::Entity)
                    .from(stock_transfer_items::Column::ProductId)
                    .to(products::Column::Id)
                    .into(),
            )
            .filter(stock_transfer_items::Column::TransferId.is_in(ids.clone()))
            .order_by_asc(stock_transfer_items::Column::Id)
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let mut grouped: HashMap<i32, Vec<dto_stock_transfer::StockTransferItem>> = HashMap::new();
        for (item, product) in item_rows {
            grouped.entry(item.transfer_id).or_default().push(
                dto_stock_transfer::StockTransferItem {
                    id: item.id,
                    product_id: item.product_id,
                    product_name: product.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
                    sku: product.as_ref().map(|p| p.sku.clone()).unwrap_or_default(),
                    quantity: item.quantity,
                    received_quantity: item.received_quantity,
                },
            );
        }

        Ok(transfers
            .into_iter()
            .map(|t| {
                let items = grouped.remove(&t.id).unwrap_or_default();
                let total_quantity = items.iter().map(|i| i.quantity).sum();
                let total_received_quantity = items.iter().map(|i| i.received_quantity).sum();

                dto_stock_transfer::StockTransfer {
                    id: t.id,
                    reference_number: t.reference_number,
                    from_store_id: t.from_store_id,
                    from_store_name: store_names
                        .get(&t.from_store_id)
                        .cloned()
                        .unwrap_or_default(),
                    to_store_id: t.to_store_id,
                    to_store_name: store_names.get(&t.to_store_id).cloned().unwrap_or_default(),
                    status: t.status,
                    notes: t.notes,
                    created_by: t.created_by,
                    approved_by: t.approved_by,
                    created_at: t.created_at.map(|v| v.to_rfc3339()),
                    updated_at: t.updated_at.map(|v| v.to_rfc3339()),
                    items,
                    total_quantity,
                    total_received_quantity,
                }
            })
            .collect())
    }

    /// Validasi produk sudah di-assign & aktif di toko asal dan kembalikan
    /// pasangan unik `(product_id, quantity)`.
    pub async fn resolve_items(
        db: &DatabaseConnection,
        from_store_id: i32,
        items: &[dto_stock_transfer::CreateStockTransferItemDto],
    ) -> Result<Vec<(i32, i32)>, String> {
        let product_ids = items.iter().map(|i| i.product_id).collect::<HashSet<_>>();

        let assigned: HashSet<i32> = store_products::Entity::find()
            .select_only()
            .column(store_products::Column::ProductId)
            .filter(
                store_products::Column::ProductId
                    .is_in(product_ids.iter().copied().collect::<Vec<_>>()),
            )
            .filter(store_products::Column::StoreId.eq(from_store_id))
            .filter(store_products::Column::IsActive.eq(true))
            .into_tuple::<i32>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();

        let mut resolved: Vec<(i32, i32)> = Vec::with_capacity(items.len());
        for item in items {
            if !assigned.contains(&item.product_id) {
                return Err(format!(
                    "Product {} is not assigned to the source store",
                    item.product_id
                ));
            }
            if let Some(existing) = resolved.iter_mut().find(|(id, _)| *id == item.product_id) {
                existing.1 += item.quantity;
            } else {
                resolved.push((item.product_id, item.quantity));
            }
        }

        Ok(resolved)
    }

    /// Nomor dokumen: `TRF-YYYYMMDD-000123`.
    pub fn build_reference_number(id: i32, now: DateTime<FixedOffset>) -> String {
        format!("TRF-{}-{:06}", now.format("%Y%m%d"), id)
    }

    async fn insert_movement(
        txn: &DatabaseTransaction,
        m: TransferMovement<'_>,
        now: DateTimeWithTimeZone,
    ) -> Result<(), String> {
        stock_movements::ActiveModel {
            store_id: ActiveValue::Set(m.store_id),
            product_id: ActiveValue::Set(m.product_id),
            r#type: ActiveValue::Set(m.kind.into()),
            quantity: ActiveValue::Set(m.quantity),
            reference_type: ActiveValue::Set("STOCK_TRANSFER".into()),
            reference_id: ActiveValue::Set(m.transfer_id),
            notes: ActiveValue::Set(m.notes),
            created_by: ActiveValue::Set(m.created_by),
            created_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    fn merge_notes(existing: Option<String>, extra: Option<&str>) -> Option<String> {
        match (existing, extra.map(str::trim).filter(|s| !s.is_empty())) {
            (Some(base), Some(add)) => Some(format!("{} | {}", base, add)),
            (Some(base), None) => Some(base),
            (None, Some(add)) => Some(add.to_string()),
            (None, None) => None,
        }
    }
}

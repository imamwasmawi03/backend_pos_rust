//! Repository order WhatsApp.
//!
//! Semua fungsi di sini **tidak** melakukan otorisasi. Filter toko ditentukan
//! service setelah scope user diresolusi. Pembuatan order berjalan dalam satu
//! transaksi: stok dikunci, divalidasi ulang, lalu dikurangi bersama order,
//! item, dan pembayaran.

use chrono::Utc;
use rust_decimal::Decimal;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, DatabaseConnection, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use entity::{
    customers, order_items, orders, payments, products, store_products,
    whatsapp_order_conversations, whatsapp_orders,
};

use crate::dtos::dto_category::PaginationMeta;

/// Satu baris keranjang yang disimpan di `draft_items`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftItem {
    pub product_id: i32,
    pub name: String,
    pub price: Decimal,
    pub qty: i32,
}

/// Produk yang boleh dijual di toko (assignment aktif dan punya harga).
#[derive(Debug, Clone)]
pub struct SellableProduct {
    pub product_id: i32,
    pub name: String,
    pub sku: String,
    pub stock: i32,
    pub price: Decimal,
}

/// Order WhatsApp beserta order POS dan item-itemnya.
#[derive(Debug, Clone)]
pub struct WhatsAppOrderView {
    pub link: whatsapp_orders::Model,
    pub order: orders::Model,
    pub items: Vec<order_items::Model>,
}

/// Hasil pembuatan order dari percakapan.
#[derive(Debug, Clone)]
pub struct CreatedWhatsAppOrder {
    pub link: whatsapp_orders::Model,
    pub order: orders::Model,
    pub items: Vec<order_items::Model>,
}

pub struct WhatsAppOrderRepository;

fn pagination(page: usize, page_size: usize, total: u64) -> PaginationMeta {
    let total_pages = if page_size == 0 {
        0
    } else {
        total.div_ceil(page_size as u64) as usize
    };
    PaginationMeta {
        current_page: page,
        page_size,
        total_items: total as usize,
        total_pages,
    }
}

fn digits(value: &str) -> String {
    value.chars().filter(|c| c.is_ascii_digit()).collect()
}

impl WhatsAppOrderRepository {
    // ==================== PRODUK ====================

    pub async fn list_sellable_products(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<Vec<SellableProduct>, String> {
        let assignments = store_products::Entity::find()
            .filter(store_products::Column::StoreId.eq(store_id))
            .filter(store_products::Column::IsActive.eq(true))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        if assignments.is_empty() {
            return Ok(Vec::new());
        }

        let ids: Vec<i32> = assignments.iter().map(|row| row.product_id).collect();
        let catalog = products::Entity::find()
            .filter(products::Column::Id.is_in(ids))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;
        let catalog: std::collections::HashMap<i32, products::Model> =
            catalog.into_iter().map(|p| (p.id, p)).collect();

        let mut rows = Vec::new();
        for assignment in assignments {
            let Some(product) = catalog.get(&assignment.product_id) else {
                continue;
            };
            let price = assignment.selling_price.or(product.selling_price);
            let Some(price) = price else {
                continue;
            };
            rows.push(SellableProduct {
                product_id: product.id,
                name: product.name.clone(),
                sku: product.sku.clone(),
                stock: assignment.stock,
                price,
            });
        }

        rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(rows)
    }

    /// Cari pelanggan toko berdasarkan nomor WhatsApp (perbandingan digit).
    pub async fn find_customer_by_phone(
        db: &DatabaseConnection,
        store_id: i32,
        phone: &str,
    ) -> Result<Option<customers::Model>, String> {
        let target = digits(phone);
        if target.is_empty() {
            return Ok(None);
        }
        let suffix: String = target
            .chars()
            .rev()
            .take(9)
            .collect::<String>()
            .chars()
            .rev()
            .collect();

        let candidates = customers::Entity::find()
            .filter(customers::Column::StoreId.eq(store_id))
            .filter(customers::Column::Phone.contains(&suffix))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(candidates
            .into_iter()
            .find(|row| digits(&row.phone) == target || digits(&row.phone).ends_with(&suffix)))
    }

    // ==================== PERCAKAPAN ====================

    pub async fn upsert_conversation(
        db: &DatabaseConnection,
        store_id: i32,
        session_id: i32,
        phone: &str,
        push_name: Option<&str>,
        state: &str,
        customer_id: Option<i32>,
        draft: &[DraftItem],
    ) -> Result<whatsapp_order_conversations::Model, String> {
        use sea_orm::sea_query::OnConflict;

        let now = Utc::now().fixed_offset();
        let draft_json = serde_json::to_value(draft).map_err(|e| e.to_string())?;

        // Satu baris per `(session_id, phone_number)`. Upsert atomik memakai
        // unique index agar dua pesan berurutan tidak gagal karena balapan
        // baca-lalu-tulis.
        let active = whatsapp_order_conversations::ActiveModel {
            store_id: Set(store_id),
            session_id: Set(session_id),
            phone_number: Set(phone.to_string()),
            push_name: Set(push_name.map(str::to_string)),
            customer_id: Set(customer_id),
            state: Set(state.to_string()),
            draft_items: Set(Some(draft_json)),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        };

        whatsapp_order_conversations::Entity::insert(active)
            .on_conflict(
                OnConflict::columns([
                    whatsapp_order_conversations::Column::SessionId,
                    whatsapp_order_conversations::Column::PhoneNumber,
                ])
                .update_columns([
                    whatsapp_order_conversations::Column::StoreId,
                    whatsapp_order_conversations::Column::PushName,
                    whatsapp_order_conversations::Column::CustomerId,
                    whatsapp_order_conversations::Column::State,
                    whatsapp_order_conversations::Column::DraftItems,
                    whatsapp_order_conversations::Column::UpdatedAt,
                ])
                .to_owned(),
            )
            .exec_with_returning(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn delete_conversation(
        db: &DatabaseConnection,
        session_id: i32,
        phone: &str,
    ) -> Result<(), String> {
        whatsapp_order_conversations::Entity::delete_many()
            .filter(whatsapp_order_conversations::Column::SessionId.eq(session_id))
            .filter(whatsapp_order_conversations::Column::PhoneNumber.eq(phone))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ==================== PEMBUATAN ORDER ====================

    /// Klaim percakapan (`SELECT ... FOR UPDATE`) lalu buat order.
    ///
    /// Klaim dilakukan di dalam transaksi yang sama dengan pembuatan order,
    /// sehingga dua balasan `#ya` yang datang bersamaan tidak bisa membuat dua
    /// order.
    pub async fn create_order_from_conversation(
        db: &DatabaseConnection,
        store_id: i32,
        session_id: i32,
        phone: &str,
        chat_jid: Option<&str>,
        push_name: Option<&str>,
    ) -> Result<CreatedWhatsAppOrder, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = Self::create_order_in_transaction(
            &txn, store_id, session_id, phone, chat_jid, push_name,
        )
        .await;

        match result {
            Ok(created) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(created)
            }
            Err(error) => {
                let _ = txn.rollback().await;
                Err(error)
            }
        }
    }

    async fn create_order_in_transaction(
        txn: &sea_orm::DatabaseTransaction,
        store_id: i32,
        session_id: i32,
        phone: &str,
        chat_jid: Option<&str>,
        push_name: Option<&str>,
    ) -> Result<CreatedWhatsAppOrder, String> {
        let conversation = whatsapp_order_conversations::Entity::find()
            .filter(whatsapp_order_conversations::Column::SessionId.eq(session_id))
            .filter(whatsapp_order_conversations::Column::PhoneNumber.eq(phone))
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Tidak ada pesanan yang menunggu konfirmasi".to_string())?;

        let draft: Vec<DraftItem> = conversation
            .draft_items
            .clone()
            .map(|value| serde_json::from_value::<Vec<DraftItem>>(value))
            .transpose()
            .map_err(|e| format!("Keranjang tidak valid: {e}"))?
            .unwrap_or_default();

        if draft.is_empty() {
            return Err("Tidak ada pesanan yang menunggu konfirmasi".to_string());
        }

        let store = entity::stores::Entity::find_by_id(store_id)
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Toko tidak ditemukan".to_string())?;

        let now = Utc::now().fixed_offset();
        let order_number = format!("WA-{}", Utc::now().timestamp_micros());
        let mut subtotal = Decimal::ZERO;
        let mut lines: Vec<(i32, String, Decimal, i32, Decimal)> = Vec::new();

        for item in &draft {
            if item.qty <= 0 {
                return Err(format!("Jumlah untuk {} tidak valid", item.name));
            }

            let assignment = store_products::Entity::find()
                .filter(store_products::Column::StoreId.eq(store_id))
                .filter(store_products::Column::ProductId.eq(item.product_id))
                .filter(store_products::Column::IsActive.eq(true))
                .lock_exclusive()
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Produk {} tidak tersedia di toko ini", item.name))?;

            let product = products::Entity::find_by_id(item.product_id)
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Produk {} tidak ditemukan", item.name))?;

            if assignment.stock < item.qty {
                return Err(format!(
                    "Stok {} tidak cukup. Tersedia {}, diminta {}",
                    product.name, assignment.stock, item.qty
                ));
            }

            let price = assignment
                .selling_price
                .or(product.selling_price)
                .ok_or_else(|| format!("Produk {} belum punya harga jual", product.name))?;
            let line_total = price * Decimal::from(item.qty);
            subtotal += line_total;
            lines.push((
                product.id,
                product.name.clone(),
                price,
                item.qty,
                line_total,
            ));

            let new_stock = assignment.stock - item.qty;
            let mut stock_active: store_products::ActiveModel = assignment.into();
            stock_active.stock = Set(new_stock);
            stock_active.updated_at = Set(Some(now));
            stock_active.update(txn).await.map_err(|e| e.to_string())?;
        }

        let total = subtotal;
        let customer_id = conversation.customer_id;

        let order = orders::ActiveModel {
            user_id: Set(store.owner_id),
            store_id: Set(store_id),
            order_number: Set(order_number),
            status: Set("PENDING".to_string()),
            subtotal: Set(Some(subtotal)),
            shipping_cost: Set(Some(Decimal::ZERO)),
            discount: Set(Some(Decimal::ZERO)),
            customer_id: Set(customer_id),
            tax_amount: Set(Some(Decimal::ZERO)),
            service_charge: Set(Some(Decimal::ZERO)),
            total: Set(Some(total)),
            shipping_name: Set(push_name
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("Pelanggan WhatsApp")
                .to_string()),
            shipping_phone: Set(phone.to_string()),
            shipping_address: Set(String::new()),
            payment_method_id: Set("WHATSAPP".to_string()),
            payment_status: Set("PENDING".to_string()),
            created_at: Set(Some(now)),
            updated_at: Set(Some(now)),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|e| e.to_string())?;

        let mut saved_items = Vec::new();
        for (product_id, name, price, qty, line_total) in lines {
            let saved = order_items::ActiveModel {
                order_id: Set(order.id),
                product_id: Set(product_id),
                product_name: Set(name),
                price: Set(Some(price)),
                qty: Set(qty),
                subtotal: Set(Some(line_total)),
                created_at: Set(Some(now)),
                updated_at: Set(Some(now)),
                ..Default::default()
            }
            .insert(txn)
            .await
            .map_err(|e| e.to_string())?;
            saved_items.push(saved);
        }

        payments::ActiveModel {
            order_id: Set(order.id),
            payment_method_id: Set("WHATSAPP".to_string()),
            amount: Set(Some(total)),
            paid_amount: Set(Some(Decimal::ZERO)),
            change_amount: Set(Some(Decimal::ZERO)),
            reference_number: Set(String::new()),
            status: Set("PENDING".to_string()),
            paid_at: Set(None),
            created_by: Set(store.owner_id),
            created_at: Set(Some(now)),
            updated_at: Set(Some(now)),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|e| e.to_string())?;

        let link = whatsapp_orders::ActiveModel {
            order_id: Set(order.id),
            store_id: Set(store_id),
            session_id: Set(session_id),
            conversation_id: Set(Some(conversation.id)),
            customer_id: Set(customer_id),
            phone_number: Set(phone.to_string()),
            chat_jid: Set(chat_jid.map(str::to_string)),
            push_name: Set(push_name.map(str::to_string)),
            created_at: Set(now),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|e| e.to_string())?;

        whatsapp_order_conversations::Entity::delete_by_id(conversation.id)
            .exec(txn)
            .await
            .map_err(|e| e.to_string())?;

        Ok(CreatedWhatsAppOrder {
            link,
            order,
            items: saved_items,
        })
    }

    // ==================== DAFTAR & AKSI ====================

    pub async fn last_order_for_phone(
        db: &DatabaseConnection,
        store_id: i32,
        phone: &str,
    ) -> Result<Option<WhatsAppOrderView>, String> {
        let link = whatsapp_orders::Entity::find()
            .filter(whatsapp_orders::Column::StoreId.eq(store_id))
            .filter(whatsapp_orders::Column::PhoneNumber.eq(phone))
            .order_by_desc(whatsapp_orders::Column::CreatedAt)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        let Some(link) = link else {
            return Ok(None);
        };
        let order = orders::Entity::find_by_id(link.order_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;
        let Some(order) = order else {
            return Ok(None);
        };
        let items = order_items::Entity::find()
            .filter(order_items::Column::OrderId.eq(order.id))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(Some(WhatsAppOrderView { link, order, items }))
    }

    pub async fn list_orders(
        db: &DatabaseConnection,
        allowed_store_ids: Option<&[i32]>,
        store_id: Option<i32>,
        search: &str,
        status: &str,
        page: usize,
        page_size: usize,
    ) -> Result<(Vec<WhatsAppOrderView>, PaginationMeta), String> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);

        let mut query = whatsapp_orders::Entity::find();

        if let Some(ids) = allowed_store_ids {
            query = query.filter(whatsapp_orders::Column::StoreId.is_in(ids.to_vec()));
        }
        if let Some(store_id) = store_id {
            query = query.filter(whatsapp_orders::Column::StoreId.eq(store_id));
        }
        if !status.trim().is_empty() {
            let matching: Vec<i32> = orders::Entity::find()
                .filter(orders::Column::Status.eq(status.trim().to_ascii_uppercase()))
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|row| row.id)
                .collect();
            query = query.filter(whatsapp_orders::Column::OrderId.is_in(matching));
        }

        if !search.trim().is_empty() {
            let term = search.trim();
            let order_ids: Vec<i32> = orders::Entity::find()
                .filter(
                    Condition::any()
                        .add(orders::Column::OrderNumber.contains(term))
                        .add(orders::Column::ShippingName.contains(term))
                        .add(orders::Column::ShippingPhone.contains(term))
                        .add(orders::Column::Status.contains(term))
                        .add(orders::Column::PaymentStatus.contains(term)),
                )
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|row| row.id)
                .collect();
            let link_ids: Vec<i32> = whatsapp_orders::Entity::find()
                .filter(
                    Condition::any()
                        .add(whatsapp_orders::Column::PhoneNumber.contains(term))
                        .add(whatsapp_orders::Column::PushName.contains(term)),
                )
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|row| row.order_id)
                .collect();

            let mut combined = order_ids;
            combined.extend(link_ids);
            combined.sort_unstable();
            combined.dedup();
            query = query.filter(whatsapp_orders::Column::OrderId.is_in(combined));
        }

        let paginator = query
            .order_by_desc(whatsapp_orders::Column::CreatedAt)
            .paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let links = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let order_ids: Vec<i32> = links.iter().map(|row| row.order_id).collect();
        let order_rows = orders::Entity::find()
            .filter(orders::Column::Id.is_in(order_ids.clone()))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;
        let order_map: std::collections::HashMap<i32, orders::Model> =
            order_rows.into_iter().map(|row| (row.id, row)).collect();

        let item_rows = order_items::Entity::find()
            .filter(order_items::Column::OrderId.is_in(order_ids))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;
        let mut item_map: std::collections::HashMap<i32, Vec<order_items::Model>> =
            std::collections::HashMap::new();
        for item in item_rows {
            item_map.entry(item.order_id).or_default().push(item);
        }

        let mut rows = Vec::new();
        for link in links {
            let Some(order) = order_map.get(&link.order_id).cloned() else {
                continue;
            };
            let items = item_map.remove(&order.id).unwrap_or_default();
            rows.push(WhatsAppOrderView { link, order, items });
        }

        Ok((rows, pagination(page, page_size, total)))
    }

    pub async fn find_link_by_order(
        db: &DatabaseConnection,
        order_id: i32,
    ) -> Result<Option<whatsapp_orders::Model>, String> {
        whatsapp_orders::Entity::find()
            .filter(whatsapp_orders::Column::OrderId.eq(order_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_order_view(
        db: &DatabaseConnection,
        order_id: i32,
    ) -> Result<Option<WhatsAppOrderView>, String> {
        let Some(link) = Self::find_link_by_order(db, order_id).await? else {
            return Ok(None);
        };
        let Some(order) = orders::Entity::find_by_id(link.order_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        let items = order_items::Entity::find()
            .filter(order_items::Column::OrderId.eq(order.id))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(Some(WhatsAppOrderView { link, order, items }))
    }

    pub async fn cancel_order(
        db: &DatabaseConnection,
        order_id: i32,
    ) -> Result<orders::Model, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let result = Self::cancel_in_transaction(&txn, order_id).await;
        match result {
            Ok(order) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(order)
            }
            Err(error) => {
                let _ = txn.rollback().await;
                Err(error)
            }
        }
    }

    async fn cancel_in_transaction(
        txn: &sea_orm::DatabaseTransaction,
        order_id: i32,
    ) -> Result<orders::Model, String> {
        let order = orders::Entity::find_by_id(order_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Order tidak ditemukan".to_string())?;

        if order.status.eq_ignore_ascii_case("CANCELLED") {
            return Ok(order);
        }
        if order.payment_status.eq_ignore_ascii_case("PAID")
            || order.status.eq_ignore_ascii_case("COMPLETED")
        {
            return Err("Order yang sudah dibayar tidak bisa dibatalkan".to_string());
        }

        let now = Utc::now().fixed_offset();
        let items = order_items::Entity::find()
            .filter(order_items::Column::OrderId.eq(order.id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;

        for item in items {
            let assignment = store_products::Entity::find()
                .filter(store_products::Column::StoreId.eq(order.store_id))
                .filter(store_products::Column::ProductId.eq(item.product_id))
                .lock_exclusive()
                .one(txn)
                .await
                .map_err(|e| e.to_string())?;
            if let Some(assignment) = assignment {
                let restored = assignment.stock + item.qty;
                let mut active: store_products::ActiveModel = assignment.into();
                active.stock = Set(restored);
                active.updated_at = Set(Some(now));
                active.update(txn).await.map_err(|e| e.to_string())?;
            }
        }

        let mut active: orders::ActiveModel = order.into();
        active.status = Set("CANCELLED".to_string());
        active.payment_status = Set("CANCELLED".to_string());
        active.updated_at = Set(Some(now));
        let order = active.update(txn).await.map_err(|e| e.to_string())?;

        let payment_rows = payments::Entity::find()
            .filter(payments::Column::OrderId.eq(order.id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;
        for payment in payment_rows {
            let mut active: payments::ActiveModel = payment.into();
            active.status = Set("CANCELLED".to_string());
            active.updated_at = Set(Some(now));
            active.update(txn).await.map_err(|e| e.to_string())?;
        }

        Ok(order)
    }

    pub async fn confirm_order(
        db: &DatabaseConnection,
        order_id: i32,
    ) -> Result<(orders::Model, bool), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let result = Self::confirm_in_transaction(&txn, order_id).await;
        match result {
            Ok(order) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(order)
            }
            Err(error) => {
                let _ = txn.rollback().await;
                Err(error)
            }
        }
    }

    async fn confirm_in_transaction(
        txn: &sea_orm::DatabaseTransaction,
        order_id: i32,
    ) -> Result<(orders::Model, bool), String> {
        let order = orders::Entity::find_by_id(order_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Order tidak ditemukan".to_string())?;

        if order.payment_status.eq_ignore_ascii_case("PAID") {
            return Ok((order, false));
        }
        if order.status.eq_ignore_ascii_case("CANCELLED") {
            return Err("Order sudah dibatalkan".to_string());
        }

        let now = Utc::now().fixed_offset();
        let total = order.total.unwrap_or(Decimal::ZERO);

        let mut active: orders::ActiveModel = order.into();
        active.status = Set("COMPLETED".to_string());
        active.payment_status = Set("PAID".to_string());
        active.updated_at = Set(Some(now));
        let order = active.update(txn).await.map_err(|e| e.to_string())?;

        let existing = payments::Entity::find()
            .filter(payments::Column::OrderId.eq(order.id))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?;

        if let Some(payment) = existing {
            let mut active: payments::ActiveModel = payment.into();
            active.status = Set("PAID".to_string());
            active.paid_amount = Set(Some(total));
            active.amount = Set(Some(total));
            active.paid_at = Set(Some(now));
            active.updated_at = Set(Some(now));
            active.update(txn).await.map_err(|e| e.to_string())?;
        } else {
            payments::ActiveModel {
                order_id: Set(order.id),
                payment_method_id: Set(order.payment_method_id.clone()),
                amount: Set(Some(total)),
                paid_amount: Set(Some(total)),
                change_amount: Set(Some(Decimal::ZERO)),
                reference_number: Set(String::new()),
                status: Set("PAID".to_string()),
                paid_at: Set(Some(now)),
                created_by: Set(order.user_id),
                created_at: Set(Some(now)),
                updated_at: Set(Some(now)),
                ..Default::default()
            }
            .insert(txn)
            .await
            .map_err(|e| e.to_string())?;
        }

        Ok((order, true))
    }
}

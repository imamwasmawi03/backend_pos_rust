use chrono::{DateTime, FixedOffset, Utc};
use entity::{products, stock_movements, store_products};
use sea_orm::{
    prelude::DateTimeWithTimeZone,
    sea_query::{Expr, OnConflict},
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, ConnectionTrait, DatabaseConnection,
    DatabaseTransaction, EntityTrait, ExprTrait, JoinType, Order, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, TransactionTrait,
};

use crate::dtos::dto_stock;

const REDUCE_REASONS: [&str; 4] = ["SALE", "DAMAGED", "EXPIRED", "LOST"];

pub struct StockRepository;

/// Data satu baris stock_movements yang akan dicatat.
struct NewMovement<'a> {
    store_id: i32,
    product_id: i32,
    kind: &'a str,
    quantity: i32,
    reference_type: &'a str,
    reference_id: i32,
    notes: String,
    created_by: i32,
}

impl StockRepository {
    // ==================== ADD STOCK (UPSERT) ====================
    // Baris belum ada  -> INSERT (movement: IN / INITIAL_STOCK)
    // Baris sudah ada  -> UPDATE stock = stock + qty (movement: IN / PURCHASE)

    pub async fn add_stock(
        db: &DatabaseConnection,
        payload: &dto_stock::AddStockDto,
        created_by: i32,
    ) -> Result<dto_stock::StockBalance, String> {
        if payload.quantity <= 0 {
            return Err("Quantity must be greater than 0".into());
        }
        if payload.min_stock.unwrap_or(0) < 0 {
            return Err("Minimum stock cannot be negative".into());
        }

        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let now: DateTimeWithTimeZone = Utc::now().into();

        let result = Self::add_stock_txn(&txn, payload, created_by, now).await;

        match result {
            Ok(balance) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(balance)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    async fn add_stock_txn(
        txn: &DatabaseTransaction,
        payload: &dto_stock::AddStockDto,
        created_by: i32,
        now: DateTimeWithTimeZone,
    ) -> Result<dto_stock::StockBalance, String> {
        // Produk harus sudah di-assign dan aktif di toko ini. Assignment
        // adalah keputusan OWNER; staf toko tidak boleh membuatnya.
        let existing = store_products::Entity::find()
            .filter(store_products::Column::StoreId.eq(payload.store_id))
            .filter(store_products::Column::ProductId.eq(payload.product_id))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Product is not assigned to this store; assign it first".to_string())?;

        if !existing.is_active {
            return Err("Product is inactive in this store".to_string());
        }

        let (reference_type, default_note) = if existing.stock == 0 {
            ("INITIAL_STOCK", "Initial product stock")
        } else {
            ("PURCHASE", "Stock added")
        };

        store_products::Entity::insert(store_products::ActiveModel {
            store_id: ActiveValue::Set(payload.store_id),
            product_id: ActiveValue::Set(payload.product_id),
            stock: ActiveValue::Set(payload.quantity),
            min_stock: ActiveValue::Set(payload.min_stock.unwrap_or(0)),
            is_active: ActiveValue::Set(true),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::columns([
                store_products::Column::StoreId,
                store_products::Column::ProductId,
            ])
            // Saat konflik: tambah stok, min_stock tidak disentuh.
            .value(
                store_products::Column::Stock,
                Expr::col((store_products::Entity, store_products::Column::Stock))
                    .add(payload.quantity),
            )
            .value(store_products::Column::UpdatedAt, Expr::value(now))
            .to_owned(),
        )
        .exec_without_returning(txn)
        .await
        .map_err(|e| e.to_string())?;

        Self::insert_movement(
            txn,
            NewMovement {
                store_id: payload.store_id,
                product_id: payload.product_id,
                kind: "IN",
                quantity: payload.quantity,
                reference_type,
                reference_id: payload.reference_id.unwrap_or(0),
                notes: payload.notes.clone().unwrap_or_else(|| default_note.into()),
                created_by,
            },
            now,
        )
        .await?;

        Self::get_balance(txn, payload.store_id, payload.product_id).await
    }

    // ==================== REDUCE STOCK ====================
    // Penjualan, barang rusak, kadaluarsa, hilang.
    // Gagal jika baris stok tidak ada atau stok tidak cukup.

    pub async fn reduce_stock(
        db: &DatabaseConnection,
        payload: &dto_stock::ReduceStockDto,
        created_by: i32,
    ) -> Result<dto_stock::StockBalance, String> {
        if payload.quantity <= 0 {
            return Err("Quantity must be greater than 0".into());
        }

        let reason = payload.reason.to_uppercase();
        if !REDUCE_REASONS.contains(&reason.as_str()) {
            return Err(format!(
                "Invalid reason; allowed: {}",
                REDUCE_REASONS.join(", ")
            ));
        }

        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let now: DateTimeWithTimeZone = Utc::now().into();

        let result = Self::reduce_stock_txn(&txn, payload, &reason, created_by, now).await;

        match result {
            Ok(balance) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(balance)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    async fn reduce_stock_txn(
        txn: &DatabaseTransaction,
        payload: &dto_stock::ReduceStockDto,
        reason: &str,
        created_by: i32,
        now: DateTimeWithTimeZone,
    ) -> Result<dto_stock::StockBalance, String> {
        // Atomik: hanya berkurang jika stok cukup.
        let res = store_products::Entity::update_many()
            .col_expr(
                store_products::Column::Stock,
                Expr::col(store_products::Column::Stock).sub(payload.quantity),
            )
            .col_expr(store_products::Column::UpdatedAt, Expr::value(now))
            .filter(store_products::Column::StoreId.eq(payload.store_id))
            .filter(store_products::Column::ProductId.eq(payload.product_id))
            .filter(store_products::Column::IsActive.eq(true))
            .filter(store_products::Column::Stock.gte(payload.quantity))
            .exec(txn)
            .await
            .map_err(|e| e.to_string())?;

        if res.rows_affected == 0 {
            return Err("Stock not found or insufficient".into());
        }

        Self::insert_movement(
            txn,
            NewMovement {
                store_id: payload.store_id,
                product_id: payload.product_id,
                kind: "OUT",
                quantity: payload.quantity,
                reference_type: reason,
                reference_id: payload.reference_id.unwrap_or(0),
                notes: payload.notes.clone().unwrap_or_default(),
                created_by,
            },
            now,
        )
        .await?;

        Self::get_balance(txn, payload.store_id, payload.product_id).await
    }

    // ==================== ADJUST STOCK (STOK OPNAME) ====================
    // Set stok ke jumlah fisik. Movement ADJUST dengan quantity bertanda
    // (selisih: positif = bertambah, negatif = berkurang).
    // Jika tidak ada selisih, tidak ada movement.

    pub async fn adjust_stock(
        db: &DatabaseConnection,
        payload: &dto_stock::AdjustStockDto,
        created_by: i32,
    ) -> Result<dto_stock::StockBalance, String> {
        if payload.new_stock < 0 {
            return Err("Stock cannot be negative".into());
        }

        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let now: DateTimeWithTimeZone = Utc::now().into();

        let result = Self::adjust_stock_txn(&txn, payload, created_by, now).await;

        match result {
            Ok(balance) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(balance)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    async fn adjust_stock_txn(
        txn: &DatabaseTransaction,
        payload: &dto_stock::AdjustStockDto,
        created_by: i32,
        now: DateTimeWithTimeZone,
    ) -> Result<dto_stock::StockBalance, String> {
        // Kunci baris supaya selisih dihitung dari saldo yang konsisten.
        // (lock_exclusive didukung PostgreSQL/MySQL, tidak untuk SQLite.)
        let current = store_products::Entity::find()
            .filter(store_products::Column::StoreId.eq(payload.store_id))
            .filter(store_products::Column::ProductId.eq(payload.product_id))
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Product stock not found".to_string())?;

        let diff = payload.new_stock - current.stock;

        if diff == 0 {
            return Ok(dto_stock::StockBalance {
                store_id: current.store_id,
                product_id: current.product_id,
                stock: current.stock,
                min_stock: current.min_stock,
            });
        }

        let mut model: store_products::ActiveModel = current.into();
        model.stock = ActiveValue::Set(payload.new_stock);
        model.updated_at = ActiveValue::Set(Some(now));
        model.update(txn).await.map_err(|e| e.to_string())?;

        Self::insert_movement(
            txn,
            NewMovement {
                store_id: payload.store_id,
                product_id: payload.product_id,
                kind: "ADJUST",
                quantity: diff,
                reference_type: "STOCK_OPNAME",
                reference_id: payload.reference_id.unwrap_or(0),
                notes: payload
                    .notes
                    .clone()
                    .unwrap_or_else(|| "Stock opname".into()),
                created_by,
            },
            now,
        )
        .await?;

        Self::get_balance(txn, payload.store_id, payload.product_id).await
    }

    // ==================== UPDATE MIN STOCK ====================
    // Hanya pengaturan batas; stok tidak berubah, jadi tanpa movement.

    pub async fn update_min_stock(
        db: &DatabaseConnection,
        payload: &dto_stock::UpdateMinStockDto,
    ) -> Result<dto_stock::StockBalance, String> {
        if payload.min_stock < 0 {
            return Err("Minimum stock cannot be negative".into());
        }

        let now: DateTimeWithTimeZone = Utc::now().into();

        let res = store_products::Entity::update_many()
            .col_expr(
                store_products::Column::MinStock,
                Expr::value(payload.min_stock),
            )
            .col_expr(store_products::Column::UpdatedAt, Expr::value(now))
            .filter(store_products::Column::StoreId.eq(payload.store_id))
            .filter(store_products::Column::ProductId.eq(payload.product_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        if res.rows_affected == 0 {
            return Err("Product stock not found".into());
        }

        Self::get_balance(db, payload.store_id, payload.product_id).await
    }

    // ==================== GET ALL STOCKS (PAGINATION) ====================

    pub async fn get_all_stocks(
        db: &DatabaseConnection,
        params: &dto_stock::StockQueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_stock::Stock>, usize, usize), String> {
        // Join manual store_products -> products (tanpa perlu Related<>).
        let mut query = store_products::Entity::find()
            .select_also(products::Entity)
            .join(
                JoinType::InnerJoin,
                store_products::Entity::belongs_to(products::Entity)
                    .from(store_products::Column::ProductId)
                    .to(products::Column::Id)
                    .into(),
            );

        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(products::Column::Name.contains(&params.search))
                    .add(products::Column::Sku.contains(&params.search))
                    .add(products::Column::Barcode.contains(&params.search)),
            );
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(store_products::Column::StoreId.eq(store_id));
        }

        // Stok yang ditampilkan hanya untuk assignment aktif.
        query = query.filter(store_products::Column::IsActive.eq(true));

        // Batas kepemilikan: `None` = tanpa batas, `Some(list)` = hanya toko tsb.
        if let Some(ids) = allowed_store_ids {
            query = query.filter(store_products::Column::StoreId.is_in(ids.to_vec()));
        }

        // Stok menipis / habis: stock <= min_stock
        if params.low_stock {
            query = query.filter(
                Expr::col((store_products::Entity, store_products::Column::Stock)).lte(Expr::col(
                    (store_products::Entity, store_products::Column::MinStock),
                )),
            );
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            Order::Desc
        } else {
            Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "name" => query.order_by(products::Column::Name, direction),
            "sku" => query.order_by(products::Column::Sku, direction),
            "stock" => query.order_by(store_products::Column::Stock, direction),
            "updated_at" => query.order_by(store_products::Column::UpdatedAt, direction),
            _ => query.order_by_asc(store_products::Column::Id),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let rows = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let data = rows
            .into_iter()
            .filter_map(|(sp, product)| {
                product.map(|p| {
                    let effective_price = sp.selling_price.or(p.selling_price);
                    dto_stock::Stock {
                        id: sp.id,
                        store_id: sp.store_id,
                        product_id: sp.product_id,
                        product_name: p.name,
                        sku: p.sku,
                        barcode: p.barcode,
                        image_url: p.image_url,
                        selling_price: effective_price,
                        stock: sp.stock,
                        min_stock: sp.min_stock,
                        updated_at: sp.updated_at.map(|v| v.to_rfc3339()),
                    }
                })
            })
            .collect();

        Ok((data, total_items, total_pages))
    }

    // ==================== GET MOVEMENTS (PAGINATION) ====================

    pub async fn get_movements(
        db: &DatabaseConnection,
        params: &dto_stock::MovementQueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_stock::StockMovement>, usize, usize), String> {
        let mut query = stock_movements::Entity::find();

        if let Some(store_id) = params.store_id {
            query = query.filter(stock_movements::Column::StoreId.eq(store_id));
        }

        // Batas kepemilikan: `None` = tanpa batas, `Some(list)` = hanya toko tsb.
        if let Some(ids) = allowed_store_ids {
            query = query.filter(stock_movements::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(product_id) = params.product_id {
            query = query.filter(stock_movements::Column::ProductId.eq(product_id));
        }

        if let Some(kind) = params.movement_type.as_deref() {
            if !kind.is_empty() {
                query = query.filter(stock_movements::Column::Type.eq(kind.to_uppercase()));
            }
        }

        // Default: terbaru di atas.
        let direction = if params.order_direction.eq_ignore_ascii_case("asc") {
            Order::Asc
        } else {
            Order::Desc
        };

        query = query
            .order_by(stock_movements::Column::CreatedAt, direction.clone())
            .order_by(stock_movements::Column::Id, direction);

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let data = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|m| dto_stock::StockMovement {
                id: m.id,
                store_id: m.store_id,
                product_id: m.product_id,
                movement_type: m.r#type,
                quantity: m.quantity,
                reference_type: m.reference_type,
                reference_id: m.reference_id,
                notes: m.notes,
                created_by: m.created_by,
                created_at: m.created_at.map(|v| v.to_rfc3339()),
            })
            .collect();

        Ok((data, total_items, total_pages))
    }

    // ==================== HELPERS ====================

    async fn insert_movement(
        txn: &DatabaseTransaction,
        m: NewMovement<'_>,
        now: DateTime<FixedOffset>,
    ) -> Result<(), String> {
        stock_movements::ActiveModel {
            store_id: ActiveValue::Set(m.store_id),
            product_id: ActiveValue::Set(m.product_id),
            r#type: ActiveValue::Set(m.kind.into()),
            quantity: ActiveValue::Set(m.quantity),
            reference_type: ActiveValue::Set(m.reference_type.into()),
            reference_id: ActiveValue::Set(m.reference_id),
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

    async fn get_balance<C: ConnectionTrait>(
        conn: &C,
        store_id: i32,
        product_id: i32,
    ) -> Result<dto_stock::StockBalance, String> {
        let row = store_products::Entity::find()
            .filter(store_products::Column::StoreId.eq(store_id))
            .filter(store_products::Column::ProductId.eq(product_id))
            .one(conn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Product stock not found".to_string())?;

        Ok(dto_stock::StockBalance {
            store_id: row.store_id,
            product_id: row.product_id,
            stock: row.stock,
            min_stock: row.min_stock,
        })
    }
}

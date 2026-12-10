use entity::{products, store_products};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection,
    DatabaseTransaction, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, TransactionTrait,
};

use crate::dtos::dto_store_product;

pub struct StoreProductRepository;

impl StoreProductRepository {
    // ==================== GET ALL STORE PRODUCTS (POS / MANAJEMEN) ====================

    pub async fn get_all_store_products(
        db: &DatabaseConnection,
        params: &dto_store_product::QueryParams,
    ) -> Result<(Vec<dto_store_product::StoreProduct>, usize, usize), String> {
        // INNER JOIN, tetap 1 query.
        let mut query = store_products::Entity::find()
            .inner_join(products::Entity)
            .select_also(products::Entity)
            .filter(store_products::Column::StoreId.eq(params.store_id));

        // POS hanya menerima assignment aktif. Halaman manajemen OWNER dapat
        // meminta `include_inactive=true`.
        if !params.include_inactive.unwrap_or(false) {
            query = query.filter(store_products::Column::IsActive.eq(true));
        }

        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(products::Column::Name.contains(&params.search))
                    .add(products::Column::Sku.contains(&params.search))
                    .add(products::Column::Barcode.contains(&params.search)),
            );
        }

        if let Some(category_id) = params.category_id {
            query = query.filter(products::Column::CategoryId.eq(category_id));
        }

        // Hanya stok tersedia (untuk menu POS).
        if params.only_in_stock.unwrap_or(false) {
            query = query.filter(store_products::Column::Stock.gt(0));
        }

        // Stok menipis: stock <= min_stock.
        // Pakai SQL tetap (tanpa input user) supaya tidak bergantung pada
        // trait ExprTrait / versi sea-query. Sintaks PostgreSQL.
        if params.low_stock.unwrap_or(false) {
            query = query.filter(Expr::cust(
                r#""store_products"."stock" <= "store_products"."min_stock""#,
            ));
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "name" => query.order_by(products::Column::Name, direction),
            "sku" => query.order_by(products::Column::Sku, direction),
            "category_id" => query.order_by(products::Column::CategoryId, direction),
            // Harga efektif: override toko, fallback harga master.
            "selling_price" => query.order_by(
                Expr::cust(
                    r#"COALESCE("store_products"."selling_price", "products"."selling_price")"#,
                ),
                direction,
            ),
            "stock" => query.order_by(store_products::Column::Stock, direction),
            "created_at" => query.order_by(store_products::Column::CreatedAt, direction),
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
            .filter_map(|(sp, product)| product.map(|p| Self::to_dto(sp, p)))
            .collect();

        Ok((data, total_items, total_pages))
    }

    // ==================== GET ASSIGNMENT BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_store_product::StoreProduct>, String> {
        let row = store_products::Entity::find_by_id(id)
            .find_also_related(products::Entity)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(row.and_then(|(sp, product)| product.map(|p| Self::to_dto(sp, p))))
    }

    /// Baris assignment mentah (untuk validasi kepemilikan & stok).
    pub async fn find_assignment(
        db: &DatabaseConnection,
        store_id: i32,
        product_id: i32,
    ) -> Result<Option<store_products::Model>, String> {
        store_products::Entity::find()
            .filter(store_products::Column::StoreId.eq(store_id))
            .filter(store_products::Column::ProductId.eq(product_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== ASSIGN (UPSERT) ====================

    /// Assign satu produk ke toko. Idempoten: jika sudah ada, hanya
    /// mengaktifkan kembali dan memperbarui harga/min_stock yang dikirim.
    pub async fn assign(
        db: &DatabaseConnection,
        payload: &dto_store_product::AssignStoreProductDto,
    ) -> Result<store_products::Model, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = Self::assign_tx(&txn, payload).await;

        match result {
            Ok(model) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(model)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    async fn assign_tx(
        txn: &DatabaseTransaction,
        payload: &dto_store_product::AssignStoreProductDto,
    ) -> Result<store_products::Model, String> {
        let now = chrono::Utc::now().fixed_offset();

        let existing = store_products::Entity::find()
            .filter(store_products::Column::StoreId.eq(payload.store_id))
            .filter(store_products::Column::ProductId.eq(payload.product_id))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?;

        let model = match existing {
            Some(found) => {
                let mut active: store_products::ActiveModel = found.into();
                active.is_active = ActiveValue::Set(true);
                if let Some(price) = payload.selling_price {
                    active.selling_price = ActiveValue::Set(Some(price));
                }
                if let Some(min_stock) = payload.min_stock {
                    active.min_stock = ActiveValue::Set(min_stock);
                }
                active.updated_at = ActiveValue::Set(Some(now));
                active.update(txn).await.map_err(|e| e.to_string())?
            }
            None => store_products::ActiveModel {
                store_id: ActiveValue::Set(payload.store_id),
                product_id: ActiveValue::Set(payload.product_id),
                stock: ActiveValue::Set(0),
                min_stock: ActiveValue::Set(payload.min_stock.unwrap_or(0)),
                selling_price: ActiveValue::Set(payload.selling_price),
                is_active: ActiveValue::Set(true),
                created_at: ActiveValue::Set(Some(now)),
                updated_at: ActiveValue::Set(Some(now)),
                ..Default::default()
            }
            .insert(txn)
            .await
            .map_err(|e| e.to_string())?,
        };

        Ok(model)
    }

    /// Assign banyak produk sekaligus dalam satu transaksi.
    pub async fn bulk_assign(
        db: &DatabaseConnection,
        payload: &dto_store_product::BulkAssignStoreProductDto,
    ) -> Result<usize, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result: Result<usize, String> = async {
            let mut count = 0usize;
            for product_id in &payload.product_ids {
                Self::assign_tx(
                    &txn,
                    &dto_store_product::AssignStoreProductDto {
                        store_id: payload.store_id,
                        product_id: *product_id,
                        selling_price: payload.selling_price,
                        min_stock: payload.min_stock,
                    },
                )
                .await?;
                count += 1;
            }
            Ok(count)
        }
        .await;

        match result {
            Ok(count) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(count)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    // ==================== UPDATE ASSIGNMENT ====================

    pub async fn update(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_store_product::UpdateStoreProductDto,
    ) -> Result<store_products::Model, String> {
        let existing = store_products::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Store product not found".to_string())?;

        let mut active: store_products::ActiveModel = existing.into();

        if payload.clear_price_override {
            active.selling_price = ActiveValue::Set(None);
        } else if let Some(price) = payload.selling_price {
            active.selling_price = ActiveValue::Set(Some(price));
        }

        if let Some(min_stock) = payload.min_stock {
            active.min_stock = ActiveValue::Set(min_stock);
        }

        if let Some(is_active) = payload.is_active {
            active.is_active = ActiveValue::Set(is_active);
        }

        active.updated_at = ActiveValue::Set(Some(chrono::Utc::now().fixed_offset()));

        active.update(db).await.map_err(|e| e.to_string())
    }

    // ==================== UNASSIGN (NONAKTIFKAN) ====================

    /// Nonaktifkan assignment tanpa menghapus riwayat stok.
    pub async fn deactivate(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<store_products::Model, String> {
        let existing = store_products::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Store product not found".to_string())?;

        let mut active: store_products::ActiveModel = existing.into();
        active.is_active = ActiveValue::Set(false);
        active.updated_at = ActiveValue::Set(Some(chrono::Utc::now().fixed_offset()));

        active.update(db).await.map_err(|e| e.to_string())
    }

    // ==================== HELPER ====================

    fn to_dto(sp: store_products::Model, p: products::Model) -> dto_store_product::StoreProduct {
        let effective = sp.selling_price.or(p.selling_price);

        dto_store_product::StoreProduct {
            id: sp.id,
            store_id: sp.store_id,
            owner_id: p.owner_id,
            product_id: p.id,
            name: p.name,
            sku: p.sku,
            barcode: p.barcode,
            image_url: p.image_url,
            category_id: p.category_id,
            selling_price: effective,
            base_price: p.selling_price,
            override_price: sp.selling_price,
            stock: sp.stock,
            min_stock: sp.min_stock,
            is_low_stock: sp.stock <= sp.min_stock,
            is_active: sp.is_active,
        }
    }
}

use chrono::Utc;
use entity::{order_items, products, stock_movements, store_products};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, EntityTrait,
    JoinType, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, RelationTrait,
};

use crate::dtos::dto_product;

pub struct ProductRepository;

impl ProductRepository {
    // ==================== CREATE PRODUCT ====================
    //
    // Master product dimiliki OWNER. Relasi ke toko tidak lagi disimpan di
    // `products.store_id`; ketersediaan per toko diatur lewat store_products.

    pub async fn create_product(
        db: &DatabaseConnection,
        owner_id: i32,
        payload: &dto_product::CreateProductDto,
        image_url: Option<String>,
    ) -> Result<dto_product::Product, String> {
        let now = Utc::now();

        let product = products::ActiveModel {
            id: ActiveValue::NotSet,
            store_id: ActiveValue::Set(None),
            owner_id: ActiveValue::Set(Some(owner_id)),
            category_id: ActiveValue::Set(payload.category_id),
            name: ActiveValue::Set(payload.name.clone()),
            sku: ActiveValue::Set(payload.sku.clone()),
            barcode: ActiveValue::Set(payload.barcode.clone()),
            image_url: ActiveValue::Set(image_url),
            purchase_price: ActiveValue::Set(payload.purchase_price),
            selling_price: ActiveValue::Set(payload.selling_price),
            created_at: ActiveValue::Set(Some(now.into())),
            updated_at: ActiveValue::Set(Some(now.into())),
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())?;

        Ok(Self::to_dto(product))
    }

    // ==================== UPDATE PRODUCT ====================

    pub async fn update_product(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_product::UpdateProductDto,
        image_url: Option<String>,
    ) -> Result<dto_product::Product, String> {
        let existing = products::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Product not found".to_string())?;

        let mut model: products::ActiveModel = existing.into();

        model.category_id = ActiveValue::Set(payload.category_id);
        model.name = ActiveValue::Set(payload.name.clone());
        model.sku = ActiveValue::Set(payload.sku.clone());
        model.barcode = ActiveValue::Set(payload.barcode.clone());
        model.image_url = ActiveValue::Set(image_url);
        model.purchase_price = ActiveValue::Set(payload.purchase_price);
        model.selling_price = ActiveValue::Set(payload.selling_price);
        model.updated_at = ActiveValue::Set(Some(Utc::now().into()));

        let product = model.update(db).await.map_err(|e| e.to_string())?;

        Ok(Self::to_dto(product))
    }

    // ==================== DELETE PRODUCT ====================

    pub async fn delete_product(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        products::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Product not found".to_string())?;

        // Produk yang sudah punya assignment/stok/riwayat tidak boleh dihapus.
        let has_stock = store_products::Entity::find()
            .filter(store_products::Column::ProductId.eq(id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .is_some();

        if has_stock {
            return Err("Product is already used in store stock; cannot delete".to_string());
        }

        let has_movement = stock_movements::Entity::find()
            .filter(stock_movements::Column::ProductId.eq(id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .is_some();

        if has_movement {
            return Err("Product has stock movement history; archive it instead".to_string());
        }

        let has_sales = order_items::Entity::find()
            .filter(order_items::Column::ProductId.eq(id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .is_some();

        if has_sales {
            return Err("Product has sales history; archive it instead".to_string());
        }

        let deleted = products::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(deleted.rows_affected)
    }

    // ==================== GET PRODUCT BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_product::Product>, String> {
        let product = products::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(product.map(Self::to_dto))
    }

    // ==================== GET ALL PRODUCTS ====================

    pub async fn get_all_products(
        db: &DatabaseConnection,
        params: &dto_product::QueryParams,
        allowed_owner_ids: Option<&[i32]>,
        filter_owner_id: Option<i32>,
    ) -> Result<(Vec<dto_product::Product>, usize, usize), String> {
        let mut query = products::Entity::find();

        // Batas kepemilikan: `None` = tanpa batas (SUPER_ADMIN).
        if let Some(ids) = allowed_owner_ids {
            query = query.filter(products::Column::OwnerId.is_in(ids.to_vec()));
        }

        if let Some(owner_id) = filter_owner_id {
            query = query.filter(products::Column::OwnerId.eq(owner_id));
        }

        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(products::Column::Name.contains(&params.search))
                    .add(products::Column::Sku.contains(&params.search))
                    .add(products::Column::Barcode.contains(&params.search)),
            );
        }

        // Filter "produk yang di-assign ke toko X" (assignment aktif).
        if let Some(store_id) = params.store_id {
            query = query
                .join(JoinType::InnerJoin, products::Relation::StoreProducts.def())
                .filter(store_products::Column::StoreId.eq(store_id))
                .filter(store_products::Column::IsActive.eq(true));
        }

        if let Some(category_id) = params.category_id {
            query = query.filter(products::Column::CategoryId.eq(category_id));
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
            "created_at" => query.order_by(products::Column::CreatedAt, direction),
            "updated_at" => query.order_by(products::Column::UpdatedAt, direction),
            _ => query.order_by_asc(products::Column::Id),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;

        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let data = models.into_iter().map(Self::to_dto).collect();

        Ok((data, total_items, total_pages))
    }

    // ==================== HELPER ====================

    fn to_dto(product: products::Model) -> dto_product::Product {
        dto_product::Product {
            id: product.id,
            owner_id: product.owner_id,
            store_id: product.store_id,
            category_id: product.category_id,
            name: product.name,
            sku: product.sku,
            barcode: product.barcode,
            image_url: product.image_url,
            purchase_price: product.purchase_price,
            selling_price: product.selling_price,
            created_at: product.created_at.map(|v| v.to_rfc3339()),
            updated_at: product.updated_at.map(|v| v.to_rfc3339()),
        }
    }
}

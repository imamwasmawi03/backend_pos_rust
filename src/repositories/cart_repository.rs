use chrono::Utc;
use rust_decimal::Decimal;
use sea_orm::{
    prelude::DateTimeWithTimeZone, ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait,
    DatabaseConnection, DatabaseTransaction, DbErr, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};

use crate::dtos::dto_cart;
use entity::{cart_items, carts, products, store_products};

pub const CART_NOT_FOUND: &str = "Cart not found";
pub const CART_ITEM_NOT_FOUND: &str = "Cart item not found";
pub const PRODUCT_NOT_FOUND: &str = "Product not found in this store";
pub const PRODUCT_PRICE_NOT_SET: &str = "Product selling price is not set";

fn db_err(e: DbErr) -> String {
    e.to_string()
}

pub struct CartRepository;

impl CartRepository {
    // ==================== CREATE CART ====================

    pub async fn create_cart(
        db: &DatabaseConnection,
        store_id: i32,
        user_id: i32,
    ) -> Result<dto_cart::Cart, String> {
        let now: DateTimeWithTimeZone = Utc::now().into();

        let cart = carts::ActiveModel {
            store_id: ActiveValue::Set(store_id),
            user_id: ActiveValue::Set(user_id),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(db_err)?;

        Ok(Self::cart_to_dto(cart))
    }

    // ==================== LIST CARTS ====================

    pub async fn get_all_carts(
        db: &DatabaseConnection,
        params: &dto_cart::CartQueryParams,
        allowed_store_ids: Option<&[i32]>,
        allow_user_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_cart::Cart>, usize, usize), String> {
        let mut query = carts::Entity::find();

        if let Some(store_id) = params.store_id {
            query = query.filter(carts::Column::StoreId.eq(store_id));
        }

        if let Some(user_id) = params.user_id {
            query = query.filter(carts::Column::UserId.eq(user_id));
        }

        // Batas kepemilikan: `None` = tanpa batas.
        if let Some(ids) = allowed_store_ids {
            query = query.filter(carts::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(ids) = allow_user_ids {
            query = query.filter(carts::Column::UserId.is_in(ids.to_vec()));
        }

        let page_size = params.page_size.unwrap_or(10).clamp(1, 100);
        let current_page = params.page.unwrap_or(1).max(1);

        let paginator = query
            .order_by_desc(carts::Column::Id)
            .paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(db_err)? as usize;
        let total_pages = paginator.num_pages().await.map_err(db_err)? as usize;

        let result = paginator
            .fetch_page(current_page - 1)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(Self::cart_to_dto)
            .collect();

        Ok((result, total_items, total_pages))
    }

    // ==================== GET CART (WITH ITEMS & TOTALS) ====================

    pub async fn get_cart_with_items(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_cart::CartWithItems>, String> {
        let Some(cart) = carts::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(db_err)?
        else {
            return Ok(None);
        };

        // cart_items LEFT JOIN products
        let rows: Vec<(cart_items::Model, Option<products::Model>)> = cart_items::Entity::find()
            .filter(cart_items::Column::CartId.eq(id))
            .find_also_related(products::Entity)
            .order_by_asc(cart_items::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;

        let items: Vec<dto_cart::CartItem> = rows
            .into_iter()
            .map(|(item, product)| Self::cart_item_to_dto(item, product))
            .collect();

        let total_qty: i32 = items.iter().map(|i| i.qty).sum();
        let total_price: Decimal = items.iter().map(|i| i.subtotal).sum();

        Ok(Some(dto_cart::CartWithItems {
            cart: Self::cart_to_dto(cart),
            total_items: items.len(),
            total_qty,
            total_price,
            items,
        }))
    }

    // ==================== DELETE CART ====================

    pub async fn delete_cart(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        let txn = db.begin().await.map_err(db_err)?;

        let result: Result<u64, String> = async {
            // Hapus item dulu agar tidak melanggar foreign key.
            cart_items::Entity::delete_many()
                .filter(cart_items::Column::CartId.eq(id))
                .exec(&txn)
                .await
                .map_err(db_err)?;

            let res = carts::Entity::delete_by_id(id)
                .exec(&txn)
                .await
                .map_err(db_err)?;

            Ok(res.rows_affected)
        }
        .await;

        match result {
            Ok(rows) => {
                txn.commit().await.map_err(db_err)?;
                Ok(rows)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    // ==================== ADD ITEM (UPSERT BY PRODUCT) ====================

    pub async fn add_item(
        db: &DatabaseConnection,
        cart_id: i32,
        payload: &dto_cart::AddCartItemDto,
    ) -> Result<dto_cart::CartItem, String> {
        let txn = db.begin().await.map_err(db_err)?;

        match Self::add_item_tx(&txn, cart_id, payload).await {
            Ok(item) => {
                txn.commit().await.map_err(db_err)?;
                Ok(item)
            }
            Err(e) => {
                let _ = txn.rollback().await;
                Err(e)
            }
        }
    }

    async fn add_item_tx(
        txn: &DatabaseTransaction,
        cart_id: i32,
        payload: &dto_cart::AddCartItemDto,
    ) -> Result<dto_cart::CartItem, String> {
        let cart = carts::Entity::find_by_id(cart_id)
            .one(txn)
            .await
            .map_err(db_err)?
            .ok_or_else(|| CART_NOT_FOUND.to_string())?;

        // Ambil assignment produk di toko milik cart. Hanya assignment aktif
        // yang boleh masuk POS; harga diambil dari override toko (fallback
        // harga master), tidak diterima dari payload.
        let (store_product, product) = store_products::Entity::find()
            .filter(store_products::Column::StoreId.eq(cart.store_id))
            .filter(store_products::Column::ProductId.eq(payload.product_id))
            .filter(store_products::Column::IsActive.eq(true))
            .find_also_related(products::Entity)
            .one(txn)
            .await
            .map_err(db_err)?
            .ok_or_else(|| PRODUCT_NOT_FOUND.to_string())?;

        let product = product.ok_or_else(|| PRODUCT_NOT_FOUND.to_string())?;

        // Harga efektif: harga khusus toko, fallback ke harga master product.
        let price: Decimal = store_product
            .selling_price
            .or(product.selling_price)
            .ok_or_else(|| PRODUCT_PRICE_NOT_SET.to_string())?;

        let now: DateTimeWithTimeZone = Utc::now().into();

        let existing = cart_items::Entity::find()
            .filter(cart_items::Column::CartId.eq(cart_id))
            .filter(cart_items::Column::ProductId.eq(payload.product_id))
            .one(txn)
            .await
            .map_err(db_err)?;

        let item = match existing {
            // Produk sudah ada di cart -> tambah qty, harga disegarkan dari produk.
            Some(found) => {
                let new_qty = found.qty + payload.qty;
                let mut model: cart_items::ActiveModel = found.into();
                model.qty = ActiveValue::Set(new_qty);
                model.price = ActiveValue::Set(Some(price));
                model.updated_at = ActiveValue::Set(Some(now));
                model.update(txn).await.map_err(db_err)?
            }
            // Produk baru -> buat baris item.
            None => cart_items::ActiveModel {
                store_id: ActiveValue::Set(cart.store_id),
                cart_id: ActiveValue::Set(cart_id),
                product_id: ActiveValue::Set(payload.product_id),
                qty: ActiveValue::Set(payload.qty),
                price: ActiveValue::Set(Some(price)),
                created_at: ActiveValue::Set(Some(now)),
                updated_at: ActiveValue::Set(Some(now)),
                ..Default::default()
            }
            .insert(txn)
            .await
            .map_err(db_err)?,
        };

        Self::touch_cart(txn, cart_id).await?;

        Ok(Self::cart_item_to_dto(item, Some(product)))
    }

    // ==================== UPDATE ITEM QTY ====================

    pub async fn update_item_qty(
        db: &DatabaseConnection,
        cart_id: i32,
        item_id: i32,
        qty: i32,
    ) -> Result<dto_cart::CartItem, String> {
        let (existing, product) = cart_items::Entity::find_by_id(item_id)
            .filter(cart_items::Column::CartId.eq(cart_id))
            .find_also_related(products::Entity)
            .one(db)
            .await
            .map_err(db_err)?
            .ok_or_else(|| CART_ITEM_NOT_FOUND.to_string())?;

        let mut model: cart_items::ActiveModel = existing.into();
        model.qty = ActiveValue::Set(qty);
        model.updated_at = ActiveValue::Set(Some(Utc::now().into()));

        let updated = model.update(db).await.map_err(db_err)?;
        Self::touch_cart(db, cart_id).await?;

        Ok(Self::cart_item_to_dto(updated, product))
    }

    // ==================== REMOVE ITEM ====================

    pub async fn remove_item(
        db: &DatabaseConnection,
        cart_id: i32,
        item_id: i32,
    ) -> Result<u64, String> {
        let res = cart_items::Entity::delete_many()
            .filter(cart_items::Column::Id.eq(item_id))
            .filter(cart_items::Column::CartId.eq(cart_id))
            .exec(db)
            .await
            .map_err(db_err)?;

        if res.rows_affected > 0 {
            Self::touch_cart(db, cart_id).await?;
        }

        Ok(res.rows_affected)
    }

    // ==================== CLEAR CART ====================

    pub async fn clear_items(db: &DatabaseConnection, cart_id: i32) -> Result<u64, String> {
        let exists = carts::Entity::find_by_id(cart_id)
            .one(db)
            .await
            .map_err(db_err)?
            .is_some();

        if !exists {
            return Err(CART_NOT_FOUND.to_string());
        }

        let res = cart_items::Entity::delete_many()
            .filter(cart_items::Column::CartId.eq(cart_id))
            .exec(db)
            .await
            .map_err(db_err)?;

        Self::touch_cart(db, cart_id).await?;

        Ok(res.rows_affected)
    }

    // ==================== HELPERS ====================

    /// Perbarui updated_at cart setiap kali isinya berubah.
    async fn touch_cart<C: ConnectionTrait>(conn: &C, cart_id: i32) -> Result<(), String> {
        carts::ActiveModel {
            id: ActiveValue::Unchanged(cart_id),
            updated_at: ActiveValue::Set(Some(Utc::now().into())),
            ..Default::default()
        }
        .update(conn)
        .await
        .map_err(db_err)?;

        Ok(())
    }

    fn cart_to_dto(cart: carts::Model) -> dto_cart::Cart {
        dto_cart::Cart {
            id: cart.id,
            store_id: cart.store_id,
            user_id: cart.user_id,
            created_at: cart.created_at,
            updated_at: cart.updated_at,
        }
    }

    fn cart_item_to_dto(
        item: cart_items::Model,
        product: Option<products::Model>,
    ) -> dto_cart::CartItem {
        // Harga efektif: harga di cart item, fallback ke harga jual produk
        let effective_price = item
            .price
            .or_else(|| product.as_ref().and_then(|p| p.selling_price));

        let subtotal = effective_price
            .map(|p| p * Decimal::from(item.qty))
            .unwrap_or_default();

        dto_cart::CartItem {
            id: item.id,
            store_id: item.store_id,
            cart_id: item.cart_id,
            product_id: item.product_id,
            product_name: product.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
            image_url: product.and_then(|p| p.image_url),
            qty: item.qty,
            price: effective_price,
            subtotal,
            created_at: item.created_at,
            updated_at: item.updated_at,
        }
    }
}

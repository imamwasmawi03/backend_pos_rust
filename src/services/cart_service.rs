use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_cart;
use crate::repositories::cart_repository::{CartRepository, CART_ITEM_NOT_FOUND, CART_NOT_FOUND};
use crate::services::scope::{ensure_store_allowed, resolve_store_scope, ScopeError};

crate::feature_error! {
    pub enum CartError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for CartError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => CartError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Cart scope resolution failed: {}", e);
                CartError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

fn map_repo_err(context: &str, e: String) -> CartError {
    tracing::error!("{} failed: {:?}", context, e);

    if e == CART_NOT_FOUND || e == CART_ITEM_NOT_FOUND {
        CartError::NotFound(e)
    } else {
        CartError::Internal(format!("{} failed", context))
    }
}

pub struct CartService;

impl CartService {
    // ==================== CREATE CART ====================

    /// Cart selalu milik pemanggil (`auth.id`), bukan `payload.user_id`.
    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_cart::CreateCartDto,
    ) -> Result<dto_cart::Cart, CartError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        CartRepository::create_cart(db, payload.store_id, auth.id)
            .await
            .map_err(|e| map_repo_err("Create cart", e))
    }

    // ==================== LIST CARTS ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_cart::CartQueryParams,
    ) -> Result<(Vec<dto_cart::Cart>, usize, usize), CartError> {
        // OWNER/SUPER_ADMIN/MANAGER melihat semua di tokonya; CASHIER/EMPLOYEE
        // hanya cart miliknya.
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let allowed_stores = scope.ids();
        let allowed_users: Option<Vec<i32>> = if auth.can_view_all_store_data() {
            None
        } else {
            Some(vec![auth.id])
        };

        CartRepository::get_all_carts(
            db,
            params,
            allowed_stores.as_deref(),
            allowed_users.as_deref(),
        )
        .await
        .map_err(|e| map_repo_err("List carts", e))
    }

    // ==================== GET CART DETAIL ====================

    pub async fn get_detail(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_cart::CartWithItems, CartError> {
        let detail = CartRepository::get_cart_with_items(db, id)
            .await
            .map_err(|e| map_repo_err("Get cart", e))?
            .ok_or_else(|| CartError::NotFound(CART_NOT_FOUND.to_string()))?;

        ensure_store_allowed(db, auth, detail.cart.store_id).await?;

        // CASHIER/EMPLOYEE hanya boleh membuka cart miliknya.
        if !auth.can_view_all_store_data() && detail.cart.user_id != auth.id {
            return Err(CartError::Forbidden("Cart not found".to_string()));
        }

        Ok(detail)
    }

    // ==================== DELETE CART ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), CartError> {
        Self::ensure_owned(db, auth, id).await?;

        match CartRepository::delete_cart(db, id).await {
            Ok(0) => Err(CartError::NotFound(CART_NOT_FOUND.to_string())),
            Ok(_) => Ok(()),
            Err(e) => Err(map_repo_err("Delete cart", e)),
        }
    }

    // ==================== ADD ITEM ====================

    pub async fn add_item(
        db: &DatabaseConnection,
        auth: &AuthUser,
        cart_id: i32,
        payload: &dto_cart::AddCartItemDto,
    ) -> Result<dto_cart::CartItem, CartError> {
        payload.validate()?;
        Self::ensure_owned(db, auth, cart_id).await?;

        CartRepository::add_item(db, cart_id, payload)
            .await
            .map_err(|e| map_repo_err("Add cart item", e))
    }

    // ==================== UPDATE ITEM QTY ====================

    pub async fn update_item_qty(
        db: &DatabaseConnection,
        auth: &AuthUser,
        cart_id: i32,
        item_id: i32,
        payload: &dto_cart::UpdateCartItemQtyDto,
    ) -> Result<dto_cart::CartItem, CartError> {
        payload.validate()?;
        Self::ensure_owned(db, auth, cart_id).await?;

        CartRepository::update_item_qty(db, cart_id, item_id, payload.qty)
            .await
            .map_err(|e| map_repo_err("Update cart item", e))
    }

    // ==================== REMOVE ITEM ====================

    pub async fn remove_item(
        db: &DatabaseConnection,
        auth: &AuthUser,
        cart_id: i32,
        item_id: i32,
    ) -> Result<(), CartError> {
        Self::ensure_owned(db, auth, cart_id).await?;

        match CartRepository::remove_item(db, cart_id, item_id).await {
            Ok(0) => Err(CartError::NotFound(CART_ITEM_NOT_FOUND.to_string())),
            Ok(_) => Ok(()),
            Err(e) => Err(map_repo_err("Remove cart item", e)),
        }
    }

    // ==================== CLEAR CART ====================

    pub async fn clear_items(
        db: &DatabaseConnection,
        auth: &AuthUser,
        cart_id: i32,
    ) -> Result<(), CartError> {
        Self::ensure_owned(db, auth, cart_id).await?;

        CartRepository::clear_items(db, cart_id)
            .await
            .map(|_| ())
            .map_err(|e| map_repo_err("Clear cart", e))
    }

    // ==================== HELPERS ====================

    /// Memastikan cart ada, berada di toko yang boleh diakses, dan
    /// (untuk kasir) memang milik pemanggil.
    async fn ensure_owned(
        db: &DatabaseConnection,
        auth: &AuthUser,
        cart_id: i32,
    ) -> Result<(), CartError> {
        let detail = CartRepository::get_cart_with_items(db, cart_id)
            .await
            .map_err(|e| map_repo_err("Get cart", e))?
            .ok_or_else(|| CartError::NotFound(CART_NOT_FOUND.to_string()))?;

        ensure_store_allowed(db, auth, detail.cart.store_id).await?;

        if !auth.can_view_all_store_data() && detail.cart.user_id != auth.id {
            return Err(CartError::Forbidden("Cart not found".to_string()));
        }

        Ok(())
    }
}

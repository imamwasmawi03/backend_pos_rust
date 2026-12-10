use sea_orm::{DatabaseConnection, EntityTrait};
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::{dto_stock, dto_store_product};
use crate::repositories::stock_repository::StockRepository;
use crate::repositories::store_product_repository::StoreProductRepository;
use crate::services::scope::{
    ensure_store_allowed, resolve_store_scope, store_owner_id, ScopeError,
};

const NOT_FOUND_MSG: &str = "Product stock not found";
const INSUFFICIENT_MSG: &str = "Stock not found or insufficient";

crate::feature_error! {
    pub enum StockError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for StockError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => StockError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Stock scope resolution failed: {}", e);
                StockError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct StockService;

impl StockService {
    // ==================== ADD STOCK ====================

    pub async fn add_stock(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_stock::AddStockDto,
        created_by: i32,
    ) -> Result<dto_stock::StockBalance, StockError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        // OWNER (semua toko miliknya) dan MANAGER (toko penempatannya) boleh
        // menambah stok untuk produk master apa pun milik owner yang sama.
        // Bila produk belum di-assign (atau assignment nonaktif), assignment
        // dibuat/diaktifkan otomatis. CASHIER/EMPLOYEE tetap harus memakai
        // assignment yang sudah ada.
        if auth.is_owner() || auth.is_global_scope() || auth.is_manager() {
            Self::ensure_owner_product_can_be_stocked(db, payload).await?;
        }

        StockRepository::add_stock(db, payload, created_by)
            .await
            .map_err(|e| Self::map_error("Add stock", e))
    }

    // ==================== REDUCE STOCK ====================

    pub async fn reduce_stock(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_stock::ReduceStockDto,
        created_by: i32,
    ) -> Result<dto_stock::StockBalance, StockError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        StockRepository::reduce_stock(db, payload, created_by)
            .await
            .map_err(|e| Self::map_error("Reduce stock", e))
    }

    // ==================== ADJUST STOCK (OPNAME) ====================

    pub async fn adjust_stock(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_stock::AdjustStockDto,
        created_by: i32,
    ) -> Result<dto_stock::StockBalance, StockError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        StockRepository::adjust_stock(db, payload, created_by)
            .await
            .map_err(|e| Self::map_error("Adjust stock", e))
    }

    // ==================== UPDATE MIN STOCK ====================

    pub async fn update_min_stock(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_stock::UpdateMinStockDto,
    ) -> Result<dto_stock::StockBalance, StockError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        StockRepository::update_min_stock(db, payload)
            .await
            .map_err(|e| Self::map_error("Update min stock", e))
    }

    // ==================== LIST STOCKS (PAGINATION) ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_stock::StockQueryParams,
    ) -> Result<(Vec<dto_stock::Stock>, usize, usize), StockError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let store_ids = scope.ids();

        StockRepository::get_all_stocks(db, params, store_ids.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get all stocks failed: {:?}", e);
                StockError::Internal("Failed to get stocks".to_string())
            })
    }

    // ==================== LIST MOVEMENTS (PAGINATION) ====================

    pub async fn movements(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_stock::MovementQueryParams,
    ) -> Result<(Vec<dto_stock::StockMovement>, usize, usize), StockError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let store_ids = scope.ids();

        StockRepository::get_movements(db, params, store_ids.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get stock movements failed: {:?}", e);
                StockError::Internal("Failed to get stock movements".to_string())
            })
    }

    // ==================== HELPERS ====================

    /// Pastikan produk milik owner toko dan siap dipakai untuk penambahan stok.
    /// Bila belum di-assign atau assignment nonaktif, aktifkan otomatis.
    async fn ensure_owner_product_can_be_stocked(
        db: &DatabaseConnection,
        payload: &dto_stock::AddStockDto,
    ) -> Result<(), StockError> {
        let store_owner = store_owner_id(db, payload.store_id)
            .await
            .map_err(|e| {
                tracing::error!("Resolve store owner failed: {}", e);
                StockError::Internal("Failed to resolve store owner".to_string())
            })?
            .ok_or_else(|| StockError::NotFound("Store not found".to_string()))?;

        let product = entity::products::Entity::find_by_id(payload.product_id)
            .one(db)
            .await
            .map_err(|e| {
                tracing::error!("Load product failed: {}", e);
                StockError::Internal("Failed to validate product".to_string())
            })?
            .ok_or_else(|| StockError::NotFound("Product not found".to_string()))?;

        if product.owner_id != Some(store_owner) {
            return Err(StockError::Validation(
                "Product does not belong to the store owner".to_string(),
            ));
        }

        let existing =
            StoreProductRepository::find_assignment(db, payload.store_id, payload.product_id)
                .await
                .map_err(|e| {
                    tracing::error!("Load store assignment failed: {}", e);
                    StockError::Internal("Failed to validate store assignment".to_string())
                })?;

        let needs_assignment = match &existing {
            None => true,
            Some(row) => !row.is_active,
        };

        if needs_assignment {
            StoreProductRepository::assign(
                db,
                &dto_store_product::AssignStoreProductDto {
                    store_id: payload.store_id,
                    product_id: payload.product_id,
                    selling_price: None,
                    min_stock: payload.min_stock,
                },
            )
            .await
            .map_err(|e| {
                tracing::error!("Auto assign store product failed: {}", e);
                StockError::Internal("Failed to prepare product for this store".to_string())
            })?;
        }

        Ok(())
    }

    /// Memetakan pesan error repository ke StockError.
    fn map_error(action: &str, e: String) -> StockError {
        tracing::error!("{} failed: {:?}", action, e);

        if e == NOT_FOUND_MSG {
            StockError::NotFound(e)
        } else if e == INSUFFICIENT_MSG {
            StockError::Conflict(e)
        } else if e.starts_with("Quantity must")
            || e.starts_with("Minimum stock")
            || e.starts_with("Stock cannot")
            || e.starts_with("Invalid reason")
        {
            // Kesalahan input / aturan bisnis, bukan error server.
            StockError::Validation(e)
        } else {
            StockError::Internal(format!("{} failed", action))
        }
    }
}

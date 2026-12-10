use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};

use crate::{
    auth::AuthUser,
    dtos::dto_store_product,
    repositories::store_product_repository::StoreProductRepository,
    services::scope::{ensure_store_allowed, store_owner_id, ScopeError},
};

crate::feature_error! {
    pub enum StoreProductError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for StoreProductError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => {
                StoreProductError::Forbidden(denied.message().to_string())
            }
            ScopeError::Internal(e) => {
                tracing::error!("Store product scope resolution failed: {}", e);
                StoreProductError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct StoreProductService;

impl StoreProductService {
    // ==================== GET ALL STORE PRODUCTS ====================

    /// Daftar produk satu toko. Toko wajib berada dalam lingkup user.
    /// POS hanya menerima assignment aktif; `include_inactive` khusus
    /// OWNER/MANAGER (pengelola katalog toko).
    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_store_product::QueryParams,
    ) -> Result<(Vec<dto_store_product::StoreProduct>, usize, usize), StoreProductError> {
        ensure_store_allowed(db, auth, params.store_id).await?;

        if params.include_inactive.unwrap_or(false)
            && !(auth.is_owner() || auth.is_global_scope() || auth.is_manager())
        {
            return Err(StoreProductError::Forbidden(
                "Forbidden: only OWNER or MANAGER can view inactive assignments".to_string(),
            ));
        }

        StoreProductRepository::get_all_store_products(db, params)
            .await
            .map_err(|e| {
                tracing::error!("Get store products failed: {:?}", e);
                StoreProductError::Internal("Failed to get store products".to_string())
            })
    }

    // ==================== ASSIGN ====================

    pub async fn assign(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_store_product::AssignStoreProductDto,
    ) -> Result<dto_store_product::StoreProduct, StoreProductError> {
        let owner_id = ensure_store_owned_by_caller(db, auth, payload.store_id).await?;
        ensure_product_owned(db, payload.product_id, owner_id).await?;
        ensure_non_negative(payload.selling_price, payload.min_stock)?;

        let assignment = StoreProductRepository::assign(db, payload)
            .await
            .map_err(|e| {
                tracing::error!("Assign store product failed: {:?}", e);
                StoreProductError::Internal("Failed to assign product to store".to_string())
            })?;

        StoreProductRepository::get_by_id(db, assignment.id)
            .await
            .map_err(|e| {
                tracing::error!("Get store product failed: {:?}", e);
                StoreProductError::Internal("Failed to get store product".to_string())
            })?
            .ok_or_else(|| StoreProductError::NotFound("Store product not found".to_string()))
    }

    // ==================== BULK ASSIGN ====================

    pub async fn bulk_assign(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_store_product::BulkAssignStoreProductDto,
    ) -> Result<usize, StoreProductError> {
        if payload.product_ids.is_empty() {
            return Err(StoreProductError::Validation(
                "product_ids must not be empty".to_string(),
            ));
        }

        let owner_id = ensure_store_owned_by_caller(db, auth, payload.store_id).await?;
        ensure_non_negative(payload.selling_price, payload.min_stock)?;

        let unique_ids = payload
            .product_ids
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();

        let products = entity::products::Entity::find()
            .filter(entity::products::Column::Id.is_in(unique_ids.clone()))
            .all(db)
            .await
            .map_err(|e| {
                tracing::error!("Load products for bulk assign failed: {}", e);
                StoreProductError::Internal("Failed to validate products".to_string())
            })?;

        if products.len() != unique_ids.len() {
            return Err(StoreProductError::Validation(
                "One or more products were not found".to_string(),
            ));
        }

        if products.iter().any(|p| p.owner_id != Some(owner_id)) {
            return Err(StoreProductError::Validation(
                "All products must belong to the store owner".to_string(),
            ));
        }

        StoreProductRepository::bulk_assign(db, payload)
            .await
            .map_err(|e| {
                tracing::error!("Bulk assign store products failed: {:?}", e);
                StoreProductError::Internal("Failed to assign products to store".to_string())
            })
    }

    // ==================== UPDATE ASSIGNMENT ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_store_product::UpdateStoreProductDto,
    ) -> Result<dto_store_product::StoreProduct, StoreProductError> {
        let existing = StoreProductRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get store product failed: {:?}", e);
                StoreProductError::Internal("Failed to get store product".to_string())
            })?
            .ok_or_else(|| StoreProductError::NotFound("Store product not found".to_string()))?;

        let owner_id = ensure_store_owned_by_caller(db, auth, existing.store_id).await?;
        ensure_product_owned(db, existing.product_id, owner_id).await?;
        ensure_non_negative(payload.selling_price, payload.min_stock)?;

        StoreProductRepository::update(db, id, payload)
            .await
            .map_err(|e| {
                tracing::error!("Update store product failed: {:?}", e);
                StoreProductError::Internal("Failed to update store product".to_string())
            })?;

        StoreProductRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get store product failed: {:?}", e);
                StoreProductError::Internal("Failed to get store product".to_string())
            })?
            .ok_or_else(|| StoreProductError::NotFound("Store product not found".to_string()))
    }

    // ==================== UNASSIGN ====================

    /// Nonaktifkan assignment. Stok dan riwayat per toko tetap tersimpan.
    pub async fn unassign(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_store_product::StoreProduct, StoreProductError> {
        let existing = StoreProductRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get store product failed: {:?}", e);
                StoreProductError::Internal("Failed to get store product".to_string())
            })?
            .ok_or_else(|| StoreProductError::NotFound("Store product not found".to_string()))?;

        ensure_store_owned_by_caller(db, auth, existing.store_id).await?;

        StoreProductRepository::deactivate(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Unassign store product failed: {:?}", e);
                StoreProductError::Internal("Failed to unassign store product".to_string())
            })?;

        StoreProductRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get store product failed: {:?}", e);
                StoreProductError::Internal("Failed to get store product".to_string())
            })?
            .ok_or_else(|| StoreProductError::NotFound("Store product not found".to_string()))
    }
}

// ==================== HELPERS ====================

/// Validasi toko dalam lingkup user DAN pastikan pemanggil adalah OWNER toko
/// atau MANAGER yang ditempatkan pada toko tersebut (operasi tulis assignment).
/// Mengembalikan owner_id toko.
async fn ensure_store_owned_by_caller(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: i32,
) -> Result<i32, StoreProductError> {
    if !(auth.is_owner() || auth.is_global_scope() || auth.is_manager()) {
        return Err(StoreProductError::Forbidden(
            "Forbidden: only OWNER or MANAGER can manage store assignments".to_string(),
        ));
    }

    // MANAGER tetap dibatasi ke toko penempatannya; OWNER ke toko miliknya.
    ensure_store_allowed(db, auth, store_id).await?;

    let owner_id = store_owner_id(db, store_id)
        .await
        .map_err(|e| {
            tracing::error!("Resolve store owner failed: {}", e);
            StoreProductError::Internal("Failed to resolve store owner".to_string())
        })?
        .ok_or_else(|| StoreProductError::NotFound("Store not found".to_string()))?;

    if auth.is_global_scope() || owner_id == auth.id || auth.is_manager() {
        Ok(owner_id)
    } else {
        Err(StoreProductError::Forbidden(
            "Forbidden: store belongs to another owner".to_string(),
        ))
    }
}

async fn ensure_product_owned(
    db: &DatabaseConnection,
    product_id: i32,
    owner_id: i32,
) -> Result<(), StoreProductError> {
    let product = entity::products::Entity::find_by_id(product_id)
        .one(db)
        .await
        .map_err(|e| {
            tracing::error!("Load product failed: {}", e);
            StoreProductError::Internal("Failed to validate product".to_string())
        })?
        .ok_or_else(|| StoreProductError::NotFound("Product not found".to_string()))?;

    if product.owner_id != Some(owner_id) {
        return Err(StoreProductError::Validation(
            "Product does not belong to the store owner".to_string(),
        ));
    }

    Ok(())
}

fn ensure_non_negative(
    selling_price: Option<rust_decimal::Decimal>,
    min_stock: Option<i32>,
) -> Result<(), StoreProductError> {
    if selling_price.is_some_and(|v| v < rust_decimal::Decimal::ZERO) {
        return Err(StoreProductError::Validation(
            "Selling price cannot be negative".to_string(),
        ));
    }

    if min_stock.is_some_and(|v| v < 0) {
        return Err(StoreProductError::Validation(
            "Minimum stock cannot be negative".to_string(),
        ));
    }

    Ok(())
}

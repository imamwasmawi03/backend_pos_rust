use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_store;
use crate::repositories::store_repository::StoreRepository;
use crate::services::notification_service::NotificationService;
use crate::services::scope::{
    accessible_store_scope, operational_store_scope, resolve_store_scope, ScopeError,
};

const NOT_FOUND_MSG: &str = "Store not found";

crate::feature_error! {
    pub enum StoreError {
        Validation,
        NotFound,
        Conflict,
        Forbidden,
        Internal,
    }
}

impl From<ScopeError> for StoreError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => StoreError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Store scope resolution failed: {}", e);
                StoreError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct StoreService;

impl StoreService {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        owner_id: i32,
        payload: &dto_store::CreateStoreDto,
    ) -> Result<(), StoreError> {
        payload
            .validate()
            .map_err(|e| StoreError::Validation(format!("Validasi gagal: {:?}", e)))?;

        StoreRepository::create_store(db, owner_id, payload)
            .await
            .map_err(|e| {
                // Detail DB hanya ke log; klien menerima pesan generik.
                tracing::error!("Create store failed: {:?}", e);
                StoreError::Internal("Failed to create store".to_string())
            })?;

        // Notifikasi platform untuk seluruh SUPER_ADMIN (best-effort).
        NotificationService::notify_super_admins(
            db,
            "STORE",
            "Toko baru",
            format!(
                "Toko \"{}\" ditambahkan oleh owner #{}.",
                payload.name_store.trim(),
                owner_id
            ),
            Some("/registered-stores"),
        )
        .await;

        Ok(())
    }

    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_store::QueryParams,
    ) -> Result<(Vec<dto_store::Store>, usize, usize), StoreError> {
        // Lingkup toko dari token: OWNER -> tokonya, MANAGER/CASHIER/EMPLOYEE
        // -> toko tempat ia ditempatkan, SUPER_ADMIN -> semua toko.
        // Halaman transfer stok memakai lingkup operasional agar MANAGER dapat
        // memilih seluruh toko milik owner yang sama.
        let scope = if params.for_transfer {
            operational_store_scope(db, auth).await
        } else {
            accessible_store_scope(db, auth).await
        }
        .map_err(|e| {
            tracing::error!("Store scope resolution failed: {}", e);
            StoreError::Internal("Failed to resolve store scope".to_string())
        })?;
        let allowed = scope.ids();

        StoreRepository::get_all_stores(db, params, allowed.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get all stores failed: {:?}", e);
                StoreError::Internal("Failed to get stores".to_string())
            })
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_store::UpdateStoreDto,
    ) -> Result<dto_store::Store, StoreError> {
        payload
            .validate()
            .map_err(|e| StoreError::Validation(format!("Validasi gagal: {:?}", e)))?;

        // Tolak lebih awal bila toko di luar lingkup user (403).
        let scope = resolve_store_scope(db, auth, Some(id)).await?;
        let allowed = scope.ids();

        StoreRepository::update_store(db, id, allowed.as_deref(), payload)
            .await
            .map_err(|e| {
                if e == NOT_FOUND_MSG {
                    StoreError::NotFound(e)
                } else {
                    tracing::error!("Update store failed: {:?}", e);
                    StoreError::Internal("Failed to update store".to_string())
                }
            })
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), StoreError> {
        let scope = resolve_store_scope(db, auth, Some(id)).await?;
        let allowed = scope.ids();

        match StoreRepository::delete_store(db, id, allowed.as_deref()).await {
            Ok(0) => Err(StoreError::NotFound(NOT_FOUND_MSG.to_string())),
            Ok(_) => Ok(()),
            Err(e) => {
                tracing::error!("Delete store failed: {:?}", e);
                Err(StoreError::Internal("Failed to delete store".to_string()))
            }
        }
    }
}

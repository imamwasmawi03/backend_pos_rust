use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_store_setting;
use crate::repositories::store_setting_repository::StoreSettingRepository;
use crate::services::scope::{ensure_store_allowed, ScopeError};

crate::feature_error! {
    pub enum StoreSettingError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for StoreSettingError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => {
                StoreSettingError::Forbidden(denied.message().to_string())
            }
            ScopeError::Internal(e) => {
                tracing::error!("Store setting scope resolution failed: {}", e);
                StoreSettingError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct StoreSettingService;

impl StoreSettingService {
    // ==================== GET ====================

    pub async fn get(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<dto_store_setting::StoreSetting, StoreSettingError> {
        ensure_store_allowed(db, auth, store_id).await?;

        StoreSettingRepository::get_by_store(db, store_id)
            .await
            .map_err(|e| {
                tracing::error!("Get store setting failed: {:?}", e);
                StoreSettingError::Internal("Failed to get store setting".to_string())
            })
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_store_setting::UpdateStoreSettingDto,
    ) -> Result<dto_store_setting::StoreSetting, StoreSettingError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        StoreSettingRepository::upsert(db, payload)
            .await
            .map_err(|e| {
                tracing::error!("Update store setting failed: {:?}", e);
                StoreSettingError::Internal("Failed to update store setting".to_string())
            })
    }
}

// src/services/apikey_service.rs
use entity::api_keys;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::dtos::dto_api_key;
use crate::repositories::api_key_repository::ApiKeyRepository;

const NOT_FOUND_MSG: &str = "API Key not found";

#[derive(Debug)]
pub enum ApiKeyError {
    Validation(String),
    NotFound(String),
    Internal(String),
}

impl ApiKeyError {
    pub fn message(&self) -> String {
        match self {
            ApiKeyError::Validation(m) | ApiKeyError::NotFound(m) | ApiKeyError::Internal(m) => {
                m.clone()
            }
        }
    }
}

pub struct ApiKeyService;

impl ApiKeyService {
    pub async fn create(
        db: &DatabaseConnection,
        payload: &dto_api_key::CreateApiKeyDto,
    ) -> Result<(), ApiKeyError> {
        payload
            .validate()
            .map_err(|e| ApiKeyError::Validation(format!("Validasi gagal: {:?}", e)))?;

        ApiKeyRepository::create_apikey(db, payload)
            .await
            .map_err(|e| {
                tracing::error!("Create Apikey failed: {:?}", e);
                ApiKeyError::Internal(format!("Failed to create API Key: {}", e))
            })
    }

    pub async fn list(
        db: &DatabaseConnection,
        params: &dto_api_key::QueryParams,
    ) -> Result<(Vec<dto_api_key::ManageApiKey>, usize, usize), ApiKeyError> {
        ApiKeyRepository::get_all_apikeys(db, params)
            .await
            .map_err(|e| {
                tracing::error!("Get all Apikeys failed: {:?}", e);
                ApiKeyError::Internal(e)
            })
    }

    pub async fn update(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_api_key::UpdateApiKeyDto,
    ) -> Result<dto_api_key::ManageApiKey, ApiKeyError> {
        payload
            .validate()
            .map_err(|e| ApiKeyError::Validation(format!("Validasi gagal: {:?}", e)))?;

        ApiKeyRepository::update_apikey(db, id, payload)
            .await
            .map_err(|e| {
                tracing::error!("Update Apikey failed: {:?}", e);
                if e == NOT_FOUND_MSG {
                    ApiKeyError::NotFound(e)
                } else {
                    ApiKeyError::Internal(e)
                }
            })
    }

    pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<(), ApiKeyError> {
        match ApiKeyRepository::delete_apikey(db, id).await {
            Ok(0) => Err(ApiKeyError::NotFound(
                "No API Key found to delete".to_string(),
            )),
            Ok(_) => Ok(()),
            Err(e) => {
                tracing::error!("Delete Apikey failed: {:?}", e);
                Err(ApiKeyError::Internal(format!("Delete failed: {}", e)))
            }
        }
    }

    /// Cari API key berdasarkan nilainya (dipakai oleh middleware).
    /// `Ok(None)` berarti key tidak ditemukan. Nilai key sengaja tidak dicatat di log.
    pub async fn find_by_api_key(
        db: &DatabaseConnection,
        key: &str,
    ) -> Result<Option<api_keys::Model>, ApiKeyError> {
        ApiKeyRepository::find_by_api_key(db, key)
            .await
            .map_err(|e| {
                tracing::error!("Find Apikey failed: {:?}", e);
                ApiKeyError::Internal(e.to_string())
            })
    }
}

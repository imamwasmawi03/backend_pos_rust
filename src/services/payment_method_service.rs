use sea_orm::DatabaseConnection;

use crate::auth::AuthUser;
use crate::dtos::dto_payment_method;
use crate::repositories::payment_method_repository::PaymentMethodRepository;
use crate::services::scope::{ensure_store_allowed, ScopeError};

crate::feature_error! {
    pub enum PaymentMethodError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for PaymentMethodError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => {
                PaymentMethodError::Forbidden(denied.message().to_string())
            }
            ScopeError::Internal(e) => {
                tracing::error!("Payment method scope resolution failed: {}", e);
                PaymentMethodError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

impl From<String> for PaymentMethodError {
    fn from(err: String) -> Self {
        tracing::error!("Payment method scope resolution failed: {}", err);
        PaymentMethodError::Internal("Failed to resolve store scope".to_string())
    }
}

pub struct PaymentMethodService;

impl PaymentMethodService {
    // ==================== LIST ====================

    /// Daftar metode pembayaran dengan status aktif **per toko** (`store_id`).
    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_payment_method::QueryParams,
    ) -> Result<(Vec<dto_payment_method::PaymentMethod>, usize, usize), PaymentMethodError> {
        ensure_store_allowed(db, auth, params.store_id).await?;

        PaymentMethodRepository::get_all_payment_methods(db, params)
            .await
            .map_err(|e| {
                tracing::error!("Get payment methods failed: {:?}", e);
                PaymentMethodError::Internal("Failed to get payment methods".to_string())
            })
    }

    // ==================== UPDATE ACTIVE STATUS (PER TOKO) ====================

    pub async fn set_active(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
        id: i32,
        is_active: bool,
    ) -> Result<dto_payment_method::PaymentMethod, PaymentMethodError> {
        ensure_store_allowed(db, auth, store_id).await?;

        PaymentMethodRepository::update_is_active(db, store_id, id, is_active)
            .await
            .map_err(|e| {
                tracing::error!("Update payment method failed: {:?}", e);
                PaymentMethodError::Internal("Failed to update payment method".to_string())
            })?
            .ok_or_else(|| PaymentMethodError::NotFound("Payment method not found".to_string()))
    }
}

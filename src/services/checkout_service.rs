use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_checkout;
use crate::repositories::checkout_repository::CheckoutRepository;
use crate::services::scope::{ensure_store_allowed, ScopeError};

crate::feature_error! {
    pub enum CheckoutError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for CheckoutError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => CheckoutError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Checkout scope resolution failed: {}", e);
                CheckoutError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct CheckoutService;

impl CheckoutService {
    // ==================== CHECKOUT ====================

    /// `auth` adalah satu-satunya sumber identitas kasir.
    /// `payload.user_id` diabaikan demi mencegah pemalsuan identitas.
    pub async fn checkout(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_checkout::CheckoutDto,
    ) -> Result<dto_checkout::CheckoutDetail, CheckoutError> {
        payload.validate()?;

        if payload.cart_id.is_none() {
            return Err(CheckoutError::Validation("Cart ID is required".to_string()));
        }

        // Kasir hanya boleh checkout di toko tempat ia bekerja.
        ensure_store_allowed(db, auth, payload.store_id).await?;

        let cashier_id = auth.id;

        CheckoutRepository::checkout(db, payload, cashier_id)
            .await
            .map_err(|e| {
                tracing::error!("Checkout failed: {:?}", e);

                if e.contains("not found") || e.contains("Not found") {
                    CheckoutError::NotFound(e)
                } else if e.contains("Insufficient stock")
                    || e.contains("Insufficient cash payment")
                    || e.contains("Cannot checkout an empty cart")
                    || e.contains("cannot be negative")
                    || e.contains("Discount cannot exceed")
                    || e.contains("Invalid quantity")
                    || e.contains("Open cash session required")
                    || e.contains("Customer is required for debt checkout")
                    || e.contains("Initial payment cannot exceed")
                    || e.contains("Installment count must be")
                    || e.contains("Installment amount must be")
                    // Aturan redeem point: pesan ini berasal dari validasi
                    // bisnis, bukan kegagalan server.
                    || e.contains("Minimum redeem")
                    || e.contains("Not enough points")
                    || e.contains("Points can only be used")
                    || e.contains("only allows using")
                    || e.contains("Point conversion is not configured")
                {
                    CheckoutError::Conflict(e)
                } else {
                    CheckoutError::Internal("Checkout failed".to_string())
                }
            })
    }
}

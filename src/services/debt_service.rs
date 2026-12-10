use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_debt;
use crate::repositories::debt_repository::DebtRepository;
use crate::services::scope::{
    ensure_store_allowed, resolve_store_scope, store_owner_id, ScopeError,
};

const NOT_FOUND_MSG: &str = "Debt not found";

crate::feature_error! {
    pub enum DebtError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for DebtError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => DebtError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Debt scope resolution failed: {}", e);
                DebtError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct DebtService;

impl DebtService {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_debt::CreateDebtDto,
    ) -> Result<dto_debt::Debt, DebtError> {
        payload.validate()?;

        ensure_store_allowed(db, auth, payload.store_id).await?;

        if payload.principal_amount <= Decimal::ZERO {
            return Err(DebtError::Validation(
                "principal_amount must be greater than 0".to_string(),
            ));
        }
        if payload.installment_count.is_some_and(|count| count < 1) {
            return Err(DebtError::Validation(
                "installment_count must be at least 1".to_string(),
            ));
        }

        let customer = DebtRepository::find_customer(db, payload.customer_id, payload.store_id)
            .await
            .map_err(|e| {
                tracing::error!("Find customer for debt failed: {}", e);
                DebtError::Internal("Failed to validate customer".to_string())
            })?
            .ok_or_else(|| DebtError::Validation("Customer not found in this store".to_string()))?;

        // Bila hutang dikaitkan ke invoice, pastikan invoice di toko yang sama
        // dan (bila ada) milik pelanggan yang sama.
        if let Some(order_id) = payload.order_id {
            let order = DebtRepository::find_order(db, order_id, payload.store_id)
                .await
                .map_err(|e| {
                    tracing::error!("Find order for debt failed: {}", e);
                    DebtError::Internal("Failed to validate order".to_string())
                })?
                .ok_or_else(|| {
                    DebtError::Validation("Order not found in this store".to_string())
                })?;

            if let Some(order_customer) = order.customer_id {
                if order_customer != payload.customer_id {
                    return Err(DebtError::Validation(
                        "Order does not belong to this customer".to_string(),
                    ));
                }
            }
        }

        let owner_id = store_owner_id(db, payload.store_id).await.map_err(|e| {
            tracing::error!("Resolve store owner failed: {}", e);
            DebtError::Internal("Failed to resolve store owner".to_string())
        })?;

        DebtRepository::create_debt(db, payload, &customer, owner_id, auth.id)
            .await
            .map_err(|e| map_repo_error(e, "Failed to create debt"))
    }

    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_debt::QueryParams,
    ) -> Result<(Vec<dto_debt::Debt>, usize, usize), DebtError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let store_ids = scope.ids();

        DebtRepository::get_all_debts(db, params, store_ids.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get all debts failed: {:?}", e);
                DebtError::Internal("Failed to get debts".to_string())
            })
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_debt::DebtDetail, DebtError> {
        let detail = DebtRepository::get_detail(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get debt detail failed: {:?}", e);
                DebtError::Internal("Failed to get debt".to_string())
            })?
            .ok_or_else(|| DebtError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, detail.debt.store_id).await?;

        Ok(detail)
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_debt::UpdateDebtDto,
    ) -> Result<dto_debt::Debt, DebtError> {
        payload.validate()?;

        let existing = DebtRepository::find_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Find debt failed: {:?}", e);
                DebtError::Internal("Failed to get debt".to_string())
            })?
            .ok_or_else(|| DebtError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, existing.store_id).await?;

        if let Some(status) = payload.status.as_ref() {
            let normalized = status.trim().to_uppercase();
            if normalized != "CANCELLED" {
                return Err(DebtError::Validation(
                    "Only status CANCELLED can be set manually".to_string(),
                ));
            }
            if existing.status.eq_ignore_ascii_case("PAID") {
                return Err(DebtError::Conflict(
                    "Paid debt cannot be cancelled".to_string(),
                ));
            }
        }

        DebtRepository::update_debt(db, existing, payload)
            .await
            .map_err(|e| map_repo_error(e, "Failed to update debt"))
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), DebtError> {
        let existing = DebtRepository::find_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Find debt failed: {:?}", e);
                DebtError::Internal("Failed to get debt".to_string())
            })?
            .ok_or_else(|| DebtError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, existing.store_id).await?;

        let payment_count = DebtRepository::count_payments(db, id).await.map_err(|e| {
            tracing::error!("Count debt payments failed: {}", e);
            DebtError::Internal("Failed to delete debt".to_string())
        })?;

        if payment_count > 0 {
            return Err(DebtError::Conflict(
                "Debt already has payments; cancel it instead of deleting".to_string(),
            ));
        }

        match DebtRepository::delete_debt(db, id).await {
            Ok(0) => Err(DebtError::NotFound(NOT_FOUND_MSG.to_string())),
            Ok(_) => Ok(()),
            Err(e) => {
                tracing::error!("Delete debt failed: {:?}", e);
                Err(DebtError::Internal("Failed to delete debt".to_string()))
            }
        }
    }

    // ==================== RECORD PAYMENT ====================

    pub async fn record_payment(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_debt::CreateDebtPaymentDto,
    ) -> Result<(dto_debt::DebtPayment, dto_debt::Debt), DebtError> {
        payload.validate()?;

        let existing = DebtRepository::find_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Find debt failed: {:?}", e);
                DebtError::Internal("Failed to get debt".to_string())
            })?
            .ok_or_else(|| DebtError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, existing.store_id).await?;

        DebtRepository::record_payment(db, id, payload, auth.id)
            .await
            .map_err(|e| map_repo_error(e, "Failed to record debt payment"))
    }

    // ==================== LIST PAYMENTS ====================

    pub async fn list_payments(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        page: usize,
        page_size: usize,
    ) -> Result<(Vec<dto_debt::DebtPayment>, usize, usize), DebtError> {
        let existing = DebtRepository::find_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Find debt failed: {:?}", e);
                DebtError::Internal("Failed to get debt".to_string())
            })?
            .ok_or_else(|| DebtError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, existing.store_id).await?;

        DebtRepository::list_payments(db, id, page, page_size)
            .await
            .map_err(|e| {
                tracing::error!("List debt payments failed: {:?}", e);
                DebtError::Internal("Failed to get debt payments".to_string())
            })
    }

    // ==================== SUMMARY ====================

    pub async fn summary(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: Option<i32>,
    ) -> Result<dto_debt::DebtSummary, DebtError> {
        let scope = resolve_store_scope(db, auth, store_id).await?;
        let store_ids = scope.ids();

        DebtRepository::summary(db, store_ids.as_deref(), store_id)
            .await
            .map_err(|e| {
                tracing::error!("Debt summary failed: {:?}", e);
                DebtError::Internal("Failed to get debt summary".to_string())
            })
    }
}

/// Petakan error string dari repository ke jenis error yang tepat.
fn map_repo_error(message: String, internal_context: &str) -> DebtError {
    let normalized = message.to_lowercase();
    if normalized.contains("not found") {
        DebtError::NotFound(message)
    } else if normalized.contains("cancelled")
        || normalized.contains("already paid")
        || normalized.contains("exceeds")
    {
        DebtError::Conflict(message)
    } else if normalized.contains("cannot")
        || normalized.contains("must be")
        || normalized.contains("greater than")
    {
        DebtError::Validation(message)
    } else {
        tracing::error!("{}: {}", internal_context, message);
        DebtError::Internal(internal_context.to_string())
    }
}

use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_store_expense;
use crate::repositories::store_expense_repository::{
    StoreExpenseRepository, StoreExpenseWriteError,
};
use crate::services::scope::{ensure_store_allowed, resolve_store_scope, ScopeError};

const NOT_FOUND_MSG: &str = "Expense not found";

crate::feature_error! {
    pub enum StoreExpenseError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for StoreExpenseError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => {
                StoreExpenseError::Forbidden(denied.message().to_string())
            }
            ScopeError::Internal(e) => {
                tracing::error!("Store expense scope resolution failed: {}", e);
                StoreExpenseError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct StoreExpenseService;

impl StoreExpenseService {
    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_store_expense::QueryParams,
    ) -> Result<(Vec<dto_store_expense::StoreExpense>, PaginationMeta), StoreExpenseError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let allowed = scope.ids();

        StoreExpenseRepository::get_all(db, params, allowed.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get store expenses failed: {:?}", e);
                StoreExpenseError::Internal("Failed to get store expenses".to_string())
            })
    }

    // ==================== SUMMARY ====================

    pub async fn summary(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_store_expense::SummaryQueryParams,
    ) -> Result<dto_store_expense::ExpenseSummary, StoreExpenseError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let allowed = scope.ids();

        StoreExpenseRepository::summary(db, params, allowed.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get store expense summary failed: {:?}", e);
                StoreExpenseError::Internal("Failed to get expense summary".to_string())
            })
    }

    // ==================== GET BY ID ====================

    pub async fn get(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_store_expense::StoreExpense, StoreExpenseError> {
        let expense = StoreExpenseRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get store expense failed: {:?}", e);
                StoreExpenseError::Internal("Failed to get store expense".to_string())
            })?
            .ok_or_else(|| StoreExpenseError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, expense.store_id).await?;

        Ok(expense)
    }

    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_store_expense::CreateStoreExpenseDto,
    ) -> Result<dto_store_expense::StoreExpense, StoreExpenseError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;
        Self::validate(payload.amount, &payload.category, &payload.description)?;
        Self::validate_cash_session(payload.cash_session_id)?;

        StoreExpenseRepository::create(db, payload, auth.id)
            .await
            .map_err(Self::map_write_error)
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_store_expense::UpdateStoreExpenseDto,
    ) -> Result<dto_store_expense::StoreExpense, StoreExpenseError> {
        payload.validate()?;

        // store_id tidak bisa diubah: pengeluaran tetap milik toko yang sama.
        Self::get(db, auth, id).await?;
        Self::validate(payload.amount, &payload.category, &payload.description)?;
        Self::validate_cash_session(payload.cash_session_id)?;

        StoreExpenseRepository::update(db, id, payload, auth.id)
            .await
            .map_err(Self::map_write_error)
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), StoreExpenseError> {
        Self::get(db, auth, id).await?;

        let deleted = StoreExpenseRepository::delete(db, id)
            .await
            .map_err(Self::map_write_error)?;

        if deleted == 0 {
            return Err(StoreExpenseError::NotFound(NOT_FOUND_MSG.to_string()));
        }

        Ok(())
    }

    // ==================== HELPERS ====================

    fn map_write_error(err: StoreExpenseWriteError) -> StoreExpenseError {
        match err {
            StoreExpenseWriteError::Validation(message) => StoreExpenseError::Validation(message),
            StoreExpenseWriteError::NotFound => {
                StoreExpenseError::NotFound(NOT_FOUND_MSG.to_string())
            }
            StoreExpenseWriteError::Internal(message) => {
                tracing::error!("Store expense write failed: {}", message);
                StoreExpenseError::Internal("Failed to process store expense".to_string())
            }
        }
    }

    fn validate_cash_session(cash_session_id: Option<i32>) -> Result<(), StoreExpenseError> {
        if let Some(session_id) = cash_session_id {
            if session_id < 1 {
                return Err(StoreExpenseError::Validation(
                    "cash_session_id must be greater than 0".to_string(),
                ));
            }
        }

        Ok(())
    }

    fn validate(
        amount: Decimal,
        category: &str,
        description: &str,
    ) -> Result<(), StoreExpenseError> {
        if amount <= Decimal::ZERO {
            return Err(StoreExpenseError::Validation(
                "Expense amount must be greater than 0".to_string(),
            ));
        }

        if category.trim().is_empty() {
            return Err(StoreExpenseError::Validation(
                "Expense category is required".to_string(),
            ));
        }

        if description.trim().is_empty() {
            return Err(StoreExpenseError::Validation(
                "Expense description is required".to_string(),
            ));
        }

        Ok(())
    }
}

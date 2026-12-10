use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_cash;
use crate::repositories::cash_repository::CashRepository;
use crate::services::scope::{
    accessible_store_scope, ensure_store_allowed, resolve_store_scope, ScopeError,
};

const SESSION_NOT_FOUND: &str = "Cash session not found";

crate::feature_error! {
    pub enum CashError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for CashError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => CashError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Cash scope resolution failed: {}", e);
                CashError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct CashService;

impl CashService {
    // ==================== CASH REGISTER ====================

    pub async fn list_registers(
        db: &DatabaseConnection,
        auth: &AuthUser,
    ) -> Result<Vec<dto_cash::CashRegister>, CashError> {
        let scope = accessible_store_scope(db, auth).await.map_err(|e| {
            tracing::error!("Cash register scope resolution failed: {}", e);
            CashError::Internal("Failed to resolve store scope".to_string())
        })?;

        CashRepository::list_registers(db, scope.ids().as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get cash registers failed: {}", e);
                CashError::Internal("Failed to get cash registers".to_string())
            })
    }

    // ==================== OPEN SESSION ====================

    pub async fn open_session(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_cash::OpenCashSessionDto,
    ) -> Result<dto_cash::CashSession, CashError> {
        payload.validate()?;

        if payload.opening_cash < Decimal::ZERO {
            return Err(CashError::Validation(
                "Opening cash cannot be negative".to_string(),
            ));
        }

        ensure_store_allowed(db, auth, payload.store_id).await?;

        CashRepository::open_session(
            db,
            payload.store_id,
            auth.id,
            payload.opening_cash,
            payload.notes.as_deref(),
        )
        .await
        .map_err(Self::map_session_error)
    }

    // ==================== CLOSE SESSION ====================

    pub async fn close_session(
        db: &DatabaseConnection,
        auth: &AuthUser,
        session_id: i32,
        payload: &dto_cash::CloseCashSessionDto,
    ) -> Result<dto_cash::CashSession, CashError> {
        payload.validate()?;

        if payload.actual_cash < Decimal::ZERO {
            return Err(CashError::Validation(
                "Actual cash cannot be negative".to_string(),
            ));
        }

        let session = Self::get_session(db, auth, session_id).await?;

        if session.status != "OPEN" {
            return Err(CashError::Conflict(
                "Cash session is already closed and cannot be changed".to_string(),
            ));
        }

        CashRepository::close_session(
            db,
            session_id,
            payload.actual_cash,
            auth.id,
            payload.notes.as_deref(),
        )
        .await
        .map_err(Self::map_session_error)
    }

    // ==================== CASH TRANSACTION ====================

    pub async fn create_transaction(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_cash::CreateCashTransactionDto,
    ) -> Result<dto_cash::CashTransaction, CashError> {
        payload.validate()?;

        let transaction_type = payload.transaction_type.trim().to_uppercase();
        if !dto_cash::MANUAL_CASH_TRANSACTION_TYPES.contains(&transaction_type.as_str()) {
            return Err(CashError::Validation(format!(
                "Transaction type must be one of: {}",
                dto_cash::MANUAL_CASH_TRANSACTION_TYPES.join(", ")
            )));
        }

        if payload.amount <= Decimal::ZERO {
            return Err(CashError::Validation(
                "Transaction amount must be greater than 0".to_string(),
            ));
        }

        if payload
            .description
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_none()
        {
            return Err(CashError::Validation(
                "Transaction description is required".to_string(),
            ));
        }

        let session = Self::get_session(db, auth, payload.session_id).await?;
        if session.status != "OPEN" {
            return Err(CashError::Conflict(
                "Cash session is closed; no new transaction can be recorded".to_string(),
            ));
        }

        CashRepository::create_transaction(db, payload, auth.id)
            .await
            .map_err(Self::map_session_error)
    }

    // ==================== LIST SESSIONS ====================

    pub async fn list_sessions(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_cash::SessionQueryParams,
    ) -> Result<(Vec<dto_cash::CashSession>, dto_cash::PaginationMeta), CashError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let only_cashier = Self::only_cashier_filter(auth);

        CashRepository::list_sessions(db, params, scope.ids().as_deref(), only_cashier)
            .await
            .map_err(|e| {
                tracing::error!("Get cash sessions failed: {}", e);
                CashError::Internal("Failed to get cash sessions".to_string())
            })
    }

    // ==================== ACTIVE SESSION ====================

    pub async fn active_session(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<Option<dto_cash::CashSession>, CashError> {
        ensure_store_allowed(db, auth, store_id).await?;

        CashRepository::get_active_session(db, store_id, auth.id)
            .await
            .map_err(|e| {
                tracing::error!("Get active cash session failed: {}", e);
                CashError::Internal("Failed to get active cash session".to_string())
            })
    }

    // ==================== GET SESSION ====================

    pub async fn get_session(
        db: &DatabaseConnection,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<dto_cash::CashSession, CashError> {
        let session = CashRepository::get_session(db, session_id)
            .await
            .map_err(|e| {
                tracing::error!("Get cash session failed: {}", e);
                CashError::Internal("Failed to get cash session".to_string())
            })?
            .ok_or_else(|| CashError::NotFound(SESSION_NOT_FOUND.to_string()))?;

        Self::ensure_session_access(db, auth, &session).await?;

        Ok(session)
    }

    // ==================== LIST TRANSACTIONS ====================

    pub async fn list_transactions(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_cash::TransactionQueryParams,
    ) -> Result<(Vec<dto_cash::CashTransaction>, dto_cash::PaginationMeta), CashError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let only_cashier = Self::only_cashier_filter(auth);

        CashRepository::list_transactions(db, params, scope.ids().as_deref(), only_cashier)
            .await
            .map_err(|e| {
                tracing::error!("Get cash transactions failed: {}", e);
                CashError::Internal("Failed to get cash transactions".to_string())
            })
    }

    // ==================== SESSION REPORT ====================

    pub async fn session_report(
        db: &DatabaseConnection,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<dto_cash::CashSessionReport, CashError> {
        // Pastikan sesi ada dan boleh diakses sebelum menyusun laporan.
        Self::get_session(db, auth, session_id).await?;

        CashRepository::session_report(db, session_id)
            .await
            .map_err(|e| {
                tracing::error!("Get cash session report failed: {}", e);
                CashError::Internal("Failed to get cash session report".to_string())
            })?
            .ok_or_else(|| CashError::NotFound(SESSION_NOT_FOUND.to_string()))
    }

    // ==================== STORE / OWNER REPORT ====================

    pub async fn store_report(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_cash::ReportQueryParams,
    ) -> Result<dto_cash::StoreCashReport, CashError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let only_cashier = Self::only_cashier_filter(auth);

        CashRepository::store_report(db, params, scope.ids().as_deref(), only_cashier)
            .await
            .map_err(|e| {
                tracing::error!("Get cash report failed: {}", e);
                CashError::Internal("Failed to get cash report".to_string())
            })
    }

    // ==================== HELPERS ====================

    /// Kasir/EMPLOYEE hanya boleh melihat sesinya sendiri; OWNER/MANAGER/
    /// SUPER_ADMIN melihat seluruh sesi dalam lingkup tokonya.
    fn only_cashier_filter(auth: &AuthUser) -> Option<i32> {
        if auth.can_view_all_store_data() {
            None
        } else {
            Some(auth.id)
        }
    }

    async fn ensure_session_access(
        db: &DatabaseConnection,
        auth: &AuthUser,
        session: &dto_cash::CashSession,
    ) -> Result<(), CashError> {
        ensure_store_allowed(db, auth, session.store_id).await?;

        if !auth.can_view_all_store_data() && session.cashier_id != auth.id {
            return Err(CashError::Forbidden(
                "Forbidden: cashier can only access their own cash session".to_string(),
            ));
        }

        Ok(())
    }

    fn map_session_error(message: String) -> CashError {
        match message.as_str() {
            "OPEN_SESSION_EXISTS" => CashError::Conflict(
                "This cashier already has an open cash session for this store".to_string(),
            ),
            "SESSION_CLOSED" => CashError::Conflict(
                "Cash session is already closed and cannot be changed".to_string(),
            ),
            "SESSION_NOT_FOUND" => CashError::NotFound(SESSION_NOT_FOUND.to_string()),
            other => {
                tracing::error!("Cash repository error: {}", other);
                CashError::Internal("Failed to process cash session".to_string())
            }
        }
    }
}

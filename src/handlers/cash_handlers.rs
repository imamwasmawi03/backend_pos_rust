use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use validator::Validate;

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_cash},
    handlers::api_error::ServiceError,
    services::cash_service::CashService,
};

// ==================== CASH REGISTER ====================

#[utoipa::path(
    get,
    path = "/api/web/cash-register",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cash registers retrieved successfully", body = dto_cash::RegisterListOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn get_cash_registers(auth: AuthUser, State(state): State<AppState>) -> Response {
    match CashService::list_registers(&state.db, &auth).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_cash::RegisterListOutput {
                status: "success".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get cash registers failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== OPEN SESSION ====================

#[utoipa::path(
    post,
    path = "/api/web/cash-session/open",
    request_body = dto_cash::OpenCashSessionDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Cash session opened successfully", body = dto_cash::SessionOutput),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 409, description = "Cashier already has an open session"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn open_cash_session(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_cash::OpenCashSessionDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match CashService::open_session(&state.db, &auth, &payload).await {
        Ok(session) => (
            StatusCode::CREATED,
            Json(dto_cash::SessionOutput {
                status: "success".to_string(),
                message: "Cash session opened successfully".to_string(),
                session: Some(session),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Open cash session failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CLOSE SESSION ====================

#[utoipa::path(
    post,
    path = "/api/web/cash-session/{id}/close",
    params(("id" = i32, Path, description = "Cash session ID")),
    request_body = dto_cash::CloseCashSessionDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cash session closed successfully", body = dto_cash::SessionOutput),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cash session not found"),
        (status = 409, description = "Cash session is already closed"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn close_cash_session(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_cash::CloseCashSessionDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match CashService::close_session(&state.db, &auth, id, &payload).await {
        Ok(session) => (
            StatusCode::OK,
            Json(dto_cash::SessionOutput {
                status: "success".to_string(),
                message: "Cash session closed successfully".to_string(),
                session: Some(session),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Close cash session failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== LIST SESSIONS ====================

#[utoipa::path(
    get,
    path = "/api/web/cash-session",
    params(dto_cash::SessionQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cash sessions retrieved successfully", body = dto_cash::PaginatedSessionsOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn get_cash_sessions(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_cash::SessionQueryParams>,
) -> Response {
    match CashService::list_sessions(&state.db, &auth, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_cash::PaginatedSessionsOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get cash sessions failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== ACTIVE SESSION ====================

#[utoipa::path(
    get,
    path = "/api/web/cash-session/active",
    params(dto_cash::ActiveSessionQuery),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Active cash session retrieved successfully", body = dto_cash::ActiveSessionOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn get_active_cash_session(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_cash::ActiveSessionQuery>,
) -> Response {
    match CashService::active_session(&state.db, &auth, params.store_id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_cash::ActiveSessionOutput {
                status: "success".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get active cash session failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET SESSION ====================

#[utoipa::path(
    get,
    path = "/api/web/cash-session/{id}",
    params(("id" = i32, Path, description = "Cash session ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cash session retrieved successfully", body = dto_cash::SessionOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cash session not found"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn get_cash_session(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match CashService::get_session(&state.db, &auth, id).await {
        Ok(session) => (
            StatusCode::OK,
            Json(dto_cash::SessionOutput {
                status: "success".to_string(),
                message: "Cash session fetched successfully".to_string(),
                session: Some(session),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get cash session failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== SESSION REPORT ====================

#[utoipa::path(
    get,
    path = "/api/web/cash-session/{id}/report",
    params(("id" = i32, Path, description = "Cash session ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cash session report retrieved successfully", body = dto_cash::SessionReportOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cash session not found"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn get_cash_session_report(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match CashService::session_report(&state.db, &auth, id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_cash::SessionReportOutput {
                status: "success".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get cash session report failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CREATE TRANSACTION ====================

#[utoipa::path(
    post,
    path = "/api/web/cash-transaction",
    request_body = dto_cash::CreateCashTransactionDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Cash transaction created successfully", body = dto_cash::TransactionOutput),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cash session not found"),
        (status = 409, description = "Cash session is closed"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn create_cash_transaction(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_cash::CreateCashTransactionDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match CashService::create_transaction(&state.db, &auth, &payload).await {
        Ok(transaction) => (
            StatusCode::CREATED,
            Json(dto_cash::TransactionOutput {
                status: "success".to_string(),
                message: "Cash transaction created successfully".to_string(),
                transaction: Some(transaction),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create cash transaction failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== LIST TRANSACTIONS ====================

#[utoipa::path(
    get,
    path = "/api/web/cash-transaction",
    params(dto_cash::TransactionQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cash transactions retrieved successfully", body = dto_cash::PaginatedTransactionsOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn get_cash_transactions(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_cash::TransactionQueryParams>,
) -> Response {
    match CashService::list_transactions(&state.db, &auth, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_cash::PaginatedTransactionsOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get cash transactions failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== STORE / OWNER REPORT ====================

#[utoipa::path(
    get,
    path = "/api/web/cash-report",
    params(dto_cash::ReportQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cash report retrieved successfully", body = dto_cash::StoreReportOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Cash Management",
)]
pub async fn get_cash_report(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_cash::ReportQueryParams>,
) -> Response {
    match CashService::store_report(&state.db, &auth, &params).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_cash::StoreReportOutput {
                status: "success".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get cash report failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

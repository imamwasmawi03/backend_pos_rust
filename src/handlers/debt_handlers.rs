use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_debt,
    handlers::api_error::ServiceError, services::debt_service::DebtService,
};

// ==================== CREATE DEBT ====================

#[utoipa::path(
    post,
    path = "/api/web/debt",
    request_body = dto_debt::CreateDebtDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Debt created successfully", body = dto_debt::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_debt::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_debt::ResponseOutput),
    ),
    tag = "Debt",
)]
pub async fn create_debt(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_debt::CreateDebtDto>,
) -> Response {
    match DebtService::create(&state.db, &user, &payload).await {
        Ok(debt) => (
            StatusCode::CREATED,
            Json(dto_debt::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Debt created successfully".to_string(),
                debt: Some(debt),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create debt failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== LIST DEBTS ====================

#[utoipa::path(
    get,
    path = "/api/web/debt",
    params(dto_debt::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List debts", body = dto_debt::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_debt::PaginatedOutput),
    ),
    tag = "Debt",
)]
pub async fn get_all_debts(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_debt::QueryParams>,
) -> Response {
    match DebtService::list(&state.db, &user, &params).await {
        Ok((debts, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_debt::PaginatedOutput {
                status: "success".to_string(),
                data: debts,
                pagination: dto_debt::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get all debts failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DEBT SUMMARY ====================

#[utoipa::path(
    get,
    path = "/api/web/debt/summary",
    params(dto_debt::SummaryQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Debt summary", body = dto_debt::ResponseSummaryOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_debt::ResponseOutput),
    ),
    tag = "Debt",
)]
pub async fn get_debt_summary(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_debt::SummaryQueryParams>,
) -> Response {
    match DebtService::summary(&state.db, &user, params.store_id).await {
        Ok(summary) => (
            StatusCode::OK,
            Json(dto_debt::ResponseSummaryOutput {
                status: "success".to_string(),
                message: "Debt summary retrieved successfully".to_string(),
                data: summary,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get debt summary failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET DEBT BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/debt/{id}",
    params(("id" = i32, Path, description = "Debt ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Debt detail with payments", body = dto_debt::ResponseDetailOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Debt not found", body = dto_debt::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_debt::ResponseOutput),
    ),
    tag = "Debt",
)]
pub async fn get_debt_by_id(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match DebtService::get_by_id(&state.db, &user, id).await {
        Ok(detail) => (
            StatusCode::OK,
            Json(dto_debt::ResponseDetailOutput {
                status: "success".to_string(),
                message: "Debt retrieved successfully".to_string(),
                data: Some(detail),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get debt failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE DEBT ====================

#[utoipa::path(
    put,
    path = "/api/web/debt/{id}",
    params(("id" = i32, Path, description = "Debt ID")),
    request_body = dto_debt::UpdateDebtDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Debt updated successfully", body = dto_debt::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_debt::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Debt not found", body = dto_debt::ResponseUpdateOutput),
        (status = 409, description = "Debt already paid", body = dto_debt::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_debt::ResponseUpdateOutput),
    ),
    tag = "Debt",
)]
pub async fn update_debt(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_debt::UpdateDebtDto>,
) -> Response {
    match DebtService::update(&state.db, &user, id, &payload).await {
        Ok(debt) => (
            StatusCode::OK,
            Json(dto_debt::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Debt updated successfully".to_string(),
                debt: Some(debt),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update debt failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE DEBT ====================

#[utoipa::path(
    delete,
    path = "/api/web/debt/{id}",
    params(("id" = i32, Path, description = "Debt ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Debt deleted successfully", body = dto_debt::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Debt not found", body = dto_debt::ResponseOutput),
        (status = 409, description = "Debt already has payments", body = dto_debt::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_debt::ResponseOutput),
    ),
    tag = "Debt",
)]
pub async fn delete_debt(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match DebtService::delete(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_debt::ResponseOutput {
                status: "success".to_string(),
                message: "Debt deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete debt failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== RECORD DEBT PAYMENT ====================

#[utoipa::path(
    post,
    path = "/api/web/debt/{id}/payment",
    params(("id" = i32, Path, description = "Debt ID")),
    request_body = dto_debt::CreateDebtPaymentDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Debt payment recorded", body = dto_debt::ResponsePaymentOutput),
        (status = 400, description = "Validation error", body = dto_debt::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Debt not found", body = dto_debt::ResponseOutput),
        (status = 409, description = "Debt paid/cancelled or amount exceeds remaining", body = dto_debt::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_debt::ResponseOutput),
    ),
    tag = "Debt",
)]
pub async fn record_debt_payment(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_debt::CreateDebtPaymentDto>,
) -> Response {
    match DebtService::record_payment(&state.db, &user, id, &payload).await {
        Ok((payment, debt)) => (
            StatusCode::CREATED,
            Json(dto_debt::ResponsePaymentOutput {
                status: "success".to_string(),
                message: "Debt payment recorded successfully".to_string(),
                payment: Some(payment),
                debt: Some(debt),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Record debt payment failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== LIST DEBT PAYMENTS ====================

#[utoipa::path(
    get,
    path = "/api/web/debt/{id}/payment",
    params(
        ("id" = i32, Path, description = "Debt ID"),
        dto_debt::PaymentQueryParams,
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List debt payments", body = dto_debt::PaginatedPaymentOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Debt not found", body = dto_debt::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_debt::PaginatedPaymentOutput),
    ),
    tag = "Debt",
)]
pub async fn list_debt_payments(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Query(params): Query<dto_debt::PaymentQueryParams>,
) -> Response {
    match DebtService::list_payments(&state.db, &user, id, params.page, params.page_size).await {
        Ok((payments, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_debt::PaginatedPaymentOutput {
                status: "success".to_string(),
                data: payments,
                pagination: dto_debt::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get debt payments failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

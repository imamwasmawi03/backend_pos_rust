use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use validator::Validate;

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_store_expense},
    handlers::api_error::ServiceError,
    services::store_expense_service::StoreExpenseService,
};

// ==================== GET ALL ====================

#[utoipa::path(
    get,
    path = "/api/web/store-expense",
    params(dto_store_expense::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Expenses retrieved successfully", body = dto_store_expense::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_store_expense::ResponseOutput),
    ),
    tag = "Store Expense",
)]
pub async fn get_all_store_expenses(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_store_expense::QueryParams>,
) -> Response {
    match StoreExpenseService::list(&state.db, &auth, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_store_expense::PaginatedOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get store expenses failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== SUMMARY ====================

#[utoipa::path(
    get,
    path = "/api/web/store-expense/summary",
    params(dto_store_expense::SummaryQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Expense summary retrieved successfully", body = dto_store_expense::SummaryOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_store_expense::ResponseOutput),
    ),
    tag = "Store Expense",
)]
pub async fn get_store_expense_summary(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_store_expense::SummaryQueryParams>,
) -> Response {
    match StoreExpenseService::summary(&state.db, &auth, &params).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_store_expense::SummaryOutput {
                status: "success".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get store expense summary failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/store-expense/{id}",
    params(("id" = i32, Path, description = "Expense ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Expense retrieved successfully", body = dto_store_expense::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Expense not found", body = dto_store_expense::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_store_expense::ResponseOutput),
    ),
    tag = "Store Expense",
)]
pub async fn get_store_expense(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match StoreExpenseService::get(&state.db, &auth, id).await {
        Ok(expense) => (
            StatusCode::OK,
            Json(dto_store_expense::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Expense fetched successfully".to_string(),
                expense: Some(expense),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get store expense failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CREATE ====================

#[utoipa::path(
    post,
    path = "/api/web/store-expense",
    request_body = dto_store_expense::CreateStoreExpenseDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Expense created successfully", body = dto_store_expense::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_store_expense::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_store_expense::ResponseOutput),
    ),
    tag = "Store Expense",
)]
pub async fn create_store_expense(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_store_expense::CreateStoreExpenseDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match StoreExpenseService::create(&state.db, &auth, &payload).await {
        Ok(expense) => (
            StatusCode::CREATED,
            Json(dto_store_expense::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Expense created successfully".to_string(),
                expense: Some(expense),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create store expense failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE ====================

#[utoipa::path(
    put,
    path = "/api/web/store-expense/{id}",
    params(("id" = i32, Path, description = "Expense ID")),
    request_body = dto_store_expense::UpdateStoreExpenseDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Expense updated successfully", body = dto_store_expense::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_store_expense::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Expense not found", body = dto_store_expense::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_store_expense::ResponseOutput),
    ),
    tag = "Store Expense",
)]
pub async fn update_store_expense(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_store_expense::UpdateStoreExpenseDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match StoreExpenseService::update(&state.db, &auth, id, &payload).await {
        Ok(expense) => (
            StatusCode::OK,
            Json(dto_store_expense::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Expense updated successfully".to_string(),
                expense: Some(expense),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update store expense failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE ====================

#[utoipa::path(
    delete,
    path = "/api/web/store-expense/{id}",
    params(("id" = i32, Path, description = "Expense ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Expense deleted successfully", body = dto_store_expense::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Expense not found", body = dto_store_expense::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_store_expense::ResponseOutput),
    ),
    tag = "Store Expense",
)]
pub async fn delete_store_expense(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match StoreExpenseService::delete(&state.db, &auth, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_store_expense::ResponseOutput {
                status: "success".to_string(),
                message: "Expense deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete store expense failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

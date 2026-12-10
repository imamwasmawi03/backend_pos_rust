use axum::{
    extract::{Json, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_stock,
    handlers::api_error::ServiceError, services::stock_service::StockService,
};

// ==================== RESPONSE HELPERS ====================

fn balance_ok(message: &str, balance: dto_stock::StockBalance) -> Response {
    (
        StatusCode::OK,
        Json(dto_stock::ResponseBalanceOutput {
            status: "success".to_string(),
            message: message.to_string(),
            data: Some(balance),
        }),
    )
        .into_response()
}

// ==================== ADD STOCK ====================

#[utoipa::path(
    post,
    path = "/api/web/stock",
    request_body = dto_stock::AddStockDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Stock added successfully", body = dto_stock::ResponseBalanceOutput),
        (status = 400, description = "Validation error", body = dto_stock::ResponseBalanceOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_stock::ResponseBalanceOutput),
    ),
    tag = "Stock",
)]
pub async fn add_stock(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_stock::AddStockDto>,
) -> Response {
    // created_by selalu dari token terverifikasi
    match StockService::add_stock(&state.db, &user, &payload, user.id).await {
        Ok(balance) => balance_ok("Stock added successfully", balance),
        Err(e) => {
            tracing::error!("Add Stock failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== REDUCE STOCK ====================

#[utoipa::path(
    post,
    path = "/api/web/stock/reduce",
    request_body = dto_stock::ReduceStockDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Stock reduced successfully", body = dto_stock::ResponseBalanceOutput),
        (status = 400, description = "Validation error", body = dto_stock::ResponseBalanceOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Product stock not found", body = dto_stock::ResponseBalanceOutput),
        (status = 409, description = "Insufficient stock", body = dto_stock::ResponseBalanceOutput),
        (status = 500, description = "Internal server error", body = dto_stock::ResponseBalanceOutput),
    ),
    tag = "Stock",
)]
pub async fn reduce_stock(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_stock::ReduceStockDto>,
) -> Response {
    match StockService::reduce_stock(&state.db, &user, &payload, user.id).await {
        Ok(balance) => balance_ok("Stock reduced successfully", balance),
        Err(e) => {
            tracing::error!("Reduce Stock failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== ADJUST STOCK (OPNAME) ====================

#[utoipa::path(
    post,
    path = "/api/web/stock/adjust",
    request_body = dto_stock::AdjustStockDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Stock adjusted successfully", body = dto_stock::ResponseBalanceOutput),
        (status = 400, description = "Validation error", body = dto_stock::ResponseBalanceOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Product stock not found", body = dto_stock::ResponseBalanceOutput),
        (status = 500, description = "Internal server error", body = dto_stock::ResponseBalanceOutput),
    ),
    tag = "Stock",
)]
pub async fn adjust_stock(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_stock::AdjustStockDto>,
) -> Response {
    match StockService::adjust_stock(&state.db, &user, &payload, user.id).await {
        Ok(balance) => balance_ok("Stock adjusted successfully", balance),
        Err(e) => {
            tracing::error!("Adjust Stock failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE MIN STOCK ====================

#[utoipa::path(
    put,
    path = "/api/web/stock/min",
    request_body = dto_stock::UpdateMinStockDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Minimum stock updated successfully", body = dto_stock::ResponseBalanceOutput),
        (status = 400, description = "Validation error", body = dto_stock::ResponseBalanceOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Product stock not found", body = dto_stock::ResponseBalanceOutput),
        (status = 500, description = "Internal server error", body = dto_stock::ResponseBalanceOutput),
    ),
    tag = "Stock",
)]
pub async fn update_min_stock(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_stock::UpdateMinStockDto>,
) -> Response {
    match StockService::update_min_stock(&state.db, &user, &payload).await {
        Ok(balance) => balance_ok("Minimum stock updated successfully", balance),
        Err(e) => {
            tracing::error!("Update Min Stock failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET ALL STOCKS ====================

#[utoipa::path(
    get,
    path = "/api/web/stock",
    params(dto_stock::StockQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List stocks per store", body = dto_stock::PaginatedStockOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_stock::PaginatedStockOutput),
    ),
    tag = "Stock",
)]
pub async fn get_all_stocks(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_stock::StockQueryParams>,
) -> Response {
    match StockService::list(&state.db, &user, &params).await {
        Ok((stocks, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_stock::PaginatedStockOutput {
                status: "success".to_string(),
                data: stocks,
                pagination: dto_stock::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get Stocks failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET STOCK MOVEMENTS ====================

#[utoipa::path(
    get,
    path = "/api/web/stock/movements",
    params(dto_stock::MovementQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List stock movements", body = dto_stock::PaginatedMovementOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_stock::PaginatedMovementOutput),
    ),
    tag = "Stock",
)]
pub async fn get_movements(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_stock::MovementQueryParams>,
) -> Response {
    match StockService::movements(&state.db, &user, &params).await {
        Ok((movements, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_stock::PaginatedMovementOutput {
                status: "success".to_string(),
                data: movements,
                pagination: dto_stock::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get Stock Movements failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_stock_transfer,
    handlers::api_error::ServiceError, services::stock_transfer_service::StockTransferService,
};

// ==================== RESPONSE HELPERS ====================

fn transfer_ok(
    status: StatusCode,
    message: &str,
    transfer: dto_stock_transfer::StockTransfer,
) -> Response {
    (
        status,
        Json(dto_stock_transfer::ResponseStockTransferOutput {
            status: "success".to_string(),
            message: message.to_string(),
            data: Some(transfer),
        }),
    )
        .into_response()
}

// ==================== CREATE ====================

#[utoipa::path(
    post,
    path = "/api/web/stock-transfers",
    request_body = dto_stock_transfer::CreateStockTransferDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Stock transfer created", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 400, description = "Validation error", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_stock_transfer::ResponseStockTransferOutput),
    ),
    tag = "Stock Transfer",
)]
pub async fn create_stock_transfer(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_stock_transfer::CreateStockTransferDto>,
) -> Response {
    match StockTransferService::create(&state.db, &user, &payload).await {
        Ok(transfer) => transfer_ok(
            StatusCode::CREATED,
            "Stock transfer created successfully",
            transfer,
        ),
        Err(e) => {
            tracing::error!("Create Stock Transfer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== LIST ====================

#[utoipa::path(
    get,
    path = "/api/web/stock-transfers",
    params(dto_stock_transfer::StockTransferQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List stock transfers", body = dto_stock_transfer::PaginatedStockTransferOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_stock_transfer::PaginatedStockTransferOutput),
    ),
    tag = "Stock Transfer",
)]
pub async fn get_all_stock_transfers(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_stock_transfer::StockTransferQueryParams>,
) -> Response {
    match StockTransferService::list(&state.db, &user, &params).await {
        Ok((transfers, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_stock_transfer::PaginatedStockTransferOutput {
                status: "success".to_string(),
                data: transfers,
                pagination: dto_stock_transfer::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get Stock Transfers failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DETAIL ====================

#[utoipa::path(
    get,
    path = "/api/web/stock-transfers/{id}",
    params(("id" = i32, Path, description = "Stock transfer id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Stock transfer detail", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Stock transfer not found", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 500, description = "Internal server error", body = dto_stock_transfer::ResponseStockTransferOutput),
    ),
    tag = "Stock Transfer",
)]
pub async fn get_stock_transfer(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match StockTransferService::get(&state.db, &user, id).await {
        Ok(transfer) => transfer_ok(StatusCode::OK, "Stock transfer found", transfer),
        Err(e) => {
            tracing::error!("Get Stock Transfer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== SEND ====================

#[utoipa::path(
    post,
    path = "/api/web/stock-transfers/{id}/send",
    params(("id" = i32, Path, description = "Stock transfer id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Stock transfer sent (stock deducted from source)", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 400, description = "Validation error", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Stock transfer not found", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 409, description = "Insufficient stock or invalid status", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 500, description = "Internal server error", body = dto_stock_transfer::ResponseStockTransferOutput),
    ),
    tag = "Stock Transfer",
)]
pub async fn send_stock_transfer(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match StockTransferService::send(&state.db, &user, id).await {
        Ok(transfer) => transfer_ok(StatusCode::OK, "Stock transfer sent successfully", transfer),
        Err(e) => {
            tracing::error!("Send Stock Transfer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== RECEIVE ====================

#[utoipa::path(
    post,
    path = "/api/web/stock-transfers/{id}/receive",
    params(("id" = i32, Path, description = "Stock transfer id")),
    request_body = dto_stock_transfer::ReceiveStockTransferDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Stock transfer received (stock added to destination)", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 400, description = "Validation error", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Stock transfer not found", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 409, description = "Invalid status", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 500, description = "Internal server error", body = dto_stock_transfer::ResponseStockTransferOutput),
    ),
    tag = "Stock Transfer",
)]
pub async fn receive_stock_transfer(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_stock_transfer::ReceiveStockTransferDto>,
) -> Response {
    match StockTransferService::receive(&state.db, &user, id, &payload).await {
        Ok(transfer) => transfer_ok(
            StatusCode::OK,
            "Stock transfer received successfully",
            transfer,
        ),
        Err(e) => {
            tracing::error!("Receive Stock Transfer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CANCEL ====================

#[utoipa::path(
    post,
    path = "/api/web/stock-transfers/{id}/cancel",
    params(("id" = i32, Path, description = "Stock transfer id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Stock transfer cancelled", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Stock transfer not found", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 409, description = "Invalid status", body = dto_stock_transfer::ResponseStockTransferOutput),
        (status = 500, description = "Internal server error", body = dto_stock_transfer::ResponseStockTransferOutput),
    ),
    tag = "Stock Transfer",
)]
pub async fn cancel_stock_transfer(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match StockTransferService::cancel(&state.db, &user, id).await {
        Ok(transfer) => transfer_ok(
            StatusCode::OK,
            "Stock transfer cancelled successfully",
            transfer,
        ),
        Err(e) => {
            tracing::error!("Cancel Stock Transfer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

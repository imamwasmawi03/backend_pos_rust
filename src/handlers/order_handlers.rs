use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_order,
    handlers::api_error::ServiceError, services::order_service::OrderService,
};

// ==================== GET ALL ORDERS ====================

#[utoipa::path(
    get,
    path = "/api/web/order",
    params(dto_order::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List all orders", body = dto_order::OrderPaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_order::OrderPaginatedOutput),
    ),
    tag = "Order",
)]
pub async fn get_all_orders(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_order::QueryParams>,
) -> Response {
    let current_page = params.page.max(1);
    let page_size = params.page_size.clamp(1, 100);

    match OrderService::list(&state.db, &user, &params).await {
        Ok((orders, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_order::OrderPaginatedOutput {
                status: "success".to_string(),
                data: orders,
                pagination: dto_order::PaginationMeta {
                    current_page,
                    page_size,
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get all orders failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_cart,
    handlers::api_error::ServiceError, services::cart_service::CartService,
};

// ==================== CREATE CART ====================

#[utoipa::path(
    post,
    path = "/api/web/cart",
    request_body = dto_cart::CreateCartDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Cart created successfully", body = dto_cart::CartResponse),
        (status = 400, description = "Validation error", body = dto_cart::CartResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_cart::CartResponse),
    ),
    tag = "Cart",
)]
pub async fn create_cart(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_cart::CreateCartDto>,
) -> Response {
    match CartService::create(&state.db, &user, &payload).await {
        Ok(cart) => (
            StatusCode::CREATED,
            Json(dto_cart::CartResponse {
                status: "success".to_string(),
                message: "Cart created successfully".to_string(),
                data: Some(cart),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== LIST CARTS ====================

#[utoipa::path(
    get,
    path = "/api/web/cart",
    params(dto_cart::CartQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List carts", body = dto_cart::CartListResponse),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_cart::CartListResponse),
    ),
    tag = "Cart",
)]
pub async fn get_all_carts(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_cart::CartQueryParams>,
) -> Response {
    let page = params.page.unwrap_or(1).max(1);
    let page_size = params.page_size.unwrap_or(10).clamp(1, 100);

    match CartService::list(&state.db, &user, &params).await {
        Ok((data, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_cart::CartListResponse {
                status: "success".to_string(),
                message: "Carts retrieved successfully".to_string(),
                data,
                pagination: dto_cart::PaginationMeta {
                    page,
                    page_size,
                    total_items: total_items as u64,
                    total_pages: total_pages as u64,
                },
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== GET CART DETAIL (ITEMS + TOTALS) ====================

#[utoipa::path(
    get,
    path = "/api/web/cart/{id}",
    params(("id" = i32, Path, description = "Cart ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cart with items and totals", body = dto_cart::CartDetailResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cart not found", body = dto_cart::CartDetailResponse),
        (status = 500, description = "Internal server error", body = dto_cart::CartDetailResponse),
    ),
    tag = "Cart",
)]
pub async fn get_cart_by_id(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match CartService::get_detail(&state.db, &user, id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_cart::CartDetailResponse {
                status: "success".to_string(),
                message: "Cart retrieved successfully".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== DELETE CART ====================

#[utoipa::path(
    delete,
    path = "/api/web/cart/{id}",
    params(("id" = i32, Path, description = "Cart ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cart deleted successfully", body = dto_cart::CartResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cart not found", body = dto_cart::CartResponse),
        (status = 500, description = "Internal server error", body = dto_cart::CartResponse),
    ),
    tag = "Cart",
)]
pub async fn delete_cart(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match CartService::delete(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_cart::CartResponse {
                status: "success".to_string(),
                message: "Cart deleted successfully".to_string(),
                data: None,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== ADD ITEM TO CART ====================

#[utoipa::path(
    post,
    path = "/api/web/cart/{id}/items",
    params(("id" = i32, Path, description = "Cart ID")),
    request_body = dto_cart::AddCartItemDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Item added to cart", body = dto_cart::CartItemResponse),
        (status = 400, description = "Validation error", body = dto_cart::CartItemResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cart not found", body = dto_cart::CartItemResponse),
        (status = 500, description = "Internal server error", body = dto_cart::CartItemResponse),
    ),
    tag = "Cart",
)]
pub async fn add_cart_item(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_cart::AddCartItemDto>,
) -> Response {
    match CartService::add_item(&state.db, &user, id, &payload).await {
        Ok(item) => (
            StatusCode::CREATED,
            Json(dto_cart::CartItemResponse {
                status: "success".to_string(),
                message: "Item added to cart".to_string(),
                data: Some(item),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== UPDATE ITEM QTY ====================

#[utoipa::path(
    put,
    path = "/api/web/cart/{id}/items/{item_id}",
    params(
        ("id" = i32, Path, description = "Cart ID"),
        ("item_id" = i32, Path, description = "Cart item ID"),
    ),
    request_body = dto_cart::UpdateCartItemQtyDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cart item updated", body = dto_cart::CartItemResponse),
        (status = 400, description = "Validation error", body = dto_cart::CartItemResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cart item not found", body = dto_cart::CartItemResponse),
        (status = 500, description = "Internal server error", body = dto_cart::CartItemResponse),
    ),
    tag = "Cart",
)]
pub async fn update_cart_item_qty(
    user: AuthUser,
    Path((id, item_id)): Path<(i32, i32)>,
    State(state): State<AppState>,
    Json(payload): Json<dto_cart::UpdateCartItemQtyDto>,
) -> Response {
    match CartService::update_item_qty(&state.db, &user, id, item_id, &payload).await {
        Ok(item) => (
            StatusCode::OK,
            Json(dto_cart::CartItemResponse {
                status: "success".to_string(),
                message: "Cart item updated successfully".to_string(),
                data: Some(item),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== REMOVE ITEM ====================

#[utoipa::path(
    delete,
    path = "/api/web/cart/{id}/items/{item_id}",
    params(
        ("id" = i32, Path, description = "Cart ID"),
        ("item_id" = i32, Path, description = "Cart item ID"),
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cart item removed", body = dto_cart::CartItemResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cart item not found", body = dto_cart::CartItemResponse),
        (status = 500, description = "Internal server error", body = dto_cart::CartItemResponse),
    ),
    tag = "Cart",
)]
pub async fn remove_cart_item(
    user: AuthUser,
    Path((id, item_id)): Path<(i32, i32)>,
    State(state): State<AppState>,
) -> Response {
    match CartService::remove_item(&state.db, &user, id, item_id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_cart::CartItemResponse {
                status: "success".to_string(),
                message: "Cart item removed successfully".to_string(),
                data: None,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== CLEAR CART ====================

#[utoipa::path(
    delete,
    path = "/api/web/cart/{id}/items",
    params(("id" = i32, Path, description = "Cart ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Cart cleared", body = dto_cart::CartResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cart not found", body = dto_cart::CartResponse),
        (status = 500, description = "Internal server error", body = dto_cart::CartResponse),
    ),
    tag = "Cart",
)]
pub async fn clear_cart(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match CartService::clear_items(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_cart::CartResponse {
                status: "success".to_string(),
                message: "Cart cleared successfully".to_string(),
                data: None,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

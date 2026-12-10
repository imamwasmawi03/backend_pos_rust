use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser,
    dtos::dto_app_state::AppState,
    dtos::{dto_product::PaginationMeta, dto_store_product},
    handlers::api_error::ServiceError,
    services::store_product_service::StoreProductService,
};

// ==================== GET ALL STORE PRODUCTS (POS) ====================

#[utoipa::path(
    get,
    path = "/api/web/store-product",
    params(dto_store_product::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List all store products", body = dto_store_product::StoreProductPaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_store_product::StoreProductPaginatedOutput),
    ),
    tag = "Store Product",
)]
pub async fn get_all_store_products(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_store_product::QueryParams>,
) -> Response {
    match StoreProductService::list(&state.db, &user, &params).await {
        Ok((items, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_store_product::StoreProductPaginatedOutput {
                status: "success".to_string(),
                data: items,
                pagination: PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get store products failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== ASSIGN PRODUCT TO STORE ====================

#[utoipa::path(
    post,
    path = "/api/web/store-product/assign",
    request_body = dto_store_product::AssignStoreProductDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Product assigned to store", body = dto_store_product::StoreProductMutationOutput),
        (status = 400, description = "Validation error", body = dto_store_product::StoreProductMutationOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Only OWNER can manage store assignments"),
        (status = 404, description = "Store or product not found", body = dto_store_product::StoreProductMutationOutput),
        (status = 500, description = "Internal server error", body = dto_store_product::StoreProductMutationOutput),
    ),
    tag = "Store Product",
)]
pub async fn assign_store_product(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_store_product::AssignStoreProductDto>,
) -> Response {
    match StoreProductService::assign(&state.db, &user, &payload).await {
        Ok(item) => (
            StatusCode::OK,
            Json(dto_store_product::StoreProductMutationOutput {
                status: "success".to_string(),
                message: "Product assigned to store successfully".to_string(),
                data: Some(item),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Assign store product failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== BULK ASSIGN PRODUCTS TO STORE ====================

#[utoipa::path(
    post,
    path = "/api/web/store-product/assign/bulk",
    request_body = dto_store_product::BulkAssignStoreProductDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Products assigned to store", body = dto_store_product::BulkAssignOutput),
        (status = 400, description = "Validation error", body = dto_store_product::BulkAssignOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Only OWNER can manage store assignments"),
        (status = 500, description = "Internal server error", body = dto_store_product::BulkAssignOutput),
    ),
    tag = "Store Product",
)]
pub async fn bulk_assign_store_products(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_store_product::BulkAssignStoreProductDto>,
) -> Response {
    match StoreProductService::bulk_assign(&state.db, &user, &payload).await {
        Ok(assigned) => (
            StatusCode::OK,
            Json(dto_store_product::BulkAssignOutput {
                status: "success".to_string(),
                message: format!("{assigned} product(s) assigned to store successfully"),
                assigned,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Bulk assign store products failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE STORE PRICE / ASSIGNMENT ====================

#[utoipa::path(
    put,
    path = "/api/web/store-product/{id}",
    params(("id" = i32, Path, description = "Store product assignment ID")),
    request_body = dto_store_product::UpdateStoreProductDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Store product updated", body = dto_store_product::StoreProductMutationOutput),
        (status = 400, description = "Validation error", body = dto_store_product::StoreProductMutationOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Only OWNER can manage store assignments"),
        (status = 404, description = "Store product not found", body = dto_store_product::StoreProductMutationOutput),
        (status = 500, description = "Internal server error", body = dto_store_product::StoreProductMutationOutput),
    ),
    tag = "Store Product",
)]
pub async fn update_store_product(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_store_product::UpdateStoreProductDto>,
) -> Response {
    match StoreProductService::update(&state.db, &user, id, &payload).await {
        Ok(item) => (
            StatusCode::OK,
            Json(dto_store_product::StoreProductMutationOutput {
                status: "success".to_string(),
                message: "Store product updated successfully".to_string(),
                data: Some(item),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update store product failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UNASSIGN PRODUCT FROM STORE ====================

#[utoipa::path(
    delete,
    path = "/api/web/store-product/{id}",
    params(("id" = i32, Path, description = "Store product assignment ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Product unassigned from store", body = dto_store_product::StoreProductMutationOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Only OWNER can manage store assignments"),
        (status = 404, description = "Store product not found", body = dto_store_product::StoreProductMutationOutput),
        (status = 500, description = "Internal server error", body = dto_store_product::StoreProductMutationOutput),
    ),
    tag = "Store Product",
)]
pub async fn unassign_store_product(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match StoreProductService::unassign(&state.db, &user, id).await {
        Ok(item) => (
            StatusCode::OK,
            Json(dto_store_product::StoreProductMutationOutput {
                status: "success".to_string(),
                message: "Product unassigned from store successfully".to_string(),
                data: Some(item),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Unassign store product failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_store,
    handlers::api_error::ServiceError, services::store_service::StoreService,
};

// ==================== CREATE STORE ====================

#[utoipa::path(
    post,
    path = "/api/web/store",
    request_body = dto_store::CreateStoreDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Store created successfully", body = dto_store::ResponseOutput),
        (status = 400, description = "Validation error", body = dto_store::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_store::ResponseOutput),
    ),
    tag = "Store",
)]
pub async fn create_store(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_store::CreateStoreDto>,
) -> Response {
    // owner selalu dari token terverifikasi
    match StoreService::create(&state.db, user.id, &payload).await {
        Ok(()) => (
            StatusCode::CREATED,
            Json(dto_store::ResponseOutput {
                status: "success".to_string(),
                message: "Store created successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create Store failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE STORE ====================

#[utoipa::path(
    put,
    path = "/api/web/store/{id}",
    params(("id" = i32, Path, description = "Store ID")),
    request_body = dto_store::UpdateStoreDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Store updated successfully", body = dto_store::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_store::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Store not found", body = dto_store::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_store::ResponseUpdateOutput),
    ),
    tag = "Store",
)]
pub async fn update_store(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_store::UpdateStoreDto>,
) -> Response {
    // Lingkup data berasal dari token, bukan dari payload.
    match StoreService::update(&state.db, &user, id, &payload).await {
        Ok(store) => (
            StatusCode::OK,
            Json(dto_store::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Store updated successfully".to_string(),
                store: Some(store),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update Store failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE STORE ====================

#[utoipa::path(
    delete,
    path = "/api/web/store/{id}",
    params(("id" = i32, Path, description = "Store ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Store deleted successfully", body = dto_store::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Store not found", body = dto_store::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_store::ResponseOutput),
    ),
    tag = "Store",
)]
pub async fn delete_store(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match StoreService::delete(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_store::ResponseOutput {
                status: "success".to_string(),
                message: "Store deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete Store failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET ALL STORES ====================

#[utoipa::path(
    get,
    path = "/api/web/store",
    params(dto_store::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List all stores", body = dto_store::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_store::PaginatedOutput),
    ),
    tag = "Store",
)]
pub async fn get_all_stores(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_store::QueryParams>,
) -> Response {
    // Lingkup toko selalu dari token; `?user_id=` diabaikan.
    // SUPER_ADMIN melihat semua toko, OWNER tokonya, dan
    // MANAGER/CASHIER/EMPLOYEE hanya toko tempat ia ditempatkan.
    match StoreService::list(&state.db, &user, &params).await {
        Ok((stores, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_store::PaginatedOutput {
                status: "success".to_string(),
                data: stores,
                pagination: dto_store::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get Stores failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

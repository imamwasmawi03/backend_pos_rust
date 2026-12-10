use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_category,
    handlers::api_error::ServiceError, services::category_service::CategoryService,
};

// ==================== CREATE CATEGORY ====================

#[utoipa::path(
    post,
    path = "/api/web/category",
    request_body = dto_category::CreateCategoryDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Category created successfully", body = dto_category::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_category::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Only OWNER can manage master categories"),
        (status = 500, description = "Internal server error", body = dto_category::ResponseOutput),
    ),
    tag = "Category",
)]
pub async fn create_category(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_category::CreateCategoryDto>,
) -> Response {
    match CategoryService::create(&state.db, &user, &payload).await {
        Ok(category) => (
            StatusCode::CREATED,
            Json(dto_category::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Category created successfully".to_string(),
                category: Some(category),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create category failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE CATEGORY ====================

#[utoipa::path(
    put,
    path = "/api/web/category/{id}",
    params(("id" = i32, Path, description = "Category ID")),
    request_body = dto_category::UpdateCategoryDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Category updated successfully", body = dto_category::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_category::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Category not found", body = dto_category::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_category::ResponseUpdateOutput),
    ),
    tag = "Category",
)]
pub async fn update_category(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_category::UpdateCategoryDto>,
) -> Response {
    match CategoryService::update(&state.db, &user, id, &payload).await {
        Ok(category) => (
            StatusCode::OK,
            Json(dto_category::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Category updated successfully".to_string(),
                category: Some(category),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update category failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE CATEGORY ====================

#[utoipa::path(
    delete,
    path = "/api/web/category/{id}",
    params(("id" = i32, Path, description = "Category ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Category deleted successfully", body = dto_category::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Category not found", body = dto_category::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_category::ResponseOutput),
    ),
    tag = "Category",
)]
pub async fn delete_category(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match CategoryService::delete(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_category::ResponseOutput {
                status: "success".to_string(),
                message: "Category deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete category failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET ALL CATEGORIES ====================

#[utoipa::path(
    get,
    path = "/api/web/category",
    params(dto_category::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List all categories", body = dto_category::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_category::PaginatedOutput),
    ),
    tag = "Category",
)]
pub async fn get_all_categories(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_category::QueryParams>,
) -> Response {
    match CategoryService::list(&state.db, &user, &params).await {
        Ok((categories, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_category::PaginatedOutput {
                status: "success".to_string(),
                data: categories,
                pagination: dto_category::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get categories failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET CATEGORY BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/category/{id}",
    params(("id" = i32, Path, description = "Category ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Category detail", body = dto_category::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Category not found", body = dto_category::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_category::ResponseUpdateOutput),
    ),
    tag = "Category",
)]
pub async fn get_category_by_id(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match CategoryService::get_by_id(&state.db, &user, id).await {
        Ok(category) => (
            StatusCode::OK,
            Json(dto_category::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Category retrieved successfully".to_string(),
                category: Some(category),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get category failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

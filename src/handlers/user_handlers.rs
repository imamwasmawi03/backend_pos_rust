use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json as JsonResponse,
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_user,
    handlers::api_error::ServiceError, services::user_service::UserService,
};

#[utoipa::path(
    post,
    path = "/api/web/user",
    request_body = dto_user::CreateUserDto,
    security(("bearer_auth" = []),),
    responses(
        (status = 201, description = "User created successfully", body = dto_user::ResponseOutput),
        (status = 400, description = "Validation error", body = crate::handlers::api_error::ErrorBody),
        (status = 403, description = "Forbidden", body = crate::handlers::api_error::ErrorBody),
        (status = 409, description = "Email already used", body = crate::handlers::api_error::ErrorBody),
        (status = 500, description = "Internal server error", body = crate::handlers::api_error::ErrorBody),
    ),
    tag = "User",
)]
pub async fn create_user(
    State(state): State<AppState>,
    Json(payload): Json<dto_user::CreateUserDto>,
) -> Response {
    match UserService::create_user(&state.db, &state.redis, &payload).await {
        Ok(()) => (
            StatusCode::CREATED,
            JsonResponse(dto_user::ResponseOutput {
                status: "success".to_string(),
                message: "User created successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create User failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

#[utoipa::path(
    put,
    path = "/api/web/user/{id}",
    params(("id" = i32, Path, description = "User ID")),
    request_body = dto_user::UpdateUserDto,
    security(("bearer_auth" = []),),
    responses(
        (status = 200, description = "User updated successfully", body = dto_user::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = crate::handlers::api_error::ErrorBody),
        (status = 404, description = "User not found", body = crate::handlers::api_error::ErrorBody),
        (status = 409, description = "Email already used", body = crate::handlers::api_error::ErrorBody),
        (status = 500, description = "Internal server error", body = crate::handlers::api_error::ErrorBody),
    ),
    tag = "User",
)]
pub async fn update_user(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_user::UpdateUserDto>,
) -> Response {
    match UserService::update_user(&state.db, &state.redis, &user, id, &payload).await {
        Ok(user) => (
            StatusCode::OK,
            JsonResponse(dto_user::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "User updated successfully".to_string(),
                user: Some(user),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update User failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

#[utoipa::path(
    delete,
    path = "/api/web/user/{id}",
    params(("id" = i32, Path, description = "User ID")),
    security(("bearer_auth" = []),),
    responses(
        (status = 200, description = "User deleted successfully", body = dto_user::ResponseOutput),
        (status = 404, description = "User not found", body = crate::handlers::api_error::ErrorBody),
        (status = 500, description = "Internal server error", body = crate::handlers::api_error::ErrorBody),
    ),
    tag = "User"
)]
pub async fn delete_user(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match UserService::delete_user(&state.db, &state.redis, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            JsonResponse(dto_user::ResponseOutput {
                status: "success".to_string(),
                message: "User deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete User failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/web/user",
    params(dto_user::QueryParams),
    security(("bearer_auth" = []),),
    responses(
        (status = 200, description = "List all user", body = dto_user::PaginatedOutput),
        (status = 500, description = "Internal server error", body = crate::handlers::api_error::ErrorBody),
    ),
    tag = "User"
)]
pub async fn get_all_users(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_user::QueryParams>,
) -> Response {
    let current_page = params.page.max(1);
    let page_size = params.page_size.clamp(1, 100);

    match UserService::get_all_users(&state.db, &user, &params).await {
        Ok((users, total_items, total_pages)) => (
            StatusCode::OK,
            JsonResponse(dto_user::PaginatedOutput {
                status: "success".to_string(),
                data: users,
                pagination: dto_user::PaginationMeta {
                    current_page,
                    page_size,
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get User failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

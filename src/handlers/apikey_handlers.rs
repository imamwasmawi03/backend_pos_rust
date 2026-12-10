// src/handlers/api_key_handlers.rs
use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
};

use crate::{
    dtos::{dto_api_key, dto_app_state::AppState},
    services::apikey_service::{ApiKeyError, ApiKeyService},
};

fn error_status(e: &ApiKeyError) -> StatusCode {
    match e {
        ApiKeyError::Validation(_) => StatusCode::BAD_REQUEST,
        ApiKeyError::NotFound(_) => StatusCode::NOT_FOUND,
        ApiKeyError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

#[utoipa::path(
    post,
    path = "/api/web/apikey",
    request_body = dto_api_key::CreateApiKeyDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "API Key created successfully", body = dto_api_key::ResponseOutput),
        (status = 400, description = "Validation error", body = dto_api_key::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_api_key::ResponseOutput),
    ),
    tag = "API Key",
)]
pub async fn create_apikey(
    State(state): State<AppState>,
    Json(payload): Json<dto_api_key::CreateApiKeyDto>,
) -> impl IntoResponse {
    match ApiKeyService::create(&state.db, &payload).await {
        Ok(_) => (
            StatusCode::CREATED,
            Json(dto_api_key::ResponseOutput {
                status: "success".to_string(),
                message: "API Key created successfully".to_string(),
            }),
        ),
        Err(e) => (
            error_status(&e),
            Json(dto_api_key::ResponseOutput {
                status: "error".to_string(),
                message: e.message(),
            }),
        ),
    }
}

#[utoipa::path(
    get,
    path = "/api/web/apikey",
    params(dto_api_key::QueryParams),
    security(("bearer_auth" = [])),
    responses((status = 200, description = "List all API Key", body = dto_api_key::PaginatedOutput)),
    tag = "API Key",
)]
pub async fn get_all_apikeys(
    State(state): State<AppState>,
    Query(params): Query<dto_api_key::QueryParams>,
) -> impl IntoResponse {
    match ApiKeyService::list(&state.db, &params).await {
        Ok((apikeys, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_api_key::PaginatedOutput {
                status: "success".to_string(),
                data: apikeys,
                pagination: dto_api_key::PaginationMeta {
                    current_page: params.page,
                    page_size: params.page_size,
                    total_items,
                    total_pages,
                },
            }),
        ),
        Err(e) => (
            error_status(&e),
            Json(dto_api_key::PaginatedOutput {
                status: e.message(),
                data: vec![],
                pagination: dto_api_key::PaginationMeta {
                    current_page: params.page,
                    page_size: params.page_size,
                    total_items: 0,
                    total_pages: 0,
                },
            }),
        ),
    }
}

#[utoipa::path(
    put,
    path = "/api/web/apikey/{id}",
    params(("id" = i32, Path, description = "API Key ID")),
    request_body = dto_api_key::UpdateApiKeyDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "API Key updated successfully", body = dto_api_key::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_api_key::ResponseUpdateOutput),
        (status = 404, description = "API Key not found", body = dto_api_key::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_api_key::ResponseUpdateOutput),
    ),
    tag = "API Key",
)]
pub async fn update_apikey(
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_api_key::UpdateApiKeyDto>,
) -> impl IntoResponse {
    match ApiKeyService::update(&state.db, id, &payload).await {
        Ok(apikey) => (
            StatusCode::OK,
            Json(dto_api_key::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "API Key updated successfully".to_string(),
                apikey: Some(apikey),
            }),
        ),
        Err(e) => (
            error_status(&e),
            Json(dto_api_key::ResponseUpdateOutput {
                status: "error".to_string(),
                message: e.message(),
                apikey: None,
            }),
        ),
    }
}

#[utoipa::path(
    delete,
    path = "/api/web/apikey/{id}",
    params(("id" = i32, Path, description = "API Key ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "API Key deleted successfully", body = dto_api_key::ResponseOutput),
        (status = 404, description = "API Key not found", body = dto_api_key::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_api_key::ResponseOutput),
    ),
    tag = "API Key",
)]
pub async fn delete_apikey(
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    match ApiKeyService::delete(&state.db, id).await {
        Ok(_) => (
            StatusCode::OK,
            Json(dto_api_key::ResponseOutput {
                status: "success".to_string(),
                message: "API Key deleted successfully".to_string(),
            }),
        ),
        Err(e) => (
            error_status(&e),
            Json(dto_api_key::ResponseOutput {
                status: "error".to_string(),
                message: e.message(),
            }),
        ),
    }
}

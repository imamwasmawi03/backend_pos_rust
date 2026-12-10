use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use validator::Validate;

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_discount},
    handlers::api_error::ServiceError,
    services::discount_service::DiscountService,
};

// ==================== GET ALL ====================

#[utoipa::path(
    get,
    path = "/api/web/discount",
    params(dto_discount::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Discounts retrieved successfully", body = dto_discount::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_discount::ResponseOutput),
    ),
    tag = "Discount",
)]
pub async fn get_all_discounts(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_discount::QueryParams>,
) -> Response {
    match DiscountService::list(&state.db, &auth, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_discount::PaginatedOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get discounts failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/discount/{id}",
    params(("id" = i32, Path, description = "Discount ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Discount retrieved successfully", body = dto_discount::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Discount not found", body = dto_discount::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_discount::ResponseOutput),
    ),
    tag = "Discount",
)]
pub async fn get_discount(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match DiscountService::get(&state.db, &auth, id).await {
        Ok(discount) => (
            StatusCode::OK,
            Json(dto_discount::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Discount fetched successfully".to_string(),
                discount: Some(discount),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get discount failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CREATE ====================

#[utoipa::path(
    post,
    path = "/api/web/discount",
    request_body = dto_discount::CreateDiscountDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Discount created successfully", body = dto_discount::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_discount::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_discount::ResponseOutput),
    ),
    tag = "Discount",
)]
pub async fn create_discount(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_discount::CreateDiscountDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match DiscountService::create(&state.db, &auth, &payload).await {
        Ok(discount) => (
            StatusCode::CREATED,
            Json(dto_discount::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Discount created successfully".to_string(),
                discount: Some(discount),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create discount failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE ====================

#[utoipa::path(
    put,
    path = "/api/web/discount/{id}",
    params(("id" = i32, Path, description = "Discount ID")),
    request_body = dto_discount::UpdateDiscountDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Discount updated successfully", body = dto_discount::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_discount::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Discount not found", body = dto_discount::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_discount::ResponseOutput),
    ),
    tag = "Discount",
)]
pub async fn update_discount(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_discount::UpdateDiscountDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match DiscountService::update(&state.db, &auth, id, &payload).await {
        Ok(discount) => (
            StatusCode::OK,
            Json(dto_discount::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Discount updated successfully".to_string(),
                discount: Some(discount),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update discount failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE ACTIVE ====================

#[utoipa::path(
    patch,
    path = "/api/web/discount/{id}/active",
    params(("id" = i32, Path, description = "Discount ID")),
    request_body = dto_discount::UpdateDiscountActiveDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Discount status updated", body = dto_discount::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Discount not found", body = dto_discount::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_discount::ResponseOutput),
    ),
    tag = "Discount",
)]
pub async fn update_discount_active(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_discount::UpdateDiscountActiveDto>,
) -> Response {
    match DiscountService::set_active(&state.db, &auth, id, payload.is_active).await {
        Ok(discount) => (
            StatusCode::OK,
            Json(dto_discount::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Discount status updated successfully".to_string(),
                discount: Some(discount),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update discount status failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE ====================

#[utoipa::path(
    delete,
    path = "/api/web/discount/{id}",
    params(("id" = i32, Path, description = "Discount ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Discount deleted successfully", body = dto_discount::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Discount not found", body = dto_discount::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_discount::ResponseOutput),
    ),
    tag = "Discount",
)]
pub async fn delete_discount(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match DiscountService::delete(&state.db, &auth, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_discount::ResponseOutput {
                status: "success".to_string(),
                message: "Discount deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete discount failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

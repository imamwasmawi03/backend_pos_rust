use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use validator::Validate;

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_membership_tier},
    handlers::api_error::ServiceError,
    services::membership_tier_service::MembershipTierService,
};

// ==================== GET ALL ====================

#[utoipa::path(
    get,
    path = "/api/web/membership-tier",
    params(dto_membership_tier::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Membership tiers retrieved successfully", body = dto_membership_tier::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_membership_tier::ResponseOutput),
    ),
    tag = "Membership Tier",
)]
pub async fn get_all_membership_tiers(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_membership_tier::QueryParams>,
) -> Response {
    match MembershipTierService::list(&state.db, &auth, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_membership_tier::PaginatedOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get membership tiers failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/membership-tier/{id}",
    params(("id" = i32, Path, description = "Membership tier ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Membership tier retrieved successfully", body = dto_membership_tier::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Membership tier not found", body = dto_membership_tier::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_membership_tier::ResponseOutput),
    ),
    tag = "Membership Tier",
)]
pub async fn get_membership_tier(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match MembershipTierService::get(&state.db, &auth, id).await {
        Ok(tier) => (
            StatusCode::OK,
            Json(dto_membership_tier::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Membership tier fetched successfully".to_string(),
                membership_tier: Some(tier),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get membership tier failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CREATE ====================

#[utoipa::path(
    post,
    path = "/api/web/membership-tier",
    request_body = dto_membership_tier::CreateMembershipTierDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Membership tier created successfully", body = dto_membership_tier::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_membership_tier::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_membership_tier::ResponseOutput),
    ),
    tag = "Membership Tier",
)]
pub async fn create_membership_tier(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_membership_tier::CreateMembershipTierDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match MembershipTierService::create(&state.db, &auth, &payload).await {
        Ok(tier) => (
            StatusCode::CREATED,
            Json(dto_membership_tier::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Membership tier created successfully".to_string(),
                membership_tier: Some(tier),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create membership tier failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE ====================

#[utoipa::path(
    put,
    path = "/api/web/membership-tier/{id}",
    params(("id" = i32, Path, description = "Membership tier ID")),
    request_body = dto_membership_tier::UpdateMembershipTierDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Membership tier updated successfully", body = dto_membership_tier::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_membership_tier::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Membership tier not found", body = dto_membership_tier::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_membership_tier::ResponseOutput),
    ),
    tag = "Membership Tier",
)]
pub async fn update_membership_tier(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_membership_tier::UpdateMembershipTierDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match MembershipTierService::update(&state.db, &auth, id, &payload).await {
        Ok(tier) => (
            StatusCode::OK,
            Json(dto_membership_tier::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Membership tier updated successfully".to_string(),
                membership_tier: Some(tier),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update membership tier failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE ACTIVE ====================

#[utoipa::path(
    patch,
    path = "/api/web/membership-tier/{id}/active",
    params(("id" = i32, Path, description = "Membership tier ID")),
    request_body = dto_membership_tier::UpdateMembershipTierActiveDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Membership tier status updated", body = dto_membership_tier::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Membership tier not found", body = dto_membership_tier::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_membership_tier::ResponseOutput),
    ),
    tag = "Membership Tier",
)]
pub async fn update_membership_tier_active(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_membership_tier::UpdateMembershipTierActiveDto>,
) -> Response {
    match MembershipTierService::set_active(&state.db, &auth, id, payload.is_active).await {
        Ok(tier) => (
            StatusCode::OK,
            Json(dto_membership_tier::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Membership tier status updated successfully".to_string(),
                membership_tier: Some(tier),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update membership tier status failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE ====================

#[utoipa::path(
    delete,
    path = "/api/web/membership-tier/{id}",
    params(("id" = i32, Path, description = "Membership tier ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Membership tier deleted successfully", body = dto_membership_tier::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Membership tier not found", body = dto_membership_tier::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_membership_tier::ResponseOutput),
    ),
    tag = "Membership Tier",
)]
pub async fn delete_membership_tier(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match MembershipTierService::delete(&state.db, &auth, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_membership_tier::ResponseOutput {
                status: "success".to_string(),
                message: "Membership tier deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete membership tier failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

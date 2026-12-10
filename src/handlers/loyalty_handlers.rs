use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_loyalty,
    handlers::api_error::ServiceError, services::loyalty_service::LoyaltyService,
};

// ==================== PENGATURAN ====================

#[utoipa::path(
    get,
    path = "/api/web/loyalty/settings",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Loyalty settings of the current owner", body = dto_loyalty::LoyaltySettingsOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Loyalty",
)]
pub async fn get_loyalty_settings(user: AuthUser, State(state): State<AppState>) -> Response {
    match LoyaltyService::get_settings(&state.db, &user).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_loyalty::LoyaltySettingsOutput {
                status: "success".to_string(),
                message: "Loyalty settings retrieved successfully".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    put,
    path = "/api/web/loyalty/settings",
    request_body = dto_loyalty::UpdateLoyaltySettingsDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Loyalty settings updated", body = dto_loyalty::LoyaltySettingsOutput),
        (status = 400, description = "Validation error", body = dto_loyalty::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_loyalty::ResponseOutput),
    ),
    tag = "Loyalty",
)]
pub async fn update_loyalty_settings(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_loyalty::UpdateLoyaltySettingsDto>,
) -> Response {
    match LoyaltyService::update_settings(&state.db, &user, &payload).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_loyalty::LoyaltySettingsOutput {
                status: "success".to_string(),
                message: "Loyalty settings updated successfully".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== MEMBER ====================

#[utoipa::path(
    get,
    path = "/api/web/loyalty/members",
    params(dto_loyalty::MemberQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Members in scope", body = dto_loyalty::PaginatedMemberOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Loyalty",
)]
pub async fn get_members(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_loyalty::MemberQueryParams>,
) -> Response {
    match LoyaltyService::list_members(&state.db, &user, &params).await {
        Ok((data, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_loyalty::PaginatedMemberOutput {
                status: "success".to_string(),
                data,
                pagination: dto_loyalty::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/web/loyalty/members/summary",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Member counters", body = dto_loyalty::MemberSummaryOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Loyalty",
)]
pub async fn get_member_summary(user: AuthUser, State(state): State<AppState>) -> Response {
    match LoyaltyService::member_summary(&state.db, &user).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_loyalty::MemberSummaryOutput {
                status: "success".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/web/loyalty/members",
    request_body = dto_loyalty::CreateMemberDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Member created", body = dto_loyalty::MemberOutput),
        (status = 400, description = "Validation error", body = dto_loyalty::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden", body = dto_loyalty::ResponseOutput),
        (status = 409, description = "Membership number already used", body = dto_loyalty::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_loyalty::ResponseOutput),
    ),
    tag = "Loyalty",
)]
pub async fn create_member(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_loyalty::CreateMemberDto>,
) -> Response {
    match LoyaltyService::create_member(&state.db, &user, &payload).await {
        Ok(data) => (
            StatusCode::CREATED,
            Json(dto_loyalty::MemberOutput {
                status: "success".to_string(),
                message: "Member created successfully".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/web/loyalty/members/{id}",
    params(("id" = i32, Path, description = "Member (customer) ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Member detail", body = dto_loyalty::MemberOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden", body = dto_loyalty::ResponseOutput),
        (status = 404, description = "Member not found", body = dto_loyalty::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_loyalty::ResponseOutput),
    ),
    tag = "Loyalty",
)]
pub async fn get_member(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match LoyaltyService::get_member(&state.db, &user, id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_loyalty::MemberOutput {
                status: "success".to_string(),
                message: "Member retrieved successfully".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    put,
    path = "/api/web/loyalty/members/{id}",
    params(("id" = i32, Path, description = "Member (customer) ID")),
    request_body = dto_loyalty::UpdateMemberDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Member updated", body = dto_loyalty::MemberOutput),
        (status = 400, description = "Validation error", body = dto_loyalty::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden", body = dto_loyalty::ResponseOutput),
        (status = 404, description = "Member not found", body = dto_loyalty::ResponseOutput),
        (status = 409, description = "Membership number already used", body = dto_loyalty::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_loyalty::ResponseOutput),
    ),
    tag = "Loyalty",
)]
pub async fn update_member(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_loyalty::UpdateMemberDto>,
) -> Response {
    match LoyaltyService::update_member(&state.db, &user, id, &payload).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_loyalty::MemberOutput {
                status: "success".to_string(),
                message: "Member updated successfully".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    delete,
    path = "/api/web/loyalty/members/{id}",
    params(("id" = i32, Path, description = "Member (customer) ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Member deleted", body = dto_loyalty::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden", body = dto_loyalty::ResponseOutput),
        (status = 404, description = "Member not found", body = dto_loyalty::ResponseOutput),
        (status = 409, description = "Member still has points or history", body = dto_loyalty::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_loyalty::ResponseOutput),
    ),
    tag = "Loyalty",
)]
pub async fn delete_member(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match LoyaltyService::delete_member(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_loyalty::ResponseOutput {
                status: "success".to_string(),
                message: "Member deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/web/loyalty/members/{id}/adjust-points",
    params(("id" = i32, Path, description = "Member (customer) ID")),
    request_body = dto_loyalty::AdjustPointDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Points adjusted", body = dto_loyalty::MemberOutput),
        (status = 400, description = "Validation error", body = dto_loyalty::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden", body = dto_loyalty::ResponseOutput),
        (status = 404, description = "Member not found", body = dto_loyalty::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_loyalty::ResponseOutput),
    ),
    tag = "Loyalty",
)]
pub async fn adjust_member_points(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_loyalty::AdjustPointDto>,
) -> Response {
    match LoyaltyService::adjust_points(&state.db, &user, id, &payload).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_loyalty::MemberOutput {
                status: "success".to_string(),
                message: "Points adjusted successfully".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== RIWAYAT POINT ====================

#[utoipa::path(
    get,
    path = "/api/web/loyalty/points",
    params(dto_loyalty::PointHistoryQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Point ledger entries", body = dto_loyalty::PaginatedPointHistoryOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Loyalty",
)]
pub async fn get_point_history(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_loyalty::PointHistoryQueryParams>,
) -> Response {
    match LoyaltyService::point_history(&state.db, &user, &params).await {
        Ok((data, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_loyalty::PaginatedPointHistoryOutput {
                status: "success".to_string(),
                data,
                pagination: dto_loyalty::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== POS ====================

#[utoipa::path(
    get,
    path = "/api/web/loyalty/members/{id}/checkout-info",
    params(
        ("id" = i32, Path, description = "Member (customer) ID"),
        dto_loyalty::MemberCheckoutQuery,
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Point balance and redeem rules for checkout", body = dto_loyalty::MemberCheckoutInfoOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden", body = dto_loyalty::ResponseOutput),
        (status = 404, description = "Member not found", body = dto_loyalty::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_loyalty::ResponseOutput),
    ),
    tag = "Loyalty",
)]
pub async fn get_member_checkout_info(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Query(query): Query<dto_loyalty::MemberCheckoutQuery>,
) -> Response {
    match LoyaltyService::checkout_info(&state.db, &user, id, query.store_id, query.amount_hint)
        .await
    {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_loyalty::MemberCheckoutInfoOutput {
                status: "success".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== AUDIT ====================

#[utoipa::path(
    get,
    path = "/api/web/loyalty/audit-logs",
    params(dto_loyalty::PointHistoryQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Loyalty audit logs", body = dto_loyalty::PaginatedLoyaltyAuditOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Loyalty",
)]
pub async fn get_loyalty_audit_logs(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_loyalty::PointHistoryQueryParams>,
) -> Response {
    match LoyaltyService::audit_logs(&state.db, &user, &params).await {
        Ok((data, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_loyalty::PaginatedLoyaltyAuditOutput {
                status: "success".to_string(),
                data,
                pagination: dto_loyalty::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

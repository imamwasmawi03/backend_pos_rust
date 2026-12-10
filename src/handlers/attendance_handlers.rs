use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_attendance},
    handlers::api_error::ServiceError,
    services::attendance_service::AttendanceService,
};

// ==================== GET ALL ====================

#[utoipa::path(
    get,
    path = "/api/web/attendance",
    params(dto_attendance::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Attendances retrieved successfully", body = dto_attendance::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_attendance::ResponseOutput),
    ),
    tag = "Attendance",
)]
pub async fn get_all_attendances(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_attendance::QueryParams>,
) -> Response {
    match AttendanceService::list(&state.db, &auth, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_attendance::PaginatedOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get attendances failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CREATE ====================

#[utoipa::path(
    post,
    path = "/api/web/attendance",
    request_body = dto_attendance::CreateAttendanceDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Attendance created successfully", body = dto_attendance::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_attendance::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Employee not found", body = dto_attendance::ResponseOutput),
        (status = 409, description = "Attendance already exists", body = dto_attendance::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_attendance::ResponseOutput),
    ),
    tag = "Attendance",
)]
pub async fn create_attendance(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_attendance::CreateAttendanceDto>,
) -> Response {
    match AttendanceService::create(&state.db, &auth, &payload).await {
        Ok(attendance) => (
            StatusCode::CREATED,
            Json(dto_attendance::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Attendance created successfully".to_string(),
                attendance: Some(attendance),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create attendance failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE ====================

#[utoipa::path(
    put,
    path = "/api/web/attendance/{id}",
    params(("id" = i32, Path, description = "Attendance ID")),
    request_body = dto_attendance::UpdateAttendanceDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Attendance updated successfully", body = dto_attendance::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_attendance::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Attendance not found", body = dto_attendance::ResponseOutput),
        (status = 409, description = "Duplicate attendance", body = dto_attendance::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_attendance::ResponseOutput),
    ),
    tag = "Attendance",
)]
pub async fn update_attendance(
    auth: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_attendance::UpdateAttendanceDto>,
) -> Response {
    match AttendanceService::update(&state.db, &auth, id, &payload).await {
        Ok(attendance) => (
            StatusCode::OK,
            Json(dto_attendance::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Attendance updated successfully".to_string(),
                attendance: Some(attendance),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update attendance failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE ====================

#[utoipa::path(
    delete,
    path = "/api/web/attendance/{id}",
    params(("id" = i32, Path, description = "Attendance ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Attendance deleted successfully", body = dto_attendance::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Attendance not found", body = dto_attendance::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_attendance::ResponseOutput),
    ),
    tag = "Attendance",
)]
pub async fn delete_attendance(
    auth: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match AttendanceService::delete(&state.db, &auth, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_attendance::ResponseOutput {
                status: "success".to_string(),
                message: "Attendance deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete attendance failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CHECK IN ====================

#[utoipa::path(
    post,
    path = "/api/web/attendance/check-in",
    request_body = dto_attendance::AttendanceStoreDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Check in recorded", body = dto_attendance::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_attendance::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 409, description = "Already checked in today", body = dto_attendance::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_attendance::ResponseOutput),
    ),
    tag = "Attendance",
)]
pub async fn check_in(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_attendance::AttendanceStoreDto>,
) -> Response {
    match AttendanceService::check_in(&state.db, &auth, payload.store_id).await {
        Ok(attendance) => (
            StatusCode::CREATED,
            Json(dto_attendance::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Check in recorded successfully".to_string(),
                attendance: Some(attendance),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Check in failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CHECK OUT ====================

#[utoipa::path(
    post,
    path = "/api/web/attendance/check-out",
    request_body = dto_attendance::AttendanceStoreDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Check out recorded", body = dto_attendance::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_attendance::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "No check in today", body = dto_attendance::ResponseOutput),
        (status = 409, description = "Already checked out today", body = dto_attendance::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_attendance::ResponseOutput),
    ),
    tag = "Attendance",
)]
pub async fn check_out(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_attendance::AttendanceStoreDto>,
) -> Response {
    match AttendanceService::check_out(&state.db, &auth, payload.store_id).await {
        Ok(attendance) => (
            StatusCode::OK,
            Json(dto_attendance::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Check out recorded successfully".to_string(),
                attendance: Some(attendance),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Check out failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

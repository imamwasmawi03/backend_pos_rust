use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_complaint},
    handlers::api_error::{AppError, ServiceError},
    services::complaint_service::ComplaintService,
};

/// Lapis kedua setelah `role_guard` di route super admin.
fn require_super_admin(user: &AuthUser) -> Result<(), AppError> {
    if user.is_global_scope() {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Forbidden: hanya SUPER_ADMIN yang dapat menindaklanjuti pengaduan".to_string(),
        ))
    }
}

// ==================== LIST (PELAPOR) ====================

#[utoipa::path(
    get,
    path = "/api/web/complaints",
    params(dto_complaint::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar pengaduan milik user", body = dto_complaint::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_complaint::ResponseOutput),
    ),
    tag = "Complaint",
)]
pub async fn get_my_complaints(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_complaint::QueryParams>,
) -> Response {
    match ComplaintService::list_mine(&state.db, &auth, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_complaint::PaginatedOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get complaint tickets failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CREATE (PELAPOR) ====================

#[utoipa::path(
    post,
    path = "/api/web/complaints",
    request_body = dto_complaint::CreateComplaintDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Pengaduan dibuat", body = dto_complaint::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_complaint::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden", body = dto_complaint::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_complaint::ResponseOutput),
    ),
    tag = "Complaint",
)]
pub async fn create_complaint(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_complaint::CreateComplaintDto>,
) -> Response {
    match ComplaintService::create(&state.db, &auth, &payload).await {
        Ok(ticket) => (
            StatusCode::CREATED,
            Json(dto_complaint::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Pengaduan berhasil dikirim".to_string(),
                ticket: Some(ticket),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create complaint ticket failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== LIST (SUPER_ADMIN) ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/complaints",
    params(dto_complaint::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar seluruh pengaduan lintas tenant", body = dto_complaint::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error", body = dto_complaint::ResponseOutput),
    ),
    tag = "Complaint",
)]
pub async fn get_all_complaints(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_complaint::QueryParams>,
) -> Response {
    if let Err(e) = require_super_admin(&auth) {
        return e.into_response();
    }

    match ComplaintService::list_all(&state.db, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_complaint::PaginatedOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get all complaint tickets failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE (SUPER_ADMIN) ====================

#[utoipa::path(
    patch,
    path = "/api/web/super-admin/complaints/{id}",
    params(("id" = i32, Path, description = "Complaint ticket ID")),
    request_body = dto_complaint::UpdateComplaintDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Pengaduan ditindaklanjuti", body = dto_complaint::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_complaint::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Tiket tidak ditemukan", body = dto_complaint::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_complaint::ResponseOutput),
    ),
    tag = "Complaint",
)]
pub async fn update_complaint(
    auth: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_complaint::UpdateComplaintDto>,
) -> Response {
    if let Err(e) = require_super_admin(&auth) {
        return e.into_response();
    }

    match ComplaintService::update_status(&state.db, &auth, id, &payload).await {
        Ok(ticket) => (
            StatusCode::OK,
            Json(dto_complaint::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Pengaduan berhasil ditindaklanjuti".to_string(),
                ticket: Some(ticket),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update complaint ticket failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

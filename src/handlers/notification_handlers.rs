use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser,
    dtos::{
        dto_app_state::AppState,
        dto_notification::{
            BroadcastNotificationDto, BroadcastNotificationOutput, NotificationMessageOutput,
            NotificationPaginatedOutput, NotificationQueryParams, NotificationUnreadCount,
        },
    },
    handlers::api_error::{AppError, ServiceError},
    services::notification_service::NotificationService,
};

/// Lapis kedua setelah `role_guard` di route.
fn require_super_admin(user: &AuthUser) -> Result<(), AppError> {
    if user.is_global_scope() {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Forbidden: hanya SUPER_ADMIN yang dapat broadcast notifikasi".to_string(),
        ))
    }
}

// ==================== LIST ====================

#[utoipa::path(
    get,
    path = "/api/web/notifications",
    params(NotificationQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar notifikasi milik user yang sedang login", body = NotificationPaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Notification",
)]
pub async fn get_notifications(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<NotificationQueryParams>,
) -> Response {
    match NotificationService::list(&state.db, auth.id, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(NotificationPaginatedOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== UNREAD COUNT ====================

#[utoipa::path(
    get,
    path = "/api/web/notifications/unread-count",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Jumlah notifikasi yang belum dibaca", body = NotificationUnreadCount),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Notification",
)]
pub async fn get_unread_count(auth: AuthUser, State(state): State<AppState>) -> Response {
    match NotificationService::unread_count(&state.db, auth.id).await {
        Ok(unread_count) => (
            StatusCode::OK,
            Json(NotificationUnreadCount {
                status: "success".to_string(),
                unread_count,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== MARK ONE ====================

#[utoipa::path(
    patch,
    path = "/api/web/notifications/{id}/read",
    params(("id" = i32, Path, description = "Notification ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Notifikasi ditandai dibaca", body = NotificationMessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Notifikasi tidak ditemukan"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Notification",
)]
pub async fn mark_notification_read(
    auth: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match NotificationService::mark_read(&state.db, auth.id, id).await {
        Ok(_) => (
            StatusCode::OK,
            Json(NotificationMessageOutput {
                status: "success".to_string(),
                message: "Notifikasi ditandai dibaca".to_string(),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== MARK ALL ====================

#[utoipa::path(
    post,
    path = "/api/web/notifications/read-all",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Semua notifikasi ditandai dibaca", body = NotificationMessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Notification",
)]
pub async fn mark_all_notifications_read(
    auth: AuthUser,
    State(state): State<AppState>,
) -> Response {
    match NotificationService::mark_all_read(&state.db, auth.id).await {
        Ok(count) => (
            StatusCode::OK,
            Json(NotificationMessageOutput {
                status: "success".to_string(),
                message: format!("{} notifikasi ditandai dibaca", count),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== BROADCAST (SUPER_ADMIN) ====================

#[utoipa::path(
    post,
    path = "/api/web/super-admin/notifications/broadcast",
    request_body = BroadcastNotificationDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Broadcast notifikasi terkirim", body = BroadcastNotificationOutput),
        (status = 400, description = "Payload tidak valid"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Notification",
)]
pub async fn broadcast_notification(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<BroadcastNotificationDto>,
) -> Response {
    if let Err(e) = require_super_admin(&auth) {
        return e.into_response();
    }

    match NotificationService::broadcast(&state.db, &payload).await {
        Ok(sent_count) => (
            StatusCode::OK,
            Json(BroadcastNotificationOutput {
                status: "success".to_string(),
                message: format!("Notifikasi terkirim ke {} pengguna", sent_count),
                sent_count,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

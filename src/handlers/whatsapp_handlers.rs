//! Endpoint HTTP integrasi WhatsApp.
//!
//! Semua handler meneruskan `AuthUser` ke service; tidak ada `store_id` yang
//! dipakai tanpa validasi scope di lapisan service.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use validator::Validate;

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_whatsapp as dto},
    handlers::api_error::ServiceError,
    services::whatsapp_service::WhatsAppService,
};

fn ok<T: serde::Serialize>(message: &str, body: T) -> Response {
    let mut value = serde_json::to_value(body).unwrap_or(serde_json::json!({}));
    if let serde_json::Value::Object(ref mut map) = value {
        map.insert("status".into(), serde_json::json!("success"));
        map.insert("message".into(), serde_json::json!(message));
    }
    (StatusCode::OK, Json(value)).into_response()
}

// ==================== DAFTAR & DETAIL AKUN ====================

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/sessions",
    params(dto::SessionQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar akun WhatsApp", body = dto::PaginatedSessionOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    tag = "WhatsApp",
)]
pub async fn list_sessions(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::SessionQueryParams>,
) -> Response {
    match WhatsAppService::list_sessions(&state.db, &user, &params).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/sessions/{session_id}",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Detail akun WhatsApp", body = dto::SessionResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn get_session(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
) -> Response {
    match WhatsAppService::get_session(&state.db, &user, session_id).await {
        Ok(session) => ok(
            "WhatsApp account fetched successfully",
            dto::SessionResponse {
                status: "success".into(),
                message: "WhatsApp account fetched successfully".into(),
                session: Some(session),
            },
        ),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== BUAT / UBAH / HAPUS ====================

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/sessions",
    request_body = dto::CreateWhatsAppSessionDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Akun WhatsApp dibuat", body = dto::SessionResponse),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    tag = "WhatsApp",
)]
pub async fn create_session(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::CreateWhatsAppSessionDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match WhatsAppService::create_session(&state.db, &state.whatsapp, &user, &payload).await {
        Ok(session) => ok(
            "WhatsApp account created successfully",
            dto::SessionResponse {
                status: "success".into(),
                message: "WhatsApp account created successfully".into(),
                session: Some(session),
            },
        ),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    put,
    path = "/api/web/whatsapp/sessions/{session_id}",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    request_body = dto::UpdateWhatsAppSessionDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Akun WhatsApp diperbarui", body = dto::SessionResponse),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn update_session(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
    Json(payload): Json<dto::UpdateWhatsAppSessionDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match WhatsAppService::update_session(&state.db, &user, session_id, &payload).await {
        Ok(session) => ok(
            "WhatsApp account updated successfully",
            dto::SessionResponse {
                status: "success".into(),
                message: "WhatsApp account updated successfully".into(),
                session: Some(session),
            },
        ),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    delete,
    path = "/api/web/whatsapp/sessions/{session_id}",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Akun WhatsApp dihapus", body = dto::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn delete_session(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
) -> Response {
    match WhatsAppService::delete_session(&state.db, &state.whatsapp, &user, session_id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto::ResponseOutput {
                status: "success".into(),
                message: "WhatsApp account deleted successfully".into(),
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== KONEKSI ====================

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/sessions/{session_id}/connect",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Koneksi dimulai (QR via WebSocket)", body = dto::ConnectResult),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
        (status = 409, description = "Conflict"),
    ),
    tag = "WhatsApp",
)]
pub async fn connect_session(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
) -> Response {
    match WhatsAppService::connect(&state.db, &state.whatsapp, &user, session_id).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/sessions/{session_id}/disconnect",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Koneksi dihentikan", body = dto::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn disconnect_session(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
) -> Response {
    match WhatsAppService::disconnect(&state.db, &state.whatsapp, &user, session_id).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/sessions/{session_id}/logout",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Sesi di-logout", body = dto::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn logout_session(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
) -> Response {
    match WhatsAppService::logout(&state.db, &state.whatsapp, &user, session_id).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/sessions/{session_id}/restart",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Sesi di-restart (QR baru)", body = dto::ConnectResult),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn restart_session(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
) -> Response {
    match WhatsAppService::restart(&state.db, &state.whatsapp, &user, session_id).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/sessions/{session_id}/status",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Status sesi", body = dto::SessionStatusOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn session_status(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
) -> Response {
    match WhatsAppService::status(&state.db, &state.whatsapp, &user, session_id).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== PENGIRIMAN ====================

#[utoipa::path(
    post,
    path = "/api/web/stores/{store_id}/whatsapp/send-receipt/{transaction_id}",
    params(
        ("store_id" = i32, Path, description = "ID toko"),
        ("transaction_id" = i32, Path, description = "ID order"),
    ),
    request_body = dto::SendReceiptDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Hasil pengiriman struk", body = dto::SendResultOutput),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn send_receipt(
    user: AuthUser,
    State(state): State<AppState>,
    Path((store_id, transaction_id)): Path<(i32, i32)>,
    Json(payload): Json<dto::SendReceiptDto>,
) -> Response {
    match WhatsAppService::send_receipt(
        &state.db,
        &state.whatsapp,
        &user,
        store_id,
        transaction_id,
        &payload,
    )
    .await
    {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/send-message",
    request_body = dto::SendMessageDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Hasil pengiriman pesan", body = dto::SendResultOutput),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn send_message(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::SendMessageDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match WhatsAppService::send_message(&state.db, &state.whatsapp, &user, &payload).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== RIWAYAT ====================

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/message-logs",
    params(dto::MessageLogQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Riwayat pesan", body = dto::PaginatedMessageLogOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    tag = "WhatsApp",
)]
pub async fn list_logs(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::MessageLogQueryParams>,
) -> Response {
    match WhatsAppService::list_logs(&state.db, &user, &params).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

// ==================== PENGATURAN ====================

#[utoipa::path(
    get,
    path = "/api/web/stores/{store_id}/whatsapp/settings",
    params(("store_id" = i32, Path, description = "ID toko")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Pengaturan WhatsApp toko", body = dto::SettingResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    tag = "WhatsApp",
)]
pub async fn get_settings(
    user: AuthUser,
    State(state): State<AppState>,
    Path(store_id): Path<i32>,
) -> Response {
    match WhatsAppService::get_settings(&state.db, &user, store_id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::SettingResponse {
                status: "success".into(),
                message: "WhatsApp setting fetched successfully".into(),
                data,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

#[utoipa::path(
    put,
    path = "/api/web/stores/{store_id}/whatsapp/settings",
    params(("store_id" = i32, Path, description = "ID toko")),
    request_body = dto::UpdateWhatsAppSettingDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Pengaturan WhatsApp diperbarui", body = dto::SettingResponse),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    tag = "WhatsApp",
)]
pub async fn update_settings(
    user: AuthUser,
    State(state): State<AppState>,
    Path(store_id): Path<i32>,
    Json(mut payload): Json<dto::UpdateWhatsAppSettingDto>,
) -> Response {
    // `store_id` di path adalah sumber kebenaran; body diabaikan bila berbeda.
    payload.store_id = store_id;
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match WhatsAppService::update_settings(&state.db, &user, &payload).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::SettingResponse {
                status: "success".into(),
                message: "WhatsApp setting updated successfully".into(),
                data,
            }),
        )
            .into_response(),
        Err(e) => e.to_app_error().into_response(),
    }
}

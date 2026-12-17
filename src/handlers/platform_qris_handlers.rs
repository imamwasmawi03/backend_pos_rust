//! Endpoint QRIS dinamis platform untuk pembayaran langganan.
//!
//! Pengaturan (unggah/ganti/aktif/hapus) khusus SUPER_ADMIN. Owner memakai
//! endpoint `/api/web/subscribe/qris` untuk menampilkan QR dinamis pada modal
//! pembayaran sesuai paket & siklus yang dipilih.

use axum::{
    extract::{FromRequest, Multipart, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_platform_qris as dto},
    handlers::api_error::ServiceError,
    services::platform_qris_service::PlatformQrisService,
};

fn bad_request(message: impl Into<String>) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(dto::MessageOutput {
            status: "error".to_string(),
            message: message.into(),
        }),
    )
        .into_response()
}

/// Ambil file gambar QRIS dari multipart (field `image` atau `file`).
async fn parse_multipart(
    state: &AppState,
    request: Request,
) -> Result<dto::PlatformQrisImageInput, String> {
    let mut multipart = Multipart::from_request(request, state)
        .await
        .map_err(|error| format!("Invalid multipart request: {error}"))?;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| format!("Failed to read multipart form: {error}"))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name != "image" && field_name != "file" {
            continue;
        }

        let filename = field.file_name().unwrap_or("").to_string();
        let mime = field.content_type().unwrap_or("").to_string();
        let bytes = field
            .bytes()
            .await
            .map_err(|error| format!("Failed to read field '{field_name}': {error}"))?;

        if !bytes.is_empty() {
            return Ok(dto::PlatformQrisImageInput {
                bytes,
                filename,
                mime,
            });
        }
    }

    Err("File gambar QRIS wajib diunggah".to_string())
}

// ==================== GET PENGATURAN ====================

#[utoipa::path(
    get,
    path = "/api/web/admin/subscription-qris",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Pengaturan QRIS pembayaran langganan", body = dto::ResponsePlatformQris),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
    ),
    tag = "Subscribe",
)]
pub async fn get_platform_qris(user: AuthUser, State(state): State<AppState>) -> Response {
    match PlatformQrisService::get(&state.db, &user).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponsePlatformQris {
                status: "success".to_string(),
                message: "Pengaturan QRIS langganan berhasil dimuat".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

// ==================== UNGGAH ====================

#[utoipa::path(
    post,
    path = "/api/web/admin/subscription-qris",
    request_body(
        content = String,
        description = "multipart/form-data dengan file gambar QRIS statis platform (field `image` atau `file`, JPG/PNG maks 5 MB)."
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "QRIS langganan berhasil diunggah", body = dto::ResponsePlatformQris),
        (status = 400, description = "Gambar bukan QRIS / tidak valid", body = dto::MessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
    ),
    tag = "Subscribe",
)]
pub async fn upload_platform_qris(
    user: AuthUser,
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let image = match parse_multipart(&state, request).await {
        Ok(image) => image,
        Err(message) => return bad_request(message),
    };

    match PlatformQrisService::upload(&state.db, &user, image).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponsePlatformQris {
                status: "success".to_string(),
                message: "QRIS langganan berhasil diunggah".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

// ==================== AKTIF / NONAKTIF ====================

#[utoipa::path(
    put,
    path = "/api/web/admin/subscription-qris",
    request_body = dto::UpdatePlatformQrisDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Status QRIS langganan diperbarui", body = dto::ResponsePlatformQris),
        (status = 400, description = "Validation error", body = dto::MessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "QRIS belum diunggah", body = dto::MessageOutput),
    ),
    tag = "Subscribe",
)]
pub async fn update_platform_qris(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::UpdatePlatformQrisDto>,
) -> Response {
    match PlatformQrisService::update(&state.db, &user, &payload).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponsePlatformQris {
                status: "success".to_string(),
                message: "Status QRIS langganan berhasil diperbarui".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

// ==================== HAPUS ====================

#[utoipa::path(
    delete,
    path = "/api/web/admin/subscription-qris",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "QRIS langganan dihapus", body = dto::MessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "QRIS belum diunggah", body = dto::MessageOutput),
    ),
    tag = "Subscribe",
)]
pub async fn delete_platform_qris(user: AuthUser, State(state): State<AppState>) -> Response {
    match PlatformQrisService::delete(&state.db, &user).await {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

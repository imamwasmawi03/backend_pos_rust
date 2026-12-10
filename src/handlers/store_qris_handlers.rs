//! Endpoint pengaturan QRIS dinamis per toko.

use axum::{
    extract::{FromRequest, Multipart, Query, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use validator::Validate;

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_store_qris as dto},
    handlers::api_error::ServiceError,
    services::store_qris_service::StoreQrisService,
};

fn respond<T: serde::Serialize>(result: Result<T, impl ServiceError>) -> Response {
    match result {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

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

#[derive(Default)]
struct UploadForm {
    store_id: Option<i32>,
    image: Option<dto::StoreQrisImageInput>,
}

async fn parse_multipart(state: &AppState, request: Request) -> Result<UploadForm, String> {
    let mut multipart = Multipart::from_request(request, state)
        .await
        .map_err(|error| format!("Invalid multipart request: {error}"))?;

    let mut form = UploadForm::default();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| format!("Failed to read multipart form: {error}"))?
    {
        let field_name = field.name().unwrap_or("").to_string();

        if field_name == "image" || field_name == "file" {
            let filename = field.file_name().unwrap_or("").to_string();
            let mime = field.content_type().unwrap_or("").to_string();
            let bytes = field
                .bytes()
                .await
                .map_err(|error| format!("Failed to read field '{field_name}': {error}"))?;

            if !bytes.is_empty() {
                form.image = Some(dto::StoreQrisImageInput {
                    bytes,
                    filename,
                    mime,
                });
            }
            continue;
        }

        let text = field
            .text()
            .await
            .map_err(|error| format!("Failed to read field '{field_name}': {error}"))?;

        if field_name == "store_id" {
            form.store_id = Some(
                text.trim()
                    .parse::<i32>()
                    .map_err(|_| "Field 'store_id' harus berupa angka".to_string())?,
            );
        }
    }

    Ok(form)
}

// ==================== GET ====================

#[utoipa::path(
    get,
    path = "/api/web/store-qris",
    params(dto::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Pengaturan QRIS toko", body = dto::ResponseOutput),
        (status = 400, description = "Validation error", body = dto::MessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Toko tidak ditemukan", body = dto::MessageOutput),
    ),
    tag = "Store QRIS",
)]
pub async fn get_store_qris(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::QueryParams>,
) -> Response {
    match StoreQrisService::get(&state.db, &user, params.store_id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseOutput {
                status: "success".to_string(),
                message: "Pengaturan QRIS berhasil dimuat".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

// ==================== QR UNTUK KASIR (POS) ====================

#[utoipa::path(
    get,
    path = "/api/web/store-qris/qr",
    params(dto::QrQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "QR dinamis untuk nominal pembayaran (data null bila QRIS belum aktif)", body = dto::QrResponseOutput),
        (status = 400, description = "Nominal tidak valid", body = dto::MessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    tag = "Store QRIS",
)]
pub async fn get_store_qris_qr(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::QrQueryParams>,
) -> Response {
    match StoreQrisService::get_pos_qr(&state.db, &user, params.store_id, &params.amount).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::QrResponseOutput {
                status: "success".to_string(),
                message: if data.is_some() {
                    "QRIS dinamis berhasil dibuat".to_string()
                } else {
                    "QRIS dinamis belum diaktifkan untuk kasir".to_string()
                },
                data,
            }),
        )
            .into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

// ==================== UPLOAD ====================

#[utoipa::path(
    post,
    path = "/api/web/store-qris",
    request_body(
        content = String,
        description = "multipart/form-data dengan field `store_id` dan file gambar QRIS (field `image` atau `file`, JPG/PNG maks 5 MB)."
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "QRIS berhasil diunggah", body = dto::ResponseOutput),
        (status = 400, description = "Gambar bukan QRIS / tidak valid", body = dto::MessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Toko tidak ditemukan", body = dto::MessageOutput),
    ),
    tag = "Store QRIS",
)]
pub async fn upload_store_qris(
    user: AuthUser,
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let form = match parse_multipart(&state, request).await {
        Ok(form) => form,
        Err(message) => return bad_request(message),
    };

    let Some(store_id) = form.store_id else {
        return bad_request("Field 'store_id' wajib diisi");
    };
    let Some(image) = form.image else {
        return bad_request("File gambar QRIS wajib diunggah");
    };

    match StoreQrisService::upload(&state.db, &user, store_id, image).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseOutput {
                status: "success".to_string(),
                message: "QRIS berhasil diunggah".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

// ==================== UPDATE ACTIVE ====================

#[utoipa::path(
    put,
    path = "/api/web/store-qris",
    request_body = dto::UpdateStoreQrisDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Status QRIS diperbarui", body = dto::ResponseOutput),
        (status = 400, description = "Validation error", body = dto::MessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "QRIS belum diunggah", body = dto::MessageOutput),
    ),
    tag = "Store QRIS",
)]
pub async fn update_store_qris(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::UpdateStoreQrisDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match StoreQrisService::update(&state.db, &user, &payload).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseOutput {
                status: "success".to_string(),
                message: "Status QRIS berhasil diperbarui".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

// ==================== DELETE ====================

#[utoipa::path(
    delete,
    path = "/api/web/store-qris",
    params(dto::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "QRIS dihapus", body = dto::MessageOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "QRIS belum diunggah", body = dto::MessageOutput),
    ),
    tag = "Store QRIS",
)]
pub async fn delete_store_qris(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::QueryParams>,
) -> Response {
    respond(StoreQrisService::delete(&state.db, &user, params.store_id).await)
}

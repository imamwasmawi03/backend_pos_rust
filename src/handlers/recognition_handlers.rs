// src/handlers/recognition_handlers.rs
use axum::{
    extract::{Multipart, State},
    Json,
};

use crate::dtos::dto_app_state::AppState;
use crate::dtos::dto_recognition::{EnrollRes, FaceEnrollDto, FaceVerifyDto, VerifyRes};
use crate::helpers::recognition::{read_form, ApiError};
use crate::services::recognition_service::RecognitionService;

#[utoipa::path(
    post,
    path = "/api/web/face-enroll",
    request_body(
        content = inline(FaceEnrollDto),
        content_type = "multipart/form-data",
        description = "Upload employee_id dan file gambar wajah"
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Enroll wajah berhasil",                   body = EnrollRes),
        (status = 400, description = "employee_id/image kosong atau form salah", body = String),
        (status = 422, description = "Wajah tidak terdeteksi / gagal diproses",  body = String),
        (status = 500, description = "Internal server error",                   body = String),
    ),
    tag = "Face Recognition",
)]
pub async fn enroll(
    State(state): State<AppState>,
    mp: Multipart,
) -> Result<Json<EnrollRes>, ApiError> {
    let (employee_id, image) = read_form(mp).await?;
    let res = RecognitionService::enroll(&state, employee_id, image).await?;
    Ok(Json(res))
}

#[utoipa::path(
    post,
    path = "/api/web/face-verify",
    request_body(
        content = inline(FaceVerifyDto),
        content_type = "multipart/form-data",
        description = "Upload employee_id dan file gambar wajah untuk dicocokkan"
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Verifikasi selesai, lihat field matched", body = VerifyRes),
        (status = 400, description = "employee_id/image kosong atau form salah", body = String),
        (status = 404, description = "Pegawai belum enroll",                    body = String),
        (status = 409, description = "Dimensi embedding berbeda, enroll ulang", body = String),
        (status = 422, description = "Wajah tidak terdeteksi / gagal diproses", body = String),
        (status = 500, description = "Internal server error",                   body = String),
    ),
    tag = "Face Recognition",
)]
pub async fn verify(
    State(state): State<AppState>,
    mp: Multipart,
) -> Result<Json<VerifyRes>, ApiError> {
    let (employee_id, image) = read_form(mp).await?;
    let res = RecognitionService::verify(&state, &employee_id, image).await?;
    Ok(Json(res))
}

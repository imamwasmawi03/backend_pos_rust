use axum::{
    extract::{Json, State},
    http::StatusCode,
    response::IntoResponse,
};
use tera::Context;
use tracing::error;
use validator::Validate;

use crate::{
    dtos::{
        dto_app_state::AppState,
        dto_email_verification::{
            EmailVerificationResponse, ResendVerificationDto, VerifyEmailDto,
        },
    },
    services::{
        email_service::EmailService,
        email_verification_service::{
            EmailVerificationError, EmailVerificationService, VerificationEmail,
        },
    },
};

fn status_from(e: &EmailVerificationError) -> StatusCode {
    match e {
        EmailVerificationError::InvalidToken => StatusCode::BAD_REQUEST,
        EmailVerificationError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn response(
    status: StatusCode,
    kind: &str,
    message: &str,
) -> (StatusCode, Json<EmailVerificationResponse>) {
    (
        status,
        Json(EmailVerificationResponse {
            status: kind.to_string(),
            message: message.to_string(),
        }),
    )
}

// ==================== VERIFY EMAIL ====================

#[utoipa::path(
    post,
    path = "/api/web/auth/verify-email",
    request_body = VerifyEmailDto,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Email verified successfully", body = EmailVerificationResponse),
        (status = 400, description = "Invalid or expired token", body = EmailVerificationResponse),
        (status = 500, description = "Internal server error", body = EmailVerificationResponse),
    ),
    tag = "Authentication",
)]
pub async fn verify_email(
    State(state): State<AppState>,
    Json(payload): Json<VerifyEmailDto>,
) -> impl IntoResponse {
    if let Err(errors) = payload.validate() {
        return response(
            StatusCode::BAD_REQUEST,
            "error",
            &format!("Validasi gagal: {:?}", errors),
        );
    }

    match EmailVerificationService::verify(&state.db, &payload.token).await {
        Ok(()) => response(
            StatusCode::OK,
            "success",
            "Email berhasil diverifikasi. Akun Anda sekarang aktif dan bisa digunakan untuk masuk.",
        ),
        Err(e) => {
            error!("Email verification failed: {:?}", e);
            response(status_from(&e), "error", &e.message())
        }
    }
}

// ==================== RESEND VERIFICATION ====================

#[utoipa::path(
    post,
    path = "/api/web/auth/resend-verification",
    request_body = ResendVerificationDto,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Verification email request accepted", body = EmailVerificationResponse),
        (status = 400, description = "Validation error", body = EmailVerificationResponse),
        (status = 500, description = "Internal server error", body = EmailVerificationResponse),
    ),
    tag = "Authentication",
)]
pub async fn resend_verification(
    State(state): State<AppState>,
    Json(payload): Json<ResendVerificationDto>,
) -> impl IntoResponse {
    if let Err(errors) = payload.validate() {
        return response(
            StatusCode::BAD_REQUEST,
            "error",
            &format!("Validasi gagal: {:?}", errors),
        );
    }

    match EmailVerificationService::request_verification(&state.db, &payload.email).await {
        Ok(Some(email_data)) => {
            if let Err(e) = send_verification_email(&email_data) {
                error!("Failed to send verification email: {}", e);
            }
            generic_success()
        }
        // Jangan bocorkan apakah email terdaftar atau sudah aktif.
        Ok(None) => generic_success(),
        Err(e) => {
            error!("Resend verification failed: {:?}", e);
            response(status_from(&e), "error", &e.message())
        }
    }
}

fn generic_success() -> (StatusCode, Json<EmailVerificationResponse>) {
    response(
        StatusCode::OK,
        "success",
        "Jika email terdaftar dan belum diverifikasi, tautan verifikasi telah dikirim.",
    )
}

// ==================== EMAIL ====================

pub fn send_verification_email(data: &VerificationEmail) -> Result<(), String> {
    let smtp_user = std::env::var("SMTP_USER").unwrap_or_default();
    let smtp_pass = std::env::var("SMTP_PASS").unwrap_or_default();
    let smtp_server = std::env::var("SMTP_SERVER").unwrap_or_default();

    if smtp_user.is_empty() || smtp_pass.is_empty() || smtp_server.is_empty() {
        return Err("SMTP configuration not set".to_string());
    }

    let from_address = std::env::var("SMTP_FROM")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "noreply@sumopod.com".to_string());
    let frontend_url =
        std::env::var("FRONTEND_URL").unwrap_or_else(|_| "https://casier.trixora.id".to_string());
    let verify_link = format!(
        "{}/verify-email?token={}",
        frontend_url.trim_end_matches('/'),
        data.token
    );

    let mut context = Context::new();
    context.insert("name", &data.name);
    context.insert("token", &data.token);
    context.insert("verify_link", &verify_link);
    context.insert(
        "ttl_hours",
        &(crate::services::email_verification_service::VERIFY_TTL_MINUTES / 60),
    );

    EmailService::send_email(
        &from_address,
        &data.to_email,
        "Verifikasi Email - Trixora",
        "email/**/*",
        "verify_email.html",
        &context,
        &smtp_user,
        &smtp_pass,
        &smtp_server,
    )
    .map_err(|e| {
        if e.contains("ownership not verified") {
            format!(
                "{} — domain pengirim '{}' belum diverifikasi. Verifikasi domain di dashboard Sumopod \
                 (DNS TXT/CNAME + SPF/DKIM) atau set SMTP_FROM ke alamat dari domain yang sudah terverifikasi.",
                e, from_address
            )
        } else {
            e
        }
    })
}

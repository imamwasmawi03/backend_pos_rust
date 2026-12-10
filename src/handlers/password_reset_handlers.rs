use axum::{
    extract::{Json, State},
    http::StatusCode,
    response::IntoResponse,
};
use tera::Context;
use tracing::error;
use validator::Validate;

use crate::{
    dtos::{dto_app_state::AppState, dto_forgot_password},
    services::{
        email_service::EmailService,
        password_reset_service::{PasswordResetEmail, PasswordResetError, PasswordResetService},
    },
};

fn status_from(e: &PasswordResetError) -> StatusCode {
    match e {
        PasswordResetError::InvalidToken => StatusCode::BAD_REQUEST,
        PasswordResetError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn success_response() -> (StatusCode, Json<dto_forgot_password::ResponseOutput>) {
    (
        StatusCode::OK,
        Json(dto_forgot_password::ResponseOutput {
            status: "success".to_string(),
            message: "If the email is registered, a password reset link has been sent".to_string(),
        }),
    )
}

// ==================== FORGOT PASSWORD ====================

#[utoipa::path(
    post,
    path = "/api/web/auth/forgot-password",
    request_body = dto_forgot_password::ForgotPasswordDto,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Reset request accepted", body = dto_forgot_password::ResponseOutput),
        (status = 400, description = "Validation error", body = dto_forgot_password::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_forgot_password::ResponseOutput),
    ),
    tag = "Authentication",
)]
pub async fn forgot_password(
    State(state): State<AppState>,
    Json(payload): Json<dto_forgot_password::ForgotPasswordDto>,
) -> impl IntoResponse {
    if let Err(errors) = payload.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(dto_forgot_password::ResponseOutput {
                status: "error".to_string(),
                message: format!("Validasi gagal: {:?}", errors),
            }),
        );
    }

    match PasswordResetService::request_reset(&state.db, &payload.email).await {
        Ok(Some(email_data)) => {
            if let Err(e) = send_reset_email(&email_data) {
                error!("Failed to send password reset email: {}", e);
            }
            success_response()
        }
        // Jangan bocorkan apakah email terdaftar atau tidak.
        Ok(None) => success_response(),
        Err(e) => {
            error!("Forgot password failed: {:?}", e);
            (
                status_from(&e),
                Json(dto_forgot_password::ResponseOutput {
                    status: "error".to_string(),
                    message: e.message(),
                }),
            )
        }
    }
}

// ==================== RESET PASSWORD ====================

#[utoipa::path(
    post,
    path = "/api/web/auth/reset-password",
    request_body = dto_forgot_password::ResetPasswordDto,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Password reset successfully", body = dto_forgot_password::ResponseOutput),
        (status = 400, description = "Validation error or invalid token", body = dto_forgot_password::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_forgot_password::ResponseOutput),
    ),
    tag = "Authentication",
)]
pub async fn reset_password(
    State(state): State<AppState>,
    Json(payload): Json<dto_forgot_password::ResetPasswordDto>,
) -> impl IntoResponse {
    if let Err(errors) = payload.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(dto_forgot_password::ResponseOutput {
                status: "error".to_string(),
                message: format!("Validasi gagal: {:?}", errors),
            }),
        );
    }

    match PasswordResetService::reset_password(&state.db, &payload.token, &payload.new_password)
        .await
    {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_forgot_password::ResponseOutput {
                status: "success".to_string(),
                message: "Password has been reset successfully".to_string(),
            }),
        ),
        Err(e) => {
            error!("Reset password failed: {:?}", e);
            (
                status_from(&e),
                Json(dto_forgot_password::ResponseOutput {
                    status: "error".to_string(),
                    message: e.message(),
                }),
            )
        }
    }
}

// ==================== EMAIL ====================

fn send_reset_email(data: &PasswordResetEmail) -> Result<(), String> {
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
        std::env::var("FRONTEND_URL").unwrap_or_else(|_| "http://localhost:5173".to_string());
    let reset_link = format!(
        "{}/reset-password?token={}",
        frontend_url.trim_end_matches('/'),
        data.token
    );

    let mut context = Context::new();
    context.insert("name", &data.name);
    context.insert("token", &data.token);
    context.insert("reset_link", &reset_link);
    context.insert(
        "ttl_minutes",
        &crate::services::password_reset_service::RESET_TTL_MINUTES,
    );

    EmailService::send_email(
        &from_address,
        &data.to_email,
        "Reset Password - Trixora",
        "email/**/*",
        "forgot_password.html",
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

use crate::dtos::dto_app_state::AppState;
use crate::dtos::dto_email;
use crate::services::email_service::EmailService;
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use std::env;
use tera::Context;
use validator::Validate;

#[utoipa::path(
    post,
    path = "/api/web/email",
    request_body = dto_email::RequestEmailDto,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Email sent successfully", body = dto_email::ResponseOutput),
        (status = 400, description = "Validation error", body = dto_email::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_email::ResponseOutput),
    ),
    tag = "Email",
)]
pub async fn send_email_handler(
    State(state): State<AppState>,
    Json(payload): Json<dto_email::RequestEmailDto>,
) -> impl IntoResponse {
    // Validate payload
    if let Err(errors) = payload.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(dto_email::ResponseOutput {
                status: "error".to_string(),
                message: format!("Validasi gagal: {:?}", errors),
            }),
        );
    }

    let smtp_user = env::var("SMTP_USER").unwrap_or_default();
    let smtp_pass = env::var("SMTP_PASS").unwrap_or_default();
    let smtp_server = env::var("SMTP_SERVER").unwrap_or_default();

    if smtp_user.is_empty() || smtp_pass.is_empty() || smtp_server.is_empty() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(dto_email::ResponseOutput {
                status: "error".to_string(),
                message: "SMTP configuration not set".to_string(),
            }),
        );
    }

    let from_address = env::var("SMTP_FROM")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "noreply@sumopod.com".to_string());
    let subject = "INFORMASI APLIKASI TRIXORA HUB";
    let template_name = "email.html";

    let mut context = Context::new();
    context.insert("name", &payload.name);

    match EmailService::send_email(
        &from_address,
        &payload.to_address,
        subject,
        "email/**/*", // More specific template path
        template_name,
        &context,
        &smtp_user,
        &smtp_pass,
        &smtp_server,
    ) {
        Ok(_) => (
            StatusCode::OK,
            Json(dto_email::ResponseOutput {
                status: "success".to_string(),
                message: "Email sent successfully".to_string(),
            }),
        ),
        Err(err) => {
            tracing::error!("Email send failed: {:?}", err);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(dto_email::ResponseOutput {
                    status: "error".to_string(),
                    message: err.to_string(),
                }),
            )
        }
    }
}

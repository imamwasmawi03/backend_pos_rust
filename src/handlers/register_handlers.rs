use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use validator::Validate;

use crate::{
    dtos::dto_app_state::AppState,
    dtos::dto_register,
    handlers::email_verification_handlers::send_verification_email,
    helpers::password::hash_password,
    services::{
        email_verification_service::{EmailVerificationService, VerificationEmail, PENDING_STATUS},
        register_service::{RegisterError, RegisterService},
    },
};

/// Map service errors to HTTP status codes.
fn status_from(e: &RegisterError) -> StatusCode {
    match e {
        RegisterError::Validation(_) => StatusCode::BAD_REQUEST,
        RegisterError::Conflict(_) => StatusCode::CONFLICT,
        RegisterError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

// ==================== REGISTER USER + STORE ====================

#[utoipa::path(
    post,
    path = "/api/web/auth/register",
    request_body = dto_register::RegisterDto,
    security(("api_key" = [])),
    responses(
        (
            status = 201,
            description = "Registration successful",
            body = dto_register::RegisterResponse
        ),
        (
            status = 400,
            description = "Validation error",
            body = dto_register::RegisterResponse
        ),
        (
            status = 409,
            description = "Email already registered",
            body = dto_register::RegisterResponse
        ),
        (
            status = 500,
            description = "Internal server error",
            body = dto_register::RegisterResponse
        ),
    ),
    tag = "Authentication",
)]
pub async fn register(
    State(state): State<AppState>,
    Json(payload): Json<dto_register::RegisterDto>,
) -> impl IntoResponse {
    // Validate request.
    if let Err(errors) = payload.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(dto_register::RegisterResponse {
                status: "error".to_string(),
                message: format!("Validasi gagal: {:?}", errors),
                data: None,
            }),
        );
    }

    // Hash the password off the async runtime (Argon2 is CPU-heavy).
    let password = payload.password.clone();
    let hashed_password = match tokio::task::spawn_blocking(move || hash_password(&password)).await
    {
        Ok(Ok(hash)) => hash,
        Ok(Err(e)) => {
            tracing::error!("Password hashing failed: {:?}", e);
            return internal_error("Failed to process password");
        }
        Err(e) => {
            tracing::error!("Password hashing task panicked: {:?}", e);
            return internal_error("Failed to process password");
        }
    };

    match RegisterService::register(&state.db, &payload, &hashed_password).await {
        Ok((user_id, created_store_id)) => {
            // Kirim tautan verifikasi. Registrasi tetap berhasil walau email
            // gagal terkirim; pengguna dapat memakai endpoint resend.
            match EmailVerificationService::issue_token(&state.db, user_id).await {
                Ok(token) => {
                    let email_data = VerificationEmail {
                        to_email: payload.email.trim().to_lowercase(),
                        name: payload.full_name.trim().to_string(),
                        token,
                    };
                    if let Err(e) = send_verification_email(&email_data) {
                        tracing::error!("Failed to send verification email: {}", e);
                    }
                }
                Err(e) => {
                    tracing::error!("Failed to create verification token: {:?}", e);
                }
            }

            (
                StatusCode::CREATED,
                Json(dto_register::RegisterResponse {
                    status: "success".to_string(),
                    message:
                        "Pendaftaran berhasil. Silakan cek email Anda untuk memverifikasi dan mengaktifkan akun."
                            .to_string(),
                    data: Some(dto_register::RegisterData {
                        user: dto_register::RegisterUser {
                            id: user_id,
                            full_name: payload.full_name.clone(),
                            email: payload.email.trim().to_lowercase(),
                            role: "OWNER".to_string(),
                            status: PENDING_STATUS.to_string(),
                            created_at: None,
                        },
                        store: dto_register::RegisterStore {
                            id: created_store_id,
                            owner_id: user_id,
                            name_store: payload.name_store.clone(),
                            addres_store: payload.addres_store.clone(),
                            number_store: payload.number_store.clone(),
                            logo_store: payload.logo_store.clone(),
                            created_at: None,
                        },
                    }),
                }),
            )
        }
        Err(e) => {
            tracing::error!("Registration failed: {:?}", e);

            (
                status_from(&e),
                Json(dto_register::RegisterResponse {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
        }
    }
}

// ==================== HELPERS ====================

fn internal_error(message: &str) -> (StatusCode, Json<dto_register::RegisterResponse>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(dto_register::RegisterResponse {
            status: "error".to_string(),
            message: message.to_string(),
            data: None,
        }),
    )
}

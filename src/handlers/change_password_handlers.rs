use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use validator::Validate;

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_change_password},
    services::change_password_service::{ChangePasswordError, ChangePasswordService},
};

fn status_from(e: &ChangePasswordError) -> StatusCode {
    match e {
        ChangePasswordError::NotFound => StatusCode::NOT_FOUND,
        ChangePasswordError::InvalidCurrentPassword
        | ChangePasswordError::PasswordMismatch
        | ChangePasswordError::SamePassword => StatusCode::BAD_REQUEST,
        ChangePasswordError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

// ==================== CHANGE PASSWORD ====================

#[utoipa::path(
    patch,
    path = "/api/web/auth/change-password",
    request_body = dto_change_password::ChangePasswordDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Password changed successfully", body = dto_change_password::ResponseOutput),
        (status = 400, description = "Validation error or wrong current password", body = dto_change_password::ResponseOutput),
        (status = 401, description = "Unauthorized", body = dto_change_password::ResponseOutput),
        (status = 404, description = "User not found", body = dto_change_password::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_change_password::ResponseOutput),
    ),
    tag = "Authentication",
)]
pub async fn change_password(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_change_password::ChangePasswordDto>,
) -> impl IntoResponse {
    if let Err(errors) = payload.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(dto_change_password::ResponseOutput {
                status: "error".to_string(),
                message: format!("Validasi gagal: {:?}", errors),
            }),
        );
    }

    match ChangePasswordService::change(
        &state.db,
        auth.id,
        &payload.current_password,
        &payload.new_password,
        &payload.confirm_password,
    )
    .await
    {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_change_password::ResponseOutput {
                status: "success".to_string(),
                message: "Password has been changed successfully".to_string(),
            }),
        ),
        Err(e) => {
            tracing::error!("Change password failed for user_id={}: {:?}", auth.id, e);
            (
                status_from(&e),
                Json(dto_change_password::ResponseOutput {
                    status: "error".to_string(),
                    message: e.message(),
                }),
            )
        }
    }
}

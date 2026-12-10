use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

// ==================== VERIFY EMAIL REQUEST ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct VerifyEmailDto {
    #[validate(length(min = 10, message = "Verification token is invalid"))]
    pub token: String,
}

// ==================== RESEND VERIFICATION REQUEST ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct ResendVerificationDto {
    #[validate(email(message = "Invalid email address"))]
    pub email: String,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct EmailVerificationResponse {
    pub status: String,
    pub message: String,
}

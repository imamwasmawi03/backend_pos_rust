use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

// ==================== FORGOT PASSWORD REQUEST ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct ForgotPasswordDto {
    #[validate(email(message = "Invalid email address"))]
    pub email: String,
}

// ==================== RESET PASSWORD REQUEST ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct ResetPasswordDto {
    #[validate(length(min = 10, message = "Reset token is invalid"))]
    pub token: String,

    #[validate(length(min = 8, message = "Password must be at least 8 characters"))]
    pub new_password: String,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

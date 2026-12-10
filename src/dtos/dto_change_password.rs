use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

// ==================== CHANGE PASSWORD REQUEST ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct ChangePasswordDto {
    #[validate(length(min = 1, message = "Current password is required"))]
    pub current_password: String,

    #[validate(length(min = 8, message = "Password must be at least 8 characters"))]
    pub new_password: String,

    #[validate(length(
        min = 8,
        message = "Password confirmation must be at least 8 characters"
    ))]
    pub confirm_password: String,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ChangePasswordResponse)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

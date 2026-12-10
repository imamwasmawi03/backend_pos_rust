use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateTokenDto {
    #[validate(length(min = 10, message = "Token must be at least 10 characters"))]
    pub token: String,

    pub user_id: i32,

    pub used: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TokenResponse {
    pub id: i32,
    pub token: String,
    pub user_id: i32,
    pub used: i32,
    pub created_at: String,
    pub updated_at: String,
}

pub struct RequestDtoRefreshToken {
    pub refresh_token: String,
}

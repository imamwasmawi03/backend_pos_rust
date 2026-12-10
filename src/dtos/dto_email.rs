use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct RequestEmailDto {
    #[validate(email(message = "Email tidak valid"))]
    pub to_address: String,

    #[validate(length(min = 3, message = "Entry name minimal 3 karakter"))]
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

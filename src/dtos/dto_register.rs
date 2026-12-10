use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

// ==================== REGISTER REQUEST ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RegisterDto {
    // User
    #[validate(length(min = 3, message = "Full name must be at least 3 characters"))]
    pub full_name: String,

    #[validate(email(message = "Invalid email address"))]
    pub email: String,

    #[validate(length(min = 8, message = "Password must be at least 8 characters"))]
    pub password: String,

    // Store
    #[validate(length(min = 1, message = "Store name is required"))]
    pub name_store: String,

    pub addres_store: String,

    pub number_store: String,

    pub logo_store: Option<String>,
}

// ==================== REGISTER RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct RegisterResponse {
    pub status: String,
    pub message: String,
    pub data: Option<RegisterData>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RegisterData {
    pub user: RegisterUser,
    pub store: RegisterStore,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RegisterUser {
    pub id: i32,
    pub full_name: String,
    pub email: String,
    pub role: String,
    pub status: String,
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RegisterStore {
    pub id: i32,
    pub owner_id: i32,
    pub name_store: String,
    pub addres_store: String,
    pub number_store: String,
    pub logo_store: Option<String>,
    pub created_at: Option<String>,
}

// ==================== LOGIN DTO ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct LoginDto {
    #[validate(email(message = "Invalid email address"))]
    pub email: String,

    #[validate(length(min = 1, message = "Password is required"))]
    pub password: String,
}

// ==================== AUTH RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthResponse {
    pub status: String,
    pub message: String,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
}

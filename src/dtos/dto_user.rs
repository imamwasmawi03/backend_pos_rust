// use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use utoipa::IntoParams;
use utoipa::ToSchema;
use validator::Validate;

#[derive(Debug, Clone, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateUserDto {
    #[validate(length(min = 3, message = "Name must be at least 3 characters"))]
    pub name: String,

    #[validate(email(message = "Email is not valid"))]
    pub email: String,

    #[validate(length(min = 3, message = "Password must be at least 3 characters"))]
    pub password: String,

    #[validate(length(min = 3, message = "Role must be at least 3 characters"))]
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateUserDto {
    #[validate(length(min = 3, message = "Name must be at least 3 characters"))]
    pub name: String,

    #[validate(email(message = "Email is not valid"))]
    pub email: String,

    #[validate(length(min = 3, message = "Password must be at least 3 characters"))]
    pub password: String,

    #[validate(length(min = 3, message = "Role must be at least 3 characters"))]
    pub role: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

// Response structure
#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<User>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct User {
    pub id: i32,
    pub name: String,
    pub email: String,
    /// Role akun (`users.role`), dipakai untuk login.
    pub role: String,
    pub is_active: bool,
    /// Penempatan toko dari `store_employees` (bila user adalah karyawan).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_name: Option<String>,
    /// Role di toko (`store_employees.role`), bisa berbeda dari role akun.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}
#[derive(Serialize)]
pub struct UserRedisDto {
    pub id: i32,
    pub name: String,
    pub email: String,
    pub role: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<User>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    #[serde(default)]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub order_by: String, // "name", "email", "created_at", etc.
    #[serde(default)]
    pub order_direction: String, // "asc" or "desc"
    pub store_id: Option<i64>,
}

fn default_page_size() -> usize {
    10
}

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== CREATE EMPLOYEE DTO ====================

#[derive(Debug, Clone, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateEmployeeDto {
    #[validate(length(min = 1, message = "Employee code is required"))]
    pub employee_code: String,

    #[validate(length(min = 3, message = "Full name must be at least 3 characters"))]
    pub full_name: String,

    #[validate(length(min = 1, message = "Phone is required"))]
    pub phone: String,

    #[validate(email(message = "Invalid email address"))]
    pub email: String,

    /// Password akun login karyawan (dibuat otomatis bersama data karyawan).
    #[validate(length(min = 6, message = "Password minimal 6 karakter"))]
    pub password: String,

    pub address: String,

    #[validate(length(min = 1, message = "Position is required"))]
    pub position: String,

    pub hire_date: Option<NaiveDate>,

    pub salary: Option<Decimal>,

    pub is_active: bool,

    // Store assignment
    pub store_id: i64,

    /// Peran karyawan di toko: `MANAGER`, `CASHIER`, atau `EMPLOYEE`.
    #[validate(length(min = 1, message = "Store role is required"))]
    pub role: String,
}

// ==================== UPDATE EMPLOYEE DTO ====================

#[derive(Debug, Clone, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateEmployeeDto {
    #[validate(length(min = 3, message = "Full name must be at least 3 characters"))]
    pub full_name: String,

    #[validate(length(min = 1, message = "Phone is required"))]
    pub phone: String,

    #[validate(email(message = "Invalid email address"))]
    pub email: String,

    /// Kosongkan bila password tidak ingin diubah.
    #[validate(length(min = 6, message = "Password minimal 6 karakter"))]
    pub password: Option<String>,

    pub address: String,

    #[validate(length(min = 1, message = "Position is required"))]
    pub position: String,

    pub hire_date: Option<NaiveDate>,

    pub salary: Option<Decimal>,

    pub is_active: bool,

    /// Peran karyawan di toko: `MANAGER`, `CASHIER`, atau `EMPLOYEE`.
    /// Bila `None`, peran yang tersimpan tidak diubah.
    pub role: Option<String>,
}

// ==================== UPDATE STORE EMPLOYEE DTO ====================

#[derive(Debug, Clone, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateStoreEmployeeDto {
    #[validate(length(min = 1, message = "Store role is required"))]
    pub role: String,

    pub is_active: bool,
}

// ==================== EMPLOYEE RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Employee {
    pub id: i64,
    pub user_id: Option<i64>,
    pub employee_code: String,
    pub full_name: String,
    pub phone: String,
    pub email: String,
    pub address: String,
    pub position: String,
    pub hire_date: Option<String>,
    pub salary: Option<Decimal>,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,

    // Store assignment
    pub store_id: i64,
    pub role: String,
    pub store_is_active: bool,
}

// ==================== RESPONSE OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

// ==================== PAGINATION ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<Employee>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

// ==================== UPDATE RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee: Option<Employee>,
}

// ==================== REDIS DTO ====================

#[derive(Debug, Serialize, Deserialize)]
pub struct EmployeeRedisDto {
    pub id: i64,
    pub user_id: Option<i64>,
    pub employee_code: String,
    pub full_name: String,
    pub phone: String,
    pub email: String,
    pub address: String,
    pub position: String,
    pub hire_date: Option<String>,
    pub salary: Option<Decimal>,
    pub is_active: bool,
    pub store_id: i64,
    pub role: String,
    pub store_is_active: bool,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    #[serde(default)]
    pub search: String,

    #[serde(default)]
    pub order_by: String,

    #[serde(default)]
    pub order_direction: String,

    pub store_id: Option<i64>,

    pub user_id: Option<i64>,

    pub is_active: Option<bool>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

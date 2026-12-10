use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== CREATE CUSTOMER DTO ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateCustomerDto {
    pub store_id: i32,

    #[validate(length(min = 1, message = "Customer code is required"))]
    pub customer_code: String,

    #[validate(length(min = 3, message = "Customer name must be at least 3 characters"))]
    pub name: String,

    #[validate(length(min = 1, message = "Phone is required"))]
    pub phone: String,

    #[validate(email(message = "Invalid email format"))]
    pub email: String,

    pub address: String,

    pub gender: String,

    pub date_of_birth: Option<NaiveDate>,

    pub points: Option<Decimal>,

    pub credit_limit: Option<Decimal>,

    pub balance: Option<Decimal>,

    pub is_active: String,

    /// Status member pelanggan. Member otomatis mendapat diskon tier saat checkout.
    #[serde(default)]
    pub is_member: Option<bool>,

    /// Tier member pilihan manual (harus milik toko yang sama).
    #[serde(default)]
    pub membership_tier_id: Option<i32>,
}

// ==================== UPDATE CUSTOMER DTO ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema, Clone)]
pub struct UpdateCustomerDto {
    #[validate(length(min = 1, message = "Customer code is required"))]
    pub customer_code: String,

    #[validate(length(min = 3, message = "Customer name must be at least 3 characters"))]
    pub name: String,

    #[validate(length(min = 1, message = "Phone is required"))]
    pub phone: String,

    #[validate(email(message = "Invalid email format"))]
    pub email: String,

    pub address: String,

    pub gender: String,

    pub date_of_birth: Option<NaiveDate>,

    pub points: Option<Decimal>,

    pub credit_limit: Option<Decimal>,

    pub balance: Option<Decimal>,

    pub is_active: String,

    #[serde(default)]
    pub is_member: Option<bool>,

    #[serde(default)]
    pub membership_tier_id: Option<i32>,
}

// ==================== CUSTOMER RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Customer {
    pub id: i32,
    pub store_id: i32,
    pub customer_code: String,
    pub name: String,
    pub phone: String,
    pub email: String,
    pub address: String,
    pub gender: String,
    pub date_of_birth: Option<String>,
    pub points: Option<Decimal>,
    pub credit_limit: Option<Decimal>,
    pub balance: Option<Decimal>,
    pub is_active: String,
    pub is_member: bool,
    pub membership_tier_id: Option<i32>,
    /// Nomor keanggotaan unik per owner (dibuat otomatis saat member diaktifkan).
    pub membership_number: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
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
    pub data: Vec<Customer>,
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
    pub customer: Option<Customer>,
}

// ==================== REDIS DTO ====================

#[derive(Debug, Serialize, Deserialize)]
pub struct CustomerRedisDto {
    pub id: i32,
    pub store_id: i32,
    pub customer_code: String,
    pub name: String,
    pub phone: String,
    pub email: String,
    pub is_active: String,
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

    /// ID toko untuk memfilter data
    pub store_id: Option<i64>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

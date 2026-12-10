use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== CREATE CATEGORY DTO ====================
//
// Master category dimiliki OWNER. `store_id` dipertahankan opsional hanya
// untuk kompatibilitas payload lama dan diabaikan oleh service.

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateCategoryDto {
    #[validate(length(min = 3, message = "Category name must be at least 3 characters"))]
    pub category: String,

    pub status: String,

    #[serde(default)]
    pub store_id: Option<i32>,

    /// Hanya SUPER_ADMIN yang boleh menentukan owner.
    #[serde(default)]
    pub owner_id: Option<i32>,

    /// Parent category (subcategory). Harus milik owner yang sama.
    #[serde(default)]
    pub parent_id: Option<i32>,
}

// ==================== UPDATE CATEGORY DTO ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateCategoryDto {
    #[validate(length(min = 3, message = "Category name must be at least 3 characters"))]
    pub category: String,

    pub status: String,

    /// `None` = jadikan kategori root (tanpa parent).
    #[serde(default)]
    pub parent_id: Option<i32>,
}

// ==================== CATEGORY RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Category {
    pub id: i32,
    pub category: String,
    pub status: String,
    /// Legacy: toko asal (nullable untuk kategori baru).
    pub store_id: Option<i32>,
    /// Pemilik master category.
    pub owner_id: Option<i32>,
    /// Parent category (subcategory).
    pub parent_id: Option<i32>,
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
    pub data: Vec<Category>,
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
    pub category: Option<Category>,
}

// ==================== REDIS DTO ====================

#[derive(Debug, Serialize, Deserialize)]
pub struct CategoryRedisDto {
    pub id: i32,
    pub category: String,
    pub status: String,
    pub store_id: Option<i32>,
    pub owner_id: Option<i32>,
    pub parent_id: Option<i32>,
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

    /// Filter kategori berdasarkan parent (subcategory).
    pub parent_id: Option<i32>,

    /// Filter pemilik master data. Hanya efektif untuk SUPER_ADMIN.
    pub owner_id: Option<i32>,

    /// Legacy: filter toko asal. Dipertahankan untuk kompatibilitas.
    pub store_id: Option<i64>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

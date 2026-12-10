use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== CREATE STORE DTO ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateStoreDto {
    #[validate(length(min = 3, message = "Store name must be at least 3 characters"))]
    pub name_store: String,

    #[validate(length(min = 3, message = "Store address must be at least 3 characters"))]
    pub addres_store: String,

    #[validate(length(min = 3, message = "Store number must be at least 3 characters"))]
    pub number_store: String,

    pub logo_store: String,
}

// ==================== UPDATE STORE DTO ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateStoreDto {
    #[validate(length(min = 3, message = "Store name must be at least 3 characters"))]
    pub name_store: String,

    #[validate(length(min = 3, message = "Store address must be at least 3 characters"))]
    pub addres_store: String,

    #[validate(length(min = 3, message = "Store number must be at least 3 characters"))]
    pub number_store: String,

    pub logo_store: String,
}

// ==================== RESPONSE OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

// ==================== STORE RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Store {
    pub id: i32,
    pub owner_id: i32,
    pub name_store: String,
    pub addres_store: String,
    pub number_store: String,
    pub logo_store: String,
    pub created_at: String,
    pub updated_at: String,
}

// ==================== PAGINATION ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<Store>,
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
    pub store: Option<Store>,
}

// ==================== REDIS DTO ====================

#[derive(Debug, Serialize, Deserialize)]
pub struct StoreRedisDto {
    pub id: i32,
    pub owner_id: i32,
    pub name_store: String,
    pub addres_store: String,
    pub number_store: String,
    pub logo_store: String,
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

    #[serde(default)]
    pub user_id: i32,

    /// Untuk halaman transfer stok: MANAGER boleh melihat seluruh toko milik
    /// owner yang sama dengan toko penempatannya.
    #[serde(default)]
    pub for_transfer: bool,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

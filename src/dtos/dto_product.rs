use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== CREATE PRODUCT DTO ====================
//
// Master product dimiliki OWNER. `store_id` dipertahankan opsional hanya
// untuk kompatibilitas payload lama dan diabaikan oleh service.
// `owner_id` hanya boleh diisi oleh SUPER_ADMIN; OWNER selalu memakai
// identitas dari token.

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateProductDto {
    #[serde(default)]
    pub store_id: Option<i32>,

    #[serde(default)]
    pub owner_id: Option<i32>,

    pub category_id: i32,

    #[validate(length(min = 3, message = "Product name must be at least 3 characters"))]
    pub name: String,

    pub sku: String,

    pub barcode: String,

    pub purchase_price: Option<Decimal>,

    pub selling_price: Option<Decimal>,

    /// Path/URL gambar produk (opsional). Bila request multipart berisi file
    /// `image`, file tersebut yang dipakai dan nilai ini diabaikan.
    #[serde(default)]
    pub image_url: Option<String>,
}

// ==================== UPDATE PRODUCT DTO ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateProductDto {
    pub category_id: i32,

    #[validate(length(min = 3, message = "Product name must be at least 3 characters"))]
    pub name: String,

    pub sku: String,

    pub barcode: String,

    pub purchase_price: Option<Decimal>,

    pub selling_price: Option<Decimal>,

    /// Set gambar ke path/URL tertentu. Kosong/`null` = gambar lama dipertahankan.
    #[serde(default)]
    pub image_url: Option<String>,

    /// Hapus gambar produk yang sedang dipakai (gambar lama ikut dihapus).
    #[serde(default)]
    pub remove_image: bool,
}

// ==================== UPLOAD IMAGE INPUT ====================

/// Data file gambar dari request multipart. Tidak diserialisasi; hanya
/// dipakai di internal handler/service. Tipe ini adalah alias dari
/// [`crate::helpers::upload::UploadFile`] agar seluruh fitur memakai bentuk
/// input upload yang sama.
pub type ProductImageInput = crate::helpers::upload::UploadFile;

// ==================== PRODUCT RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Product {
    pub id: i32,
    /// Pemilik master product.
    pub owner_id: Option<i32>,
    /// Legacy: toko asal (nullable untuk produk baru).
    pub store_id: Option<i32>,
    pub category_id: i32,
    pub name: String,
    pub sku: String,
    pub barcode: String,
    /// Path publik gambar produk; `null` bila produk tanpa gambar.
    pub image_url: Option<String>,
    pub purchase_price: Option<Decimal>,
    pub selling_price: Option<Decimal>,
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
    pub data: Vec<Product>,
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
    pub product: Option<Product>,
}

// ==================== REDIS DTO ====================

#[derive(Debug, Serialize, Deserialize)]
pub struct ProductRedisDto {
    pub id: i32,
    pub owner_id: Option<i32>,
    pub store_id: Option<i32>,
    pub category_id: i32,
    pub name: String,
    pub sku: String,
    pub barcode: String,
    pub image_url: Option<String>,
    pub purchase_price: Option<Decimal>,
    pub selling_price: Option<Decimal>,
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

    pub category_id: Option<i32>,

    /// Filter produk yang di-assign ke toko tertentu (dalam lingkup user).
    pub store_id: Option<i32>,

    /// Filter pemilik master data. Hanya efektif untuk SUPER_ADMIN.
    pub owner_id: Option<i32>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

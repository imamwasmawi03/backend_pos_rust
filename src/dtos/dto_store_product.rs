use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_product::PaginationMeta;

// ==================== STORE PRODUCT RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreProduct {
    /// ID baris store_products (assignment + inventory + price).
    pub id: i32,
    pub store_id: i32,
    pub owner_id: Option<i32>,
    pub product_id: i32,
    pub name: String,
    pub sku: String,
    pub barcode: String,
    /// Gambar master product (opsional).
    pub image_url: Option<String>,
    pub category_id: i32,
    /// Harga efektif yang dipakai POS: override toko, fallback harga master.
    pub selling_price: Option<Decimal>,
    /// Harga master product.
    pub base_price: Option<Decimal>,
    /// Override harga khusus toko (null = memakai harga master).
    pub override_price: Option<Decimal>,
    pub stock: i32,
    pub min_stock: i32,
    pub is_low_stock: bool,
    /// Assignment aktif: hanya produk aktif yang tampil di POS.
    pub is_active: bool,
}

// ==================== PAGINATED OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreProductPaginatedOutput {
    pub status: String,
    pub data: Vec<StoreProduct>,
    pub pagination: PaginationMeta,
}

// ==================== ASSIGNMENT INPUT ====================

/// Assign satu master product ke satu toko (idempoten / upsert).
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct AssignStoreProductDto {
    pub store_id: i32,
    pub product_id: i32,

    /// Harga jual khusus toko. Kosong = memakai harga master product.
    pub selling_price: Option<Decimal>,

    /// Dipakai saat baris assignment baru dibuat.
    pub min_stock: Option<i32>,
}

/// Assign beberapa master product sekaligus ke satu toko.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct BulkAssignStoreProductDto {
    pub store_id: i32,

    #[validate(length(min = 1, message = "product_ids must not be empty"))]
    pub product_ids: Vec<i32>,

    pub selling_price: Option<Decimal>,
    pub min_stock: Option<i32>,
}

/// Update harga/status assignment. Harga `None` = tidak berubah; gunakan
/// `clear_price_override = true` untuk kembali ke harga master.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateStoreProductDto {
    pub selling_price: Option<Decimal>,

    #[serde(default)]
    pub clear_price_override: bool,

    pub min_stock: Option<i32>,

    pub is_active: Option<bool>,
}

// ==================== ASSIGNMENT OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreProductMutationOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<StoreProduct>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BulkAssignOutput {
    pub status: String,
    pub message: String,
    pub assigned: usize,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    /// ID toko (wajib, karena stok & harga bersifat per toko)
    pub store_id: i32,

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

    /// Hanya tampilkan produk dengan stok > 0 (berguna untuk menu POS)
    pub only_in_stock: Option<bool>,

    /// Hanya tampilkan produk dengan stok <= min_stock
    pub low_stock: Option<bool>,

    /// Hanya untuk halaman manajemen assignment (OWNER).
    /// Default false: POS hanya menerima produk yang aktif.
    pub include_inactive: Option<bool>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

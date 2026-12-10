use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== INPUT ====================

/// Tambah stok (upsert). Baris store_products dibuat jika belum ada.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct AddStockDto {
    pub store_id: i32,
    pub product_id: i32,

    #[validate(range(min = 1, message = "Quantity must be greater than 0"))]
    pub quantity: i32,

    /// Hanya dipakai saat baris stok baru dibuat.
    #[validate(range(min = 0, message = "Minimum stock cannot be negative"))]
    pub min_stock: Option<i32>,

    /// Id dokumen asal (mis. pembelian). Kosong = 0.
    pub reference_id: Option<i32>,
    pub notes: Option<String>,
}

/// Kurangi stok: SALE, DAMAGED, EXPIRED, atau LOST.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct ReduceStockDto {
    pub store_id: i32,
    pub product_id: i32,

    #[validate(range(min = 1, message = "Quantity must be greater than 0"))]
    pub quantity: i32,

    /// SALE | DAMAGED | EXPIRED | LOST
    pub reason: String,
    pub reference_id: Option<i32>,
    pub notes: Option<String>,
}

/// Stok opname: set stok ke jumlah fisik sebenarnya.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct AdjustStockDto {
    pub store_id: i32,
    pub product_id: i32,

    #[validate(range(min = 0, message = "Stock cannot be negative"))]
    pub new_stock: i32,

    pub reference_id: Option<i32>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateMinStockDto {
    pub store_id: i32,
    pub product_id: i32,

    #[validate(range(min = 0, message = "Minimum stock cannot be negative"))]
    pub min_stock: i32,
}

// ==================== OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StockBalance {
    pub store_id: i32,
    pub product_id: i32,
    pub stock: i32,
    pub min_stock: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Stock {
    pub id: i32,
    pub store_id: i32,
    pub product_id: i32,
    pub product_name: String,
    pub sku: String,
    pub barcode: String,
    /// Gambar master product (opsional).
    pub image_url: Option<String>,
    pub selling_price: Option<Decimal>,
    pub stock: i32,
    pub min_stock: i32,
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StockMovement {
    pub id: i32,
    pub store_id: i32,
    pub product_id: i32,
    pub movement_type: String,
    pub quantity: i32,
    pub reference_type: String,
    pub reference_id: i32,
    pub notes: String,
    pub created_by: i32,
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedStockOutput {
    pub status: String,
    pub data: Vec<Stock>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedMovementOutput {
    pub status: String,
    pub data: Vec<StockMovement>,
    pub pagination: PaginationMeta,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct StockQueryParams {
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

    pub store_id: Option<i32>,

    /// true = hanya stok menipis/habis (stock <= min_stock)
    #[serde(default)]
    pub low_stock: bool,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct MovementQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    pub store_id: Option<i32>,
    pub product_id: Option<i32>,

    /// IN | OUT | ADJUST
    pub movement_type: Option<String>,

    #[serde(default)]
    pub order_direction: String,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

// ==================== RESPONSE OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseBalanceOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<StockBalance>,
}

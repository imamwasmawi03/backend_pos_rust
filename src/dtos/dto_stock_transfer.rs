use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== INPUT ====================

/// Satu produk yang dikirim dalam dokumen transfer.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateStockTransferItemDto {
    #[validate(range(min = 1, message = "Product is required"))]
    pub product_id: i32,

    #[validate(range(min = 1, message = "Quantity must be greater than 0"))]
    pub quantity: i32,
}

/// Buat dokumen transfer stok dari satu toko ke toko lain.
///
/// Dokumen dibuat dengan status `PENDING`: stok asal **belum** dikurangi dan
/// belum ada perubahan stok sampai [`crate::services::stock_transfer_service`]
/// menerima permintaan pengiriman.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateStockTransferDto {
    pub from_store_id: i32,
    pub to_store_id: i32,

    pub notes: Option<String>,

    #[validate(length(min = 1, message = "Transfer must have at least one product"))]
    #[validate(nested)]
    pub items: Vec<CreateStockTransferItemDto>,
}

/// Terima satu baris item transfer di toko tujuan.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct ReceiveStockTransferItemDto {
    #[validate(range(min = 1, message = "Product is required"))]
    pub product_id: i32,

    /// Jumlah yang benar-benar diterima (boleh kurang dari jumlah dikirim).
    #[validate(range(min = 0, message = "Received quantity cannot be negative"))]
    pub received_quantity: i32,
}

/// Konfirmasi penerimaan dokumen di toko tujuan.
///
/// `items` boleh kosong; baris yang tidak disebutkan dianggap diterima
/// penuh sejumlah `quantity`.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct ReceiveStockTransferDto {
    #[validate(nested)]
    pub items: Vec<ReceiveStockTransferItemDto>,

    pub notes: Option<String>,
}

// ==================== OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StockTransferItem {
    pub id: i32,
    pub product_id: i32,
    pub product_name: String,
    pub sku: String,
    pub quantity: i32,
    pub received_quantity: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StockTransfer {
    pub id: i32,
    pub reference_number: String,
    pub from_store_id: i32,
    pub from_store_name: String,
    pub to_store_id: i32,
    pub to_store_name: String,
    /// PENDING | IN_TRANSIT | RECEIVED | CANCELLED
    pub status: String,
    pub notes: Option<String>,
    pub created_by: i32,
    pub approved_by: Option<i32>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub items: Vec<StockTransferItem>,
    pub total_quantity: i32,
    pub total_received_quantity: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedStockTransferOutput {
    pub status: String,
    pub data: Vec<StockTransfer>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseStockTransferOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<StockTransfer>,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct StockTransferQueryParams {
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

    /// PENDING | IN_TRANSIT | RECEIVED | CANCELLED
    pub status: Option<String>,

    /// Filter dokumen yang berasal dari toko tertentu.
    pub from_store_id: Option<i32>,

    /// Filter dokumen yang dikirim ke toko tertentu.
    pub to_store_id: Option<i32>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

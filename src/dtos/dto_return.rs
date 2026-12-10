use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

pub use crate::dtos::dto_category::PaginationMeta;

/// Kondisi barang yang dikembalikan pelanggan.
///
/// - `RESTOCK`    : barang layak jual, kembali ke stok tersedia.
/// - `QUARANTINE` : menunggu pemeriksaan, masuk stok karantina.
/// - `DAMAGED`    : rusak, masuk stok rusak (tidak dijual).
pub const RETURN_ITEM_CONDITIONS: [&str; 3] = ["RESTOCK", "QUARANTINE", "DAMAGED"];

/// Status dokumen retur.
pub const RETURN_STATUS_PENDING: &str = "PENDING";
pub const RETURN_STATUS_APPROVED: &str = "APPROVED";
pub const RETURN_STATUS_REJECTED: &str = "REJECTED";

// ==================== REQUEST ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateReturnItemDto {
    #[validate(range(min = 1, message = "order_item_id is required"))]
    pub order_item_id: i32,

    #[validate(range(min = 1, message = "Quantity must be greater than 0"))]
    pub qty: i32,

    /// `RESTOCK`, `QUARANTINE`, atau `DAMAGED`.
    pub condition: String,

    #[serde(default)]
    #[validate(length(max = 500, message = "Notes cannot exceed 500 characters"))]
    pub notes: Option<String>,
}

/// Buat pengajuan retur berdasarkan nomor invoice.
///
/// `invoice_number` menerima `order_number` (nomor invoice) atau ID order.
/// Dokumen dibuat berstatus `PENDING` dan baru mengubah stok/kas setelah
/// disetujui manager.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateReturnDto {
    #[validate(length(min = 1, max = 225, message = "Invoice number is required"))]
    pub invoice_number: String,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Reason cannot exceed 1000 characters"))]
    pub reason: Option<String>,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Notes cannot exceed 1000 characters"))]
    pub notes: Option<String>,

    #[validate(length(min = 1, message = "Return must have at least one item"))]
    #[validate(nested)]
    pub items: Vec<CreateReturnItemDto>,
}

/// Persetujuan / penolakan retur (manager).
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct ApproveReturnDto {
    /// Jumlah uang yang dikembalikan. Bila kosong, seluruh nilai barang
    /// yang diretur dikembalikan penuh.
    pub refund_amount: Option<Decimal>,

    /// Metode refund: `CASH`, `TRANSFER`, `QRIS`, dll. Bila kosong,
    /// memakai metode pembayaran invoice.
    pub refund_method_id: Option<String>,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Notes cannot exceed 1000 characters"))]
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RejectReturnDto {
    #[validate(length(min = 1, max = 1000, message = "Rejection reason is required"))]
    pub rejection_reason: String,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ReturnItem {
    pub id: i32,
    pub return_id: i32,
    pub order_item_id: i32,
    pub product_id: i32,
    pub product_name: String,
    #[schema(value_type = String)]
    pub price: Decimal,
    pub qty: i32,
    #[schema(value_type = String)]
    pub subtotal: Decimal,
    /// RESTOCK | QUARANTINE | DAMAGED
    pub condition: String,
    pub notes: Option<String>,
    /// Qty invoice (sebagai isi total baris invoice).
    pub invoice_qty: i32,
    /// Qty yang sudah diretur sebelum dokumen ini dibuat.
    pub returned_before_qty: i32,
    /// Sisa qty invoice yang belum diretur (termasuk dokumen ini).
    pub returnable_qty: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CashRefundRecord {
    pub cash_transaction_id: Option<i32>,
    pub session_id: Option<i32>,
    #[schema(value_type = String)]
    pub amount: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SalesReturn {
    pub id: i32,
    pub return_number: String,
    pub store_id: i32,
    pub store_name: String,
    pub order_id: i32,
    pub order_number: String,
    /// PENDING | APPROVED | REJECTED
    pub status: String,
    #[schema(value_type = String)]
    pub total_amount: Decimal,
    #[schema(value_type = String)]
    pub refund_amount: Decimal,
    pub refund_method_id: Option<String>,
    pub reason: String,
    pub notes: Option<String>,
    pub created_by: i32,
    pub created_by_name: Option<String>,
    pub approved_by: Option<i32>,
    pub approved_by_name: Option<String>,
    pub approved_at: Option<String>,
    pub rejection_reason: Option<String>,
    /// Refund tunai yang tercatat di sesi kas (bila ada).
    pub cash_refund: Option<CashRefundRecord>,
    /// Point EARN yang dibatalkan saat retur ini disetujui.
    #[schema(value_type = String)]
    pub points_reversed: Decimal,
    /// Point REDEEM yang dikembalikan saat retur ini disetujui.
    #[schema(value_type = String)]
    pub redeem_reversed: Decimal,
    pub created_at: String,
    pub updated_at: String,
    pub items: Vec<ReturnItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReturnOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<SalesReturn>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedReturnOutput {
    pub status: String,
    pub data: Vec<SalesReturn>,
    pub pagination: PaginationMeta,
}

// ==================== INVOICE LOOKUP ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct InvoiceLookupOrder {
    pub id: i32,
    pub order_number: String,
    pub store_id: i32,
    pub store_name: String,
    pub status: String,
    pub payment_status: String,
    pub payment_method_id: String,
    #[schema(value_type = String)]
    pub total: Decimal,
    pub customer_name: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InvoiceReturnableItem {
    pub order_item_id: i32,
    pub product_id: i32,
    pub product_name: String,
    #[schema(value_type = String)]
    pub price: Decimal,
    pub qty: i32,
    #[schema(value_type = String)]
    pub subtotal: Decimal,
    /// Qty yang sudah diretur (dokumen PENDING + APPROVED).
    pub returned_qty: i32,
    /// Sisa qty yang masih bisa diretur.
    pub returnable_qty: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InvoiceLookup {
    pub order: InvoiceLookupOrder,
    pub items: Vec<InvoiceReturnableItem>,
    pub returns: Vec<SalesReturn>,
    #[schema(value_type = String)]
    pub refundable_amount: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InvoiceLookupOutput {
    pub status: String,
    pub data: InvoiceLookup,
}

// ==================== AUDIT LOG ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct AuditLog {
    pub id: i32,
    pub module: String,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<i32>,
    pub store_id: Option<i32>,
    pub user_id: i32,
    pub user_name: Option<String>,
    pub description: Option<String>,
    pub metadata: Option<serde_json::Value>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedAuditLogOutput {
    pub status: String,
    pub data: Vec<AuditLog>,
    pub pagination: PaginationMeta,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct ReturnQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    pub store_id: Option<i32>,

    /// PENDING | APPROVED | REJECTED
    pub status: Option<String>,

    /// Cari nomor retur / nomor invoice.
    #[serde(default)]
    pub search: String,

    /// Awal periode berdasarkan `created_at` (YYYY-MM-DD), inklusif.
    pub start_date: Option<NaiveDate>,

    /// Akhir periode berdasarkan `created_at` (YYYY-MM-DD), inklusif.
    pub end_date: Option<NaiveDate>,

    #[serde(default)]
    pub order_by: String,

    #[serde(default)]
    pub order_direction: String,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct AuditLogQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    /// Filter modul (mis. `RETURN`, `CASH`).
    pub module: Option<String>,

    /// Filter aksi (mis. `CREATE`, `APPROVE`).
    pub action: Option<String>,

    /// Filter entity (mis. `RETURN`, `ORDER`).
    pub entity_type: Option<String>,

    pub entity_id: Option<i32>,
    pub store_id: Option<i32>,
    pub user_id: Option<i32>,

    /// Awal periode berdasarkan `created_at` (YYYY-MM-DD), inklusif.
    pub start_date: Option<NaiveDate>,

    /// Akhir periode berdasarkan `created_at` (YYYY-MM-DD), inklusif.
    pub end_date: Option<NaiveDate>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== SUPPLIER ====================
//
// Master data supplier dimiliki OWNER, bukan per toko: satu daftar supplier
// dipakai oleh semua toko milik owner yang sama. `store_id` opsional hanya
// mencatat toko asal pendaftaran dan tidak menjadi batas akses.
//
// `owner_id` hanya boleh diisi SUPER_ADMIN untuk memilih tenant; OWNER selalu
// memakai identitas dari token (tidak dipercaya dari payload).

pub const MAX_PAYMENT_TERM_DAYS: i32 = 365;

// ==================== CREATE SUPPLIER DTO ====================

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateSupplierDto {
    /// Toko asal pendaftaran (opsional, harus dalam lingkup user).
    #[serde(default)]
    pub store_id: Option<i32>,

    /// Hanya untuk SUPER_ADMIN. Diabaikan untuk role lain.
    #[serde(default)]
    pub owner_id: Option<i32>,

    /// Kode supplier unik per owner, mis. `SUP-001`.
    #[validate(length(
        min = 1,
        max = 50,
        message = "Supplier code is required (max 50 characters)"
    ))]
    pub code: String,

    #[validate(length(
        min = 2,
        max = 150,
        message = "Supplier name must be between 2 and 150 characters"
    ))]
    pub name: String,

    #[serde(default)]
    #[validate(length(max = 150, message = "Contact person is too long"))]
    pub contact_person: Option<String>,

    #[serde(default)]
    #[validate(length(max = 30, message = "Phone is too long"))]
    pub phone: Option<String>,

    #[serde(default)]
    #[validate(email(message = "Invalid email format"))]
    pub email: Option<String>,

    #[serde(default)]
    pub address: Option<String>,

    #[serde(default)]
    #[validate(length(max = 100, message = "City is too long"))]
    pub city: Option<String>,

    #[serde(default)]
    #[validate(length(max = 50, message = "Tax number is too long"))]
    pub tax_number: Option<String>,

    /// Termin pembayaran (hari). Kosong = tunai.
    #[serde(default)]
    pub payment_term_days: Option<i32>,

    #[serde(default)]
    #[validate(length(max = 100, message = "Bank account is too long"))]
    pub bank_account: Option<String>,

    /// Default aktif bila tidak dikirim.
    #[serde(default)]
    pub is_active: Option<bool>,

    #[serde(default)]
    pub notes: Option<String>,
}

// ==================== UPDATE SUPPLIER DTO ====================
//
// Update parsial: field yang tidak dikirim bernilai `None` dan tidak diubah.
// Field teks yang dikirim `null` / string kosong akan dikosongkan.

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateSupplierDto {
    #[serde(default)]
    #[validate(length(
        min = 1,
        max = 50,
        message = "Supplier code is required (max 50 characters)"
    ))]
    pub code: Option<String>,

    #[serde(default)]
    #[validate(length(
        min = 2,
        max = 150,
        message = "Supplier name must be between 2 and 150 characters"
    ))]
    pub name: Option<String>,

    #[serde(default)]
    #[validate(length(max = 150, message = "Contact person is too long"))]
    pub contact_person: Option<Option<String>>,

    #[serde(default)]
    #[validate(length(max = 30, message = "Phone is too long"))]
    pub phone: Option<Option<String>>,

    #[serde(default)]
    #[validate(email(message = "Invalid email format"))]
    pub email: Option<Option<String>>,

    #[serde(default)]
    pub address: Option<Option<String>>,

    #[serde(default)]
    #[validate(length(max = 100, message = "City is too long"))]
    pub city: Option<Option<String>>,

    #[serde(default)]
    #[validate(length(max = 50, message = "Tax number is too long"))]
    pub tax_number: Option<Option<String>>,

    #[serde(default)]
    pub payment_term_days: Option<Option<i32>>,

    #[serde(default)]
    #[validate(length(max = 100, message = "Bank account is too long"))]
    pub bank_account: Option<Option<String>>,

    #[serde(default)]
    pub is_active: Option<bool>,

    #[serde(default)]
    pub notes: Option<Option<String>>,
}

// ==================== SUPPLIER RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Supplier {
    pub id: i32,
    pub owner_id: i32,
    pub store_id: Option<i32>,
    pub code: String,
    pub name: String,
    pub contact_person: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub city: Option<String>,
    pub tax_number: Option<String>,
    /// Termin pembayaran (hari). `None` = tunai.
    pub payment_term_days: Option<i32>,
    pub bank_account: Option<String>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_by: Option<i32>,
    pub created_at: String,
    pub updated_at: String,
}

// ==================== RESPONSE OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSupplierOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplier: Option<Supplier>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<Supplier>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

// ==================== SUMMARY ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct SupplierSummary {
    pub total: i64,
    pub active: i64,
    pub inactive: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SupplierSummaryOutput {
    pub status: String,
    pub data: SupplierSummary,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    /// Cari kode, nama, kontak, telepon, atau email.
    #[serde(default)]
    pub search: String,

    #[serde(default)]
    pub order_by: String,

    #[serde(default)]
    pub order_direction: String,

    /// Filter status aktif. `None` = semua.
    pub is_active: Option<bool>,

    /// Hanya efektif untuk SUPER_ADMIN.
    pub owner_id: Option<i32>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

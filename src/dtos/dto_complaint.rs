use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

// Nilai status/kategori/prioritas yang disimpan di database.
pub const COMPLAINT_STATUSES: [&str; 4] = ["OPEN", "IN_PROGRESS", "RESOLVED", "CLOSED"];
pub const COMPLAINT_CATEGORIES: [&str; 4] = ["TECHNICAL", "BILLING", "FEATURE", "OTHER"];
pub const COMPLAINT_PRIORITIES: [&str; 3] = ["LOW", "MEDIUM", "HIGH"];

// ==================== CREATE ====================

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
pub struct CreateComplaintDto {
    /// Toko terkait; kosongkan untuk pengaduan umum.
    pub store_id: Option<i32>,

    #[validate(length(
        min = 3,
        max = 200,
        message = "Subjek pengaduan harus antara 3 dan 200 karakter"
    ))]
    pub subject: String,

    /// TECHNICAL | BILLING | FEATURE | OTHER
    #[validate(length(min = 1, max = 30, message = "Kategori wajib dipilih"))]
    pub category: String,

    /// LOW | MEDIUM | HIGH. Default MEDIUM.
    #[serde(default)]
    pub priority: Option<String>,

    #[validate(length(
        min = 10,
        max = 5000,
        message = "Deskripsi pengaduan harus antara 10 dan 5000 karakter"
    ))]
    pub description: String,
}

// ==================== UPDATE (SUPER_ADMIN) ====================

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
pub struct UpdateComplaintDto {
    /// OPEN | IN_PROGRESS | RESOLVED | CLOSED
    #[validate(length(min = 1, max = 20, message = "Status wajib diisi"))]
    pub status: String,

    /// Tanggapan/penyelesaian untuk pelapor.
    #[serde(default)]
    #[validate(length(max = 5000, message = "Tanggapan maksimal 5000 karakter"))]
    pub admin_response: Option<String>,

    /// LOW | MEDIUM | HIGH. Kosongkan bila tidak diubah.
    #[serde(default)]
    pub priority: Option<String>,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ComplaintItem {
    pub id: i32,
    pub ticket_number: String,
    pub user_id: i32,
    pub user_name: String,
    pub user_email: String,
    /// Role pelapor: OWNER | MANAGER | CASHIER.
    pub user_role: String,
    pub store_id: Option<i32>,
    pub store_name: Option<String>,
    pub subject: String,
    /// TECHNICAL | BILLING | FEATURE | OTHER
    pub category: String,
    /// LOW | MEDIUM | HIGH
    pub priority: String,
    pub description: String,
    /// OPEN | IN_PROGRESS | RESOLVED | CLOSED
    pub status: String,
    pub admin_response: Option<String>,
    pub handled_by: Option<i32>,
    pub handled_by_name: Option<String>,
    pub handled_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<ComplaintItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<ComplaintItem>,
    pub pagination: PaginationMeta,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Clone, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    /// Cari nomor tiket, subjek, atau deskripsi.
    #[serde(default)]
    pub search: String,

    /// OPEN | IN_PROGRESS | RESOLVED | CLOSED
    pub status: Option<String>,

    /// TECHNICAL | BILLING | FEATURE | OTHER
    pub category: Option<String>,

    /// LOW | MEDIUM | HIGH
    pub priority: Option<String>,

    /// Filter toko tertentu (SUPER_ADMIN).
    pub store_id: Option<i32>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

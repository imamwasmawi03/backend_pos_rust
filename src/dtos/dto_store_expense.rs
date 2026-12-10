use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

// ==================== CREATE ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateStoreExpenseDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    /// Opsional: sesi kas yang membayar pengeluaran ini. Jika diisi, backend
    /// membuat transaksi kas bertipe `EXPENSE` dan mengurangi saldo kas.
    #[serde(default)]
    pub cash_session_id: Option<i32>,

    /// Tanggal pengeluaran (YYYY-MM-DD).
    pub expense_date: NaiveDate,

    #[validate(length(
        min = 1,
        max = 50,
        message = "Category must be between 1 and 50 characters"
    ))]
    pub category: String,

    #[validate(length(
        min = 1,
        max = 255,
        message = "Description must be between 1 and 255 characters"
    ))]
    pub description: String,

    /// Nominal pengeluaran, harus lebih besar dari 0.
    pub amount: Decimal,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Notes cannot exceed 1000 characters"))]
    pub notes: Option<String>,
}

// ==================== UPDATE ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateStoreExpenseDto {
    /// Opsional: sesi kas yang membayar pengeluaran ini. Kirim `null` untuk
    /// melepas tautan kas, atau ID sesi untuk menautkan/memindahkan.
    #[serde(default)]
    pub cash_session_id: Option<i32>,

    /// Tanggal pengeluaran (YYYY-MM-DD).
    pub expense_date: NaiveDate,

    #[validate(length(
        min = 1,
        max = 50,
        message = "Category must be between 1 and 50 characters"
    ))]
    pub category: String,

    #[validate(length(
        min = 1,
        max = 255,
        message = "Description must be between 1 and 255 characters"
    ))]
    pub description: String,

    /// Nominal pengeluaran, harus lebih besar dari 0.
    pub amount: Decimal,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Notes cannot exceed 1000 characters"))]
    pub notes: Option<String>,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = StoreExpense)]
pub struct StoreExpense {
    pub id: i32,
    pub store_id: i32,
    /// Sesi kas yang membayar pengeluaran ini, jika ada.
    pub cash_session_id: Option<i32>,
    /// Tanggal pengeluaran (YYYY-MM-DD).
    pub expense_date: String,
    pub category: String,
    pub description: String,
    #[schema(value_type = String)]
    pub amount: Decimal,
    pub notes: Option<String>,
    pub created_by: Option<i32>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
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

    pub store_id: Option<i32>,

    /// Filter kategori (mis. "Operasional").
    pub category: Option<String>,

    /// Awal periode (YYYY-MM-DD), inklusif.
    pub start_date: Option<NaiveDate>,

    /// Akhir periode (YYYY-MM-DD), inklusif.
    pub end_date: Option<NaiveDate>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct SummaryQueryParams {
    pub store_id: Option<i32>,

    /// Filter kategori (mis. "Operasional").
    pub category: Option<String>,

    /// Awal periode (YYYY-MM-DD), inklusif.
    pub start_date: Option<NaiveDate>,

    /// Akhir periode (YYYY-MM-DD), inklusif.
    pub end_date: Option<NaiveDate>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

// ==================== SUMMARY ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ExpenseCategorySummary {
    pub category: String,
    #[schema(value_type = String)]
    pub total_amount: Decimal,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExpenseSummary {
    #[schema(value_type = String)]
    pub total_amount: Decimal,
    pub total_count: i64,
    #[schema(value_type = String)]
    pub average_amount: Decimal,
    pub by_category: Vec<ExpenseCategorySummary>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = StoreExpenseSummaryOutput)]
pub struct SummaryOutput {
    pub status: String,
    pub data: ExpenseSummary,
}

// ==================== OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = StoreExpenseMessage)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = StoreExpenseUpdateOutput)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub expense: Option<StoreExpense>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = PaginatedStoreExpenseOutput)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<StoreExpense>,
    pub pagination: PaginationMeta,
}

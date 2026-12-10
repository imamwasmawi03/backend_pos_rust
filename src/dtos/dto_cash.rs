use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

pub use crate::dtos::dto_category::PaginationMeta;

/// Tipe transaksi kas yang boleh dibuat lewat API.
///
/// `CASH_SALE` hanya dibuat otomatis oleh checkout, bukan dari endpoint manual.
pub const MANUAL_CASH_TRANSACTION_TYPES: [&str; 3] = ["CASH_IN", "CASH_OUT", "REFUND"];

// ==================== OPEN SESSION ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct OpenCashSessionDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    /// Saldo awal kas fisik saat sesi dibuka.
    pub opening_cash: Decimal,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Notes cannot exceed 1000 characters"))]
    pub notes: Option<String>,
}

// ==================== CLOSE SESSION ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CloseCashSessionDto {
    /// Saldo kas fisik yang benar-benar dihitung saat menutup sesi.
    pub actual_cash: Decimal,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Notes cannot exceed 1000 characters"))]
    pub notes: Option<String>,
}

// ==================== CREATE TRANSACTION ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateCashTransactionDto {
    #[validate(range(min = 1, message = "session_id must be greater than 0"))]
    pub session_id: i32,

    /// `CASH_IN`, `CASH_OUT`, atau `REFUND`. Pengeluaran (`EXPENSE`) dibuat
    /// otomatis dari modul Store Expense agar tidak tercatat ganda.
    pub transaction_type: String,

    /// Nominal transaksi, harus lebih besar dari 0.
    pub amount: Decimal,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Description cannot exceed 1000 characters"))]
    pub description: Option<String>,

    /// Opsional: tipe referensi (mis. `ORDER`).
    #[serde(default)]
    #[validate(length(max = 30, message = "Reference type cannot exceed 30 characters"))]
    pub reference_type: Option<String>,

    /// Opsional: ID referensi (mis. order id).
    pub reference_id: Option<i32>,
}

// ==================== CASH REGISTER ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CashRegister {
    pub id: i32,
    pub store_id: i32,
    pub name: String,
    pub is_active: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RegisterListOutput {
    pub status: String,
    pub data: Vec<CashRegister>,
}

// ==================== CASH SESSION ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CashSession {
    pub id: i32,
    pub store_id: i32,
    pub cash_register_id: i32,
    pub cashier_id: i32,
    /// Nama kasir pemilik sesi (bila user ditemukan).
    pub cashier_name: Option<String>,
    /// `OPEN` atau `CLOSED`.
    pub status: String,

    #[schema(value_type = String)]
    pub opening_cash: Decimal,
    #[schema(value_type = String)]
    pub total_cash_sales: Decimal,
    #[schema(value_type = String)]
    pub total_cash_in: Decimal,
    #[schema(value_type = String)]
    pub total_cash_out: Decimal,
    #[schema(value_type = String)]
    pub total_expense: Decimal,
    #[schema(value_type = String)]
    pub total_refund: Decimal,

    #[schema(value_type = Option<String>)]
    pub expected_cash: Option<Decimal>,
    #[schema(value_type = Option<String>)]
    pub actual_cash: Option<Decimal>,
    #[schema(value_type = Option<String>)]
    pub cash_difference: Option<Decimal>,

    pub opened_at: String,
    pub closed_at: Option<String>,
    pub closed_by: Option<i32>,
    pub notes: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub transaction_count: i64,
}

// ==================== CASH TRANSACTION ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CashTransaction {
    pub id: i32,
    pub session_id: i32,
    pub store_id: i32,
    /// `CASH_SALE`, `CASH_IN`, `CASH_OUT`, `EXPENSE`, atau `REFUND`.
    pub transaction_type: String,
    #[schema(value_type = String)]
    pub amount: Decimal,
    pub description: Option<String>,
    pub reference_type: Option<String>,
    pub reference_id: Option<i32>,
    pub created_by: i32,
    pub created_by_name: Option<String>,
    pub created_at: Option<String>,
}

// ==================== SESSION REPORT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CashSessionReport {
    pub session_id: i32,
    pub store_id: i32,
    pub cashier_id: i32,
    pub cashier_name: Option<String>,
    pub status: String,
    pub opened_at: String,
    pub closed_at: Option<String>,

    #[schema(value_type = String)]
    pub opening_cash: Decimal,
    #[schema(value_type = String)]
    pub cash_sales: Decimal,
    #[schema(value_type = String)]
    pub cash_in: Decimal,
    #[schema(value_type = String)]
    pub cash_out: Decimal,
    #[schema(value_type = String)]
    pub expense: Decimal,
    #[schema(value_type = String)]
    pub refund: Decimal,
    #[schema(value_type = String)]
    pub expected_cash: Decimal,
    #[schema(value_type = Option<String>)]
    pub actual_cash: Option<Decimal>,
    #[schema(value_type = Option<String>)]
    pub cash_difference: Option<Decimal>,

    pub transaction_count: i64,
    pub transactions: Vec<CashTransaction>,
}

// ==================== STORE / OWNER REPORT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CashReportTotals {
    pub session_count: i64,
    #[schema(value_type = String)]
    pub opening_cash: Decimal,
    #[schema(value_type = String)]
    pub cash_sales: Decimal,
    #[schema(value_type = String)]
    pub cash_in: Decimal,
    #[schema(value_type = String)]
    pub cash_out: Decimal,
    #[schema(value_type = String)]
    pub expense: Decimal,
    #[schema(value_type = String)]
    pub refund: Decimal,
    #[schema(value_type = String)]
    pub expected_cash: Decimal,
    #[schema(value_type = String)]
    pub actual_cash: Decimal,
    #[schema(value_type = String)]
    pub cash_difference: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreCashReportRow {
    pub store_id: i32,
    pub store_name: String,
    pub session_count: i64,
    #[schema(value_type = String)]
    pub opening_cash: Decimal,
    #[schema(value_type = String)]
    pub cash_sales: Decimal,
    #[schema(value_type = String)]
    pub cash_in: Decimal,
    #[schema(value_type = String)]
    pub cash_out: Decimal,
    #[schema(value_type = String)]
    pub expense: Decimal,
    #[schema(value_type = String)]
    pub refund: Decimal,
    #[schema(value_type = String)]
    pub expected_cash: Decimal,
    #[schema(value_type = String)]
    pub actual_cash: Decimal,
    #[schema(value_type = String)]
    pub cash_difference: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreCashReport {
    pub totals: CashReportTotals,
    pub by_store: Vec<StoreCashReportRow>,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct SessionQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    pub store_id: Option<i32>,

    /// Filter kasir (hanya dihormati untuk OWNER/MANAGER).
    pub cashier_id: Option<i32>,

    /// `OPEN` atau `CLOSED`.
    pub status: Option<String>,

    /// Awal periode berdasarkan `opened_at` (YYYY-MM-DD), inklusif.
    pub start_date: Option<NaiveDate>,

    /// Akhir periode berdasarkan `opened_at` (YYYY-MM-DD), inklusif.
    pub end_date: Option<NaiveDate>,

    #[serde(default)]
    pub order_by: String,

    #[serde(default)]
    pub order_direction: String,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct TransactionQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    pub session_id: Option<i32>,
    pub store_id: Option<i32>,

    /// `CASH_SALE`, `CASH_IN`, `CASH_OUT`, `EXPENSE`, atau `REFUND`.
    pub transaction_type: Option<String>,

    /// Awal periode berdasarkan `created_at` (YYYY-MM-DD), inklusif.
    pub start_date: Option<NaiveDate>,

    /// Akhir periode berdasarkan `created_at` (YYYY-MM-DD), inklusif.
    pub end_date: Option<NaiveDate>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct ActiveSessionQuery {
    pub store_id: i32,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct ReportQueryParams {
    pub store_id: Option<i32>,

    /// Awal periode berdasarkan `opened_at` (YYYY-MM-DD), inklusif.
    pub start_date: Option<NaiveDate>,

    /// Akhir periode berdasarkan `opened_at` (YYYY-MM-DD), inklusif.
    pub end_date: Option<NaiveDate>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

// ==================== OUTPUTS ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<CashSession>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActiveSessionOutput {
    pub status: String,
    pub data: Option<CashSession>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TransactionOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction: Option<CashTransaction>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedSessionsOutput {
    pub status: String,
    pub data: Vec<CashSession>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedTransactionsOutput {
    pub status: String,
    pub data: Vec<CashTransaction>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionReportOutput {
    pub status: String,
    pub data: CashSessionReport,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreReportOutput {
    pub status: String,
    pub data: StoreCashReport,
}

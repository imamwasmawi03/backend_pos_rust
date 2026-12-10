use chrono::{DateTime, FixedOffset, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== CREATE DEBT DTO ====================

/// Membuat catatan hutang pelanggan (piutang/kasbon).
///
/// `principal_amount` adalah total nilai hutang. `initial_payment` opsional
/// untuk langsung mencatat pembayaran/cicilan pertama saat hutang dibuat
/// (mis. kasbon dengan DP).
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateDebtDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    #[validate(range(min = 1, message = "customer_id must be greater than 0"))]
    pub customer_id: i32,

    /// Invoice/POS order asal hutang (opsional). Bila diisi, harus berada di
    /// toko dan pelanggan yang sama.
    #[serde(default)]
    pub order_id: Option<i32>,

    /// Total nilai hutang (harus > 0). Divalidasi di service.
    pub principal_amount: Decimal,

    #[serde(default)]
    pub due_date: Option<NaiveDate>,

    /// Rencana jumlah cicilan (opsional, informasi).
    #[serde(default)]
    pub installment_count: Option<i32>,

    /// Rencana nominal per cicilan (opsional, informasi).
    #[serde(default)]
    pub installment_amount: Option<Decimal>,

    #[serde(default)]
    pub note: Option<String>,

    /// Pembayaran awal (opsional) yang dicatat bersamaan saat hutang dibuat.
    #[serde(default)]
    pub initial_payment: Option<Decimal>,

    /// Metode pembayaran untuk `initial_payment`.
    #[serde(default)]
    pub payment_method_id: Option<String>,
}

// ==================== UPDATE DEBT DTO ====================

/// Ubah rencana cicilan / jatuh tempo / catatan. Semua field opsional
/// (field yang `None` tidak diubah).
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateDebtDto {
    #[serde(default)]
    pub due_date: Option<NaiveDate>,

    #[serde(default)]
    pub installment_count: Option<i32>,

    #[serde(default)]
    pub installment_amount: Option<Decimal>,

    #[serde(default)]
    pub note: Option<String>,

    /// Satu-satunya perubahan status yang diizinkan: `CANCELLED`.
    #[serde(default)]
    pub status: Option<String>,
}

// ==================== CREATE DEBT PAYMENT DTO ====================

/// Mencatat pembayaran/cicilan hutang.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateDebtPaymentDto {
    /// Nominal pembayaran/cicilan (harus > 0). Divalidasi di service.
    pub amount: Decimal,

    /// Metode pembayaran (default `CASH`).
    #[serde(default)]
    pub payment_method_id: Option<String>,

    #[serde(default)]
    pub reference_number: Option<String>,

    #[serde(default)]
    pub note: Option<String>,

    /// Waktu pembayaran; default sekarang.
    #[serde(default)]
    pub paid_at: Option<DateTime<FixedOffset>>,
}

// ==================== DEBT RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Debt {
    pub id: i32,
    pub store_id: i32,
    pub owner_id: Option<i32>,
    pub customer_id: i32,
    pub customer_name: String,
    pub customer_phone: Option<String>,
    pub order_id: Option<i32>,
    pub debt_number: String,
    pub principal_amount: Decimal,
    pub paid_amount: Decimal,
    pub remaining_amount: Decimal,
    /// `UNPAID` | `PARTIAL` | `PAID` | `CANCELLED`.
    pub status: String,
    pub due_date: Option<String>,
    pub installment_count: Option<i32>,
    pub installment_amount: Option<Decimal>,
    pub note: Option<String>,
    pub created_by: i32,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

// ==================== DEBT PAYMENT RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct DebtPayment {
    pub id: i32,
    pub debt_id: i32,
    pub store_id: i32,
    pub amount: Decimal,
    pub payment_method_id: String,
    pub reference_number: Option<String>,
    pub note: Option<String>,
    pub paid_at: Option<String>,
    pub created_by: i32,
    pub created_at: Option<String>,
}

// ==================== DEBT DETAIL ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct DebtDetail {
    pub debt: Debt,
    pub payments: Vec<DebtPayment>,
    /// Jumlah cicilan yang sudah dibayar (jumlah baris pembayaran).
    pub paid_installments: usize,
    /// Sisa cicilan bila rencana `installment_count` diisi.
    pub remaining_installments: Option<i32>,
    /// Hutang melewati `due_date` dan belum lunas.
    pub is_overdue: bool,
}

// ==================== DEBT SUMMARY ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct DebtSummary {
    pub total_debts: i64,
    pub total_principal: Decimal,
    pub total_paid: Decimal,
    pub total_remaining: Decimal,
    pub unpaid_count: i64,
    pub partial_count: i64,
    pub paid_count: i64,
    pub cancelled_count: i64,
    pub overdue_count: i64,
}

// ==================== RESPONSE OUTPUT ====================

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
    pub debt: Option<Debt>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseDetailOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<DebtDetail>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponsePaymentOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<DebtPayment>,

    /// Ringkasan hutang setelah pembayaran dicatat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debt: Option<Debt>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSummaryOutput {
    pub status: String,
    pub message: String,
    pub data: DebtSummary,
}

// ==================== PAGINATION ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<Debt>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedPaymentOutput {
    pub status: String,
    pub data: Vec<DebtPayment>,
    pub pagination: PaginationMeta,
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

    /// Filter berdasarkan toko (wajib dalam cakupan user).
    pub store_id: Option<i32>,

    /// Filter hutang satu pelanggan.
    pub customer_id: Option<i32>,

    /// `UNPAID` | `PARTIAL` | `PAID` | `CANCELLED`.
    pub status: Option<String>,

    /// Hanya hutang yang melewati jatuh tempo dan belum lunas.
    pub overdue_only: Option<bool>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct PaymentQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct SummaryQueryParams {
    /// Filter ringkasan untuk satu toko (wajib dalam cakupan user).
    pub store_id: Option<i32>,
}

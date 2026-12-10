use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

// ==================== QUERY PARAMS ====================

/// Filter laporan. Bila tanggal kosong, default N hari terakhir (lihat `days`).
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SummaryParams {
    /// Kosongkan untuk semua toko
    pub store_id: Option<i32>,
    /// Format YYYY-MM-DD
    #[param(value_type = Option<String>, format = Date)]
    pub start_date: Option<NaiveDate>,
    /// Format YYYY-MM-DD, tanggal ini ikut dihitung
    #[param(value_type = Option<String>, format = Date)]
    pub end_date: Option<NaiveDate>,
    /// Dipakai bila start_date/end_date kosong (default 7, maks 366)
    pub days: Option<i64>,
}

/// Filter tabel transaksi + pagination.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TransactionsParams {
    /// Kosongkan untuk semua toko
    pub store_id: Option<i32>,
    /// Format YYYY-MM-DD
    #[param(value_type = Option<String>, format = Date)]
    pub start_date: Option<NaiveDate>,
    /// Format YYYY-MM-DD, tanggal ini ikut dihitung
    #[param(value_type = Option<String>, format = Date)]
    pub end_date: Option<NaiveDate>,
    /// Dipakai bila start_date/end_date kosong (default 7, maks 366)
    pub days: Option<i64>,
    /// Cari no. transaksi atau nama pelanggan
    #[serde(default)]
    pub search: String,
    /// Filter kode metode pembayaran (mis. CASH, QRIS). Kosong = semua
    pub payment_method_id: Option<String>,
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    8
}

// ==================== SUMMARY ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ReportSummary {
    #[schema(value_type = String)]
    pub total_sales: Decimal,
    pub total_transactions: i64,
    /// Rata-rata nilai per transaksi
    #[schema(value_type = String)]
    pub average_transaction: Decimal,
    pub products_sold: i64,

    // Periode pembanding (durasi sama, tepat sebelum periode ini)
    pub sales_change_percentage: Option<f64>,
    pub transactions_change_percentage: Option<f64>,
    pub average_change_percentage: Option<f64>,
    pub products_change_percentage: Option<f64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DailyReportPoint {
    /// Format YYYY-MM-DD waktu toko (WIB)
    pub date: String,
    #[schema(value_type = String)]
    pub total_sales: Decimal,
    pub total_orders: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TopProduct {
    pub product_id: i32,
    pub product_name: String,
    pub qty: i64,
    #[schema(value_type = String)]
    pub revenue: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CategoryBreakdown {
    pub category_id: Option<i32>,
    pub category_name: String,
    #[schema(value_type = String)]
    pub revenue: Decimal,
    pub quantity: i64,
    /// Persen dari total pendapatan periode
    pub percentage: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaymentMethodBreakdown {
    /// Kode metode (mis. CASH, QRIS)
    pub payment_method_id: String,
    /// Nama tampilan dari tabel payment_methods (fallback ke kode)
    pub payment_method_name: String,
    #[schema(value_type = String)]
    pub revenue: Decimal,
    pub transactions: i64,
    /// Persen dari total pendapatan periode
    pub percentage: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReportResult {
    /// Tanggal awal periode (YYYY-MM-DD)
    pub start_date: String,
    /// Tanggal akhir periode, inklusif (YYYY-MM-DD)
    pub end_date: String,
    pub summary: ReportSummary,
    pub daily: Vec<DailyReportPoint>,
    pub top_products: Vec<TopProduct>,
    pub categories: Vec<CategoryBreakdown>,
    pub payment_methods: Vec<PaymentMethodBreakdown>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseReport {
    pub status: String,
    pub message: String,
    pub data: Option<ReportResult>,
}

// ==================== TRANSACTIONS ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct TransactionLine {
    pub product_id: i32,
    pub product_name: String,
    pub qty: i32,
    #[schema(value_type = String)]
    pub price: Decimal,
    #[schema(value_type = String)]
    pub subtotal: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReportTransaction {
    pub id: i32,
    pub order_number: String,
    pub created_at: Option<String>,
    pub store_id: i32,
    /// Nama pelanggan (dari `orders.shipping_name`)
    pub customer: String,
    pub payment_method_id: String,
    pub payment_method_name: String,
    pub status: String,
    pub payment_status: String,
    #[schema(value_type = String)]
    pub total: Decimal,
    pub items: Vec<TransactionLine>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseTransactions {
    pub status: String,
    pub message: String,
    pub data: Vec<ReportTransaction>,
    pub pagination: PaginationMeta,
}

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

// ==================== QUERY PARAMS ====================

/// Filter laporan konsolidasi owner.
///
/// `store_id` kosong = seluruh toko milik owner. Bila tanggal kosong, dipakai
/// `days` hari terakhir (default 7, maks 366).
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct OwnerReportParams {
    /// Kosongkan untuk seluruh toko milik owner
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

/// Filter valuasi stok (snapshot saat ini, bukan per periode).
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct InventoryValuationParams {
    /// Kosongkan untuk seluruh toko milik owner
    pub store_id: Option<i32>,
}

// ==================== SALES PER STORE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreSalesRow {
    pub store_id: i32,
    pub store_name: String,
    #[schema(value_type = String)]
    pub gross_sales: Decimal,
    #[schema(value_type = String)]
    pub returns_amount: Decimal,
    #[schema(value_type = String)]
    pub net_sales: Decimal,
    pub transactions: i64,
    pub items_sold: i64,
    #[schema(value_type = String)]
    pub cogs: Decimal,
    #[schema(value_type = String)]
    pub gross_profit: Decimal,
    #[schema(value_type = String)]
    pub expenses: Decimal,
    #[schema(value_type = String)]
    pub net_profit: Decimal,
    /// Persen kontribusi terhadap penjualan bruto seluruh toko
    pub sales_percentage: f64,
}

// ==================== CONSOLIDATED & P&L ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ConsolidatedTotals {
    #[schema(value_type = String)]
    pub gross_sales: Decimal,
    #[schema(value_type = String)]
    pub returns_amount: Decimal,
    #[schema(value_type = String)]
    pub net_sales: Decimal,
    pub transactions: i64,
    pub items_sold: i64,
    pub store_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProfitLoss {
    /// Penjualan bruto (order lunas, tidak dibatalkan)
    #[schema(value_type = String)]
    pub gross_sales: Decimal,
    /// Nilai retur yang disetujui pada periode
    #[schema(value_type = String)]
    pub returns_amount: Decimal,
    /// Penjualan bersih = bruto - retur
    #[schema(value_type = String)]
    pub net_sales: Decimal,
    /// Harga pokok penjualan (HPP) = qty terjual x harga beli
    #[schema(value_type = String)]
    pub cogs: Decimal,
    /// Laba kotor = penjualan bersih - HPP
    #[schema(value_type = String)]
    pub gross_profit: Decimal,
    /// Margin laba kotor (%)
    pub gross_margin_percent: f64,
    /// Beban operasional dari pengeluaran toko
    #[schema(value_type = String)]
    pub expenses: Decimal,
    /// Laba bersih = laba kotor - beban
    #[schema(value_type = String)]
    pub net_profit: Decimal,
    /// Margin laba bersih (%)
    pub net_margin_percent: f64,
}

// ==================== PAYMENT METHODS ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct OwnerPaymentMethodRow {
    pub payment_method_id: String,
    pub payment_method_name: String,
    #[schema(value_type = String)]
    pub revenue: Decimal,
    pub transactions: i64,
    pub percentage: f64,
}

// ==================== BEST SELLING PRODUCTS ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct OwnerBestProductRow {
    pub product_id: i32,
    pub product_name: String,
    pub qty: i64,
    #[schema(value_type = String)]
    pub revenue: Decimal,
    #[schema(value_type = String)]
    pub cogs: Decimal,
    #[schema(value_type = String)]
    pub gross_profit: Decimal,
}

// ==================== SALES PER CASHIER ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CashierSalesRow {
    pub user_id: i32,
    pub full_name: String,
    pub transactions: i64,
    #[schema(value_type = String)]
    pub revenue: Decimal,
    #[schema(value_type = String)]
    pub average_transaction: Decimal,
}

// ==================== CASH FLOW ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CashFlow {
    /// Saldo awal kas dari sesi kas yang dibuka pada periode
    #[schema(value_type = String)]
    pub opening: Decimal,
    /// Penjualan tunai (CASH_SALE)
    #[schema(value_type = String)]
    pub cash_sales: Decimal,
    /// Kas masuk manual (CASH_IN)
    #[schema(value_type = String)]
    pub cash_in: Decimal,
    /// Kas keluar manual (CASH_OUT)
    #[schema(value_type = String)]
    pub cash_out: Decimal,
    /// Beban kas (EXPENSE)
    #[schema(value_type = String)]
    pub expense: Decimal,
    /// Refund kas ke pelanggan (REFUND)
    #[schema(value_type = String)]
    pub refund: Decimal,
    /// Arus kas bersih = opening + penjualan tunai + masuk - keluar - beban - refund
    #[schema(value_type = String)]
    pub net_cash_flow: Decimal,
}

// ==================== DAILY ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct OwnerDailyPoint {
    /// Format YYYY-MM-DD (WIB)
    pub date: String,
    #[schema(value_type = String)]
    pub gross_sales: Decimal,
    #[schema(value_type = String)]
    pub net_sales: Decimal,
    pub transactions: i64,
}

// ==================== RESULT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct OwnerReportResult {
    pub start_date: String,
    pub end_date: String,
    /// true bila mencakup lebih dari satu toko (laporan konsolidasi)
    pub consolidated: bool,
    pub totals: ConsolidatedTotals,
    pub profit_loss: ProfitLoss,
    pub stores: Vec<StoreSalesRow>,
    pub payment_methods: Vec<OwnerPaymentMethodRow>,
    pub best_products: Vec<OwnerBestProductRow>,
    pub cashiers: Vec<CashierSalesRow>,
    pub cash_flow: CashFlow,
    pub daily: Vec<OwnerDailyPoint>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOwnerReport {
    pub status: String,
    pub message: String,
    pub data: Option<OwnerReportResult>,
}

// ==================== INVENTORY VALUATION ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreInventoryRow {
    pub store_id: i32,
    pub store_name: String,
    pub sku_count: i64,
    /// Stok tersedia (siap jual)
    pub available_stock: i64,
    pub quarantine_stock: i64,
    pub damaged_stock: i64,
    /// Nilai stok berdasarkan harga beli
    #[schema(value_type = String)]
    pub cost_value: Decimal,
    /// Nilai stok berdasarkan harga jual
    #[schema(value_type = String)]
    pub retail_value: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InventoryValuation {
    /// Tanggal snapshot (YYYY-MM-DD, WIB)
    pub as_of: String,
    pub sku_count: i64,
    pub available_stock: i64,
    pub quarantine_stock: i64,
    pub damaged_stock: i64,
    #[schema(value_type = String)]
    pub cost_value: Decimal,
    #[schema(value_type = String)]
    pub retail_value: Decimal,
    /// Potensi laba = nilai jual - nilai beli
    #[schema(value_type = String)]
    pub potential_profit: Decimal,
    pub stores: Vec<StoreInventoryRow>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseInventoryValuation {
    pub status: String,
    pub message: String,
    pub data: Option<InventoryValuation>,
}

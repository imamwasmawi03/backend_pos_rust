use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

// ==================== QUERY PARAMS ====================

/// Filter tanggal. `start_date` dan `end_date` harus dikirim berpasangan.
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
}

/// Filter tanggal untuk chart harian. Bila kosong, default 7 hari terakhir.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SalesTrendParams {
    /// Kosongkan untuk semua toko
    pub store_id: Option<i32>,
    /// Format YYYY-MM-DD
    #[param(value_type = Option<String>, format = Date)]
    pub start_date: Option<NaiveDate>,
    /// Format YYYY-MM-DD, tanggal ini ikut dihitung
    #[param(value_type = Option<String>, format = Date)]
    pub end_date: Option<NaiveDate>,
}

// ==================== SUMMARY ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreContribution {
    pub store_id: i32,
    pub store_name: String,
    #[schema(value_type = String)]
    pub total_sales: Decimal,
    /// Persen dari penjualan semua toko
    pub percentage: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardSummary {
    /// Total penjualan sesuai filter (store_id & tanggal)
    #[schema(value_type = String)]
    pub total_sales: Decimal,
    pub total_orders: i64,
    pub products_sold: i64,
    /// Jumlah toko aktif (mengikuti filter store_id)
    pub total_stores: i64,
    /// Total penjualan semua toko (tidak difilter store) dalam juta Rupiah
    pub total_sales_all_stores_million: f64,
    /// Persentase pertumbuhan penjualan dibanding periode sebelumnya (null bila tidak ada data pembanding)
    pub sales_change_percentage: Option<f64>,
    /// Persentase pertumbuhan total order dibanding periode sebelumnya
    pub orders_change_percentage: Option<f64>,
    /// Persentase pertumbuhan produk terjual dibanding periode sebelumnya
    pub products_change_percentage: Option<f64>,
    pub store_contributions: Vec<StoreContribution>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSummary {
    pub status: String,
    pub message: String,
    pub data: Option<DashboardSummary>,
}

// ==================== STORE PERFORMANCE (TABLE) ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StorePerformance {
    pub store_id: i32,
    pub store_name: String,
    pub address: String,
    pub owner_id: i32,
    /// Manager toko (bila ada)
    pub manager: Option<String>,
    pub total_orders: i64,
    pub products_sold: i64,
    #[schema(value_type = String)]
    pub total_sales: Decimal,
    /// Persen kontribusi dari total penjualan semua toko
    pub percentage: f64,
    /// Rata-rata nilai per order
    #[schema(value_type = String)]
    pub average_order_value: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseStorePerformance {
    pub status: String,
    pub message: String,
    pub data: Option<Vec<StorePerformance>>,
}

// ==================== SALES TREND (CHART) ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct DailySalesPoint {
    /// Format YYYY-MM-DD waktu toko (WIB)
    pub date: String,
    /// Label singkat (Sen, Sel, Rab, ...)
    pub day: String,
    #[schema(value_type = String)]
    pub total_sales: Decimal,
    pub total_orders: i64,
    /// Penjualan dalam juta Rupiah untuk chart
    pub sales_million: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SalesTrend {
    pub start_date: String,
    pub end_date: String,
    pub points: Vec<DailySalesPoint>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSalesTrend {
    pub status: String,
    pub message: String,
    pub data: Option<SalesTrend>,
}

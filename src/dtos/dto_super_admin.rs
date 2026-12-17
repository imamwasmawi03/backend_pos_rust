//! Data khusus dashboard SUPER_ADMIN: ringkasan platform, daftar pendaftar
//! (akun OWNER yang mendaftar), dan daftar toko terdaftar lintas tenant.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

// ==================== ITEMS ====================

/// Satu akun pendaftar (role OWNER) beserta jumlah toko miliknya.
#[derive(Debug, Serialize, ToSchema)]
pub struct RegistrantItem {
    pub id: i32,
    pub full_name: String,
    pub email: String,
    /// Status akun: `PENDING`, `ACTIVE`, atau `INACTIVE`.
    pub status: String,
    pub store_count: i64,
    pub created_at: String,
}

/// Satu toko terdaftar beserta identitas pemiliknya.
#[derive(Debug, Serialize, ToSchema)]
pub struct RegisteredStoreItem {
    pub id: i32,
    pub name_store: String,
    pub addres_store: String,
    pub number_store: String,
    pub owner_id: i32,
    pub owner_name: String,
    pub owner_email: String,
    /// Status akun pemilik toko.
    pub owner_status: String,
    pub created_at: Option<String>,
}

/// Satu owner yang pernah/masih berlangganan, berdasarkan tagihan terbarunya.
#[derive(Debug, Serialize, ToSchema)]
pub struct SubscriberItem {
    /// ID tagihan langganan terbaru (dipakai untuk konfirmasi pembayaran).
    pub subscription_id: i32,
    pub owner_id: i32,
    pub owner_name: String,
    pub owner_email: String,
    /// Status akun pemilik: `PENDING`, `ACTIVE`, atau `INACTIVE`.
    pub owner_status: String,
    pub store_count: i64,
    pub invoice_number: String,
    pub plan_name: String,
    /// `bulanan` atau `tahunan`
    pub billing_cycle: String,
    /// `PAID` atau `PENDING`
    pub payment_status: String,
    /// Total tagihan terbaru (termasuk pajak), Rupiah.
    pub total_amount: i64,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    /// Sisa hari masa aktif (0 bila sudah berakhir).
    pub days_left: i64,
    /// Lunas dan masa aktif belum berakhir.
    pub is_active: bool,
    pub subscribed_at: String,
}

/// Ringkasan platform untuk dashboard SUPER_ADMIN.
#[derive(Debug, Serialize, ToSchema)]
pub struct Summary {
    /// Jumlah akun OWNER (pendaftar).
    pub total_registrants: i64,
    /// Pendaftar yang emailnya belum diverifikasi.
    pub pending_registrants: i64,
    pub total_stores: i64,
    /// Tagihan langganan lunas yang masa aktifnya masih berjalan.
    pub active_subscriptions: i64,
    /// Total nilai tagihan lunas (Rupiah).
    pub total_revenue: i64,
    pub recent_registrants: Vec<RegistrantItem>,
    pub recent_stores: Vec<RegisteredStoreItem>,
}

// ==================== PAGINATION ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct SuperAdminPaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

// ==================== RESPONSES ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSummary {
    pub status: String,
    pub message: String,
    pub data: Summary,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseRegistrants {
    pub status: String,
    pub data: Vec<RegistrantItem>,
    pub pagination: SuperAdminPaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseStores {
    pub status: String,
    pub data: Vec<RegisteredStoreItem>,
    pub pagination: SuperAdminPaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSubscribers {
    pub status: String,
    pub message: String,
    pub data: Vec<SubscriberItem>,
    pub pagination: SuperAdminPaginationMeta,
}

// ==================== TRANSACTION OVERVIEW ====================

/// Satu transaksi terbaru lintas toko.
#[derive(Debug, Serialize, ToSchema)]
pub struct GlobalTransactionItem {
    pub id: i32,
    pub order_number: String,
    pub store_id: i32,
    pub store_name: String,
    pub total: i64,
    /// `COMPLETED`, `CANCELLED`, dll.
    pub status: String,
    /// `PAID` atau `PENDING`
    pub payment_status: String,
    pub created_at: Option<String>,
}

/// Total transaksi & pendapatan per toko.
#[derive(Debug, Serialize, ToSchema)]
pub struct StoreTransactionTotal {
    pub store_id: i32,
    pub store_name: String,
    pub transactions: i64,
    pub revenue: i64,
}

/// Satu titik tren transaksi harian (7 hari terakhir, WIB).
#[derive(Debug, Serialize, ToSchema)]
pub struct DailyTransactionPoint {
    /// Format YYYY-MM-DD (WIB)
    pub date: String,
    pub transactions: i64,
    pub revenue: i64,
}

/// Ringkasan transaksi global seluruh toko.
#[derive(Debug, Serialize, ToSchema)]
pub struct TransactionOverview {
    pub total_transactions: i64,
    /// Transaksi lunas dan tidak dibatalkan.
    pub paid_transactions: i64,
    /// Belum lunas dan tidak dibatalkan.
    pub pending_transactions: i64,
    pub cancelled_transactions: i64,
    /// Total nilai transaksi lunas (Rupiah).
    pub total_revenue: i64,
    pub products_sold: i64,
    /// Rata-rata nilai per transaksi lunas (Rupiah).
    pub average_order_value: i64,
    pub today_transactions: i64,
    pub today_revenue: i64,
    /// Toko yang punya minimal satu transaksi lunas.
    pub active_stores: i64,
    pub recent_transactions: Vec<GlobalTransactionItem>,
    pub store_totals: Vec<StoreTransactionTotal>,
    pub daily_trend: Vec<DailyTransactionPoint>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseTransactionOverview {
    pub status: String,
    pub message: String,
    pub data: TransactionOverview,
}

// ==================== SYSTEM MONITORING ====================

/// Status satu komponen sistem.
#[derive(Debug, Serialize, ToSchema)]
pub struct ComponentStatus {
    /// `online`, `degraded`, atau `offline`.
    pub status: String,
    /// Waktu respons pengecekan (ms), bila relevan.
    pub latency_ms: Option<i64>,
    /// Keterangan tambahan yang aman ditampilkan.
    pub detail: Option<String>,
}

/// Satu baris error sistem dari log aplikasi.
#[derive(Debug, Serialize, ToSchema)]
pub struct SystemErrorItem {
    pub timestamp: Option<String>,
    pub message: String,
}

/// Status server, API, database, Redis, dan error sistem.
#[derive(Debug, Serialize, ToSchema)]
pub struct SystemMonitoring {
    pub server: ComponentStatus,
    pub api: ComponentStatus,
    pub database: ComponentStatus,
    pub redis: ComponentStatus,
    pub version: String,
    pub environment: String,
    pub uptime_seconds: i64,
    pub started_at: String,
    pub current_time: String,
    /// Jumlah baris ERROR pada log hari ini.
    pub error_count_today: i64,
    /// Error terbaru dari log aplikasi (terlama -> terbaru).
    pub recent_errors: Vec<SystemErrorItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSystemMonitoring {
    pub status: String,
    pub message: String,
    pub data: SystemMonitoring,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct RegistrantQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default)]
    pub search: String,
    /// Filter status akun, mis. `PENDING` atau `ACTIVE`.
    pub status: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct StoreQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default)]
    pub search: String,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct SubscriberQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    /// Cari nama/email pemilik, nomor invoice, atau nama paket.
    #[serde(default)]
    pub search: String,
    /// `ACTIVE` (masih berlangganan) atau `EXPIRED` (sudah berakhir).
    pub status: Option<String>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

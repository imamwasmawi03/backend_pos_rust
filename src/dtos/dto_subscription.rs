use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

// ==================== REQUEST ====================

/// Pilih / ganti paket langganan.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct SubscribeDto {
    /// Kode paket, mis. `starter`, `business`, `enterprise`
    #[validate(length(min = 1, message = "Paket wajib dipilih"))]
    pub plan_id: String,
    /// `bulanan` atau `tahunan`
    #[validate(length(min = 1, message = "Periode wajib dipilih"))]
    pub billing_cycle: String,
    /// `QRIS`, `Transfer Bank`, atau `Kartu`
    #[validate(length(min = 1, message = "Metode pembayaran wajib dipilih"))]
    pub payment_method: String,
}

// ==================== RESPONSE ====================

/// Satu paket langganan.
#[derive(Debug, Serialize, ToSchema)]
pub struct PlanItem {
    /// Kode paket (juga dipakai frontend sebagai `id`)
    pub id: String,
    pub name: String,
    pub description: String,
    /// Harga per bulan (sebelum diskon tahunan), dalam Rupiah
    pub monthly: i64,
    /// Diskon bila dibayar per tahun (persen)
    pub yearly_discount_percent: i32,
    pub popular: bool,
    pub max_stores: Option<i32>,
    pub max_employees: Option<i32>,
    pub features: Vec<String>,
}

/// Paket aktif milik owner.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActiveSubscription {
    /// Kode paket
    pub plan_id: String,
    pub plan_name: String,
    /// `bulanan` atau `tahunan`
    pub billing_cycle: String,
    /// Berlaku sampai (RFC3339 / waktu toko, WIB)
    pub period_end: String,
    /// Sisa hari (tidak pernah negatif)
    pub days_left: i64,
    /// Total hari dalam siklus ini (30 atau 365)
    pub period_days: i64,
}

/// Satu baris riwayat tagihan.
#[derive(Debug, Serialize, ToSchema)]
pub struct InvoiceItem {
    /// ID tagihan langganan (dipakai SUPER_ADMIN untuk konfirmasi pembayaran).
    pub id: i32,
    pub invoice_number: String,
    /// Tanggal tagihan (YYYY-MM-DD)
    pub date: String,
    pub plan_name: String,
    pub billing_cycle: String,
    pub base_amount: i64,
    pub tax_amount: i64,
    pub total_amount: i64,
    /// `PAID`, `PENDING`, atau `CANCELLED`
    pub payment_status: String,
}

/// Ringkasan langganan owner: paket aktif + riwayat tagihan.
#[derive(Debug, Serialize, ToSchema)]
pub struct SubscriptionOverview {
    pub current: Option<ActiveSubscription>,
    pub invoices: Vec<InvoiceItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponsePlans {
    pub status: String,
    pub message: String,
    pub data: Vec<PlanItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOverview {
    pub status: String,
    pub message: String,
    pub data: Option<SubscriptionOverview>,
}

/// Hasil transaksi langganan (paket baru + tagihan yang dibuat).
#[derive(Debug, Serialize, ToSchema)]
pub struct SubscribeResult {
    /// Paket aktif saat ini; `null` bila tagihan baru belum dibayar/dikonfirmasi.
    pub current: Option<ActiveSubscription>,
    pub invoice: InvoiceItem,
    /// Ringkasan lengkap setelah transaksi
    pub overview: SubscriptionOverview,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSubscribe {
    pub status: String,
    pub message: String,
    pub data: Option<SubscribeResult>,
}

/// Hasil konfirmasi pembayaran tagihan langganan oleh SUPER_ADMIN.
#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseConfirmSubscription {
    pub status: String,
    pub message: String,
    /// Paket yang aktif setelah pembayaran dikonfirmasi.
    pub data: Option<ActiveSubscription>,
}

// ==================== ADMIN (SUPER_ADMIN) ====================
//
// Paket langganan dikelola oleh SUPER_ADMIN: harga dapat diubah kapan saja
// dan daftar fitur dapat ditambah/dikurangi tanpa migration.

/// Satu paket langganan dari sisi admin (termasuk paket non-aktif).
#[derive(Debug, Serialize, ToSchema)]
pub struct AdminPlanItem {
    pub id: i32,
    pub code: String,
    pub name: String,
    pub description: String,
    /// Harga per bulan (sebelum diskon tahunan), dalam Rupiah
    pub monthly: i64,
    pub yearly_discount_percent: i32,
    pub popular: bool,
    pub max_stores: Option<i32>,
    pub max_employees: Option<i32>,
    pub features: Vec<String>,
    pub sort_order: i32,
    pub is_active: bool,
}

fn default_true() -> bool {
    true
}

/// Buat paket langganan baru.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreatePlanDto {
    /// Kode unik paket, mis. `starter`, `business`, `enterprise`.
    #[validate(length(min = 2, max = 50, message = "Kode paket harus 2-50 karakter"))]
    pub code: String,
    #[validate(length(
        min = 1,
        max = 100,
        message = "Nama paket wajib diisi (maksimal 100 karakter)"
    ))]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Harga per bulan (Rupiah). Boleh 0 untuk paket gratis.
    #[validate(range(min = 0, message = "Harga tidak boleh negatif"))]
    pub monthly: i64,
    /// Diskon bila dibayar per tahun (persen).
    #[serde(default)]
    #[validate(range(min = 0, max = 100, message = "Diskon tahunan harus 0-100"))]
    pub yearly_discount_percent: i32,
    /// Daftar fitur yang ditampilkan ke calon pelanggan.
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub max_stores: Option<i32>,
    #[serde(default)]
    pub max_employees: Option<i32>,
    #[serde(default)]
    pub popular: bool,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

/// Perbarui paket langganan. Kode paket tidak diubah agar referensi aman.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdatePlanDto {
    #[validate(length(
        min = 1,
        max = 100,
        message = "Nama paket wajib diisi (maksimal 100 karakter)"
    ))]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[validate(range(min = 0, message = "Harga tidak boleh negatif"))]
    pub monthly: i64,
    #[validate(range(min = 0, max = 100, message = "Diskon tahunan harus 0-100"))]
    pub yearly_discount_percent: i32,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub max_stores: Option<i32>,
    #[serde(default)]
    pub max_employees: Option<i32>,
    #[serde(default)]
    pub popular: bool,
    #[serde(default)]
    pub sort_order: i32,
    pub is_active: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseAdminPlans {
    pub status: String,
    pub message: String,
    pub data: Vec<AdminPlanItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseAdminPlan {
    pub status: String,
    pub message: String,
    pub data: Option<AdminPlanItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponsePlanMessage {
    pub status: String,
    pub message: String,
}

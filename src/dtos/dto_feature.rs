use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

fn default_true() -> bool {
    true
}

// ==================== KATALOG FITUR (SUPER_ADMIN) ====================

/// Satu fitur pada katalog platform.
#[derive(Debug, Serialize, ToSchema)]
pub struct FeatureItem {
    pub id: i32,
    /// Kode unik fitur, mis. `multi_store`, `loyalty_points`.
    pub code: String,
    pub name: String,
    pub description: String,
    /// Pengelompokan tampilan, mis. `core`, `operation`, `report`.
    pub category: Option<String>,
    pub icon: Option<String>,
    pub sort_order: i32,
    pub is_active: bool,
}

/// Buat fitur baru.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateFeatureDto {
    /// Kode unik fitur (huruf kecil, angka, `_`, atau `-`).
    #[validate(length(min = 2, max = 50, message = "Kode fitur harus 2-50 karakter"))]
    pub code: String,
    #[validate(length(
        min = 1,
        max = 100,
        message = "Nama fitur wajib diisi (maksimal 100 karakter)"
    ))]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

/// Perbarui fitur. Kode fitur tidak diubah agar referensi paket tetap aman.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateFeatureDto {
    #[validate(length(
        min = 1,
        max = 100,
        message = "Nama fitur wajib diisi (maksimal 100 karakter)"
    ))]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

/// Filter daftar fitur.
#[derive(Debug, Default, Deserialize, ToSchema, IntoParams)]
pub struct FeatureQueryParams {
    /// Cari pada kode, nama, atau deskripsi.
    pub search: Option<String>,
    /// Filter status aktif/non-aktif.
    pub is_active: Option<bool>,
}

// ==================== PEMETAAN FITUR KE PAKET ====================

/// Satu fitur yang dipasangkan ke paket langganan.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct PlanFeatureInput {
    pub feature_id: i32,
    #[serde(default = "default_true")]
    pub is_enabled: bool,
    /// Kuota opsional untuk fitur berbasis batas.
    #[serde(default)]
    pub limit_value: Option<i32>,
    #[serde(default)]
    pub sort_order: i32,
}

/// Ganti seluruh pemetaan fitur sebuah paket.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdatePlanFeaturesDto {
    #[serde(default)]
    pub features: Vec<PlanFeatureInput>,
}

/// Detail satu fitur pada sebuah paket.
#[derive(Debug, Serialize, ToSchema)]
pub struct PlanFeatureItem {
    pub feature_id: i32,
    pub code: String,
    pub name: String,
    pub description: String,
    pub category: Option<String>,
    pub icon: Option<String>,
    pub is_enabled: bool,
    pub limit_value: Option<i32>,
    pub sort_order: i32,
}

/// Daftar fitur yang terpasang pada sebuah paket.
#[derive(Debug, Serialize, ToSchema)]
pub struct PlanFeatures {
    pub plan_id: i32,
    pub plan_code: String,
    pub plan_name: String,
    pub features: Vec<PlanFeatureItem>,
}

// ==================== FITUR AKTIF (OWNER) ====================

/// Fitur yang sedang aktif untuk owner berdasarkan paket langganannya.
#[derive(Debug, Serialize, ToSchema)]
pub struct ActiveFeatureItem {
    pub code: String,
    pub name: String,
    pub description: String,
    pub category: Option<String>,
    pub icon: Option<String>,
    pub limit_value: Option<i32>,
}

/// Ringkasan fitur aktif milik owner.
#[derive(Debug, Serialize, ToSchema)]
pub struct ActiveFeatureOverview {
    /// Kode paket aktif; `None` bila tidak ada langganan aktif.
    pub plan_id: Option<String>,
    pub plan_name: Option<String>,
    pub billing_cycle: Option<String>,
    /// Berakhir pada (RFC3339) bila ada langganan aktif.
    pub period_end: Option<String>,
    pub features: Vec<ActiveFeatureItem>,
}

// ==================== RESPONSE WRAPPER ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseFeatureList {
    pub status: String,
    pub message: String,
    pub data: Vec<FeatureItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseFeature {
    pub status: String,
    pub message: String,
    pub data: Option<FeatureItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponsePlanFeatures {
    pub status: String,
    pub message: String,
    pub data: Option<PlanFeatures>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseActiveFeatures {
    pub status: String,
    pub message: String,
    pub data: ActiveFeatureOverview,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseMessage {
    pub status: String,
    pub message: String,
}

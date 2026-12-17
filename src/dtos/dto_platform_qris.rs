//! DTO QRIS dinamis platform untuk pembayaran langganan.
//!
//! Pengaturan QRIS statis platform hanya dikelola SUPER_ADMIN. Owner melihat
//! QR dinamis (nominal sesuai paket + siklus yang dipilih) pada modal
//! pembayaran di halaman `/subscribe`.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// Data file gambar QRIS dari request multipart (dipakai internal handler).
pub type PlatformQrisImageInput = crate::helpers::upload::UploadFile;

// ==================== ADMIN (SUPER_ADMIN) ====================

/// Pengaturan QRIS pembayaran langganan milik platform.
#[derive(Debug, Serialize, ToSchema)]
pub struct PlatformQris {
    /// Path gambar QRIS statis (`/uploads/...`); `null` bila belum diunggah.
    pub image_url: Option<String>,
    /// Nama merchant hasil decode QRIS.
    pub merchant_name: Option<String>,
    /// Bila nonaktif, QR dinamis tidak dibuatkan untuk owner.
    pub is_active: bool,
    pub updated_at: Option<String>,
}

/// Ubah status aktif QRIS pembayaran langganan.
#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdatePlatformQrisDto {
    pub is_active: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponsePlatformQris {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<PlatformQris>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MessageOutput {
    pub status: String,
    pub message: String,
}

// ==================== MODAL PEMBAYARAN (/subscribe) ====================

/// Pilihan paket & siklus untuk QR dinamis pada modal pembayaran.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SubscribeQrisQuery {
    /// Kode paket, mis. `starter`, `business`, `enterprise`.
    pub plan_id: String,
    /// `bulanan` atau `tahunan`.
    pub billing_cycle: String,
}

/// QR dinamis siap tampil pada modal pembayaran langganan.
#[derive(Debug, Serialize, ToSchema)]
pub struct SubscribeQris {
    /// Kode paket yang dipilih.
    pub plan_id: String,
    pub plan_name: String,
    /// `bulanan` atau `tahunan` (hasil normalisasi).
    pub billing_cycle: String,
    /// Harga paket sebelum pajak (rupiah).
    pub base_amount: i64,
    /// PPN dari harga paket (rupiah).
    pub tax_amount: i64,
    /// Total yang tertanam di QR (rupiah bulat).
    pub total_amount: i64,
    pub merchant_name: Option<String>,
    /// Gambar PNG hasil render QR dinamis (base64 tanpa prefix `data:`).
    pub image_base64: String,
    /// Selalu `QRIS` — satu-satunya metode pembayaran langganan.
    pub payment_method: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseSubscribeQris {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<SubscribeQris>,
}

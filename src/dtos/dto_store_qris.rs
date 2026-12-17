//! DTO pengaturan QRIS dinamis per toko.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

/// Data file gambar QRIS dari request multipart. Tidak diserialisasi; hanya
/// dipakai internal handler/service. Alias dari
/// [`crate::helpers::upload::UploadFile`] agar bentuk input upload konsisten
/// dengan fitur lain (produk).
pub type StoreQrisImageInput = crate::helpers::upload::UploadFile;

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreQris {
    /// Toko yang memiliki pengaturan QRIS.
    pub store_id: i32,
    /// Path gambar QRIS asli (`/uploads/...`); `null` bila belum diunggah.
    pub image_url: Option<String>,
    /// Nama merchant hasil decode QRIS.
    pub merchant_name: Option<String>,
    /// Bila nonaktif, QRIS tidak otomatis dikirim ke order WhatsApp.
    pub is_active: bool,
    /// Bila aktif, QR dinamis ditampilkan pada modal pembayaran kasir (POS).
    pub pos_enabled: bool,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateStoreQrisDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    pub is_active: bool,
    pub pos_enabled: bool,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct QrQueryParams {
    /// ID toko yang QRIS-nya dipakai.
    pub store_id: i32,
    /// Nominal pembayaran dalam rupiah (string desimal; dibulatkan ke rupiah).
    pub amount: String,
}

/// QR dinamis siap tampil di kasir.
#[derive(Debug, Serialize, ToSchema)]
pub struct StoreQrisQr {
    pub store_id: i32,
    /// Nominal final yang tertanam di QR (rupiah bulat).
    pub amount: String,
    pub merchant_name: Option<String>,
    /// Gambar PNG yang sudah di-encode base64 (tanpa prefix `data:`).
    pub image_base64: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QrResponseOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<StoreQrisQr>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct QueryParams {
    /// ID toko yang pengaturan QRIS-nya dibaca/diubah.
    pub store_id: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<StoreQris>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MessageOutput {
    pub status: String,
    pub message: String,
}

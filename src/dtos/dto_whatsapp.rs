//! DTO integrasi WhatsApp.
//!
//! Semua field sensitif (kredensial sesi, isi SQLite `whatsapp-rust`) tidak
//! pernah muncul di DTO. Yang dikirim ke klien hanya metadata akun, QR, status,
//! riwayat pengiriman, dan saklar notifikasi.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

// ==================== AKUN WHATSAPP ====================

/// Satu akun WhatsApp milik toko.
#[derive(Debug, Serialize, ToSchema)]
pub struct WhatsAppSession {
    pub id: i32,
    pub store_id: i32,
    pub name: String,
    /// Nomor WhatsApp (tanpa `+`). `null` sampai QR berhasil dipindai.
    pub phone_number: Option<String>,
    /// CREATED | INITIALIZING | WAITING_FOR_QR | CONNECTING | CONNECTED |
    /// DISCONNECTED | RECONNECTING | LOGGED_OUT | ERROR
    pub status: String,
    pub is_default: bool,
    pub enabled: bool,
    pub push_name: Option<String>,
    pub last_error: Option<String>,
    pub last_connected_at: Option<String>,
    pub last_disconnected_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Buat akun WhatsApp baru. Koneksi/QR dibuat lewat endpoint `connect`.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateWhatsAppSessionDto {
    /// ID toko pemilik akun. Untuk kasir/staff, server memakai toko tempat ia
    /// ditempatkan (nilai ini tidak dipercaya).
    #[serde(default)]
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: Option<i32>,

    #[validate(length(
        min = 2,
        max = 100,
        message = "Account name must be between 2 and 100 characters"
    ))]
    pub name: String,

    /// Jadikan akun default toko untuk pengiriman struk.
    #[serde(default)]
    pub is_default: bool,
}

/// Ubah nama/default/aktif akun WhatsApp.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateWhatsAppSessionDto {
    #[serde(default)]
    #[validate(length(
        min = 2,
        max = 100,
        message = "Account name must be between 2 and 100 characters"
    ))]
    pub name: Option<String>,

    #[serde(default)]
    pub is_default: Option<bool>,

    #[serde(default)]
    pub enabled: Option<bool>,
}

/// Query parameter daftar akun.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct SessionQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    /// Filter pencarian nama/nomor akun.
    #[serde(default)]
    pub search: String,

    /// `created_at` (default) atau `name`.
    #[serde(default)]
    pub order_by: String,

    /// `asc` atau `desc` (default `desc`).
    #[serde(default)]
    pub order_direction: String,
}

/// Hasil daftar akun (semua toko yang boleh diakses user).
#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedSessionOutput {
    pub status: String,
    pub data: Vec<WhatsAppSession>,
    pub pagination: PaginationMeta,
}

/// Respons satu akun.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionResponse {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<WhatsAppSession>,
}

/// Respons umum tanpa payload.
#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

// ==================== QR / STATUS REALTIME ====================

/// Hasil permintaan `connect`: QR terbaru (bila ada) dikirim lewat WebSocket.
#[derive(Debug, Serialize, ToSchema)]
pub struct ConnectResult {
    pub status: String,
    pub message: String,
    pub session_id: i32,
    pub session_status: String,
    /// `true` bila worker sudah berjalan sebelumnya (tidak membuat koneksi baru).
    pub already_running: bool,
    /// Status terakhir (mis. `WAITING_FOR_QR`). QR hanya lewat WebSocket.
    pub phone_number: Option<String>,
}

/// Snapshot status satu akun.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionStatusOutput {
    pub status: String,
    pub session_id: i32,
    pub session_status: String,
    pub phone_number: Option<String>,
    pub last_error: Option<String>,
    /// `true` bila worker Tokio untuk sesi ini sedang berjalan.
    pub worker_running: bool,
}

// ==================== PENGIRIMAN ====================

/// Kirim struk untuk satu order lewat WhatsApp.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct SendReceiptDto {
    /// ID akun WhatsApp yang dipakai. Kosong = akun default toko.
    #[serde(default)]
    pub session_id: Option<i32>,

    /// Nomor tujuan. Kosong = nomor pelanggan order tersebut.
    #[serde(default)]
    pub phone_number: Option<String>,

    /// Kirim ulang walau log terakhir untuk order ini sudah `SENT`.
    #[serde(default)]
    pub force: bool,
}

/// Kirim pesan bebas (kasir perlu izin; lihat route guard).
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct SendMessageDto {
    /// ID toko. Wajib untuk SUPER_ADMIN; role lain memakai toko penempatannya.
    #[serde(default)]
    pub store_id: Option<i32>,

    /// ID akun WhatsApp pengirim. Kosong = akun default toko.
    #[serde(default)]
    pub session_id: Option<i32>,

    #[validate(custom(function = "validate_phone"))]
    pub phone_number: String,

    #[validate(length(
        min = 1,
        max = 4000,
        message = "Message must be between 1 and 4000 characters"
    ))]
    pub message: String,
}

/// Satu baris riwayat pesan keluar.
#[derive(Debug, Serialize, ToSchema)]
pub struct MessageLog {
    pub id: i32,
    pub store_id: i32,
    pub session_id: Option<i32>,
    pub transaction_id: Option<i32>,
    pub customer_id: Option<i32>,
    pub recipient_phone: String,
    /// RECEIPT | NOTIFICATION | MANUAL
    pub message_type: String,
    pub message_content: String,
    /// PENDING | SENT | FAILED
    pub status: String,
    pub error_message: Option<String>,
    pub whatsapp_message_id: Option<String>,
    pub created_at: String,
    pub sent_at: Option<String>,
}

/// Query parameter riwayat pesan.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct MessageLogQueryParams {
    /// Filter per toko (divalidasi terhadap scope user).
    #[serde(default)]
    pub store_id: Option<i32>,

    #[serde(default)]
    pub session_id: Option<i32>,

    #[serde(default)]
    pub transaction_id: Option<i32>,

    /// RECEIPT | NOTIFICATION | MANUAL
    #[serde(default)]
    pub message_type: String,

    /// PENDING | SENT | FAILED
    #[serde(default)]
    pub status: String,

    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,
}

/// Hasil daftar riwayat pesan.
#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedMessageLogOutput {
    pub status: String,
    pub data: Vec<MessageLog>,
    pub pagination: PaginationMeta,
}

/// Respons hasil pengiriman.
#[derive(Debug, Serialize, ToSchema)]
pub struct SendResultOutput {
    pub status: String,
    pub message: String,
    pub log: MessageLog,
}

// ==================== PENGATURAN TOKO ====================

/// Pengaturan notifikasi WhatsApp satu toko.
#[derive(Debug, Serialize, ToSchema)]
pub struct WhatsAppStoreSetting {
    pub id: Option<i32>,
    pub store_id: i32,
    pub receipt_enabled: bool,
    pub sale_notification_enabled: bool,
    pub refund_notification_enabled: bool,
    pub default_session_id: Option<i32>,
}

/// Ubah pengaturan notifikasi WhatsApp toko.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateWhatsAppSettingDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    pub receipt_enabled: bool,
    pub sale_notification_enabled: bool,
    pub refund_notification_enabled: bool,

    #[serde(default)]
    pub default_session_id: Option<i32>,
}

/// Respons pengaturan.
#[derive(Debug, Serialize, ToSchema)]
pub struct SettingResponse {
    pub status: String,
    pub message: String,
    pub data: WhatsAppStoreSetting,
}

// ==================== VALIDASI ====================

/// Nomor WhatsApp: 8-15 digit, boleh diawali `+`.
fn validate_phone(value: &str) -> Result<(), validator::ValidationError> {
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
    if !(8..=15).contains(&digits.len()) {
        let mut error = validator::ValidationError::new("phone_number");
        error.message = Some("phone_number must contain 8-15 digits".into());
        return Err(error);
    }
    if value
        .chars()
        .any(|c| !(c.is_ascii_digit() || c == '+' || c == '-' || c == ' '))
    {
        let mut error = validator::ValidationError::new("phone_number");
        error.message = Some("phone_number contains invalid characters".into());
        return Err(error);
    }
    Ok(())
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

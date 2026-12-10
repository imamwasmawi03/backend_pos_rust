use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== CONSTANTS ====================

pub const POINT_TYPE_EARN: &str = "EARN";
pub const POINT_TYPE_REDEEM: &str = "REDEEM";
pub const POINT_TYPE_ADJUSTMENT: &str = "ADJUSTMENT";
pub const POINT_TYPE_REVERSAL: &str = "REVERSAL";

pub const REFERENCE_ORDER: &str = "ORDER";
pub const REFERENCE_RETURN: &str = "RETURN";
pub const REFERENCE_MANUAL: &str = "MANUAL";

/// Batas atas rasio perolehan (rupiah per 1 point). Nilai kecil membuat point
/// cepat membengkak; batas ini menjaga angka tetap wajar.
pub const MAX_EARN_RATE: i64 = 10_000_000;

/// Batas atas nilai konversi 1 point (rupiah).
pub const MAX_REDEEM_VALUE: i64 = 1_000_000;

// ==================== OWNER LOYALTY SETTINGS ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct LoyaltySettings {
    pub id: i32,
    pub owner_id: i32,
    pub loyalty_enabled: bool,
    /// 1 point untuk setiap `earn_rate` rupiah.
    #[schema(value_type = String)]
    pub earn_rate: Decimal,
    /// Nilai rupiah dari 1 point saat redeem.
    #[schema(value_type = String)]
    pub redeem_value: Decimal,
    /// Minimum point per transaksi redeem.
    #[schema(value_type = String)]
    pub min_redeem: Decimal,
    /// Masa berlaku point (hari). `null` = tanpa kedaluwarsa.
    pub expiry_days: Option<i32>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateLoyaltySettingsDto {
    pub loyalty_enabled: bool,

    /// Rupiah per 1 point. Harus lebih besar dari 0.
    pub earn_rate: Decimal,

    /// Nilai rupiah 1 point saat redeem. Harus lebih besar dari 0.
    pub redeem_value: Decimal,

    /// Minimum point yang boleh ditukar per transaksi (boleh 0).
    pub min_redeem: Decimal,

    /// Masa berlaku point (hari). `null`/0 = tanpa kedaluwarsa.
    #[validate(range(
        min = 0,
        max = 3650,
        message = "expiry_days must be between 0 and 3650"
    ))]
    pub expiry_days: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LoyaltySettingsOutput {
    pub status: String,
    pub message: String,
    pub data: LoyaltySettings,
}

// ==================== MEMBER ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateMemberDto {
    /// Toko asal pendaftaran. MANAGER wajib mengirim toko tempat ia bertugas;
    /// untuk OWNER opsional (dipakai sebagai toko asal catatan).
    pub store_id: Option<i32>,

    /// Hanya SUPER_ADMIN yang boleh memilih owner tujuan.
    pub owner_id: Option<i32>,

    /// Nomor keanggotaan. Kosong = dibuat otomatis (`MBR-000123`).
    #[validate(length(max = 32, message = "membership_number must be at most 32 characters"))]
    #[serde(default)]
    pub membership_number: Option<String>,

    #[validate(length(
        min = 3,
        max = 150,
        message = "Name must be between 3 and 150 characters"
    ))]
    pub name: String,

    #[validate(length(max = 30, message = "Phone must be at most 30 characters"))]
    #[serde(default)]
    pub phone: Option<String>,

    #[serde(default)]
    #[validate(email(message = "Invalid email format"))]
    pub email: Option<String>,

    #[serde(default)]
    pub address: Option<String>,

    #[serde(default)]
    pub gender: Option<String>,

    #[serde(default)]
    pub member_notes: Option<String>,

    /// Tier member (harus milik toko asal). Kosong = tier default berdasarkan point.
    #[serde(default)]
    pub membership_tier_id: Option<i32>,

    /// Point awal opsional (dicatat sebagai ADJUSTMENT bila > 0).
    #[serde(default)]
    pub initial_points: Option<Decimal>,
}

/// Update parsial member. Field yang tidak dikirim tidak diubah; `null` atau
/// teks kosong mengosongkan field teks.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateMemberDto {
    #[validate(length(
        min = 3,
        max = 150,
        message = "Name must be between 3 and 150 characters"
    ))]
    #[serde(default)]
    pub name: Option<String>,

    #[serde(default)]
    pub phone: Option<Option<String>>,

    #[serde(default)]
    #[validate(email(message = "Invalid email format"))]
    pub email: Option<Option<String>>,

    #[serde(default)]
    pub address: Option<Option<String>>,

    #[serde(default)]
    pub gender: Option<Option<String>>,

    #[serde(default)]
    pub member_notes: Option<Option<String>>,

    /// Status aktif member. Member nonaktif tidak mendapat/memakai point.
    #[serde(default)]
    pub is_active: Option<bool>,

    /// Ubah tier manual. `null` = hapus override (tier dihitung dari point).
    #[serde(default)]
    pub membership_tier_id: Option<Option<i32>>,

    /// Ubah nomor keanggotaan (harus unik per owner).
    #[serde(default)]
    pub membership_number: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Member {
    pub id: i32,
    pub owner_id: Option<i32>,
    pub store_id: i32,
    pub store_name: String,
    pub customer_code: String,
    pub membership_number: Option<String>,
    pub name: String,
    pub phone: String,
    pub email: String,
    pub address: String,
    pub gender: String,
    pub is_active: bool,
    pub is_member: bool,
    pub membership_tier_id: Option<i32>,
    pub membership_tier_name: Option<String>,
    /// Saldo point aktif (hasil ledger).
    #[schema(value_type = String)]
    pub points: Decimal,
    pub member_since: Option<String>,
    pub member_notes: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MemberOutput {
    pub status: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Member>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct MemberQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,

    /// Cari nomor keanggotaan, nama, telepon, atau email.
    #[serde(default)]
    pub search: String,

    /// Filter status aktif (string `true`/`false` agar cocok dengan data
    /// pelanggan yang bertipe teks).
    pub is_active: Option<String>,

    #[serde(default)]
    pub order_by: String,
    #[serde(default)]
    pub order_direction: String,

    /// SUPER_ADMIN: filter owner tertentu.
    pub owner_id: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedMemberOutput {
    pub status: String,
    pub data: Vec<Member>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MemberSummary {
    pub total_members: usize,
    pub active_members: usize,
    #[schema(value_type = String)]
    pub total_points: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MemberSummaryOutput {
    pub status: String,
    pub data: MemberSummary,
}

/// Ringkasan untuk modal member di POS: saldo + aturan redeem yang berlaku.
#[derive(Debug, Serialize, ToSchema)]
pub struct MemberCheckoutInfo {
    pub customer_id: i32,
    pub name: String,
    pub membership_number: Option<String>,
    pub is_member: bool,
    pub is_active: bool,
    pub loyalty_enabled: bool,
    #[schema(value_type = String)]
    pub points: Decimal,
    #[schema(value_type = String)]
    pub min_redeem: Decimal,
    /// Nilai rupiah konversi 1 point.
    #[schema(value_type = String)]
    pub redeem_value: Decimal,
    /// 1 point untuk setiap `earn_rate` rupiah.
    #[schema(value_type = String)]
    pub earn_rate: Decimal,
    /// Estimasi point yang didapat bila belanja `amount_hint`.
    #[schema(value_type = String)]
    pub estimated_earn: Decimal,
    /// Point maksimum yang bisa dipakai (saldo bila memenuhi minimum).
    #[schema(value_type = String)]
    pub max_redeemable: Decimal,
    /// Potongan rupiah bila semua `max_redeemable` dipakai.
    #[schema(value_type = String)]
    pub max_discount: Decimal,
    /// Pesan alasan bila redeem belum tersedia (mis. saldo < minimum).
    pub redeem_blocked_reason: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct MemberCheckoutQuery {
    pub store_id: i32,
    /// Estimasi nilai belanja untuk menghitung estimasi point.
    pub amount_hint: Option<Decimal>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MemberCheckoutInfoOutput {
    pub status: String,
    pub data: MemberCheckoutInfo,
}

// ==================== POINT LEDGER ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct PointHistoryItem {
    pub id: i32,
    pub customer_id: i32,
    pub store_id: Option<i32>,
    pub store_name: Option<String>,
    /// EARN | REDEEM | ADJUSTMENT | REVERSAL
    pub transaction_type: String,
    /// Unit point pada baris ini; `direction` menentukan tanda.
    pub points: Decimal,
    /// +1 = saldo bertambah, -1 = saldo berkurang.
    pub direction: i32,
    pub reference_type: Option<String>,
    pub reference_id: Option<i32>,
    pub order_id: Option<i32>,
    pub order_number: Option<String>,
    pub description: Option<String>,
    pub created_by: Option<i32>,
    pub created_by_name: Option<String>,
    /// Saldo setelah baris ini.
    pub balance_after: Decimal,
    pub expires_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedPointHistoryOutput {
    pub status: String,
    pub data: Vec<PointHistoryItem>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct PointHistoryQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,

    pub customer_id: Option<i32>,
    pub store_id: Option<i32>,

    /// EARN | REDEEM | ADJUSTMENT | REVERSAL
    pub transaction_type: Option<String>,

    pub start_date: Option<chrono::NaiveDate>,
    pub end_date: Option<chrono::NaiveDate>,

    #[serde(default)]
    pub order_by: String,
    #[serde(default)]
    pub order_direction: String,
}

/// Penyesuaian point manual (tambah/kurang). Wajib beralasan; seluruh
/// perubahan tercatat di ledger dan audit log.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct AdjustPointDto {
    /// Positif menambah saldo; negatif mengurangi (tidak boleh melebihi saldo).
    pub points: Decimal,

    #[validate(length(
        min = 3,
        max = 500,
        message = "Reason must be between 3 and 500 characters"
    ))]
    pub reason: String,

    /// Toko konteks (opsional; dipakai untuk audit).
    pub store_id: Option<i32>,
}

// ==================== CHECKOUT POINT USE ====================

/// Informasi point yang dihitung otomatis pada struk checkout.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CheckoutPoints {
    pub customer_id: i32,
    pub is_member: bool,
    #[schema(value_type = String)]
    pub points_earned: Decimal,
    #[schema(value_type = String)]
    pub points_redeemed: Decimal,
    #[schema(value_type = String)]
    pub redeem_discount: Decimal,
    #[schema(value_type = String)]
    pub balance_after: Decimal,
}

// ==================== AUDIT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct LoyaltyAuditLog {
    pub id: i32,
    pub module: String,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<i32>,
    pub store_id: Option<i32>,
    pub user_id: i32,
    pub user_name: Option<String>,
    pub description: Option<String>,
    pub metadata: Option<serde_json::Value>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedLoyaltyAuditOutput {
    pub status: String,
    pub data: Vec<LoyaltyAuditLog>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

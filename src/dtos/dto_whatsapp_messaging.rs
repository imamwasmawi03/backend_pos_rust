//! DTO broadcast, template, campaign, dan reminder WhatsApp.
//!
//! Seluruh operasi bersifat per toko. `store_id` dari klien hanya merupakan
//! permintaan; service memvalidasinya terhadap scope user sebelum menyentuh
//! repository.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

// ==================== RESPONS UMUM ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct MessagingResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QueuedOutput {
    pub status: String,
    pub message: String,
    /// Jumlah job yang berhasil dimasukkan ke antrean.
    pub queued: usize,
    pub backend: String,
}

// ==================== TEMPLATE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct TemplateData {
    pub id: i32,
    pub store_id: i32,
    pub name: String,
    /// RECEIPT | REMINDER | PROMO | FOLLOW_UP | CUSTOM
    pub category: String,
    pub body: String,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateTemplateDto {
    #[serde(default)]
    pub store_id: Option<i32>,

    #[validate(length(
        min = 2,
        max = 100,
        message = "Template name must be between 2 and 100 characters"
    ))]
    pub name: String,

    /// RECEIPT | REMINDER | PROMO | FOLLOW_UP | CUSTOM
    #[serde(default = "default_category")]
    pub category: String,

    #[validate(length(
        min = 1,
        max = 4000,
        message = "Template body must be between 1 and 4000 characters"
    ))]
    pub body: String,

    #[serde(default = "default_true")]
    pub is_active: bool,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateTemplateDto {
    #[serde(default)]
    #[validate(length(
        min = 2,
        max = 100,
        message = "Template name must be between 2 and 100 characters"
    ))]
    pub name: Option<String>,

    #[serde(default)]
    pub category: Option<String>,

    #[serde(default)]
    #[validate(length(
        min = 1,
        max = 4000,
        message = "Template body must be between 1 and 4000 characters"
    ))]
    pub body: Option<String>,

    #[serde(default)]
    pub is_active: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct TemplateQueryParams {
    #[serde(default)]
    pub store_id: Option<i32>,

    #[serde(default)]
    pub search: String,

    #[serde(default)]
    pub category: String,

    #[serde(default)]
    pub active_only: bool,

    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TemplateListOutput {
    pub status: String,
    pub data: Vec<TemplateData>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TemplateResponse {
    pub status: String,
    pub message: String,
    pub data: TemplateData,
}

// ==================== QUERY UMUM ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct MessagingQueryParams {
    #[serde(default)]
    pub store_id: Option<i32>,

    #[serde(default)]
    pub search: String,

    /// DRAFT | SCHEDULED | QUEUED | RUNNING | COMPLETED | FAILED | CANCELLED
    #[serde(default)]
    pub status: String,

    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct RecipientQueryParams {
    /// PENDING | QUEUED | SENT | FAILED | SKIPPED
    #[serde(default)]
    pub status: String,

    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,
}

// ==================== BROADCAST ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct BroadcastData {
    pub id: i32,
    pub store_id: i32,
    pub name: String,
    pub template_id: Option<i32>,
    pub message_body: String,
    /// ALL | MEMBERS | BIRTHDAY | INACTIVE | CUSTOM
    pub audience: String,
    pub status: String,
    pub session_id: Option<i32>,
    pub scheduled_at: Option<String>,
    pub total_recipients: i32,
    pub sent_count: i32,
    pub failed_count: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateBroadcastDto {
    #[serde(default)]
    pub store_id: Option<i32>,

    #[validate(length(
        min = 2,
        max = 100,
        message = "Broadcast name must be between 2 and 100 characters"
    ))]
    pub name: String,

    /// Template milik toko yang sama. Bila `message_body` kosong, isi template
    /// dipakai sebagai pesan.
    #[serde(default)]
    pub template_id: Option<i32>,

    #[serde(default)]
    #[validate(length(max = 4000, message = "Message must be at most 4000 characters"))]
    pub message_body: Option<String>,

    /// ALL | MEMBERS | BIRTHDAY | INACTIVE | CUSTOM
    #[serde(default = "default_audience")]
    pub audience: String,

    /// Akun WhatsApp pengirim. Kosong = akun default toko.
    #[serde(default)]
    pub session_id: Option<i32>,

    /// RFC3339. Bila kosong dan `send_now` true, siaran langsung diantrekan.
    #[serde(default)]
    pub scheduled_at: Option<String>,

    /// Langsung antrekan (default true). Bila `scheduled_at` diisi, nilai ini
    /// diabaikan dan siaran menunggu jadwal.
    #[serde(default = "default_true")]
    pub send_now: bool,

    /// Untuk audiens CUSTOM: daftar pelanggan yang dipilih.
    #[serde(default)]
    pub customer_ids: Option<Vec<i32>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BroadcastListOutput {
    pub status: String,
    pub data: Vec<BroadcastData>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BroadcastResponse {
    pub status: String,
    pub message: String,
    pub data: BroadcastData,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BroadcastRecipientData {
    pub id: i32,
    pub broadcast_id: i32,
    pub store_id: i32,
    pub customer_id: Option<i32>,
    pub phone_number: String,
    pub status: String,
    pub attempts: i32,
    pub error_message: Option<String>,
    pub message_log_id: Option<i32>,
    pub sent_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BroadcastRecipientListOutput {
    pub status: String,
    pub data: Vec<BroadcastRecipientData>,
    pub pagination: PaginationMeta,
}

// ==================== CAMPAIGN ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CampaignData {
    pub id: i32,
    pub store_id: i32,
    pub name: String,
    pub template_id: Option<i32>,
    pub message_body: String,
    pub audience: String,
    pub status: String,
    pub session_id: Option<i32>,
    pub scheduled_at: Option<String>,
    pub throttle_per_minute: i32,
    pub total_recipients: i32,
    pub sent_count: i32,
    pub failed_count: i32,
    pub last_run_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateCampaignDto {
    #[serde(default)]
    pub store_id: Option<i32>,

    #[validate(length(
        min = 2,
        max = 100,
        message = "Campaign name must be between 2 and 100 characters"
    ))]
    pub name: String,

    #[serde(default)]
    pub template_id: Option<i32>,

    #[serde(default)]
    #[validate(length(max = 4000, message = "Message must be at most 4000 characters"))]
    pub message_body: Option<String>,

    #[serde(default = "default_audience")]
    pub audience: String,

    #[serde(default)]
    pub session_id: Option<i32>,

    #[serde(default)]
    pub scheduled_at: Option<String>,

    #[serde(default = "default_true")]
    pub send_now: bool,

    #[serde(default)]
    pub customer_ids: Option<Vec<i32>>,

    /// Batas kirim per menit (1-600). Scheduler mengantre bertahap.
    #[serde(default = "default_throttle")]
    #[validate(range(
        min = 1,
        max = 600,
        message = "throttle_per_minute must be between 1 and 600"
    ))]
    pub throttle_per_minute: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CampaignListOutput {
    pub status: String,
    pub data: Vec<CampaignData>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CampaignResponse {
    pub status: String,
    pub message: String,
    pub data: CampaignData,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CampaignRecipientData {
    pub id: i32,
    pub campaign_id: i32,
    pub store_id: i32,
    pub customer_id: Option<i32>,
    pub phone_number: String,
    pub status: String,
    pub attempts: i32,
    pub error_message: Option<String>,
    pub message_log_id: Option<i32>,
    pub sent_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CampaignRecipientListOutput {
    pub status: String,
    pub data: Vec<CampaignRecipientData>,
    pub pagination: PaginationMeta,
}

// ==================== REMINDER ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ReminderData {
    pub id: i32,
    pub store_id: i32,
    pub customer_id: Option<i32>,
    pub phone_number: String,
    pub template_id: Option<i32>,
    pub message_body: String,
    pub remind_at: String,
    pub status: String,
    /// NONE | DAILY | WEEKLY | MONTHLY
    pub recurrence: String,
    pub attempts: i32,
    pub error_message: Option<String>,
    pub message_log_id: Option<i32>,
    pub sent_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateReminderDto {
    #[serde(default)]
    pub store_id: Option<i32>,

    /// Bila diisi dan `phone_number` kosong, nomor diambil dari pelanggan.
    #[serde(default)]
    pub customer_id: Option<i32>,

    #[serde(default)]
    pub phone_number: Option<String>,

    #[serde(default)]
    pub template_id: Option<i32>,

    #[serde(default)]
    #[validate(length(max = 4000, message = "Message must be at most 4000 characters"))]
    pub message_body: Option<String>,

    /// RFC3339, mis. `2026-12-25T09:00:00+07:00`.
    pub remind_at: String,

    /// NONE | DAILY | WEEKLY | MONTHLY
    #[serde(default = "default_recurrence")]
    pub recurrence: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateReminderDto {
    #[serde(default)]
    pub customer_id: Option<i32>,

    #[serde(default)]
    pub phone_number: Option<String>,

    #[serde(default)]
    pub template_id: Option<i32>,

    #[serde(default)]
    #[validate(length(max = 4000, message = "Message must be at most 4000 characters"))]
    pub message_body: Option<String>,

    #[serde(default)]
    pub remind_at: Option<String>,

    #[serde(default)]
    pub recurrence: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReminderListOutput {
    pub status: String,
    pub data: Vec<ReminderData>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReminderResponse {
    pub status: String,
    pub message: String,
    pub data: ReminderData,
}

// ==================== DEFAULT ====================

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

fn default_true() -> bool {
    true
}

fn default_category() -> String {
    "CUSTOM".into()
}

fn default_audience() -> String {
    "ALL".into()
}

fn default_recurrence() -> String {
    "NONE".into()
}

fn default_throttle() -> i32 {
    30
}

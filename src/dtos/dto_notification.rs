use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

/// Penerima broadcast notifikasi.
pub const BROADCAST_AUDIENCES: [&str; 6] = [
    "ALL",
    "OWNER",
    "MANAGER",
    "CASHIER",
    "EMPLOYEE",
    "SUPER_ADMIN",
];

// ==================== REQUEST ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct BroadcastNotificationDto {
    #[validate(length(min = 3, max = 200, message = "Judul notifikasi harus 3-200 karakter"))]
    pub title: String,

    #[validate(length(
        min = 3,
        max = 2000,
        message = "Pesan notifikasi harus 3-2000 karakter"
    ))]
    pub message: String,

    /// Path internal tujuan saat notifikasi diklik, mis. `/dashboard`.
    pub link: Option<String>,

    /// ALL | OWNER | MANAGER | CASHIER | EMPLOYEE | SUPER_ADMIN.
    /// Kosong berarti ALL.
    pub audience: Option<String>,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct NotificationItem {
    pub id: i32,
    /// COMPLAINT | REGISTRANT | STORE | SUBSCRIPTION | BROADCAST | SYSTEM
    pub kind: String,
    pub title: String,
    pub message: String,
    /// Tujuan saat diklik, mis. `/complaints`.
    pub link: Option<String>,
    pub is_read: bool,
    pub read_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NotificationPaginatedOutput {
    pub status: String,
    pub data: Vec<NotificationItem>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NotificationUnreadCount {
    pub status: String,
    pub unread_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NotificationMessageOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BroadcastNotificationOutput {
    pub status: String,
    pub message: String,
    /// Jumlah penerima yang mendapat notifikasi.
    pub sent_count: usize,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Clone, Deserialize, ToSchema, IntoParams)]
pub struct NotificationQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    /// `true` = hanya notifikasi yang belum dibaca.
    #[serde(default)]
    pub unread_only: bool,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

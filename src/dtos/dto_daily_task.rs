use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

/// Status tugas harian yang disimpan di database.
pub const DAILY_TASK_STATUSES: [&str; 3] = ["PENDING", "IN_PROGRESS", "DONE"];

// ==================== CREATE ====================

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
pub struct CreateDailyTaskDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    /// Penanggung jawab (`employees.id`). Kosongkan untuk semua staf toko.
    pub employee_id: Option<i64>,

    #[validate(length(
        min = 1,
        max = 200,
        message = "Judul tugas harus antara 1 dan 200 karakter"
    ))]
    pub title: String,

    #[serde(default)]
    #[validate(length(max = 2000, message = "Description cannot exceed 2000 characters"))]
    pub description: Option<String>,

    /// Tanggal tugas (YYYY-MM-DD).
    pub task_date: NaiveDate,

    /// PENDING | IN_PROGRESS | DONE. Default PENDING.
    #[serde(default)]
    pub status: Option<String>,
}

// ==================== UPDATE ====================

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
pub struct UpdateDailyTaskDto {
    /// Penanggung jawab (`employees.id`). Kosongkan untuk semua staf toko.
    pub employee_id: Option<i64>,

    #[validate(length(
        min = 1,
        max = 200,
        message = "Judul tugas harus antara 1 dan 200 karakter"
    ))]
    pub title: String,

    #[serde(default)]
    #[validate(length(max = 2000, message = "Description cannot exceed 2000 characters"))]
    pub description: Option<String>,

    /// Tanggal tugas (YYYY-MM-DD).
    pub task_date: NaiveDate,

    /// PENDING | IN_PROGRESS | DONE.
    #[validate(length(min = 1, max = 20, message = "Status wajib diisi"))]
    pub status: String,
}

// ==================== UPDATE STATUS ====================

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
pub struct UpdateDailyTaskStatusDto {
    /// PENDING | IN_PROGRESS | DONE.
    #[validate(length(min = 1, max = 20, message = "Status wajib diisi"))]
    pub status: String,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct DailyTask {
    pub id: i32,
    pub store_id: i32,
    pub store_name: String,
    pub employee_id: Option<i64>,
    /// `null` berarti tugas untuk semua staf toko.
    pub employee_name: Option<String>,
    pub title: String,
    pub description: Option<String>,
    /// Tanggal tugas (YYYY-MM-DD).
    pub task_date: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

// ==================== OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<DailyTask>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<DailyTask>,
    pub pagination: PaginationMeta,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Clone, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    pub store_id: Option<i32>,

    pub employee_id: Option<i64>,

    /// Filter status: PENDING | IN_PROGRESS | DONE.
    pub status: Option<String>,

    /// Filter tanggal tugas (YYYY-MM-DD).
    pub task_date: Option<NaiveDate>,

    /// Awal periode (YYYY-MM-DD), inklusif.
    pub start_date: Option<NaiveDate>,

    /// Akhir periode (YYYY-MM-DD), inklusif.
    pub end_date: Option<NaiveDate>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

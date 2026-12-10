use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

/// Status presensi yang disimpan di database.
pub const ATTENDANCE_STATUSES: [&str; 5] = ["PRESENT", "LATE", "PERMISSION", "SICK", "ABSENT"];

// ==================== CREATE ====================

/// Presensi yang diinput manual oleh OWNER / MANAGER / CASHIER.
#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
pub struct CreateAttendanceDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    /// ID karyawan (`employees.id`) di toko tersebut.
    pub employee_id: i64,

    /// Tanggal presensi (YYYY-MM-DD).
    pub attendance_date: NaiveDate,

    /// PRESENT | LATE | PERMISSION | SICK | ABSENT.
    #[validate(length(min = 1, max = 20, message = "Status wajib diisi"))]
    pub status: String,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Notes cannot exceed 1000 characters"))]
    pub notes: Option<String>,
}

// ==================== UPDATE ====================

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
pub struct UpdateAttendanceDto {
    /// Tanggal presensi (YYYY-MM-DD).
    pub attendance_date: NaiveDate,

    /// PRESENT | LATE | PERMISSION | SICK | ABSENT.
    #[validate(length(min = 1, max = 20, message = "Status wajib diisi"))]
    pub status: String,

    #[serde(default)]
    #[validate(length(max = 1000, message = "Notes cannot exceed 1000 characters"))]
    pub notes: Option<String>,
}

// ==================== CHECK IN / CHECK OUT ====================

#[derive(Debug, Clone, Deserialize, Validate, ToSchema)]
pub struct AttendanceStoreDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Attendance {
    pub id: i32,
    pub store_id: i32,
    pub store_name: String,
    pub employee_id: i64,
    pub employee_name: String,
    /// Tanggal presensi (YYYY-MM-DD).
    pub attendance_date: String,
    /// Waktu absen masuk (RFC 3339), `null` bila belum absen.
    pub check_in_at: Option<String>,
    /// Waktu absen pulang (RFC 3339), `null` bila belum absen.
    pub check_out_at: Option<String>,
    pub status: String,
    pub notes: Option<String>,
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
    pub attendance: Option<Attendance>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<Attendance>,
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

    /// Filter status: PRESENT | LATE | PERMISSION | SICK | ABSENT.
    pub status: Option<String>,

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

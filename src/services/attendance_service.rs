use chrono::Local;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_attendance;
use crate::dtos::dto_category::PaginationMeta;
use crate::repositories::attendance_repository::{
    AttendanceRepository, NewAttendance, ALREADY_CHECKED_OUT, ATTENDANCE_EXISTS,
    ATTENDANCE_NOT_FOUND,
};
use crate::services::scope::{ensure_store_allowed, resolve_store_scope, ScopeError};

const NOT_FOUND_MSG: &str = "Attendance not found";

crate::feature_error! {
    pub enum AttendanceError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for AttendanceError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => AttendanceError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Attendance scope resolution failed: {}", e);
                AttendanceError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

/// Normalisasi status presensi dari payload (case-insensitive + alias).
fn normalize_status(raw: &str) -> Result<String, AttendanceError> {
    let value = raw.trim().to_ascii_uppercase();
    let canonical = match value.as_str() {
        "PRESENT" | "HADIR" => "PRESENT",
        "LATE" | "TERLAMBAT" => "LATE",
        "PERMISSION" | "IZIN" => "PERMISSION",
        "SICK" | "SAKIT" => "SICK",
        "ABSENT" | "ALPHA" | "TIDAK_HADIR" => "ABSENT",
        _ => {
            return Err(AttendanceError::Validation(format!(
                "Validasi gagal: status harus salah satu dari {:?}",
                dto_attendance::ATTENDANCE_STATUSES
            )));
        }
    };

    Ok(canonical.to_string())
}

pub struct AttendanceService;

impl AttendanceService {
    // ==================== CREATE (MANUAL) ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_attendance::CreateAttendanceDto,
    ) -> Result<dto_attendance::Attendance, AttendanceError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        let employee = AttendanceRepository::employee_by_id(db, payload.employee_id)
            .await
            .map_err(|e| {
                tracing::error!("Get employee for attendance failed: {:?}", e);
                AttendanceError::Internal("Failed to get employee".to_string())
            })?
            .ok_or_else(|| AttendanceError::NotFound("Employee not found".to_string()))?;

        if !employee.is_active {
            return Err(AttendanceError::Validation(
                "Karyawan tidak aktif sehingga tidak bisa dicatat presensinya".to_string(),
            ));
        }

        let in_store = AttendanceRepository::employee_in_store(db, employee.id, payload.store_id)
            .await
            .map_err(|e| {
                tracing::error!("Check employee placement failed: {:?}", e);
                AttendanceError::Internal("Failed to verify employee placement".to_string())
            })?;

        if !in_store {
            return Err(AttendanceError::Validation(
                "Karyawan tidak ditempatkan di toko ini".to_string(),
            ));
        }

        let status = normalize_status(&payload.status)?;
        let user_id = employee.user_id.and_then(|v| i32::try_from(v).ok());

        // Selain OWNER/SUPER_ADMIN hanya boleh mencatat presensi diri sendiri.
        if !Self::is_full_viewer(auth) && user_id != Some(auth.id) {
            return Err(AttendanceError::Forbidden(
                "Anda hanya dapat mencatat presensi milik Anda sendiri".to_string(),
            ));
        }

        AttendanceRepository::create(
            db,
            NewAttendance {
                store_id: payload.store_id,
                employee_id: payload.employee_id,
                user_id,
                attendance_date: payload.attendance_date,
                status,
                notes: trim_optional(payload.notes.as_deref()),
                check_in_at: None,
            },
            auth.id,
        )
        .await
        .map_err(|e| Self::map_write_error(e, "create attendance"))
    }

    // ==================== CHECK IN / CHECK OUT ====================

    pub async fn check_in(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<dto_attendance::Attendance, AttendanceError> {
        ensure_store_allowed(db, auth, store_id).await?;

        let employee = Self::current_employee(db, auth, store_id).await?;
        let today = Local::now().date_naive();

        AttendanceRepository::create(
            db,
            NewAttendance {
                store_id,
                employee_id: employee.id,
                user_id: Some(auth.id),
                attendance_date: today,
                status: "PRESENT".to_string(),
                notes: None,
                check_in_at: Some(Local::now().fixed_offset()),
            },
            auth.id,
        )
        .await
        .map_err(|e| Self::map_write_error(e, "check in"))
    }

    pub async fn check_out(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<dto_attendance::Attendance, AttendanceError> {
        ensure_store_allowed(db, auth, store_id).await?;

        let employee = Self::current_employee(db, auth, store_id).await?;
        let today = Local::now().date_naive();

        let record = AttendanceRepository::find_by_employee_date(db, store_id, employee.id, today)
            .await
            .map_err(|e| {
                tracing::error!("Find today's attendance failed: {:?}", e);
                AttendanceError::Internal("Failed to get today's attendance".to_string())
            })?
            .ok_or_else(|| {
                AttendanceError::NotFound(
                    "Belum ada presensi masuk hari ini. Silakan absen masuk terlebih dahulu."
                        .to_string(),
                )
            })?;

        AttendanceRepository::check_out(db, record.id)
            .await
            .map_err(|e| Self::map_write_error(e, "check out"))
    }

    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_attendance::QueryParams,
    ) -> Result<(Vec<dto_attendance::Attendance>, PaginationMeta), AttendanceError> {
        let mut params = params.clone();

        if let Some(status) = params.status.as_deref() {
            if !status.trim().is_empty() {
                params.status = Some(normalize_status(status)?);
            }
        }

        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let allowed = scope.ids();

        // Selain OWNER (dan SUPER_ADMIN), daftar presensi dibatasi ke data
        // milik akun sendiri. User tanpa data karyawan mendapat daftar kosong.
        let forced_employee_id = if Self::is_full_viewer(auth) {
            None
        } else {
            let employee_id = AttendanceRepository::employee_for_user(db, auth.id)
                .await
                .map_err(|e| {
                    tracing::error!("Get employee for attendance list failed: {:?}", e);
                    AttendanceError::Internal("Failed to get employee".to_string())
                })?
                .map(|e| e.id)
                .unwrap_or(-1);
            Some(employee_id)
        };

        AttendanceRepository::list(db, &params, allowed.as_deref(), forced_employee_id)
            .await
            .map_err(|e| {
                tracing::error!("Get attendances failed: {:?}", e);
                AttendanceError::Internal("Failed to get attendances".to_string())
            })
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_attendance::UpdateAttendanceDto,
    ) -> Result<dto_attendance::Attendance, AttendanceError> {
        payload.validate()?;

        let existing = Self::find_record(db, id).await?;
        ensure_store_allowed(db, auth, existing.store_id).await?;
        Self::ensure_own_record(auth, &existing)?;

        let status = normalize_status(&payload.status)?;

        AttendanceRepository::update(
            db,
            id,
            payload.attendance_date,
            status,
            trim_optional(payload.notes.as_deref()),
        )
        .await
        .map_err(|e| Self::map_write_error(e, "update attendance"))
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), AttendanceError> {
        let existing = Self::find_record(db, id).await?;
        ensure_store_allowed(db, auth, existing.store_id).await?;
        Self::ensure_own_record(auth, &existing)?;

        match AttendanceRepository::delete(db, id).await {
            Ok(0) => Err(AttendanceError::NotFound(NOT_FOUND_MSG.to_string())),
            Ok(_) => Ok(()),
            Err(e) => {
                tracing::error!("Delete attendance failed: {:?}", e);
                Err(AttendanceError::Internal(
                    "Failed to delete attendance".to_string(),
                ))
            }
        }
    }

    // ==================== HELPERS ====================

    /// Role yang boleh melihat & mengelola seluruh presensi dalam lingkupnya.
    fn is_full_viewer(auth: &AuthUser) -> bool {
        matches!(
            auth.parsed_role(),
            Some(Role::Owner) | Some(Role::SuperAdmin)
        )
    }

    /// Selain OWNER/SUPER_ADMIN hanya boleh menyentuh presensi miliknya sendiri.
    fn ensure_own_record(
        auth: &AuthUser,
        existing: &entity::attendances::Model,
    ) -> Result<(), AttendanceError> {
        if Self::is_full_viewer(auth) {
            return Ok(());
        }

        if existing.user_id != Some(auth.id) {
            return Err(AttendanceError::Forbidden(
                "Anda hanya dapat mengubah presensi milik Anda sendiri".to_string(),
            ));
        }

        Ok(())
    }

    async fn find_record(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<entity::attendances::Model, AttendanceError> {
        AttendanceRepository::find_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get attendance by ID failed: {:?}", e);
                AttendanceError::Internal("Failed to get attendance".to_string())
            })?
            .ok_or_else(|| AttendanceError::NotFound(NOT_FOUND_MSG.to_string()))
    }

    /// Karyawan milik user login, divalidasi aktif & ditempatkan di toko.
    async fn current_employee(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<entity::employees::Model, AttendanceError> {
        let employee = AttendanceRepository::employee_for_user(db, auth.id)
            .await
            .map_err(|e| {
                tracing::error!("Get employee for current user failed: {:?}", e);
                AttendanceError::Internal("Failed to get employee".to_string())
            })?
            .ok_or_else(|| {
                AttendanceError::Forbidden("Akun ini tidak terhubung ke data karyawan".to_string())
            })?;

        if !employee.is_active {
            return Err(AttendanceError::Forbidden(
                "Data karyawan sudah tidak aktif".to_string(),
            ));
        }

        let in_store = AttendanceRepository::employee_in_store(db, employee.id, store_id)
            .await
            .map_err(|e| {
                tracing::error!("Check employee placement failed: {:?}", e);
                AttendanceError::Internal("Failed to verify employee placement".to_string())
            })?;

        if !in_store {
            return Err(AttendanceError::Forbidden(
                "Anda tidak ditempatkan di toko ini".to_string(),
            ));
        }

        Ok(employee)
    }

    fn map_write_error(message: String, context: &str) -> AttendanceError {
        if message == ATTENDANCE_EXISTS {
            return AttendanceError::Conflict(
                "Presensi karyawan pada tanggal tersebut sudah ada".to_string(),
            );
        }
        if message == ALREADY_CHECKED_OUT {
            return AttendanceError::Conflict(
                "Presensi hari ini sudah memiliki jam pulang".to_string(),
            );
        }
        if message == ATTENDANCE_NOT_FOUND {
            return AttendanceError::NotFound(NOT_FOUND_MSG.to_string());
        }

        tracing::error!("{} failed: {:?}", context, message);
        AttendanceError::Internal(format!("Failed to {}", context))
    }
}

fn trim_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

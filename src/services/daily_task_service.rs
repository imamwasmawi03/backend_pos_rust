use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_daily_task;
use crate::repositories::attendance_repository::AttendanceRepository;
use crate::repositories::daily_task_repository::{
    DailyTaskRepository, NewDailyTask, TASK_NOT_FOUND,
};
use crate::services::scope::{ensure_store_allowed, resolve_store_scope, ScopeError};

const NOT_FOUND_MSG: &str = "Task not found";

crate::feature_error! {
    pub enum DailyTaskError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for DailyTaskError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => DailyTaskError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Daily task scope resolution failed: {}", e);
                DailyTaskError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

/// Normalisasi status tugas (case-insensitive + alias).
fn normalize_status(raw: &str) -> Result<String, DailyTaskError> {
    let value = raw.trim().to_ascii_uppercase();
    let canonical = match value.as_str() {
        "PENDING" | "TODO" | "BELUM" => "PENDING",
        "IN_PROGRESS" | "PROGRESS" | "DIKERJAKAN" => "IN_PROGRESS",
        "DONE" | "SELESAI" | "COMPLETED" => "DONE",
        _ => {
            return Err(DailyTaskError::Validation(format!(
                "Validasi gagal: status tugas harus salah satu dari {:?}",
                dto_daily_task::DAILY_TASK_STATUSES
            )))
        }
    };

    Ok(canonical.to_string())
}

pub struct DailyTaskService;

impl DailyTaskService {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_daily_task::CreateDailyTaskDto,
    ) -> Result<dto_daily_task::DailyTask, DailyTaskError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;
        Self::validate_assignee(db, payload.store_id, payload.employee_id).await?;

        let status = match payload.status.as_deref() {
            Some(raw) if !raw.trim().is_empty() => normalize_status(raw)?,
            _ => "PENDING".to_string(),
        };

        DailyTaskRepository::create(
            db,
            NewDailyTask {
                store_id: payload.store_id,
                employee_id: payload.employee_id,
                title: payload.title.trim().to_string(),
                description: trim_optional(payload.description.as_deref()),
                task_date: payload.task_date,
                status,
            },
            auth.id,
        )
        .await
        .map_err(|e| {
            tracing::error!("Create daily task failed: {:?}", e);
            DailyTaskError::Internal("Failed to create task".to_string())
        })
    }

    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_daily_task::QueryParams,
    ) -> Result<(Vec<dto_daily_task::DailyTask>, PaginationMeta), DailyTaskError> {
        let mut params = params.clone();

        if let Some(status) = params.status.as_deref() {
            if !status.trim().is_empty() {
                params.status = Some(normalize_status(status)?);
            }
        }

        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let allowed = scope.ids();

        // Selain OWNER (dan SUPER_ADMIN), daftar tugas dibatasi ke tugas yang
        // ditugaskan ke akun sendiri + tugas bersama (tanpa penanggung jawab).
        let forced_employee_id = if Self::is_full_viewer(auth) {
            None
        } else {
            let employee_id = AttendanceRepository::employee_for_user(db, auth.id)
                .await
                .map_err(|e| {
                    tracing::error!("Get employee for task list failed: {:?}", e);
                    DailyTaskError::Internal("Failed to get employee".to_string())
                })?
                .map(|e| e.id)
                .unwrap_or(-1);
            Some(employee_id)
        };

        DailyTaskRepository::list(db, &params, allowed.as_deref(), forced_employee_id)
            .await
            .map_err(|e| {
                tracing::error!("Get daily tasks failed: {:?}", e);
                DailyTaskError::Internal("Failed to get tasks".to_string())
            })
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_daily_task::UpdateDailyTaskDto,
    ) -> Result<dto_daily_task::DailyTask, DailyTaskError> {
        payload.validate()?;

        let existing = Self::find_record(db, id).await?;
        ensure_store_allowed(db, auth, existing.store_id).await?;
        Self::validate_assignee(db, existing.store_id, payload.employee_id).await?;

        let status = normalize_status(&payload.status)?;

        DailyTaskRepository::update(
            db,
            id,
            payload.employee_id,
            payload.title.trim().to_string(),
            trim_optional(payload.description.as_deref()),
            payload.task_date,
            status,
        )
        .await
        .map_err(|e| Self::map_write_error(e, "update task"))
    }

    // ==================== UPDATE STATUS ====================

    pub async fn update_status(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_daily_task::UpdateDailyTaskStatusDto,
    ) -> Result<dto_daily_task::DailyTask, DailyTaskError> {
        payload.validate()?;

        let existing = Self::find_record(db, id).await?;
        ensure_store_allowed(db, auth, existing.store_id).await?;

        // Selain OWNER/SUPER_ADMIN hanya boleh mengubah status tugas miliknya /
        // tugas bersama (tanpa penanggung jawab).
        if !Self::is_full_viewer(auth) {
            let employee_id = AttendanceRepository::employee_for_user(db, auth.id)
                .await
                .map_err(|e| {
                    tracing::error!("Get employee for task status failed: {:?}", e);
                    DailyTaskError::Internal("Failed to get employee".to_string())
                })?
                .map(|e| e.id);

            if existing.employee_id.is_some() && existing.employee_id != employee_id {
                return Err(DailyTaskError::Forbidden(
                    "Tugas ini bukan untuk Anda".to_string(),
                ));
            }
        }

        let status = normalize_status(&payload.status)?;

        DailyTaskRepository::update_status(db, id, status)
            .await
            .map_err(|e| Self::map_write_error(e, "update task status"))
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), DailyTaskError> {
        let existing = Self::find_record(db, id).await?;
        ensure_store_allowed(db, auth, existing.store_id).await?;

        match DailyTaskRepository::delete(db, id).await {
            Ok(0) => Err(DailyTaskError::NotFound(NOT_FOUND_MSG.to_string())),
            Ok(_) => Ok(()),
            Err(e) => {
                tracing::error!("Delete daily task failed: {:?}", e);
                Err(DailyTaskError::Internal(
                    "Failed to delete task".to_string(),
                ))
            }
        }
    }

    // ==================== HELPER ====================

    /// Role yang boleh mengelola seluruh tugas dalam lingkupnya (termasuk
    /// menambah tugas/tupoksi untuk karyawan lain).
    fn is_full_viewer(auth: &AuthUser) -> bool {
        matches!(
            auth.parsed_role(),
            Some(Role::Owner) | Some(Role::SuperAdmin)
        )
    }

    async fn find_record(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<entity::daily_tasks::Model, DailyTaskError> {
        DailyTaskRepository::find_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get daily task by ID failed: {:?}", e);
                DailyTaskError::Internal("Failed to get task".to_string())
            })?
            .ok_or_else(|| DailyTaskError::NotFound(NOT_FOUND_MSG.to_string()))
    }

    /// Penanggung jawab (bila diisi) harus karyawan aktif di toko tersebut.
    async fn validate_assignee(
        db: &DatabaseConnection,
        store_id: i32,
        employee_id: Option<i64>,
    ) -> Result<(), DailyTaskError> {
        let Some(employee_id) = employee_id else {
            return Ok(());
        };

        let employee = AttendanceRepository::employee_by_id(db, employee_id)
            .await
            .map_err(|e| {
                tracing::error!("Get assignee failed: {:?}", e);
                DailyTaskError::Internal("Failed to get employee".to_string())
            })?
            .ok_or_else(|| DailyTaskError::NotFound("Employee not found".to_string()))?;

        if !employee.is_active {
            return Err(DailyTaskError::Validation(
                "Karyawan tidak aktif sehingga tidak bisa ditugaskan".to_string(),
            ));
        }

        let in_store = AttendanceRepository::employee_in_store(db, employee.id, store_id)
            .await
            .map_err(|e| {
                tracing::error!("Check assignee placement failed: {:?}", e);
                DailyTaskError::Internal("Failed to verify employee placement".to_string())
            })?;

        if !in_store {
            return Err(DailyTaskError::Validation(
                "Karyawan tidak ditempatkan di toko ini".to_string(),
            ));
        }

        Ok(())
    }

    fn map_write_error(message: String, context: &str) -> DailyTaskError {
        if message == TASK_NOT_FOUND {
            return DailyTaskError::NotFound(NOT_FOUND_MSG.to_string());
        }

        tracing::error!("{} failed: {:?}", context, message);
        DailyTaskError::Internal(format!("Failed to {}", context))
    }
}

fn trim_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

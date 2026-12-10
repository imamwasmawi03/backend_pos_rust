use std::collections::HashMap;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect,
};

use entity::{attendances, employees, store_employees, stores};

use crate::dtos::dto_attendance::{Attendance, QueryParams};
use crate::dtos::dto_category::PaginationMeta;

/// Penanda error: presensi karyawan pada tanggal tersebut sudah ada.
pub const ATTENDANCE_EXISTS: &str = "ERR_ATTENDANCE_EXISTS";

/// Penanda error: presensi tidak ditemukan.
pub const ATTENDANCE_NOT_FOUND: &str = "ERR_ATTENDANCE_NOT_FOUND";

/// Penanda error: presensi hari ini sudah memiliki jam pulang.
pub const ALREADY_CHECKED_OUT: &str = "ERR_ALREADY_CHECKED_OUT";

/// Data presensi baru yang dibentuk service.
pub struct NewAttendance {
    pub store_id: i32,
    pub employee_id: i64,
    pub user_id: Option<i32>,
    pub attendance_date: NaiveDate,
    pub status: String,
    pub notes: Option<String>,
    pub check_in_at: Option<DateTime<FixedOffset>>,
}

pub struct AttendanceRepository;

impl AttendanceRepository {
    // ==================== EMPLOYEE HELPERS ====================

    /// Akun karyawan milik user login (baris `employees` pertama).
    pub async fn employee_for_user(
        db: &DatabaseConnection,
        user_id: i32,
    ) -> Result<Option<employees::Model>, String> {
        employees::Entity::find()
            .filter(employees::Column::UserId.eq(i64::from(user_id)))
            .order_by_asc(employees::Column::Id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn employee_by_id(
        db: &DatabaseConnection,
        employee_id: i64,
    ) -> Result<Option<employees::Model>, String> {
        employees::Entity::find_by_id(employee_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Apakah karyawan ditempatkan di toko tersebut (aktif)?
    ///
    /// Sumber utama `store_employees`; data lama tanpa penempatan memakai
    /// `employees.store_id`.
    pub async fn employee_in_store(
        db: &DatabaseConnection,
        employee_id: i64,
        store_id: i32,
    ) -> Result<bool, String> {
        let placement = store_employees::Entity::find()
            .filter(store_employees::Column::EmployeeId.eq(employee_id))
            .filter(store_employees::Column::StoreId.eq(i64::from(store_id)))
            .filter(store_employees::Column::IsActive.eq(true))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        if placement.is_some() {
            return Ok(true);
        }

        let employee = Self::employee_by_id(db, employee_id).await?;
        Ok(employee.and_then(|e| e.store_id) == Some(i64::from(store_id)))
    }

    // ==================== READ ====================

    pub async fn find_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<attendances::Model>, String> {
        attendances::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_by_employee_date(
        db: &DatabaseConnection,
        store_id: i32,
        employee_id: i64,
        attendance_date: NaiveDate,
    ) -> Result<Option<attendances::Model>, String> {
        attendances::Entity::find()
            .filter(attendances::Column::StoreId.eq(store_id))
            .filter(attendances::Column::EmployeeId.eq(employee_id))
            .filter(attendances::Column::AttendanceDate.eq(attendance_date))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        new: NewAttendance,
        created_by: i32,
    ) -> Result<Attendance, String> {
        if Self::find_by_employee_date(db, new.store_id, new.employee_id, new.attendance_date)
            .await?
            .is_some()
        {
            return Err(ATTENDANCE_EXISTS.to_string());
        }

        let now = Utc::now().fixed_offset();
        let model = attendances::ActiveModel {
            id: ActiveValue::NotSet,
            store_id: ActiveValue::Set(new.store_id),
            employee_id: ActiveValue::Set(new.employee_id),
            user_id: ActiveValue::Set(new.user_id),
            attendance_date: ActiveValue::Set(new.attendance_date),
            check_in_at: ActiveValue::Set(new.check_in_at),
            check_out_at: ActiveValue::Set(None),
            status: ActiveValue::Set(new.status),
            notes: ActiveValue::Set(new.notes),
            created_by: ActiveValue::Set(Some(created_by)),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        };

        let inserted = model.insert(db).await.map_err(|e| {
            let message = e.to_string();
            // Unique index (store_id, employee_id, attendance_date).
            if message.contains("duplicate key") || message.contains("unique") {
                ATTENDANCE_EXISTS.to_string()
            } else {
                message
            }
        })?;

        Self::decorate(db, vec![inserted])
            .await?
            .pop()
            .ok_or_else(|| "Failed to build attendance response".to_string())
    }

    // ==================== CHECK OUT ====================

    pub async fn check_out(db: &DatabaseConnection, id: i32) -> Result<Attendance, String> {
        let model = Self::find_by_id(db, id)
            .await?
            .ok_or_else(|| ATTENDANCE_NOT_FOUND.to_string())?;

        if model.check_out_at.is_some() {
            return Err(ALREADY_CHECKED_OUT.to_string());
        }

        let now = Utc::now().fixed_offset();
        let mut active: attendances::ActiveModel = model.into();
        active.check_out_at = ActiveValue::Set(Some(now));
        active.updated_at = ActiveValue::Set(now);

        let updated = active.update(db).await.map_err(|e| e.to_string())?;

        Self::decorate(db, vec![updated])
            .await?
            .pop()
            .ok_or_else(|| "Failed to build attendance response".to_string())
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        id: i32,
        attendance_date: NaiveDate,
        status: String,
        notes: Option<String>,
    ) -> Result<Attendance, String> {
        let model = Self::find_by_id(db, id)
            .await?
            .ok_or_else(|| ATTENDANCE_NOT_FOUND.to_string())?;

        let now = Utc::now().fixed_offset();
        let mut active: attendances::ActiveModel = model.into();
        active.attendance_date = ActiveValue::Set(attendance_date);
        active.status = ActiveValue::Set(status);
        active.notes = ActiveValue::Set(notes);
        active.updated_at = ActiveValue::Set(now);

        let updated = active.update(db).await.map_err(|e| {
            let message = e.to_string();
            if message.contains("duplicate key") || message.contains("unique") {
                ATTENDANCE_EXISTS.to_string()
            } else {
                message
            }
        })?;

        Self::decorate(db, vec![updated])
            .await?
            .pop()
            .ok_or_else(|| "Failed to build attendance response".to_string())
    }

    // ==================== DELETE ====================

    pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        attendances::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map(|r| r.rows_affected)
            .map_err(|e| e.to_string())
    }

    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        params: &QueryParams,
        allowed_store_ids: Option<&[i32]>,
        forced_employee_id: Option<i64>,
    ) -> Result<(Vec<Attendance>, PaginationMeta), String> {
        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);

        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                return Ok((
                    Vec::new(),
                    PaginationMeta {
                        current_page,
                        page_size: page_size as usize,
                        total_items: 0,
                        total_pages: 0,
                    },
                ));
            }
        }

        let mut query = attendances::Entity::find();

        if let Some(ids) = allowed_store_ids {
            query = query.filter(attendances::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(attendances::Column::StoreId.eq(store_id));
        }

        // Role karyawan hanya boleh melihat presensinya sendiri.
        let employee_id = forced_employee_id.or(params.employee_id);
        if let Some(employee_id) = employee_id {
            query = query.filter(attendances::Column::EmployeeId.eq(employee_id));
        }

        if let Some(status) = params.status.as_deref() {
            let status = status.trim();
            if !status.is_empty() {
                query = query.filter(attendances::Column::Status.eq(status));
            }
        }

        if let Some(start_date) = params.start_date {
            query = query.filter(attendances::Column::AttendanceDate.gte(start_date));
        }

        if let Some(end_date) = params.end_date {
            query = query.filter(attendances::Column::AttendanceDate.lte(end_date));
        }

        query = query
            .order_by_desc(attendances::Column::AttendanceDate)
            .order_by_desc(attendances::Column::Id);

        let paginator = query.paginate(db, page_size);
        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;
        let models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let data = Self::decorate(db, models).await?;

        Ok((
            data,
            PaginationMeta {
                current_page,
                page_size: page_size as usize,
                total_items,
                total_pages,
            },
        ))
    }

    // ==================== HELPERS ====================

    async fn decorate(
        db: &DatabaseConnection,
        models: Vec<attendances::Model>,
    ) -> Result<Vec<Attendance>, String> {
        if models.is_empty() {
            return Ok(Vec::new());
        }

        let store_ids: Vec<i32> = models
            .iter()
            .map(|m| m.store_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let employee_ids: Vec<i64> = models
            .iter()
            .map(|m| m.employee_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();

        let store_map: HashMap<i32, String> = stores::Entity::find()
            .select_only()
            .column(stores::Column::Id)
            .column(stores::Column::NameStore)
            .filter(stores::Column::Id.is_in(store_ids))
            .into_tuple::<(i32, String)>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();

        let employee_map: HashMap<i64, String> = employees::Entity::find()
            .select_only()
            .column(employees::Column::Id)
            .column(employees::Column::FullName)
            .filter(employees::Column::Id.is_in(employee_ids))
            .into_tuple::<(i64, String)>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();

        Ok(models
            .into_iter()
            .map(|model| Attendance {
                store_name: store_map
                    .get(&model.store_id)
                    .cloned()
                    .unwrap_or_else(|| format!("Toko #{}", model.store_id)),
                employee_name: employee_map
                    .get(&model.employee_id)
                    .cloned()
                    .unwrap_or_else(|| format!("Karyawan #{}", model.employee_id)),
                id: model.id,
                store_id: model.store_id,
                employee_id: model.employee_id,
                attendance_date: model.attendance_date.format("%Y-%m-%d").to_string(),
                check_in_at: model.check_in_at.map(|v| v.to_rfc3339()),
                check_out_at: model.check_out_at.map(|v| v.to_rfc3339()),
                status: model.status,
                notes: model.notes,
                created_at: model.created_at.to_rfc3339(),
                updated_at: model.updated_at.to_rfc3339(),
            })
            .collect())
    }
}

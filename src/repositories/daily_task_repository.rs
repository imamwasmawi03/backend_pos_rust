use std::collections::HashMap;

use chrono::{NaiveDate, Utc};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
};

use entity::{daily_tasks, employees, stores};

use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_daily_task::{DailyTask, QueryParams};

/// Penanda error: tugas tidak ditemukan.
pub const TASK_NOT_FOUND: &str = "ERR_DAILY_TASK_NOT_FOUND";

/// Data tugas baru yang dibentuk service.
pub struct NewDailyTask {
    pub store_id: i32,
    pub employee_id: Option<i64>,
    pub title: String,
    pub description: Option<String>,
    pub task_date: NaiveDate,
    pub status: String,
}

pub struct DailyTaskRepository;

impl DailyTaskRepository {
    // ==================== READ ====================

    pub async fn find_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<daily_tasks::Model>, String> {
        daily_tasks::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        new: NewDailyTask,
        created_by: i32,
    ) -> Result<DailyTask, String> {
        let now = Utc::now().fixed_offset();
        let model = daily_tasks::ActiveModel {
            id: ActiveValue::NotSet,
            store_id: ActiveValue::Set(new.store_id),
            employee_id: ActiveValue::Set(new.employee_id),
            title: ActiveValue::Set(new.title),
            description: ActiveValue::Set(new.description),
            task_date: ActiveValue::Set(new.task_date),
            status: ActiveValue::Set(new.status),
            created_by: ActiveValue::Set(Some(created_by)),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        };

        let inserted = model.insert(db).await.map_err(|e| e.to_string())?;

        Self::decorate(db, vec![inserted])
            .await?
            .pop()
            .ok_or_else(|| "Failed to build task response".to_string())
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        id: i32,
        employee_id: Option<i64>,
        title: String,
        description: Option<String>,
        task_date: NaiveDate,
        status: String,
    ) -> Result<DailyTask, String> {
        let model = Self::find_by_id(db, id)
            .await?
            .ok_or_else(|| TASK_NOT_FOUND.to_string())?;

        let now = Utc::now().fixed_offset();
        let mut active: daily_tasks::ActiveModel = model.into();
        active.employee_id = ActiveValue::Set(employee_id);
        active.title = ActiveValue::Set(title);
        active.description = ActiveValue::Set(description);
        active.task_date = ActiveValue::Set(task_date);
        active.status = ActiveValue::Set(status);
        active.updated_at = ActiveValue::Set(now);

        let updated = active.update(db).await.map_err(|e| e.to_string())?;

        Self::decorate(db, vec![updated])
            .await?
            .pop()
            .ok_or_else(|| "Failed to build task response".to_string())
    }

    pub async fn update_status(
        db: &DatabaseConnection,
        id: i32,
        status: String,
    ) -> Result<DailyTask, String> {
        let model = Self::find_by_id(db, id)
            .await?
            .ok_or_else(|| TASK_NOT_FOUND.to_string())?;

        let now = Utc::now().fixed_offset();
        let mut active: daily_tasks::ActiveModel = model.into();
        active.status = ActiveValue::Set(status);
        active.updated_at = ActiveValue::Set(now);

        let updated = active.update(db).await.map_err(|e| e.to_string())?;

        Self::decorate(db, vec![updated])
            .await?
            .pop()
            .ok_or_else(|| "Failed to build task response".to_string())
    }

    // ==================== DELETE ====================

    pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        daily_tasks::Entity::delete_by_id(id)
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
    ) -> Result<(Vec<DailyTask>, PaginationMeta), String> {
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

        let mut query = daily_tasks::Entity::find();

        if let Some(ids) = allowed_store_ids {
            query = query.filter(daily_tasks::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(daily_tasks::Column::StoreId.eq(store_id));
        }

        // Karyawan melihat tugas miliknya sendiri dan tugas tanpa penanggung
        // jawab (berlaku untuk semua staf toko).
        if let Some(employee_id) = forced_employee_id {
            query = query.filter(
                Condition::any()
                    .add(daily_tasks::Column::EmployeeId.eq(employee_id))
                    .add(daily_tasks::Column::EmployeeId.is_null()),
            );
        } else if let Some(employee_id) = params.employee_id {
            query = query.filter(daily_tasks::Column::EmployeeId.eq(employee_id));
        }

        if let Some(status) = params.status.as_deref() {
            let status = status.trim();
            if !status.is_empty() {
                query = query.filter(daily_tasks::Column::Status.eq(status));
            }
        }

        if let Some(task_date) = params.task_date {
            query = query.filter(daily_tasks::Column::TaskDate.eq(task_date));
        }

        if let Some(start_date) = params.start_date {
            query = query.filter(daily_tasks::Column::TaskDate.gte(start_date));
        }

        if let Some(end_date) = params.end_date {
            query = query.filter(daily_tasks::Column::TaskDate.lte(end_date));
        }

        query = query
            .order_by_desc(daily_tasks::Column::TaskDate)
            .order_by_desc(daily_tasks::Column::Id);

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
        models: Vec<daily_tasks::Model>,
    ) -> Result<Vec<DailyTask>, String> {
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
            .filter_map(|m| m.employee_id)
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

        let employee_map: HashMap<i64, String> = if employee_ids.is_empty() {
            HashMap::new()
        } else {
            employees::Entity::find()
                .select_only()
                .column(employees::Column::Id)
                .column(employees::Column::FullName)
                .filter(employees::Column::Id.is_in(employee_ids))
                .into_tuple::<(i64, String)>()
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .collect()
        };

        Ok(models
            .into_iter()
            .map(|model| DailyTask {
                store_name: store_map
                    .get(&model.store_id)
                    .cloned()
                    .unwrap_or_else(|| format!("Toko #{}", model.store_id)),
                employee_name: model
                    .employee_id
                    .and_then(|id| employee_map.get(&id).cloned()),
                id: model.id,
                store_id: model.store_id,
                employee_id: model.employee_id,
                title: model.title,
                description: model.description,
                task_date: model.task_date.format("%Y-%m-%d").to_string(),
                status: model.status,
                created_at: model.created_at.to_rfc3339(),
                updated_at: model.updated_at.to_rfc3339(),
            })
            .collect())
    }
}

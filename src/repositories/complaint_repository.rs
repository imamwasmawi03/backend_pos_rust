use std::collections::HashMap;

use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
};

use entity::{complaint_tickets, stores, users};

use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_complaint::{ComplaintItem, QueryParams};

/// Penanda error: tiket pengaduan tidak ditemukan.
pub const COMPLAINT_NOT_FOUND: &str = "ERR_COMPLAINT_NOT_FOUND";

/// Data tiket baru yang dibentuk service.
pub struct NewComplaint {
    pub ticket_number: String,
    pub user_id: i32,
    pub store_id: Option<i32>,
    pub subject: String,
    pub category: String,
    pub priority: String,
    pub description: String,
}

pub struct ComplaintRepository;

impl ComplaintRepository {
    // ==================== READ ====================

    pub async fn find_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<complaint_tickets::Model>, String> {
        complaint_tickets::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        new: NewComplaint,
    ) -> Result<ComplaintItem, String> {
        let now = Utc::now().fixed_offset();
        let model = complaint_tickets::ActiveModel {
            id: ActiveValue::NotSet,
            ticket_number: ActiveValue::Set(new.ticket_number),
            user_id: ActiveValue::Set(new.user_id),
            store_id: ActiveValue::Set(new.store_id),
            subject: ActiveValue::Set(new.subject),
            category: ActiveValue::Set(new.category),
            priority: ActiveValue::Set(new.priority),
            description: ActiveValue::Set(new.description),
            status: ActiveValue::Set("OPEN".to_string()),
            admin_response: ActiveValue::Set(None),
            handled_by: ActiveValue::Set(None),
            handled_at: ActiveValue::Set(None),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        };

        let inserted = model.insert(db).await.map_err(|e| e.to_string())?;

        Self::decorate(db, vec![inserted])
            .await?
            .pop()
            .ok_or_else(|| "Failed to build complaint response".to_string())
    }

    // ==================== UPDATE (SUPER_ADMIN) ====================

    pub async fn update_handling(
        db: &DatabaseConnection,
        id: i32,
        status: String,
        admin_response: Option<String>,
        priority: Option<String>,
        handled_by: i32,
    ) -> Result<ComplaintItem, String> {
        let model = Self::find_by_id(db, id)
            .await?
            .ok_or_else(|| COMPLAINT_NOT_FOUND.to_string())?;

        let now = Utc::now().fixed_offset();
        let mut active: complaint_tickets::ActiveModel = model.into();
        active.status = ActiveValue::Set(status);
        active.admin_response = ActiveValue::Set(admin_response);
        if let Some(priority) = priority {
            active.priority = ActiveValue::Set(priority);
        }
        active.handled_by = ActiveValue::Set(Some(handled_by));
        active.handled_at = ActiveValue::Set(Some(now));
        active.updated_at = ActiveValue::Set(now);

        let updated = active.update(db).await.map_err(|e| e.to_string())?;

        Self::decorate(db, vec![updated])
            .await?
            .pop()
            .ok_or_else(|| "Failed to build complaint response".to_string())
    }

    // ==================== LIST ====================

    /// Daftar tiket. `reporter_id = Some(id)` membatasi ke tiket milik user
    /// (OWNER/MANAGER/CASHIER); `None` berarti seluruh tiket (SUPER_ADMIN).
    pub async fn list(
        db: &DatabaseConnection,
        params: &QueryParams,
        reporter_id: Option<i32>,
    ) -> Result<(Vec<ComplaintItem>, PaginationMeta), String> {
        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);

        let mut query = complaint_tickets::Entity::find();

        if let Some(user_id) = reporter_id {
            query = query.filter(complaint_tickets::Column::UserId.eq(user_id));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(complaint_tickets::Column::StoreId.eq(store_id));
        }

        if let Some(status) = params
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            query = query.filter(complaint_tickets::Column::Status.eq(status));
        }

        if let Some(category) = params
            .category
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            query = query.filter(complaint_tickets::Column::Category.eq(category));
        }

        if let Some(priority) = params
            .priority
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            query = query.filter(complaint_tickets::Column::Priority.eq(priority));
        }

        let term = params.search.trim();
        if !term.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(complaint_tickets::Column::TicketNumber.contains(term))
                    .add(complaint_tickets::Column::Subject.contains(term))
                    .add(complaint_tickets::Column::Description.contains(term)),
            );
        }

        let paginator = query
            .order_by_desc(complaint_tickets::Column::CreatedAt)
            .order_by_desc(complaint_tickets::Column::Id)
            .paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let models = paginator
            .fetch_page(current_page.saturating_sub(1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let data = Self::decorate(db, models).await?;

        Ok((
            data,
            PaginationMeta {
                current_page,
                page_size: page_size as usize,
                total_items,
                total_pages: total_items.div_ceil(page_size as usize),
            },
        ))
    }

    // ==================== DECORATE ====================

    /// Lengkapi model dengan nama pelapor, toko, dan penindak lanjut.
    async fn decorate(
        db: &DatabaseConnection,
        models: Vec<complaint_tickets::Model>,
    ) -> Result<Vec<ComplaintItem>, String> {
        if models.is_empty() {
            return Ok(Vec::new());
        }

        let mut user_ids: Vec<i32> = Vec::new();
        let mut store_ids: Vec<i32> = Vec::new();

        for model in &models {
            user_ids.push(model.user_id);
            if let Some(handler) = model.handled_by {
                user_ids.push(handler);
            }
            if let Some(store_id) = model.store_id {
                store_ids.push(store_id);
            }
        }
        user_ids.sort_unstable();
        user_ids.dedup();
        store_ids.sort_unstable();
        store_ids.dedup();

        let users_map = users_map(db, &user_ids).await?;
        let stores_map = stores_map(db, &store_ids).await?;

        Ok(models
            .into_iter()
            .map(|model| {
                let reporter = users_map.get(&model.user_id);
                let handler = model.handled_by.and_then(|id| users_map.get(&id));

                ComplaintItem {
                    id: model.id,
                    ticket_number: model.ticket_number,
                    user_id: model.user_id,
                    user_name: reporter.map(|u| u.full_name.clone()).unwrap_or_default(),
                    user_email: reporter.map(|u| u.email.clone()).unwrap_or_default(),
                    user_role: reporter.map(|u| u.role.clone()).unwrap_or_default(),
                    store_id: model.store_id,
                    store_name: model.store_id.and_then(|id| stores_map.get(&id).cloned()),
                    subject: model.subject,
                    category: model.category,
                    priority: model.priority,
                    description: model.description,
                    status: model.status,
                    admin_response: model.admin_response,
                    handled_by: model.handled_by,
                    handled_by_name: handler.map(|u| u.full_name.clone()),
                    handled_at: model.handled_at.map(|date| date.to_rfc3339()),
                    created_at: model.created_at.to_rfc3339(),
                    updated_at: model.updated_at.to_rfc3339(),
                }
            })
            .collect())
    }
}

// ==================== HELPERS ====================

async fn users_map(
    db: &DatabaseConnection,
    user_ids: &[i32],
) -> Result<HashMap<i32, users::Model>, String> {
    if user_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let models = users::Entity::find()
        .filter(users::Column::Id.is_in(user_ids.to_vec()))
        .all(db)
        .await
        .map_err(|e| e.to_string())?;

    Ok(models.into_iter().map(|user| (user.id, user)).collect())
}

async fn stores_map(
    db: &DatabaseConnection,
    store_ids: &[i32],
) -> Result<HashMap<i32, String>, String> {
    if store_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = stores::Entity::find()
        .select_only()
        .column(stores::Column::Id)
        .column(stores::Column::NameStore)
        .filter(stores::Column::Id.is_in(store_ids.to_vec()))
        .into_tuple::<(i32, String)>()
        .all(db)
        .await
        .map_err(|e| e.to_string())?;

    Ok(rows.into_iter().collect())
}

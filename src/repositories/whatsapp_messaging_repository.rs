//! Repository messaging WhatsApp: template, broadcast, campaign, reminder.
//!
//! Repository **tidak** melakukan otorisasi. Semua filter toko ditentukan oleh
//! service setelah scope user diresolusi, sehingga tidak ada jalur query yang
//! bisa melewati batas tenant.

use chrono::{Datelike, Local, Utc};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, Condition, DatabaseConnection, EntityTrait,
    ExprTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set,
};

use entity::{
    whatsapp_broadcast_recipients, whatsapp_broadcasts, whatsapp_campaign_recipients,
    whatsapp_campaigns, whatsapp_reminders, whatsapp_templates,
};

use crate::dtos::dto_category::PaginationMeta;

pub struct TemplatePage {
    pub rows: Vec<whatsapp_templates::Model>,
    pub pagination: PaginationMeta,
}

pub struct BroadcastPage {
    pub rows: Vec<whatsapp_broadcasts::Model>,
    pub pagination: PaginationMeta,
}

pub struct CampaignPage {
    pub rows: Vec<whatsapp_campaigns::Model>,
    pub pagination: PaginationMeta,
}

pub struct ReminderPage {
    pub rows: Vec<whatsapp_reminders::Model>,
    pub pagination: PaginationMeta,
}

pub struct BroadcastRecipientPage {
    pub rows: Vec<whatsapp_broadcast_recipients::Model>,
    pub pagination: PaginationMeta,
}

pub struct CampaignRecipientPage {
    pub rows: Vec<whatsapp_campaign_recipients::Model>,
    pub pagination: PaginationMeta,
}

/// Penerima baru sebelum disimpan.
#[derive(Debug, Clone)]
pub struct NewRecipient {
    pub customer_id: Option<i32>,
    pub phone_number: String,
}

fn pagination(page: usize, page_size: usize, total: u64) -> PaginationMeta {
    let total_pages = if page_size == 0 {
        0
    } else {
        total.div_ceil(page_size as u64) as usize
    };
    PaginationMeta {
        current_page: page,
        page_size,
        total_items: total as usize,
        total_pages,
    }
}

pub struct WhatsAppMessagingRepository;

impl WhatsAppMessagingRepository {
    // ==================== TEMPLATES ====================

    pub async fn list_templates(
        db: &DatabaseConnection,
        store_ids: Option<Vec<i32>>,
        search: &str,
        category: &str,
        active_only: bool,
        page: usize,
        page_size: usize,
    ) -> Result<TemplatePage, String> {
        let mut query = whatsapp_templates::Entity::find();
        if let Some(ids) = store_ids {
            query = query.filter(whatsapp_templates::Column::StoreId.is_in(ids));
        }

        if !search.trim().is_empty() {
            let term = format!("%{}%", search.trim());
            query = query.filter(
                Condition::any()
                    .add(whatsapp_templates::Column::Name.like(&term))
                    .add(whatsapp_templates::Column::Body.like(&term)),
            );
        }
        if !category.trim().is_empty() {
            query = query.filter(
                whatsapp_templates::Column::Category.eq(category.trim().to_ascii_uppercase()),
            );
        }
        if active_only {
            query = query.filter(whatsapp_templates::Column::IsActive.eq(true));
        }

        let paginator = query
            .order_by_desc(whatsapp_templates::Column::UpdatedAt)
            .paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let rows = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;
        Ok(TemplatePage {
            rows,
            pagination: pagination(page, page_size, total),
        })
    }

    pub async fn find_template(
        db: &DatabaseConnection,
        store_id: i32,
        template_id: i32,
    ) -> Result<Option<whatsapp_templates::Model>, String> {
        whatsapp_templates::Entity::find_by_id(template_id)
            .filter(whatsapp_templates::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_template_raw(
        db: &DatabaseConnection,
        template_id: i32,
    ) -> Result<Option<whatsapp_templates::Model>, String> {
        whatsapp_templates::Entity::find_by_id(template_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn template_name_exists(
        db: &DatabaseConnection,
        store_id: i32,
        name: &str,
        except_id: Option<i32>,
    ) -> Result<bool, String> {
        let mut query = whatsapp_templates::Entity::find()
            .filter(whatsapp_templates::Column::StoreId.eq(store_id))
            .filter(whatsapp_templates::Column::Name.eq(name.trim()));
        if let Some(id) = except_id {
            query = query.filter(whatsapp_templates::Column::Id.ne(id));
        }
        Ok(query.one(db).await.map_err(|e| e.to_string())?.is_some())
    }

    pub async fn insert_template(
        db: &DatabaseConnection,
        store_id: i32,
        name: &str,
        category: &str,
        body: &str,
        is_active: bool,
        created_by: Option<i32>,
    ) -> Result<whatsapp_templates::Model, String> {
        let now = Utc::now().fixed_offset();
        whatsapp_templates::ActiveModel {
            store_id: Set(store_id),
            name: Set(name.trim().to_string()),
            category: Set(category.to_ascii_uppercase()),
            body: Set(body.trim().to_string()),
            is_active: Set(is_active),
            created_by: Set(created_by),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn update_template(
        db: &DatabaseConnection,
        template_id: i32,
        name: Option<&str>,
        category: Option<&str>,
        body: Option<&str>,
        is_active: Option<bool>,
    ) -> Result<whatsapp_templates::Model, String> {
        let mut model = whatsapp_templates::ActiveModel {
            id: Set(template_id),
            updated_at: Set(Utc::now().fixed_offset()),
            ..Default::default()
        };
        if let Some(value) = name {
            model.name = Set(value.trim().to_string());
        }
        if let Some(value) = category {
            model.category = Set(value.to_ascii_uppercase());
        }
        if let Some(value) = body {
            model.body = Set(value.trim().to_string());
        }
        if let Some(value) = is_active {
            model.is_active = Set(value);
        }
        model.update(db).await.map_err(|e| e.to_string())
    }

    pub async fn delete_template(db: &DatabaseConnection, template_id: i32) -> Result<(), String> {
        whatsapp_templates::Entity::delete_by_id(template_id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ==================== BROADCASTS ====================

    pub async fn list_broadcasts(
        db: &DatabaseConnection,
        store_ids: Option<Vec<i32>>,
        search: &str,
        status: &str,
        page: usize,
        page_size: usize,
    ) -> Result<BroadcastPage, String> {
        let mut query = whatsapp_broadcasts::Entity::find();
        if let Some(ids) = store_ids {
            query = query.filter(whatsapp_broadcasts::Column::StoreId.is_in(ids));
        }
        if !search.trim().is_empty() {
            query = query
                .filter(whatsapp_broadcasts::Column::Name.like(&format!("%{}%", search.trim())));
        }
        if !status.trim().is_empty() {
            query = query
                .filter(whatsapp_broadcasts::Column::Status.eq(status.trim().to_ascii_uppercase()));
        }
        let paginator = query
            .order_by_desc(whatsapp_broadcasts::Column::CreatedAt)
            .paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let rows = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;
        Ok(BroadcastPage {
            rows,
            pagination: pagination(page, page_size, total),
        })
    }

    pub async fn find_broadcast(
        db: &DatabaseConnection,
        store_id: i32,
        broadcast_id: i32,
    ) -> Result<Option<whatsapp_broadcasts::Model>, String> {
        whatsapp_broadcasts::Entity::find_by_id(broadcast_id)
            .filter(whatsapp_broadcasts::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_broadcast_raw(
        db: &DatabaseConnection,
        broadcast_id: i32,
    ) -> Result<Option<whatsapp_broadcasts::Model>, String> {
        whatsapp_broadcasts::Entity::find_by_id(broadcast_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_broadcast(
        db: &DatabaseConnection,
        store_id: i32,
        name: &str,
        template_id: Option<i32>,
        message_body: &str,
        audience: &str,
        status: &str,
        session_id: Option<i32>,
        scheduled_at: Option<chrono::DateTime<chrono::FixedOffset>>,
        created_by: Option<i32>,
    ) -> Result<whatsapp_broadcasts::Model, String> {
        let now = Utc::now().fixed_offset();
        whatsapp_broadcasts::ActiveModel {
            store_id: Set(store_id),
            name: Set(name.trim().to_string()),
            template_id: Set(template_id),
            message_body: Set(message_body.to_string()),
            audience: Set(audience.to_ascii_uppercase()),
            status: Set(status.to_string()),
            session_id: Set(session_id),
            scheduled_at: Set(scheduled_at),
            created_by: Set(created_by),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn set_broadcast_status(
        db: &DatabaseConnection,
        broadcast_id: i32,
        status: &str,
    ) -> Result<(), String> {
        whatsapp_broadcasts::Entity::update_many()
            .col_expr(
                whatsapp_broadcasts::Column::Status,
                Expr::value(status.to_string()),
            )
            .col_expr(
                whatsapp_broadcasts::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_broadcasts::Column::Id.eq(broadcast_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn set_broadcast_total(
        db: &DatabaseConnection,
        broadcast_id: i32,
        total: i32,
    ) -> Result<(), String> {
        whatsapp_broadcasts::Entity::update_many()
            .col_expr(
                whatsapp_broadcasts::Column::TotalRecipients,
                Expr::value(total),
            )
            .filter(whatsapp_broadcasts::Column::Id.eq(broadcast_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn delete_broadcast(
        db: &DatabaseConnection,
        broadcast_id: i32,
    ) -> Result<(), String> {
        whatsapp_broadcasts::Entity::delete_by_id(broadcast_id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn insert_broadcast_recipients(
        db: &DatabaseConnection,
        broadcast_id: i32,
        store_id: i32,
        recipients: &[NewRecipient],
    ) -> Result<usize, String> {
        if recipients.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().fixed_offset();
        let models: Vec<whatsapp_broadcast_recipients::ActiveModel> = recipients
            .iter()
            .map(|recipient| whatsapp_broadcast_recipients::ActiveModel {
                broadcast_id: Set(broadcast_id),
                store_id: Set(store_id),
                customer_id: Set(recipient.customer_id),
                phone_number: Set(recipient.phone_number.clone()),
                status: Set("PENDING".into()),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            })
            .collect();

        whatsapp_broadcast_recipients::Entity::insert_many(models)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(recipients.len())
    }

    pub async fn list_broadcast_recipients(
        db: &DatabaseConnection,
        broadcast_id: i32,
        status: &str,
        page: usize,
        page_size: usize,
    ) -> Result<BroadcastRecipientPage, String> {
        let mut query = whatsapp_broadcast_recipients::Entity::find()
            .filter(whatsapp_broadcast_recipients::Column::BroadcastId.eq(broadcast_id));
        if !status.trim().is_empty() {
            query = query.filter(
                whatsapp_broadcast_recipients::Column::Status
                    .eq(status.trim().to_ascii_uppercase()),
            );
        }
        let paginator = query
            .order_by_asc(whatsapp_broadcast_recipients::Column::Id)
            .paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let rows = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;
        Ok(BroadcastRecipientPage {
            rows,
            pagination: pagination(page, page_size, total),
        })
    }

    pub async fn pending_broadcast_recipients(
        db: &DatabaseConnection,
        broadcast_id: i32,
        limit: u64,
    ) -> Result<Vec<whatsapp_broadcast_recipients::Model>, String> {
        whatsapp_broadcast_recipients::Entity::find()
            .filter(whatsapp_broadcast_recipients::Column::BroadcastId.eq(broadcast_id))
            .filter(whatsapp_broadcast_recipients::Column::Status.eq("PENDING"))
            .order_by_asc(whatsapp_broadcast_recipients::Column::Id)
            .limit(limit)
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_broadcast_recipient(
        db: &DatabaseConnection,
        recipient_id: i32,
    ) -> Result<Option<whatsapp_broadcast_recipients::Model>, String> {
        whatsapp_broadcast_recipients::Entity::find_by_id(recipient_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Klaim atomik. Hanya satu consumer yang boleh memproses satu baris.
    pub async fn claim_broadcast_recipient(
        db: &DatabaseConnection,
        recipient_id: i32,
    ) -> Result<bool, String> {
        let result = whatsapp_broadcast_recipients::Entity::update_many()
            .col_expr(
                whatsapp_broadcast_recipients::Column::Status,
                Expr::value("QUEUED"),
            )
            .col_expr(
                whatsapp_broadcast_recipients::Column::Attempts,
                Expr::col(whatsapp_broadcast_recipients::Column::Attempts).add(1),
            )
            .col_expr(
                whatsapp_broadcast_recipients::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_broadcast_recipients::Column::Id.eq(recipient_id))
            .filter(whatsapp_broadcast_recipients::Column::Status.eq("PENDING"))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(result.rows_affected > 0)
    }

    pub async fn reset_broadcast_recipient_pending(
        db: &DatabaseConnection,
        recipient_id: i32,
    ) -> Result<(), String> {
        whatsapp_broadcast_recipients::Entity::update_many()
            .col_expr(
                whatsapp_broadcast_recipients::Column::Status,
                Expr::value("PENDING"),
            )
            .filter(whatsapp_broadcast_recipients::Column::Id.eq(recipient_id))
            .filter(whatsapp_broadcast_recipients::Column::Status.eq("QUEUED"))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Selesaikan baris yang masih `QUEUED`; duplikat job diabaikan.
    pub async fn finish_broadcast_recipient(
        db: &DatabaseConnection,
        recipient_id: i32,
        status: &str,
        error: Option<&str>,
        log_id: Option<i32>,
    ) -> Result<(), String> {
        let now = Utc::now().fixed_offset();
        let mut update = whatsapp_broadcast_recipients::Entity::update_many()
            .col_expr(
                whatsapp_broadcast_recipients::Column::Status,
                Expr::value(status.to_string()),
            )
            .col_expr(
                whatsapp_broadcast_recipients::Column::UpdatedAt,
                Expr::value(now),
            )
            .filter(whatsapp_broadcast_recipients::Column::Id.eq(recipient_id))
            .filter(whatsapp_broadcast_recipients::Column::Status.eq("QUEUED"));
        if status == "SENT" {
            update = update.col_expr(
                whatsapp_broadcast_recipients::Column::SentAt,
                Expr::value(now),
            );
        }
        if let Some(error) = error {
            update = update.col_expr(
                whatsapp_broadcast_recipients::Column::ErrorMessage,
                Expr::value(error.chars().take(255).collect::<String>()),
            );
        }
        if let Some(log_id) = log_id {
            update = update.col_expr(
                whatsapp_broadcast_recipients::Column::MessageLogId,
                Expr::value(log_id),
            );
        }
        update.exec(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn count_broadcast_recipients(
        db: &DatabaseConnection,
        broadcast_id: i32,
        statuses: &[&str],
    ) -> Result<u64, String> {
        whatsapp_broadcast_recipients::Entity::find()
            .filter(whatsapp_broadcast_recipients::Column::BroadcastId.eq(broadcast_id))
            .filter(whatsapp_broadcast_recipients::Column::Status.is_in(statuses.to_vec()))
            .count(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Perbarui statistik broadcast dan tandai selesai bila tidak ada sisa.
    pub async fn refresh_broadcast_stats(
        db: &DatabaseConnection,
        broadcast_id: i32,
    ) -> Result<(), String> {
        let sent = Self::count_broadcast_recipients(db, broadcast_id, &["SENT"]).await?;
        let failed =
            Self::count_broadcast_recipients(db, broadcast_id, &["FAILED", "SKIPPED"]).await?;
        let pending =
            Self::count_broadcast_recipients(db, broadcast_id, &["PENDING", "QUEUED"]).await?;

        let mut update = whatsapp_broadcasts::Entity::update_many()
            .col_expr(
                whatsapp_broadcasts::Column::SentCount,
                Expr::value(sent as i32),
            )
            .col_expr(
                whatsapp_broadcasts::Column::FailedCount,
                Expr::value(failed as i32),
            )
            .col_expr(
                whatsapp_broadcasts::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_broadcasts::Column::Id.eq(broadcast_id))
            .filter(whatsapp_broadcasts::Column::Status.ne("CANCELLED"));
        if pending == 0 {
            let final_status = if sent == 0 && failed > 0 {
                "FAILED"
            } else {
                "COMPLETED"
            };
            update = update.col_expr(
                whatsapp_broadcasts::Column::Status,
                Expr::value(final_status),
            );
        }
        update.exec(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn due_broadcasts(
        db: &DatabaseConnection,
        now: chrono::DateTime<chrono::FixedOffset>,
        limit: u64,
    ) -> Result<Vec<whatsapp_broadcasts::Model>, String> {
        whatsapp_broadcasts::Entity::find()
            .filter(whatsapp_broadcasts::Column::Status.eq("SCHEDULED"))
            .filter(whatsapp_broadcasts::Column::ScheduledAt.lte(now))
            .order_by_asc(whatsapp_broadcasts::Column::ScheduledAt)
            .limit(limit)
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Broadcast yang masih punya penerima tertunda (pulih setelah restart).
    pub async fn resumable_broadcasts(
        db: &DatabaseConnection,
        limit: u64,
    ) -> Result<Vec<whatsapp_broadcasts::Model>, String> {
        whatsapp_broadcasts::Entity::find()
            .filter(whatsapp_broadcasts::Column::Status.is_in(["QUEUED", "RUNNING"]))
            .order_by_asc(whatsapp_broadcasts::Column::Id)
            .limit(limit)
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== CAMPAIGNS ====================

    pub async fn list_campaigns(
        db: &DatabaseConnection,
        store_ids: Option<Vec<i32>>,
        search: &str,
        status: &str,
        page: usize,
        page_size: usize,
    ) -> Result<CampaignPage, String> {
        let mut query = whatsapp_campaigns::Entity::find();
        if let Some(ids) = store_ids {
            query = query.filter(whatsapp_campaigns::Column::StoreId.is_in(ids));
        }
        if !search.trim().is_empty() {
            query = query
                .filter(whatsapp_campaigns::Column::Name.like(&format!("%{}%", search.trim())));
        }
        if !status.trim().is_empty() {
            query = query
                .filter(whatsapp_campaigns::Column::Status.eq(status.trim().to_ascii_uppercase()));
        }
        let paginator = query
            .order_by_desc(whatsapp_campaigns::Column::CreatedAt)
            .paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let rows = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;
        Ok(CampaignPage {
            rows,
            pagination: pagination(page, page_size, total),
        })
    }

    pub async fn find_campaign(
        db: &DatabaseConnection,
        store_id: i32,
        campaign_id: i32,
    ) -> Result<Option<whatsapp_campaigns::Model>, String> {
        whatsapp_campaigns::Entity::find_by_id(campaign_id)
            .filter(whatsapp_campaigns::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_campaign_raw(
        db: &DatabaseConnection,
        campaign_id: i32,
    ) -> Result<Option<whatsapp_campaigns::Model>, String> {
        whatsapp_campaigns::Entity::find_by_id(campaign_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_campaign(
        db: &DatabaseConnection,
        store_id: i32,
        name: &str,
        template_id: Option<i32>,
        message_body: &str,
        audience: &str,
        status: &str,
        session_id: Option<i32>,
        scheduled_at: Option<chrono::DateTime<chrono::FixedOffset>>,
        throttle_per_minute: i32,
        created_by: Option<i32>,
    ) -> Result<whatsapp_campaigns::Model, String> {
        let now = Utc::now().fixed_offset();
        whatsapp_campaigns::ActiveModel {
            store_id: Set(store_id),
            name: Set(name.trim().to_string()),
            template_id: Set(template_id),
            message_body: Set(message_body.to_string()),
            audience: Set(audience.to_ascii_uppercase()),
            status: Set(status.to_string()),
            session_id: Set(session_id),
            scheduled_at: Set(scheduled_at),
            throttle_per_minute: Set(throttle_per_minute),
            created_by: Set(created_by),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn set_campaign_status(
        db: &DatabaseConnection,
        campaign_id: i32,
        status: &str,
    ) -> Result<(), String> {
        whatsapp_campaigns::Entity::update_many()
            .col_expr(
                whatsapp_campaigns::Column::Status,
                Expr::value(status.to_string()),
            )
            .col_expr(
                whatsapp_campaigns::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_campaigns::Column::Id.eq(campaign_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn set_campaign_total(
        db: &DatabaseConnection,
        campaign_id: i32,
        total: i32,
    ) -> Result<(), String> {
        whatsapp_campaigns::Entity::update_many()
            .col_expr(
                whatsapp_campaigns::Column::TotalRecipients,
                Expr::value(total),
            )
            .filter(whatsapp_campaigns::Column::Id.eq(campaign_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn touch_campaign_run(
        db: &DatabaseConnection,
        campaign_id: i32,
    ) -> Result<(), String> {
        whatsapp_campaigns::Entity::update_many()
            .col_expr(
                whatsapp_campaigns::Column::LastRunAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_campaigns::Column::Id.eq(campaign_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn delete_campaign(db: &DatabaseConnection, campaign_id: i32) -> Result<(), String> {
        whatsapp_campaigns::Entity::delete_by_id(campaign_id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn insert_campaign_recipients(
        db: &DatabaseConnection,
        campaign_id: i32,
        store_id: i32,
        recipients: &[NewRecipient],
    ) -> Result<usize, String> {
        if recipients.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().fixed_offset();
        let models: Vec<whatsapp_campaign_recipients::ActiveModel> = recipients
            .iter()
            .map(|recipient| whatsapp_campaign_recipients::ActiveModel {
                campaign_id: Set(campaign_id),
                store_id: Set(store_id),
                customer_id: Set(recipient.customer_id),
                phone_number: Set(recipient.phone_number.clone()),
                status: Set("PENDING".into()),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            })
            .collect();

        whatsapp_campaign_recipients::Entity::insert_many(models)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(recipients.len())
    }

    pub async fn list_campaign_recipients(
        db: &DatabaseConnection,
        campaign_id: i32,
        status: &str,
        page: usize,
        page_size: usize,
    ) -> Result<CampaignRecipientPage, String> {
        let mut query = whatsapp_campaign_recipients::Entity::find()
            .filter(whatsapp_campaign_recipients::Column::CampaignId.eq(campaign_id));
        if !status.trim().is_empty() {
            query = query.filter(
                whatsapp_campaign_recipients::Column::Status.eq(status.trim().to_ascii_uppercase()),
            );
        }
        let paginator = query
            .order_by_asc(whatsapp_campaign_recipients::Column::Id)
            .paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let rows = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;
        Ok(CampaignRecipientPage {
            rows,
            pagination: pagination(page, page_size, total),
        })
    }

    pub async fn pending_campaign_recipients(
        db: &DatabaseConnection,
        campaign_id: i32,
        limit: u64,
    ) -> Result<Vec<whatsapp_campaign_recipients::Model>, String> {
        whatsapp_campaign_recipients::Entity::find()
            .filter(whatsapp_campaign_recipients::Column::CampaignId.eq(campaign_id))
            .filter(whatsapp_campaign_recipients::Column::Status.eq("PENDING"))
            .order_by_asc(whatsapp_campaign_recipients::Column::Id)
            .limit(limit)
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_campaign_recipient(
        db: &DatabaseConnection,
        recipient_id: i32,
    ) -> Result<Option<whatsapp_campaign_recipients::Model>, String> {
        whatsapp_campaign_recipients::Entity::find_by_id(recipient_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn claim_campaign_recipient(
        db: &DatabaseConnection,
        recipient_id: i32,
    ) -> Result<bool, String> {
        let result = whatsapp_campaign_recipients::Entity::update_many()
            .col_expr(
                whatsapp_campaign_recipients::Column::Status,
                Expr::value("QUEUED"),
            )
            .col_expr(
                whatsapp_campaign_recipients::Column::Attempts,
                Expr::col(whatsapp_campaign_recipients::Column::Attempts).add(1),
            )
            .col_expr(
                whatsapp_campaign_recipients::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_campaign_recipients::Column::Id.eq(recipient_id))
            .filter(whatsapp_campaign_recipients::Column::Status.eq("PENDING"))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(result.rows_affected > 0)
    }

    pub async fn reset_campaign_recipient_pending(
        db: &DatabaseConnection,
        recipient_id: i32,
    ) -> Result<(), String> {
        whatsapp_campaign_recipients::Entity::update_many()
            .col_expr(
                whatsapp_campaign_recipients::Column::Status,
                Expr::value("PENDING"),
            )
            .filter(whatsapp_campaign_recipients::Column::Id.eq(recipient_id))
            .filter(whatsapp_campaign_recipients::Column::Status.eq("QUEUED"))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn finish_campaign_recipient(
        db: &DatabaseConnection,
        recipient_id: i32,
        status: &str,
        error: Option<&str>,
        log_id: Option<i32>,
    ) -> Result<(), String> {
        let now = Utc::now().fixed_offset();
        let mut update = whatsapp_campaign_recipients::Entity::update_many()
            .col_expr(
                whatsapp_campaign_recipients::Column::Status,
                Expr::value(status.to_string()),
            )
            .col_expr(
                whatsapp_campaign_recipients::Column::UpdatedAt,
                Expr::value(now),
            )
            .filter(whatsapp_campaign_recipients::Column::Id.eq(recipient_id))
            .filter(whatsapp_campaign_recipients::Column::Status.eq("QUEUED"));
        if status == "SENT" {
            update = update.col_expr(
                whatsapp_campaign_recipients::Column::SentAt,
                Expr::value(now),
            );
        }
        if let Some(error) = error {
            update = update.col_expr(
                whatsapp_campaign_recipients::Column::ErrorMessage,
                Expr::value(error.chars().take(255).collect::<String>()),
            );
        }
        if let Some(log_id) = log_id {
            update = update.col_expr(
                whatsapp_campaign_recipients::Column::MessageLogId,
                Expr::value(log_id),
            );
        }
        update.exec(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn count_campaign_recipients(
        db: &DatabaseConnection,
        campaign_id: i32,
        statuses: &[&str],
    ) -> Result<u64, String> {
        whatsapp_campaign_recipients::Entity::find()
            .filter(whatsapp_campaign_recipients::Column::CampaignId.eq(campaign_id))
            .filter(whatsapp_campaign_recipients::Column::Status.is_in(statuses.to_vec()))
            .count(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn refresh_campaign_stats(
        db: &DatabaseConnection,
        campaign_id: i32,
    ) -> Result<(), String> {
        let sent = Self::count_campaign_recipients(db, campaign_id, &["SENT"]).await?;
        let failed =
            Self::count_campaign_recipients(db, campaign_id, &["FAILED", "SKIPPED"]).await?;
        let pending =
            Self::count_campaign_recipients(db, campaign_id, &["PENDING", "QUEUED"]).await?;

        let mut update = whatsapp_campaigns::Entity::update_many()
            .col_expr(
                whatsapp_campaigns::Column::SentCount,
                Expr::value(sent as i32),
            )
            .col_expr(
                whatsapp_campaigns::Column::FailedCount,
                Expr::value(failed as i32),
            )
            .col_expr(
                whatsapp_campaigns::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_campaigns::Column::Id.eq(campaign_id))
            .filter(whatsapp_campaigns::Column::Status.ne("CANCELLED"));
        if pending == 0 {
            let final_status = if sent == 0 && failed > 0 {
                "FAILED"
            } else {
                "COMPLETED"
            };
            update = update.col_expr(
                whatsapp_campaigns::Column::Status,
                Expr::value(final_status),
            );
        }
        update.exec(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn due_campaigns(
        db: &DatabaseConnection,
        now: chrono::DateTime<chrono::FixedOffset>,
        limit: u64,
    ) -> Result<Vec<whatsapp_campaigns::Model>, String> {
        whatsapp_campaigns::Entity::find()
            .filter(whatsapp_campaigns::Column::Status.eq("SCHEDULED"))
            .filter(whatsapp_campaigns::Column::ScheduledAt.lte(now))
            .order_by_asc(whatsapp_campaigns::Column::ScheduledAt)
            .limit(limit)
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn running_campaigns(
        db: &DatabaseConnection,
        limit: u64,
    ) -> Result<Vec<whatsapp_campaigns::Model>, String> {
        whatsapp_campaigns::Entity::find()
            .filter(whatsapp_campaigns::Column::Status.eq("RUNNING"))
            .order_by_asc(whatsapp_campaigns::Column::Id)
            .limit(limit)
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== REMINDERS ====================

    pub async fn list_reminders(
        db: &DatabaseConnection,
        store_ids: Option<Vec<i32>>,
        search: &str,
        status: &str,
        page: usize,
        page_size: usize,
    ) -> Result<ReminderPage, String> {
        let mut query = whatsapp_reminders::Entity::find();
        if let Some(ids) = store_ids {
            query = query.filter(whatsapp_reminders::Column::StoreId.is_in(ids));
        }
        if !search.trim().is_empty() {
            query = query.filter(
                whatsapp_reminders::Column::PhoneNumber.like(&format!("%{}%", search.trim())),
            );
        }
        if !status.trim().is_empty() {
            query = query
                .filter(whatsapp_reminders::Column::Status.eq(status.trim().to_ascii_uppercase()));
        }
        let paginator = query
            .order_by_asc(whatsapp_reminders::Column::RemindAt)
            .paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let rows = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;
        Ok(ReminderPage {
            rows,
            pagination: pagination(page, page_size, total),
        })
    }

    pub async fn find_reminder(
        db: &DatabaseConnection,
        store_id: i32,
        reminder_id: i32,
    ) -> Result<Option<whatsapp_reminders::Model>, String> {
        whatsapp_reminders::Entity::find_by_id(reminder_id)
            .filter(whatsapp_reminders::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_reminder_raw(
        db: &DatabaseConnection,
        reminder_id: i32,
    ) -> Result<Option<whatsapp_reminders::Model>, String> {
        whatsapp_reminders::Entity::find_by_id(reminder_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_reminder(
        db: &DatabaseConnection,
        store_id: i32,
        customer_id: Option<i32>,
        phone_number: &str,
        template_id: Option<i32>,
        message_body: &str,
        remind_at: chrono::DateTime<chrono::FixedOffset>,
        recurrence: &str,
        created_by: Option<i32>,
    ) -> Result<whatsapp_reminders::Model, String> {
        let now = Utc::now().fixed_offset();
        whatsapp_reminders::ActiveModel {
            store_id: Set(store_id),
            customer_id: Set(customer_id),
            phone_number: Set(phone_number.to_string()),
            template_id: Set(template_id),
            message_body: Set(message_body.to_string()),
            remind_at: Set(remind_at),
            status: Set("SCHEDULED".into()),
            recurrence: Set(recurrence.to_ascii_uppercase()),
            created_by: Set(created_by),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn update_reminder(
        db: &DatabaseConnection,
        reminder_id: i32,
        customer_id: Option<Option<i32>>,
        phone_number: Option<&str>,
        template_id: Option<Option<i32>>,
        message_body: Option<&str>,
        remind_at: Option<chrono::DateTime<chrono::FixedOffset>>,
        recurrence: Option<&str>,
    ) -> Result<whatsapp_reminders::Model, String> {
        let mut model = whatsapp_reminders::ActiveModel {
            id: Set(reminder_id),
            updated_at: Set(Utc::now().fixed_offset()),
            ..Default::default()
        };
        if let Some(value) = customer_id {
            model.customer_id = Set(value);
        }
        if let Some(value) = phone_number {
            model.phone_number = Set(value.to_string());
        }
        if let Some(value) = template_id {
            model.template_id = Set(value);
        }
        if let Some(value) = message_body {
            model.message_body = Set(value.to_string());
        }
        if let Some(value) = remind_at {
            model.remind_at = Set(value);
            model.status = Set("SCHEDULED".into());
        }
        if let Some(value) = recurrence {
            model.recurrence = Set(value.to_ascii_uppercase());
        }
        model.update(db).await.map_err(|e| e.to_string())
    }

    pub async fn delete_reminder(db: &DatabaseConnection, reminder_id: i32) -> Result<(), String> {
        whatsapp_reminders::Entity::delete_by_id(reminder_id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn set_reminder_status(
        db: &DatabaseConnection,
        reminder_id: i32,
        status: &str,
    ) -> Result<(), String> {
        whatsapp_reminders::Entity::update_many()
            .col_expr(
                whatsapp_reminders::Column::Status,
                Expr::value(status.to_string()),
            )
            .col_expr(
                whatsapp_reminders::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_reminders::Column::Id.eq(reminder_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn due_reminders(
        db: &DatabaseConnection,
        now: chrono::DateTime<chrono::FixedOffset>,
        limit: u64,
    ) -> Result<Vec<whatsapp_reminders::Model>, String> {
        whatsapp_reminders::Entity::find()
            .filter(whatsapp_reminders::Column::Status.eq("SCHEDULED"))
            .filter(whatsapp_reminders::Column::RemindAt.lte(now))
            .order_by_asc(whatsapp_reminders::Column::RemindAt)
            .limit(limit)
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Klaim atomik reminder agar tidak dikirim dua kali.
    pub async fn claim_reminder(db: &DatabaseConnection, reminder_id: i32) -> Result<bool, String> {
        let result = whatsapp_reminders::Entity::update_many()
            .col_expr(whatsapp_reminders::Column::Status, Expr::value("QUEUED"))
            .col_expr(
                whatsapp_reminders::Column::Attempts,
                Expr::col(whatsapp_reminders::Column::Attempts).add(1),
            )
            .col_expr(
                whatsapp_reminders::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(whatsapp_reminders::Column::Id.eq(reminder_id))
            .filter(whatsapp_reminders::Column::Status.eq("SCHEDULED"))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(result.rows_affected > 0)
    }

    pub async fn reset_reminder_scheduled(
        db: &DatabaseConnection,
        reminder_id: i32,
        error: &str,
    ) -> Result<(), String> {
        whatsapp_reminders::Entity::update_many()
            .col_expr(whatsapp_reminders::Column::Status, Expr::value("SCHEDULED"))
            .col_expr(
                whatsapp_reminders::Column::ErrorMessage,
                Expr::value(error.chars().take(255).collect::<String>()),
            )
            .filter(whatsapp_reminders::Column::Id.eq(reminder_id))
            .filter(whatsapp_reminders::Column::Status.eq("QUEUED"))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn finish_reminder(
        db: &DatabaseConnection,
        reminder_id: i32,
        status: &str,
        error: Option<&str>,
        log_id: Option<i32>,
        next_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    ) -> Result<(), String> {
        let now = Utc::now().fixed_offset();
        let mut update = whatsapp_reminders::Entity::update_many()
            .col_expr(whatsapp_reminders::Column::UpdatedAt, Expr::value(now))
            .filter(whatsapp_reminders::Column::Id.eq(reminder_id));
        match next_at {
            Some(next) => {
                update = update
                    .col_expr(whatsapp_reminders::Column::Status, Expr::value("SCHEDULED"))
                    .col_expr(whatsapp_reminders::Column::RemindAt, Expr::value(next))
                    .col_expr(whatsapp_reminders::Column::Attempts, Expr::value(0))
                    .col_expr(whatsapp_reminders::Column::SentAt, Expr::value(now));
            }
            None => {
                update = update.col_expr(
                    whatsapp_reminders::Column::Status,
                    Expr::value(status.to_string()),
                );
                if status == "SENT" {
                    update = update.col_expr(whatsapp_reminders::Column::SentAt, Expr::value(now));
                }
            }
        }
        if let Some(error) = error {
            update = update.col_expr(
                whatsapp_reminders::Column::ErrorMessage,
                Expr::value(error.chars().take(255).collect::<String>()),
            );
        }
        if let Some(log_id) = log_id {
            update = update.col_expr(
                whatsapp_reminders::Column::MessageLogId,
                Expr::value(log_id),
            );
        }
        update.exec(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    // ==================== AUDIENCE ====================

    /// Ambil pelanggan yang cocok dengan audiens broadcast/campaign.
    ///
    /// - `ALL`: pelanggan aktif dengan nomor telepon.
    /// - `MEMBERS`: pelanggan aktif yang member.
    /// - `BIRTHDAY`: pelanggan aktif yang berulang tahun hari ini.
    /// - `INACTIVE`: pelanggan non-aktif (untuk reaktivasi).
    /// - `CUSTOM`: hanya `customer_ids` yang dikirim.
    pub async fn eligible_customers(
        db: &DatabaseConnection,
        store_id: i32,
        audience: &str,
        customer_ids: Option<&[i32]>,
    ) -> Result<Vec<NewRecipient>, String> {
        use entity::customers;

        let audience = audience.trim().to_ascii_uppercase();
        let mut query = customers::Entity::find()
            .filter(customers::Column::StoreId.eq(store_id))
            .filter(customers::Column::Phone.ne(""));

        match audience.as_str() {
            "MEMBERS" => {
                query = query.filter(customers::Column::IsMember.eq(true));
            }
            "INACTIVE" => {
                query = query.filter(
                    Condition::any()
                        .add(customers::Column::IsActive.eq("false"))
                        .add(customers::Column::IsActive.eq("0")),
                );
            }
            "CUSTOM" => {
                let ids = customer_ids.unwrap_or(&[]);
                if ids.is_empty() {
                    return Ok(Vec::new());
                }
                query = query.filter(customers::Column::Id.is_in(ids.to_vec()));
            }
            _ => {
                query = query
                    .filter(customers::Column::IsActive.ne("false"))
                    .filter(customers::Column::IsActive.ne("0"));
            }
        }

        let rows = query.all(db).await.map_err(|e| e.to_string())?;
        let today = Local::now().date_naive();

        let mut seen = std::collections::BTreeSet::new();
        let mut recipients = Vec::new();
        for row in rows {
            if audience == "BIRTHDAY" {
                let matches_today = row
                    .date_of_birth
                    .map(|date| date.month() == today.month() && date.day() == today.day())
                    .unwrap_or(false);
                if !matches_today {
                    continue;
                }
            }
            let phone = row.phone.trim().to_string();
            if phone.is_empty() || !seen.insert(phone.clone()) {
                continue;
            }
            recipients.push(NewRecipient {
                customer_id: Some(row.id),
                phone_number: phone,
            });
        }
        Ok(recipients)
    }
}

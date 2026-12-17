//! Service broadcast, template, campaign, dan reminder WhatsApp.
//!
//! Aturan bisnis + otorisasi tenant berada di sini. `store_id` dari klien
//! hanyalah permintaan; setiap operasi melewati [`crate::services::scope`].
//! Pengiriman selalu lewat antrean dan memakai worker WhatsApp yang sudah ada
//! (`WhatsAppManager`), bukan koneksi baru per request.

use chrono::{DateTime, Duration, FixedOffset, Local, NaiveDateTime, Utc};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use validator::Validate;

use crate::auth::{AuthUser, Role};
use crate::config::messaging as cfg;
use crate::dtos::dto_whatsapp_messaging as dto;
use crate::repositories::whatsapp_messaging_repository::WhatsAppMessagingRepository;
use crate::repositories::whatsapp_repository::WhatsAppRepository;
use crate::services::queue::{MessagingJob, QueuePublisher};
use crate::services::scope::{ensure_store_allowed, resolve_store_scope, ScopeError, StoreScope};
use crate::services::whatsapp_service::{normalize_phone, WhatsAppService};

crate::feature_error! {
    pub enum WhatsAppMessagingError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Unavailable,
        Internal,
    }
}

impl From<ScopeError> for WhatsAppMessagingError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => {
                WhatsAppMessagingError::Forbidden(denied.message().to_string())
            }
            ScopeError::Internal(e) => {
                tracing::error!("Messaging scope resolution failed: {e}");
                WhatsAppMessagingError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

impl From<String> for WhatsAppMessagingError {
    fn from(value: String) -> Self {
        tracing::error!("Messaging internal error: {value}");
        WhatsAppMessagingError::Internal(
            "Internal error while processing WhatsApp messaging request".into(),
        )
    }
}

fn internal(context: &str, error: impl std::fmt::Display) -> WhatsAppMessagingError {
    tracing::error!("{context}: {error}");
    WhatsAppMessagingError::Internal(format!("{context} failed"))
}

fn ensure_can_manage(auth: &AuthUser) -> Result<(), WhatsAppMessagingError> {
    match auth.parsed_role() {
        Some(Role::Owner) | Some(Role::Manager) => Ok(()),
        Some(role) if role.is_global() => Ok(()),
        _ => Err(WhatsAppMessagingError::Forbidden(
            "Forbidden: only owner or manager can manage WhatsApp messaging".into(),
        )),
    }
}

fn single_store(scope: StoreScope) -> Result<i32, WhatsAppMessagingError> {
    match scope.ids() {
        Some(ids) if ids.len() == 1 => Ok(ids[0]),
        _ => Err(WhatsAppMessagingError::Validation(
            "store_id is required because more than one store is accessible".into(),
        )),
    }
}

fn parse_datetime(value: &str) -> Result<DateTime<FixedOffset>, WhatsAppMessagingError> {
    let trimmed = value.trim();
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(parsed);
    }
    for format in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, format) {
            if let Some(local) = naive.and_local_timezone(Local).single() {
                return Ok(local.fixed_offset());
            }
        }
    }
    Err(WhatsAppMessagingError::Validation(
        "datetime must be a valid RFC3339 value, e.g. 2026-12-25T09:00:00+07:00".into(),
    ))
}

fn validate_audience(value: &str) -> Result<String, WhatsAppMessagingError> {
    let audience = value.trim().to_ascii_uppercase();
    if matches!(
        audience.as_str(),
        "ALL" | "MEMBERS" | "BIRTHDAY" | "INACTIVE" | "CUSTOM"
    ) {
        Ok(audience)
    } else {
        Err(WhatsAppMessagingError::Validation(
            "audience must be one of ALL, MEMBERS, BIRTHDAY, INACTIVE, CUSTOM".into(),
        ))
    }
}

fn validate_category(value: &str) -> Result<String, WhatsAppMessagingError> {
    let category = value.trim().to_ascii_uppercase();
    if matches!(
        category.as_str(),
        "RECEIPT" | "REMINDER" | "PROMO" | "FOLLOW_UP" | "CUSTOM"
    ) {
        Ok(category)
    } else {
        Err(WhatsAppMessagingError::Validation(
            "category must be one of RECEIPT, REMINDER, PROMO, FOLLOW_UP, CUSTOM".into(),
        ))
    }
}

fn validate_recurrence(value: &str) -> Result<String, WhatsAppMessagingError> {
    let recurrence = value.trim().to_ascii_uppercase();
    if matches!(recurrence.as_str(), "NONE" | "DAILY" | "WEEKLY" | "MONTHLY") {
        Ok(recurrence)
    } else {
        Err(WhatsAppMessagingError::Validation(
            "recurrence must be one of NONE, DAILY, WEEKLY, MONTHLY".into(),
        ))
    }
}

/// Tentukan isi pesan: template (bila ada) atau teks bebas.
async fn resolve_message(
    db: &DatabaseConnection,
    store_id: i32,
    template_id: Option<i32>,
    message_body: Option<&str>,
) -> Result<(Option<i32>, String), WhatsAppMessagingError> {
    let provided = message_body.unwrap_or("").trim().to_string();

    if let Some(template_id) = template_id {
        let template = WhatsAppMessagingRepository::find_template(db, store_id, template_id)
            .await
            .map_err(|e| internal("Find WhatsApp template", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp template not found in this store".into())
            })?;
        if !template.is_active {
            return Err(WhatsAppMessagingError::Validation(
                "WhatsApp template is inactive".into(),
            ));
        }
        let body = if provided.is_empty() {
            template.body
        } else {
            provided
        };
        if body.trim().is_empty() {
            return Err(WhatsAppMessagingError::Validation(
                "message body cannot be empty".into(),
            ));
        }
        return Ok((Some(template_id), body));
    }

    if provided.is_empty() {
        return Err(WhatsAppMessagingError::Validation(
            "message_body is required when template_id is not provided".into(),
        ));
    }
    Ok((None, provided))
}

/// Pastikan akun pengirim (bila eksplisit) milik toko yang sama.
async fn ensure_sender(
    db: &DatabaseConnection,
    store_id: i32,
    session_id: Option<i32>,
) -> Result<(), WhatsAppMessagingError> {
    if let Some(session_id) = session_id {
        let found = WhatsAppRepository::find_store_session(db, store_id, session_id)
            .await
            .map_err(|e| internal("Validate WhatsApp sender", e))?;
        if found.is_none() {
            return Err(WhatsAppMessagingError::Validation(
                "session_id does not belong to this store".into(),
            ));
        }
    }
    Ok(())
}

async fn customer_phone(
    db: &DatabaseConnection,
    store_id: i32,
    customer_id: i32,
) -> Result<String, WhatsAppMessagingError> {
    let customer = entity::customers::Entity::find_by_id(customer_id)
        .filter(entity::customers::Column::StoreId.eq(store_id))
        .one(db)
        .await
        .map_err(|e| internal("Find customer", e))?
        .ok_or_else(|| {
            WhatsAppMessagingError::NotFound("Customer not found in this store".into())
        })?;
    if customer.phone.trim().is_empty() {
        return Err(WhatsAppMessagingError::Validation(
            "customer does not have a phone number".into(),
        ));
    }
    Ok(customer.phone)
}

fn normalize_or_error(phone: &str) -> Result<String, WhatsAppMessagingError> {
    normalize_phone(phone).map_err(|error| WhatsAppMessagingError::Validation(error.message()))
}

// ==================== PEMETAAN ====================

fn to_template(model: entity::whatsapp_templates::Model) -> dto::TemplateData {
    dto::TemplateData {
        id: model.id,
        store_id: model.store_id,
        name: model.name,
        category: model.category,
        body: model.body,
        is_active: model.is_active,
        created_at: model.created_at.to_rfc3339(),
        updated_at: model.updated_at.to_rfc3339(),
    }
}

fn to_broadcast(model: entity::whatsapp_broadcasts::Model) -> dto::BroadcastData {
    dto::BroadcastData {
        id: model.id,
        store_id: model.store_id,
        name: model.name,
        template_id: model.template_id,
        message_body: model.message_body,
        audience: model.audience,
        status: model.status,
        session_id: model.session_id,
        scheduled_at: model.scheduled_at.map(|t| t.to_rfc3339()),
        total_recipients: model.total_recipients,
        sent_count: model.sent_count,
        failed_count: model.failed_count,
        created_at: model.created_at.to_rfc3339(),
        updated_at: model.updated_at.to_rfc3339(),
    }
}

fn to_broadcast_recipient(
    model: entity::whatsapp_broadcast_recipients::Model,
) -> dto::BroadcastRecipientData {
    dto::BroadcastRecipientData {
        id: model.id,
        broadcast_id: model.broadcast_id,
        store_id: model.store_id,
        customer_id: model.customer_id,
        phone_number: model.phone_number,
        status: model.status,
        attempts: model.attempts,
        error_message: model.error_message,
        message_log_id: model.message_log_id,
        sent_at: model.sent_at.map(|t| t.to_rfc3339()),
        created_at: model.created_at.to_rfc3339(),
    }
}

fn to_campaign(model: entity::whatsapp_campaigns::Model) -> dto::CampaignData {
    dto::CampaignData {
        id: model.id,
        store_id: model.store_id,
        name: model.name,
        template_id: model.template_id,
        message_body: model.message_body,
        audience: model.audience,
        status: model.status,
        session_id: model.session_id,
        scheduled_at: model.scheduled_at.map(|t| t.to_rfc3339()),
        throttle_per_minute: model.throttle_per_minute,
        total_recipients: model.total_recipients,
        sent_count: model.sent_count,
        failed_count: model.failed_count,
        last_run_at: model.last_run_at.map(|t| t.to_rfc3339()),
        created_at: model.created_at.to_rfc3339(),
        updated_at: model.updated_at.to_rfc3339(),
    }
}

fn to_campaign_recipient(
    model: entity::whatsapp_campaign_recipients::Model,
) -> dto::CampaignRecipientData {
    dto::CampaignRecipientData {
        id: model.id,
        campaign_id: model.campaign_id,
        store_id: model.store_id,
        customer_id: model.customer_id,
        phone_number: model.phone_number,
        status: model.status,
        attempts: model.attempts,
        error_message: model.error_message,
        message_log_id: model.message_log_id,
        sent_at: model.sent_at.map(|t| t.to_rfc3339()),
        created_at: model.created_at.to_rfc3339(),
    }
}

fn to_reminder(model: entity::whatsapp_reminders::Model) -> dto::ReminderData {
    dto::ReminderData {
        id: model.id,
        store_id: model.store_id,
        customer_id: model.customer_id,
        phone_number: model.phone_number,
        template_id: model.template_id,
        message_body: model.message_body,
        remind_at: model.remind_at.to_rfc3339(),
        status: model.status,
        recurrence: model.recurrence,
        attempts: model.attempts,
        error_message: model.error_message,
        message_log_id: model.message_log_id,
        sent_at: model.sent_at.map(|t| t.to_rfc3339()),
        created_at: model.created_at.to_rfc3339(),
        updated_at: model.updated_at.to_rfc3339(),
    }
}

// ==================== ANTREAN ====================

async fn enqueue_broadcast(
    db: &DatabaseConnection,
    publisher: &QueuePublisher,
    broadcast: &entity::whatsapp_broadcasts::Model,
    limit: u64,
) -> Result<usize, String> {
    let rows =
        WhatsAppMessagingRepository::pending_broadcast_recipients(db, broadcast.id, limit).await?;
    let mut queued = 0usize;
    for row in rows {
        let job = MessagingJob {
            store_id: broadcast.store_id,
            session_id: broadcast.session_id,
            customer_id: row.customer_id,
            phone_number: row.phone_number.clone(),
            message_type: "BROADCAST".into(),
            content: broadcast.message_body.clone(),
            broadcast_recipient_id: Some(row.id),
            campaign_recipient_id: None,
            reminder_id: None,
            created_by: broadcast.created_by,
        };
        if let Err(error) = publisher.publish(&job).await {
            tracing::warn!("Gagal mengantrekan broadcast {}: {error}", row.id);
            break;
        }
        queued += 1;
    }
    Ok(queued)
}

async fn enqueue_campaign(
    db: &DatabaseConnection,
    publisher: &QueuePublisher,
    campaign: &entity::whatsapp_campaigns::Model,
    limit: u64,
) -> Result<usize, String> {
    let rows =
        WhatsAppMessagingRepository::pending_campaign_recipients(db, campaign.id, limit).await?;
    let mut queued = 0usize;
    for row in rows {
        let job = MessagingJob {
            store_id: campaign.store_id,
            session_id: campaign.session_id,
            customer_id: row.customer_id,
            phone_number: row.phone_number.clone(),
            message_type: "CAMPAIGN".into(),
            content: campaign.message_body.clone(),
            broadcast_recipient_id: None,
            campaign_recipient_id: Some(row.id),
            reminder_id: None,
            created_by: campaign.created_by,
        };
        if let Err(error) = publisher.publish(&job).await {
            tracing::warn!("Gagal mengantrekan campaign {}: {error}", row.id);
            break;
        }
        queued += 1;
    }
    Ok(queued)
}

/// Scheduler: reminder jatuh tempo, broadcast/campaign terjadwal, dan resume
/// pekerjaan yang tertunda setelah restart.
pub async fn run_scheduler_tick(
    db: &DatabaseConnection,
    publisher: &QueuePublisher,
) -> Result<(), String> {
    let now = Utc::now().fixed_offset();
    let batch = (*cfg::MESSAGING_BATCH_SIZE).max(1);
    let interval = (*cfg::MESSAGING_SCHEDULER_INTERVAL_SECS).max(5) as u64;

    // Reminder jatuh tempo.
    for reminder in WhatsAppMessagingRepository::due_reminders(db, now, 100).await? {
        let job = MessagingJob {
            store_id: reminder.store_id,
            session_id: None,
            customer_id: reminder.customer_id,
            phone_number: reminder.phone_number.clone(),
            message_type: "REMINDER".into(),
            content: reminder.message_body.clone(),
            broadcast_recipient_id: None,
            campaign_recipient_id: None,
            reminder_id: Some(reminder.id),
            created_by: reminder.created_by,
        };
        if let Err(error) = publisher.publish(&job).await {
            tracing::warn!("Gagal mengantrekan reminder {}: {error}", reminder.id);
        }
    }

    // Broadcast terjadwal -> antrekan.
    for broadcast in WhatsAppMessagingRepository::due_broadcasts(db, now, 50).await? {
        WhatsAppMessagingRepository::set_broadcast_status(db, broadcast.id, "QUEUED").await?;
    }
    for broadcast in WhatsAppMessagingRepository::resumable_broadcasts(db, 50).await? {
        let _ = enqueue_broadcast(db, publisher, &broadcast, batch).await?;
    }

    // Campaign terjadwal -> antrekan bertahap sesuai throttle.
    for campaign in WhatsAppMessagingRepository::due_campaigns(db, now, 50).await? {
        WhatsAppMessagingRepository::set_campaign_status(db, campaign.id, "RUNNING").await?;
    }
    for campaign in WhatsAppMessagingRepository::running_campaigns(db, 50).await? {
        let per_tick = ((campaign.throttle_per_minute.max(1) as u64 * interval) / 60).max(1);
        let queued = enqueue_campaign(db, publisher, &campaign, per_tick).await?;
        if queued > 0 {
            WhatsAppMessagingRepository::touch_campaign_run(db, campaign.id).await?;
        }
    }

    Ok(())
}

pub struct WhatsAppMessagingService;

impl WhatsAppMessagingService {
    // ==================== TEMPLATES ====================

    pub async fn list_templates(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto::TemplateQueryParams,
    ) -> Result<dto::TemplateListOutput, WhatsAppMessagingError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);

        let result = WhatsAppMessagingRepository::list_templates(
            db,
            scope.ids(),
            &params.search,
            &params.category,
            params.active_only,
            page,
            page_size,
        )
        .await
        .map_err(|e| internal("List WhatsApp templates", e))?;

        Ok(dto::TemplateListOutput {
            status: "success".into(),
            data: result.rows.into_iter().map(to_template).collect(),
            pagination: result.pagination,
        })
    }

    pub async fn get_template(
        db: &DatabaseConnection,
        auth: &AuthUser,
        template_id: i32,
    ) -> Result<dto::TemplateData, WhatsAppMessagingError> {
        let model = WhatsAppMessagingRepository::find_template_raw(db, template_id)
            .await
            .map_err(|e| internal("Find WhatsApp template", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp template not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;
        Ok(to_template(model))
    }

    pub async fn create_template(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto::CreateTemplateDto,
    ) -> Result<dto::TemplateData, WhatsAppMessagingError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        let scope = resolve_store_scope(db, auth, payload.store_id).await?;
        let store_id = single_store(scope)?;
        let category = validate_category(&payload.category)?;

        if WhatsAppMessagingRepository::template_name_exists(db, store_id, &payload.name, None)
            .await
            .map_err(|e| internal("Check WhatsApp template name", e))?
        {
            return Err(WhatsAppMessagingError::Conflict(
                "Template name already exists in this store".into(),
            ));
        }

        let model = WhatsAppMessagingRepository::insert_template(
            db,
            store_id,
            &payload.name,
            &category,
            &payload.body,
            payload.is_active,
            Some(auth.id),
        )
        .await
        .map_err(|e| internal("Create WhatsApp template", e))?;

        Ok(to_template(model))
    }

    pub async fn update_template(
        db: &DatabaseConnection,
        auth: &AuthUser,
        template_id: i32,
        payload: &dto::UpdateTemplateDto,
    ) -> Result<dto::TemplateData, WhatsAppMessagingError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        let existing = WhatsAppMessagingRepository::find_template_raw(db, template_id)
            .await
            .map_err(|e| internal("Find WhatsApp template", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp template not found".into())
            })?;
        ensure_store_allowed(db, auth, existing.store_id).await?;

        if let Some(name) = &payload.name {
            if WhatsAppMessagingRepository::template_name_exists(
                db,
                existing.store_id,
                name,
                Some(template_id),
            )
            .await
            .map_err(|e| internal("Check WhatsApp template name", e))?
            {
                return Err(WhatsAppMessagingError::Conflict(
                    "Template name already exists in this store".into(),
                ));
            }
        }

        let category = payload
            .category
            .as_deref()
            .map(validate_category)
            .transpose()?;

        let model = WhatsAppMessagingRepository::update_template(
            db,
            template_id,
            payload.name.as_deref(),
            category.as_deref(),
            payload.body.as_deref(),
            payload.is_active,
        )
        .await
        .map_err(|e| internal("Update WhatsApp template", e))?;

        Ok(to_template(model))
    }

    pub async fn delete_template(
        db: &DatabaseConnection,
        auth: &AuthUser,
        template_id: i32,
    ) -> Result<(), WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let existing = WhatsAppMessagingRepository::find_template_raw(db, template_id)
            .await
            .map_err(|e| internal("Find WhatsApp template", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp template not found".into())
            })?;
        ensure_store_allowed(db, auth, existing.store_id).await?;

        WhatsAppMessagingRepository::delete_template(db, template_id)
            .await
            .map_err(|e| internal("Delete WhatsApp template", e))
    }

    // ==================== BROADCASTS ====================

    pub async fn list_broadcasts(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto::MessagingQueryParams,
    ) -> Result<dto::BroadcastListOutput, WhatsAppMessagingError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);

        let result = WhatsAppMessagingRepository::list_broadcasts(
            db,
            scope.ids(),
            &params.search,
            &params.status,
            page,
            page_size,
        )
        .await
        .map_err(|e| internal("List WhatsApp broadcasts", e))?;

        Ok(dto::BroadcastListOutput {
            status: "success".into(),
            data: result.rows.into_iter().map(to_broadcast).collect(),
            pagination: result.pagination,
        })
    }

    pub async fn get_broadcast(
        db: &DatabaseConnection,
        auth: &AuthUser,
        broadcast_id: i32,
    ) -> Result<dto::BroadcastData, WhatsAppMessagingError> {
        let model = WhatsAppMessagingRepository::find_broadcast_raw(db, broadcast_id)
            .await
            .map_err(|e| internal("Find WhatsApp broadcast", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp broadcast not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;
        Ok(to_broadcast(model))
    }

    pub async fn create_broadcast(
        db: &DatabaseConnection,
        publisher: Option<&QueuePublisher>,
        auth: &AuthUser,
        payload: &dto::CreateBroadcastDto,
    ) -> Result<dto::BroadcastData, WhatsAppMessagingError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        let scope = resolve_store_scope(db, auth, payload.store_id).await?;
        let store_id = single_store(scope)?;
        let audience = validate_audience(&payload.audience)?;
        ensure_sender(db, store_id, payload.session_id).await?;

        let (template_id, body) = resolve_message(
            db,
            store_id,
            payload.template_id,
            payload.message_body.as_deref(),
        )
        .await?;

        let scheduled = payload
            .scheduled_at
            .as_deref()
            .map(parse_datetime)
            .transpose()?;
        let status = if scheduled.is_some() {
            "SCHEDULED"
        } else if payload.send_now {
            "QUEUED"
        } else {
            "DRAFT"
        };
        if status == "QUEUED" && publisher.is_none() {
            return Err(WhatsAppMessagingError::Unavailable(
                "Messaging queue is not available".into(),
            ));
        }

        let recipients = WhatsAppMessagingRepository::eligible_customers(
            db,
            store_id,
            &audience,
            payload.customer_ids.as_deref(),
        )
        .await
        .map_err(|e| internal("Resolve broadcast recipients", e))?;
        if recipients.is_empty() {
            return Err(WhatsAppMessagingError::Validation(
                "No eligible recipients were found for this audience".into(),
            ));
        }

        let created = WhatsAppMessagingRepository::insert_broadcast(
            db,
            store_id,
            &payload.name,
            template_id,
            &body,
            &audience,
            status,
            payload.session_id,
            scheduled,
            Some(auth.id),
        )
        .await
        .map_err(|e| internal("Create WhatsApp broadcast", e))?;

        WhatsAppMessagingRepository::insert_broadcast_recipients(
            db,
            created.id,
            store_id,
            &recipients,
        )
        .await
        .map_err(|e| internal("Insert broadcast recipients", e))?;
        WhatsAppMessagingRepository::set_broadcast_total(db, created.id, recipients.len() as i32)
            .await
            .map_err(|e| internal("Update broadcast total", e))?;

        if status == "QUEUED" {
            if let Some(publisher) = publisher {
                let _ =
                    enqueue_broadcast(db, publisher, &created, (*cfg::MESSAGING_BATCH_SIZE).max(1))
                        .await
                        .map_err(|e| internal("Queue broadcast recipients", e))?;
            }
        }

        let latest = WhatsAppMessagingRepository::find_broadcast_raw(db, created.id)
            .await
            .map_err(|e| internal("Reload WhatsApp broadcast", e))?
            .unwrap_or(created);
        Ok(to_broadcast(latest))
    }

    pub async fn send_broadcast(
        db: &DatabaseConnection,
        publisher: &QueuePublisher,
        auth: &AuthUser,
        broadcast_id: i32,
    ) -> Result<dto::QueuedOutput, WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let model = WhatsAppMessagingRepository::find_broadcast_raw(db, broadcast_id)
            .await
            .map_err(|e| internal("Find WhatsApp broadcast", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp broadcast not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;

        if matches!(model.status.as_str(), "COMPLETED" | "CANCELLED") {
            return Err(WhatsAppMessagingError::Conflict(format!(
                "Broadcast is already {}",
                model.status
            )));
        }

        WhatsAppMessagingRepository::set_broadcast_status(db, model.id, "QUEUED")
            .await
            .map_err(|e| internal("Start WhatsApp broadcast", e))?;
        let queued = enqueue_broadcast(db, publisher, &model, (*cfg::MESSAGING_BATCH_SIZE).max(1))
            .await
            .map_err(|e| internal("Queue broadcast recipients", e))?;

        Ok(dto::QueuedOutput {
            status: "success".into(),
            message: if queued == 0 {
                "No pending recipients to queue".into()
            } else {
                "Broadcast queued for delivery".into()
            },
            queued,
            backend: publisher.backend().to_string(),
        })
    }

    pub async fn cancel_broadcast(
        db: &DatabaseConnection,
        auth: &AuthUser,
        broadcast_id: i32,
    ) -> Result<dto::MessagingResponseOutput, WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let model = WhatsAppMessagingRepository::find_broadcast_raw(db, broadcast_id)
            .await
            .map_err(|e| internal("Find WhatsApp broadcast", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp broadcast not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;

        WhatsAppMessagingRepository::set_broadcast_status(db, model.id, "CANCELLED")
            .await
            .map_err(|e| internal("Cancel WhatsApp broadcast", e))?;

        Ok(dto::MessagingResponseOutput {
            status: "success".into(),
            message: "Broadcast cancelled".into(),
        })
    }

    pub async fn delete_broadcast(
        db: &DatabaseConnection,
        auth: &AuthUser,
        broadcast_id: i32,
    ) -> Result<(), WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let model = WhatsAppMessagingRepository::find_broadcast_raw(db, broadcast_id)
            .await
            .map_err(|e| internal("Find WhatsApp broadcast", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp broadcast not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;

        WhatsAppMessagingRepository::delete_broadcast(db, broadcast_id)
            .await
            .map_err(|e| internal("Delete WhatsApp broadcast", e))
    }

    pub async fn list_broadcast_recipients(
        db: &DatabaseConnection,
        auth: &AuthUser,
        broadcast_id: i32,
        params: &dto::RecipientQueryParams,
    ) -> Result<dto::BroadcastRecipientListOutput, WhatsAppMessagingError> {
        let model = WhatsAppMessagingRepository::find_broadcast_raw(db, broadcast_id)
            .await
            .map_err(|e| internal("Find WhatsApp broadcast", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp broadcast not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;

        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);
        let result = WhatsAppMessagingRepository::list_broadcast_recipients(
            db,
            broadcast_id,
            &params.status,
            page,
            page_size,
        )
        .await
        .map_err(|e| internal("List broadcast recipients", e))?;

        Ok(dto::BroadcastRecipientListOutput {
            status: "success".into(),
            data: result
                .rows
                .into_iter()
                .map(to_broadcast_recipient)
                .collect(),
            pagination: result.pagination,
        })
    }

    // ==================== CAMPAIGNS ====================

    pub async fn list_campaigns(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto::MessagingQueryParams,
    ) -> Result<dto::CampaignListOutput, WhatsAppMessagingError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);

        let result = WhatsAppMessagingRepository::list_campaigns(
            db,
            scope.ids(),
            &params.search,
            &params.status,
            page,
            page_size,
        )
        .await
        .map_err(|e| internal("List WhatsApp campaigns", e))?;

        Ok(dto::CampaignListOutput {
            status: "success".into(),
            data: result.rows.into_iter().map(to_campaign).collect(),
            pagination: result.pagination,
        })
    }

    pub async fn get_campaign(
        db: &DatabaseConnection,
        auth: &AuthUser,
        campaign_id: i32,
    ) -> Result<dto::CampaignData, WhatsAppMessagingError> {
        let model = WhatsAppMessagingRepository::find_campaign_raw(db, campaign_id)
            .await
            .map_err(|e| internal("Find WhatsApp campaign", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp campaign not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;
        Ok(to_campaign(model))
    }

    pub async fn create_campaign(
        db: &DatabaseConnection,
        publisher: Option<&QueuePublisher>,
        auth: &AuthUser,
        payload: &dto::CreateCampaignDto,
    ) -> Result<dto::CampaignData, WhatsAppMessagingError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        let scope = resolve_store_scope(db, auth, payload.store_id).await?;
        let store_id = single_store(scope)?;
        let audience = validate_audience(&payload.audience)?;
        ensure_sender(db, store_id, payload.session_id).await?;

        let (template_id, body) = resolve_message(
            db,
            store_id,
            payload.template_id,
            payload.message_body.as_deref(),
        )
        .await?;

        let scheduled = payload
            .scheduled_at
            .as_deref()
            .map(parse_datetime)
            .transpose()?;
        let status = if scheduled.is_some() {
            "SCHEDULED"
        } else if payload.send_now {
            "RUNNING"
        } else {
            "DRAFT"
        };
        if status == "RUNNING" && publisher.is_none() {
            return Err(WhatsAppMessagingError::Unavailable(
                "Messaging queue is not available".into(),
            ));
        }

        let recipients = WhatsAppMessagingRepository::eligible_customers(
            db,
            store_id,
            &audience,
            payload.customer_ids.as_deref(),
        )
        .await
        .map_err(|e| internal("Resolve campaign recipients", e))?;
        if recipients.is_empty() {
            return Err(WhatsAppMessagingError::Validation(
                "No eligible recipients were found for this audience".into(),
            ));
        }

        let created = WhatsAppMessagingRepository::insert_campaign(
            db,
            store_id,
            &payload.name,
            template_id,
            &body,
            &audience,
            status,
            payload.session_id,
            scheduled,
            payload.throttle_per_minute,
            Some(auth.id),
        )
        .await
        .map_err(|e| internal("Create WhatsApp campaign", e))?;

        WhatsAppMessagingRepository::insert_campaign_recipients(
            db,
            created.id,
            store_id,
            &recipients,
        )
        .await
        .map_err(|e| internal("Insert campaign recipients", e))?;
        WhatsAppMessagingRepository::set_campaign_total(db, created.id, recipients.len() as i32)
            .await
            .map_err(|e| internal("Update campaign total", e))?;

        if status == "RUNNING" {
            if let Some(publisher) = publisher {
                let _ =
                    enqueue_campaign(db, publisher, &created, (*cfg::MESSAGING_BATCH_SIZE).max(1))
                        .await
                        .map_err(|e| internal("Queue campaign recipients", e))?;
                WhatsAppMessagingRepository::touch_campaign_run(db, created.id)
                    .await
                    .map_err(|e| internal("Touch campaign run", e))?;
            }
        }

        let latest = WhatsAppMessagingRepository::find_campaign_raw(db, created.id)
            .await
            .map_err(|e| internal("Reload WhatsApp campaign", e))?
            .unwrap_or(created);
        Ok(to_campaign(latest))
    }

    pub async fn send_campaign(
        db: &DatabaseConnection,
        publisher: &QueuePublisher,
        auth: &AuthUser,
        campaign_id: i32,
    ) -> Result<dto::QueuedOutput, WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let model = WhatsAppMessagingRepository::find_campaign_raw(db, campaign_id)
            .await
            .map_err(|e| internal("Find WhatsApp campaign", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp campaign not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;

        if matches!(model.status.as_str(), "COMPLETED" | "CANCELLED") {
            return Err(WhatsAppMessagingError::Conflict(format!(
                "Campaign is already {}",
                model.status
            )));
        }

        WhatsAppMessagingRepository::set_campaign_status(db, model.id, "RUNNING")
            .await
            .map_err(|e| internal("Start WhatsApp campaign", e))?;
        let queued = enqueue_campaign(db, publisher, &model, (*cfg::MESSAGING_BATCH_SIZE).max(1))
            .await
            .map_err(|e| internal("Queue campaign recipients", e))?;
        WhatsAppMessagingRepository::touch_campaign_run(db, model.id)
            .await
            .map_err(|e| internal("Touch campaign run", e))?;

        Ok(dto::QueuedOutput {
            status: "success".into(),
            message: if queued == 0 {
                "No pending recipients to queue".into()
            } else {
                "Campaign queued for delivery".into()
            },
            queued,
            backend: publisher.backend().to_string(),
        })
    }

    pub async fn cancel_campaign(
        db: &DatabaseConnection,
        auth: &AuthUser,
        campaign_id: i32,
    ) -> Result<dto::MessagingResponseOutput, WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let model = WhatsAppMessagingRepository::find_campaign_raw(db, campaign_id)
            .await
            .map_err(|e| internal("Find WhatsApp campaign", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp campaign not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;

        WhatsAppMessagingRepository::set_campaign_status(db, model.id, "CANCELLED")
            .await
            .map_err(|e| internal("Cancel WhatsApp campaign", e))?;

        Ok(dto::MessagingResponseOutput {
            status: "success".into(),
            message: "Campaign cancelled".into(),
        })
    }

    pub async fn delete_campaign(
        db: &DatabaseConnection,
        auth: &AuthUser,
        campaign_id: i32,
    ) -> Result<(), WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let model = WhatsAppMessagingRepository::find_campaign_raw(db, campaign_id)
            .await
            .map_err(|e| internal("Find WhatsApp campaign", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp campaign not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;

        WhatsAppMessagingRepository::delete_campaign(db, campaign_id)
            .await
            .map_err(|e| internal("Delete WhatsApp campaign", e))
    }

    pub async fn list_campaign_recipients(
        db: &DatabaseConnection,
        auth: &AuthUser,
        campaign_id: i32,
        params: &dto::RecipientQueryParams,
    ) -> Result<dto::CampaignRecipientListOutput, WhatsAppMessagingError> {
        let model = WhatsAppMessagingRepository::find_campaign_raw(db, campaign_id)
            .await
            .map_err(|e| internal("Find WhatsApp campaign", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp campaign not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;

        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);
        let result = WhatsAppMessagingRepository::list_campaign_recipients(
            db,
            campaign_id,
            &params.status,
            page,
            page_size,
        )
        .await
        .map_err(|e| internal("List campaign recipients", e))?;

        Ok(dto::CampaignRecipientListOutput {
            status: "success".into(),
            data: result.rows.into_iter().map(to_campaign_recipient).collect(),
            pagination: result.pagination,
        })
    }

    // ==================== REMINDERS ====================

    pub async fn list_reminders(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto::MessagingQueryParams,
    ) -> Result<dto::ReminderListOutput, WhatsAppMessagingError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);

        let result = WhatsAppMessagingRepository::list_reminders(
            db,
            scope.ids(),
            &params.search,
            &params.status,
            page,
            page_size,
        )
        .await
        .map_err(|e| internal("List WhatsApp reminders", e))?;

        Ok(dto::ReminderListOutput {
            status: "success".into(),
            data: result.rows.into_iter().map(to_reminder).collect(),
            pagination: result.pagination,
        })
    }

    pub async fn get_reminder(
        db: &DatabaseConnection,
        auth: &AuthUser,
        reminder_id: i32,
    ) -> Result<dto::ReminderData, WhatsAppMessagingError> {
        let model = WhatsAppMessagingRepository::find_reminder_raw(db, reminder_id)
            .await
            .map_err(|e| internal("Find WhatsApp reminder", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp reminder not found".into())
            })?;
        ensure_store_allowed(db, auth, model.store_id).await?;
        Ok(to_reminder(model))
    }

    pub async fn create_reminder(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto::CreateReminderDto,
    ) -> Result<dto::ReminderData, WhatsAppMessagingError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        let scope = resolve_store_scope(db, auth, payload.store_id).await?;
        let store_id = single_store(scope)?;
        let recurrence = validate_recurrence(&payload.recurrence)?;
        let remind_at = parse_datetime(&payload.remind_at)?;

        let (template_id, body) = resolve_message(
            db,
            store_id,
            payload.template_id,
            payload.message_body.as_deref(),
        )
        .await?;

        let raw_phone = match payload.phone_number.as_deref() {
            Some(phone) if !phone.trim().is_empty() => phone.trim().to_string(),
            _ => match payload.customer_id {
                Some(customer_id) => customer_phone(db, store_id, customer_id).await?,
                None => {
                    return Err(WhatsAppMessagingError::Validation(
                        "phone_number or customer_id is required".into(),
                    ));
                }
            },
        };
        let phone = normalize_or_error(&raw_phone)?;

        let model = WhatsAppMessagingRepository::insert_reminder(
            db,
            store_id,
            payload.customer_id,
            &phone,
            template_id,
            &body,
            remind_at,
            &recurrence,
            Some(auth.id),
        )
        .await
        .map_err(|e| internal("Create WhatsApp reminder", e))?;

        Ok(to_reminder(model))
    }

    pub async fn update_reminder(
        db: &DatabaseConnection,
        auth: &AuthUser,
        reminder_id: i32,
        payload: &dto::UpdateReminderDto,
    ) -> Result<dto::ReminderData, WhatsAppMessagingError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        let existing = WhatsAppMessagingRepository::find_reminder_raw(db, reminder_id)
            .await
            .map_err(|e| internal("Find WhatsApp reminder", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp reminder not found".into())
            })?;
        ensure_store_allowed(db, auth, existing.store_id).await?;

        if matches!(existing.status.as_str(), "QUEUED" | "SENT") {
            return Err(WhatsAppMessagingError::Conflict(
                "Reminder is already being processed".into(),
            ));
        }

        let recurrence = payload
            .recurrence
            .as_deref()
            .map(validate_recurrence)
            .transpose()?;
        let remind_at = payload
            .remind_at
            .as_deref()
            .map(parse_datetime)
            .transpose()?;
        let phone = match payload.phone_number.as_deref() {
            Some(phone) if !phone.trim().is_empty() => Some(normalize_or_error(phone)?),
            _ => None,
        };

        let model = WhatsAppMessagingRepository::update_reminder(
            db,
            reminder_id,
            payload.customer_id.map(Some),
            phone.as_deref(),
            payload.template_id.map(Some),
            payload.message_body.as_deref(),
            remind_at,
            recurrence.as_deref(),
        )
        .await
        .map_err(|e| internal("Update WhatsApp reminder", e))?;

        Ok(to_reminder(model))
    }

    pub async fn delete_reminder(
        db: &DatabaseConnection,
        auth: &AuthUser,
        reminder_id: i32,
    ) -> Result<(), WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let existing = WhatsAppMessagingRepository::find_reminder_raw(db, reminder_id)
            .await
            .map_err(|e| internal("Find WhatsApp reminder", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp reminder not found".into())
            })?;
        ensure_store_allowed(db, auth, existing.store_id).await?;

        WhatsAppMessagingRepository::delete_reminder(db, reminder_id)
            .await
            .map_err(|e| internal("Delete WhatsApp reminder", e))
    }

    pub async fn send_reminder(
        db: &DatabaseConnection,
        publisher: &QueuePublisher,
        auth: &AuthUser,
        reminder_id: i32,
    ) -> Result<dto::QueuedOutput, WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let existing = WhatsAppMessagingRepository::find_reminder_raw(db, reminder_id)
            .await
            .map_err(|e| internal("Find WhatsApp reminder", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp reminder not found".into())
            })?;
        ensure_store_allowed(db, auth, existing.store_id).await?;

        if existing.status == "CANCELLED" {
            return Err(WhatsAppMessagingError::Conflict(
                "Reminder is cancelled".into(),
            ));
        }
        if existing.status == "SENT" && existing.recurrence == "NONE" {
            return Err(WhatsAppMessagingError::Conflict(
                "Reminder has already been sent".into(),
            ));
        }

        let now = Utc::now().fixed_offset();
        WhatsAppMessagingRepository::update_reminder(
            db,
            reminder_id,
            None,
            None,
            None,
            None,
            Some(now),
            None,
        )
        .await
        .map_err(|e| internal("Schedule WhatsApp reminder", e))?;

        let job = MessagingJob {
            store_id: existing.store_id,
            session_id: None,
            customer_id: existing.customer_id,
            phone_number: existing.phone_number.clone(),
            message_type: "REMINDER".into(),
            content: existing.message_body.clone(),
            broadcast_recipient_id: None,
            campaign_recipient_id: None,
            reminder_id: Some(existing.id),
            created_by: existing.created_by,
        };
        publisher
            .publish(&job)
            .await
            .map_err(|e| internal("Queue WhatsApp reminder", e))?;

        Ok(dto::QueuedOutput {
            status: "success".into(),
            message: "Reminder queued for delivery".into(),
            queued: 1,
            backend: publisher.backend().to_string(),
        })
    }

    pub async fn cancel_reminder(
        db: &DatabaseConnection,
        auth: &AuthUser,
        reminder_id: i32,
    ) -> Result<dto::MessagingResponseOutput, WhatsAppMessagingError> {
        ensure_can_manage(auth)?;
        let existing = WhatsAppMessagingRepository::find_reminder_raw(db, reminder_id)
            .await
            .map_err(|e| internal("Find WhatsApp reminder", e))?
            .ok_or_else(|| {
                WhatsAppMessagingError::NotFound("WhatsApp reminder not found".into())
            })?;
        ensure_store_allowed(db, auth, existing.store_id).await?;

        WhatsAppMessagingRepository::set_reminder_status(db, reminder_id, "CANCELLED")
            .await
            .map_err(|e| internal("Cancel WhatsApp reminder", e))?;

        Ok(dto::MessagingResponseOutput {
            status: "success".into(),
            message: "Reminder cancelled".into(),
        })
    }
}

/// Dipakai worker untuk memastikan helper tetap diekspor pada modul ini.
pub(crate) fn next_occurrence(
    recurrence: &str,
    from: DateTime<FixedOffset>,
) -> Option<DateTime<FixedOffset>> {
    match recurrence {
        "DAILY" => Some(from + Duration::days(1)),
        "WEEKLY" => Some(from + Duration::days(7)),
        "MONTHLY" => Some(from + Duration::days(30)),
        _ => None,
    }
}

/// Kirim satu job lewat jalur pengiriman yang sudah ada.
pub(crate) async fn deliver_job(
    db: &DatabaseConnection,
    whatsapp: &std::sync::OnceLock<std::sync::Arc<crate::services::whatsapp::WhatsAppManager>>,
    job: &MessagingJob,
) -> Result<entity::whatsapp_message_logs::Model, String> {
    let session: entity::whatsapp_sessions::Model =
        WhatsAppService::resolve_sender(db, job.store_id, job.session_id)
            .await
            .map_err(|error| error.message())?;

    WhatsAppService::deliver(
        db,
        whatsapp,
        job.store_id,
        &session,
        job.phone_number.clone(),
        &job.message_type,
        job.content.clone(),
        None,
        job.customer_id,
        job.created_by,
    )
    .await
    .map_err(|error| error.message())
}

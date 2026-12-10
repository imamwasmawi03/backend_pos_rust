//! Pemrosesan job pengiriman WhatsApp dari antrean.
//!
//! Setiap job mengklaim barisnya (`PENDING -> QUEUED`) secara atomik sebelum
//! mengirim. Job duplikat dari broker (at-least-once) akan gagal klaim dan
//! dilewati sehingga pesan tidak terkirim dua kali.

use std::sync::{Arc, OnceLock};

use sea_orm::DatabaseConnection;

use crate::repositories::whatsapp_messaging_repository::WhatsAppMessagingRepository;
use crate::services::queue::MessagingJob;
use crate::services::whatsapp::WhatsAppManager;
use crate::services::whatsapp_messaging_service::{deliver_job, next_occurrence};

type ManagerCell = Arc<OnceLock<Arc<WhatsAppManager>>>;

pub async fn process_job(
    db: &DatabaseConnection,
    whatsapp: &ManagerCell,
    job: MessagingJob,
) -> Result<(), String> {
    match job.message_type.as_str() {
        "BROADCAST" => process_broadcast(db, whatsapp, &job).await,
        "CAMPAIGN" => process_campaign(db, whatsapp, &job).await,
        "REMINDER" => process_reminder(db, whatsapp, &job).await,
        other => Err(format!("unknown message_type: {other}")),
    }
}

async fn process_broadcast(
    db: &DatabaseConnection,
    whatsapp: &ManagerCell,
    job: &MessagingJob,
) -> Result<(), String> {
    let Some(recipient_id) = job.broadcast_recipient_id else {
        return Err("broadcast job missing recipient id".into());
    };

    if !WhatsAppMessagingRepository::claim_broadcast_recipient(db, recipient_id).await? {
        // Sudah diproses consumer lain.
        return Ok(());
    }

    let recipient = WhatsAppMessagingRepository::find_broadcast_recipient(db, recipient_id)
        .await?
        .ok_or_else(|| "broadcast recipient not found".to_string())?;

    let (status, error, log_id) = match deliver_job(db, whatsapp.as_ref(), job).await {
        Ok(log) => (log.status.clone(), log.error_message.clone(), Some(log.id)),
        Err(error) => ("FAILED".to_string(), Some(error), None),
    };

    WhatsAppMessagingRepository::finish_broadcast_recipient(
        db,
        recipient_id,
        &status,
        error.as_deref(),
        log_id,
    )
    .await?;
    WhatsAppMessagingRepository::refresh_broadcast_stats(db, recipient.broadcast_id).await?;
    Ok(())
}

async fn process_campaign(
    db: &DatabaseConnection,
    whatsapp: &ManagerCell,
    job: &MessagingJob,
) -> Result<(), String> {
    let Some(recipient_id) = job.campaign_recipient_id else {
        return Err("campaign job missing recipient id".into());
    };

    if !WhatsAppMessagingRepository::claim_campaign_recipient(db, recipient_id).await? {
        return Ok(());
    }

    let recipient = WhatsAppMessagingRepository::find_campaign_recipient(db, recipient_id)
        .await?
        .ok_or_else(|| "campaign recipient not found".to_string())?;

    let (status, error, log_id) = match deliver_job(db, whatsapp.as_ref(), job).await {
        Ok(log) => (log.status.clone(), log.error_message.clone(), Some(log.id)),
        Err(error) => ("FAILED".to_string(), Some(error), None),
    };

    WhatsAppMessagingRepository::finish_campaign_recipient(
        db,
        recipient_id,
        &status,
        error.as_deref(),
        log_id,
    )
    .await?;
    WhatsAppMessagingRepository::refresh_campaign_stats(db, recipient.campaign_id).await?;
    Ok(())
}

async fn process_reminder(
    db: &DatabaseConnection,
    whatsapp: &ManagerCell,
    job: &MessagingJob,
) -> Result<(), String> {
    let Some(reminder_id) = job.reminder_id else {
        return Err("reminder job missing reminder id".into());
    };

    if !WhatsAppMessagingRepository::claim_reminder(db, reminder_id).await? {
        return Ok(());
    }

    let reminder = WhatsAppMessagingRepository::find_reminder_raw(db, reminder_id)
        .await?
        .ok_or_else(|| "reminder not found".to_string())?;

    let (status, error, log_id) = match deliver_job(db, whatsapp.as_ref(), job).await {
        Ok(log) => (log.status.clone(), log.error_message.clone(), Some(log.id)),
        Err(error) => ("FAILED".to_string(), Some(error), None),
    };

    // Reminder berulang hanya dijadwalkan ulang bila pengiriman sukses.
    let next_at = if status == "SENT" {
        next_occurrence(&reminder.recurrence, reminder.remind_at)
    } else {
        None
    };

    WhatsAppMessagingRepository::finish_reminder(
        db,
        reminder_id,
        &status,
        error.as_deref(),
        log_id,
        next_at,
    )
    .await?;
    Ok(())
}

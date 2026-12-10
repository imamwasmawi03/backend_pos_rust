//! Repository integrasi WhatsApp (akses database PostgreSQL).
//!
//! Repository **tidak** melakukan pengecekan otorisasi; semua filter tenant
//! diberikan oleh service setelah scope user diresolusi. Dengan begitu tidak
//! ada jalur query yang bisa melewati batas toko tanpa disengaja.

use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, DatabaseConnection, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, Set,
};

use entity::{whatsapp_message_logs, whatsapp_sessions, whatsapp_store_settings};

use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_whatsapp as dto;

pub struct WhatsAppRepository;

pub struct SessionPage {
    pub rows: Vec<whatsapp_sessions::Model>,
    pub pagination: PaginationMeta,
}

pub struct LogPage {
    pub rows: Vec<whatsapp_message_logs::Model>,
    pub pagination: PaginationMeta,
}

impl WhatsAppRepository {
    // ==================== SESI ====================

    pub async fn find_session(
        db: &DatabaseConnection,
        session_id: i32,
    ) -> Result<Option<whatsapp_sessions::Model>, String> {
        whatsapp_sessions::Entity::find_by_id(session_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_store_session(
        db: &DatabaseConnection,
        store_id: i32,
        session_id: i32,
    ) -> Result<Option<whatsapp_sessions::Model>, String> {
        whatsapp_sessions::Entity::find_by_id(session_id)
            .filter(whatsapp_sessions::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Daftar akun, dibatasi `allowed_store_ids` (`None` = semua toko).
    #[allow(clippy::too_many_arguments)]
    pub async fn list_sessions(
        db: &DatabaseConnection,
        allowed_store_ids: Option<Vec<i32>>,
        search: &str,
        order_by: &str,
        descending: bool,
        page: usize,
        page_size: usize,
    ) -> Result<SessionPage, String> {
        let mut query = whatsapp_sessions::Entity::find();

        if let Some(ids) = allowed_store_ids {
            query = query.filter(whatsapp_sessions::Column::StoreId.is_in(ids));
        }

        if !search.trim().is_empty() {
            let term = format!("%{}%", search.trim());
            query = query.filter(
                Condition::any()
                    .add(whatsapp_sessions::Column::Name.like(&term))
                    .add(whatsapp_sessions::Column::PhoneNumber.like(&term)),
            );
        }

        let column = match order_by {
            "name" => whatsapp_sessions::Column::Name,
            _ => whatsapp_sessions::Column::CreatedAt,
        };
        query = if descending {
            query.order_by_desc(column)
        } else {
            query.order_by_asc(column)
        };

        let paginator = query.paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let rows = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        Ok(SessionPage {
            rows,
            pagination: pagination(page, page_size, total),
        })
    }

    /// Alokasikan slot device baru dan simpan baris akun.
    pub async fn insert_session(
        db: &DatabaseConnection,
        store_id: i32,
        name: &str,
        device_slot: i32,
        created_by: Option<i32>,
    ) -> Result<whatsapp_sessions::Model, String> {
        let now = Utc::now().fixed_offset();
        whatsapp_sessions::ActiveModel {
            store_id: Set(store_id),
            name: Set(name.trim().to_string()),
            status: Set("CREATED".into()),
            device_slot: Set(device_slot),
            is_default: Set(false),
            enabled: Set(true),
            created_by: Set(created_by),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())
    }

    /// Slot device sudah dipakai akun lain?
    pub async fn slot_in_use(db: &DatabaseConnection, device_slot: i32) -> Result<bool, String> {
        let found = whatsapp_sessions::Entity::find()
            .filter(whatsapp_sessions::Column::DeviceSlot.eq(device_slot))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(found.is_some())
    }

    pub async fn update_name(
        db: &DatabaseConnection,
        session_id: i32,
        name: &str,
    ) -> Result<whatsapp_sessions::Model, String> {
        whatsapp_sessions::ActiveModel {
            id: Set(session_id),
            name: Set(name.trim().to_string()),
            updated_at: Set(Utc::now().fixed_offset()),
            ..Default::default()
        }
        .update(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn update_enabled(
        db: &DatabaseConnection,
        session_id: i32,
        enabled: bool,
    ) -> Result<whatsapp_sessions::Model, String> {
        whatsapp_sessions::ActiveModel {
            id: Set(session_id),
            enabled: Set(enabled),
            updated_at: Set(Utc::now().fixed_offset()),
            ..Default::default()
        }
        .update(db)
        .await
        .map_err(|e| e.to_string())
    }

    /// Set satu akun sebagai default toko, lepas default lainnya.
    pub async fn set_default(
        db: &DatabaseConnection,
        store_id: i32,
        session_id: i32,
        is_default: bool,
    ) -> Result<(), String> {
        let now = Utc::now().fixed_offset();

        whatsapp_sessions::Entity::update_many()
            .col_expr(
                whatsapp_sessions::Column::IsDefault,
                sea_orm::sea_query::Expr::value(false),
            )
            .filter(whatsapp_sessions::Column::StoreId.eq(store_id))
            .filter(whatsapp_sessions::Column::IsDefault.eq(true))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        whatsapp_sessions::ActiveModel {
            id: Set(session_id),
            is_default: Set(is_default),
            updated_at: Set(now),
            ..Default::default()
        }
        .update(db)
        .await
        .map_err(|e| e.to_string())?;

        // Selaraskan pengaturan toko bila sudah ada barisnya.
        if let Some(setting) = whatsapp_store_settings::Entity::find()
            .filter(whatsapp_store_settings::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
        {
            whatsapp_store_settings::ActiveModel {
                id: Set(setting.id),
                default_session_id: Set(if is_default { Some(session_id) } else { None }),
                updated_at: Set(now),
                ..Default::default()
            }
            .update(db)
            .await
            .map_err(|e| e.to_string())?;
        }

        Ok(())
    }

    /// Bersihkan metadata pairing setelah reset/restart.
    pub async fn clear_pairing(
        db: &DatabaseConnection,
        session_id: i32,
        status: &str,
    ) -> Result<(), String> {
        whatsapp_sessions::ActiveModel {
            id: Set(session_id),
            status: Set(status.to_string()),
            phone_number: Set(None),
            push_name: Set(None),
            last_error: Set(None),
            updated_at: Set(Utc::now().fixed_offset()),
            ..Default::default()
        }
        .update(db)
        .await
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Lepas referensi akun pada riwayat pesan, lalu hapus baris akun.
    pub async fn delete_session(db: &DatabaseConnection, session_id: i32) -> Result<(), String> {
        whatsapp_message_logs::Entity::update_many()
            .col_expr(
                whatsapp_message_logs::Column::SessionId,
                sea_orm::sea_query::Expr::value(Option::<i32>::None),
            )
            .filter(whatsapp_message_logs::Column::SessionId.eq(session_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        whatsapp_sessions::Entity::delete_by_id(session_id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ==================== PEMILIH AKUN PENGIRIM ====================

    pub async fn default_setting_session(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<Option<whatsapp_sessions::Model>, String> {
        let setting = whatsapp_store_settings::Entity::find()
            .filter(whatsapp_store_settings::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        let Some(default_id) = setting.and_then(|s| s.default_session_id) else {
            return Ok(None);
        };

        Self::find_store_session(db, store_id, default_id).await
    }

    pub async fn flagged_default_session(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<Option<whatsapp_sessions::Model>, String> {
        whatsapp_sessions::Entity::find()
            .filter(whatsapp_sessions::Column::StoreId.eq(store_id))
            .filter(whatsapp_sessions::Column::IsDefault.eq(true))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn enabled_sessions(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<Vec<whatsapp_sessions::Model>, String> {
        whatsapp_sessions::Entity::find()
            .filter(whatsapp_sessions::Column::StoreId.eq(store_id))
            .filter(whatsapp_sessions::Column::Enabled.eq(true))
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== RIWAYAT PESAN ====================

    pub async fn insert_log(
        db: &DatabaseConnection,
        store_id: i32,
        session_id: Option<i32>,
        transaction_id: Option<i32>,
        customer_id: Option<i32>,
        recipient_phone: &str,
        message_type: &str,
        content: &str,
        created_by: Option<i32>,
    ) -> Result<whatsapp_message_logs::Model, String> {
        whatsapp_message_logs::ActiveModel {
            store_id: Set(store_id),
            session_id: Set(session_id),
            transaction_id: Set(transaction_id),
            customer_id: Set(customer_id),
            recipient_phone: Set(recipient_phone.to_string()),
            message_type: Set(message_type.to_string()),
            message_content: Set(content.to_string()),
            status: Set("PENDING".into()),
            created_by: Set(created_by),
            created_at: Set(Utc::now().fixed_offset()),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn mark_sent(
        db: &DatabaseConnection,
        log_id: i32,
        message_id: Option<String>,
    ) -> Result<whatsapp_message_logs::Model, String> {
        whatsapp_message_logs::ActiveModel {
            id: Set(log_id),
            status: Set("SENT".into()),
            whatsapp_message_id: Set(message_id),
            sent_at: Set(Some(Utc::now().fixed_offset())),
            ..Default::default()
        }
        .update(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn mark_failed(
        db: &DatabaseConnection,
        log_id: i32,
        reason: &str,
    ) -> Result<whatsapp_message_logs::Model, String> {
        whatsapp_message_logs::ActiveModel {
            id: Set(log_id),
            status: Set("FAILED".into()),
            error_message: Set(Some(reason.chars().take(255).collect())),
            ..Default::default()
        }
        .update(db)
        .await
        .map_err(|e| e.to_string())
    }

    pub async fn find_sent_receipt(
        db: &DatabaseConnection,
        store_id: i32,
        transaction_id: i32,
    ) -> Result<Option<whatsapp_message_logs::Model>, String> {
        whatsapp_message_logs::Entity::find()
            .filter(whatsapp_message_logs::Column::StoreId.eq(store_id))
            .filter(whatsapp_message_logs::Column::TransactionId.eq(transaction_id))
            .filter(whatsapp_message_logs::Column::MessageType.eq("RECEIPT"))
            .filter(whatsapp_message_logs::Column::Status.eq("SENT"))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn list_logs(
        db: &DatabaseConnection,
        allowed_store_ids: Option<Vec<i32>>,
        session_id: Option<i32>,
        transaction_id: Option<i32>,
        message_type: &str,
        status: &str,
        page: usize,
        page_size: usize,
    ) -> Result<LogPage, String> {
        let mut query = whatsapp_message_logs::Entity::find();

        if let Some(ids) = allowed_store_ids {
            query = query.filter(whatsapp_message_logs::Column::StoreId.is_in(ids));
        }
        if let Some(session_id) = session_id {
            query = query.filter(whatsapp_message_logs::Column::SessionId.eq(session_id));
        }
        if let Some(transaction_id) = transaction_id {
            query = query.filter(whatsapp_message_logs::Column::TransactionId.eq(transaction_id));
        }
        if !message_type.trim().is_empty() {
            query =
                query.filter(whatsapp_message_logs::Column::MessageType.eq(message_type.trim()));
        }
        if !status.trim().is_empty() {
            query = query.filter(
                whatsapp_message_logs::Column::Status.eq(status.trim().to_ascii_uppercase()),
            );
        }

        let paginator = query
            .order_by_desc(whatsapp_message_logs::Column::CreatedAt)
            .paginate(db, page_size as u64);
        let total = paginator.num_items().await.map_err(|e| e.to_string())?;
        let rows = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        Ok(LogPage {
            rows,
            pagination: pagination(page, page_size, total),
        })
    }

    // ==================== PENGATURAN TOKO ====================

    pub async fn find_settings(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<Option<whatsapp_store_settings::Model>, String> {
        whatsapp_store_settings::Entity::find()
            .filter(whatsapp_store_settings::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn upsert_settings(
        db: &DatabaseConnection,
        payload: &dto::UpdateWhatsAppSettingDto,
    ) -> Result<whatsapp_store_settings::Model, String> {
        let now = Utc::now().fixed_offset();
        match Self::find_settings(db, payload.store_id).await? {
            Some(existing) => whatsapp_store_settings::ActiveModel {
                id: Set(existing.id),
                receipt_enabled: Set(payload.receipt_enabled),
                sale_notification_enabled: Set(payload.sale_notification_enabled),
                refund_notification_enabled: Set(payload.refund_notification_enabled),
                default_session_id: Set(payload.default_session_id),
                updated_at: Set(now),
                ..Default::default()
            }
            .update(db)
            .await
            .map_err(|e| e.to_string()),
            None => whatsapp_store_settings::ActiveModel {
                store_id: Set(payload.store_id),
                receipt_enabled: Set(payload.receipt_enabled),
                sale_notification_enabled: Set(payload.sale_notification_enabled),
                refund_notification_enabled: Set(payload.refund_notification_enabled),
                default_session_id: Set(payload.default_session_id),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            }
            .insert(db)
            .await
            .map_err(|e| e.to_string()),
        }
    }
}

/// Metadata pagination konsisten dengan feature lain.
fn pagination(current_page: usize, page_size: usize, total_items: u64) -> PaginationMeta {
    let total_pages = if page_size == 0 {
        0
    } else {
        total_items.div_ceil(page_size as u64) as usize
    };
    PaginationMeta {
        current_page,
        page_size,
        total_items: total_items as usize,
        total_pages,
    }
}

//! Service integrasi WhatsApp: aturan bisnis + otorisasi tenant.
//!
//! `store_id`/`session_id` dari klien hanya dianggap *permintaan*; setiap
//! operasi melewati [`crate::services::scope`] sebelum menyentuh repository.
//! Pengiriman memakai `Client` milik worker Tokio yang sudah hidup — tidak ada
//! koneksi WhatsApp yang dibuka per request HTTP.

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_whatsapp as dto;
use crate::repositories::whatsapp_repository::WhatsAppRepository;
use crate::services::scope::{
    accessible_store_scope, ensure_store_allowed, resolve_store_scope, ScopeError,
};
use crate::services::whatsapp::header;
use crate::services::whatsapp::manager::WhatsAppManager;
use crate::services::whatsapp::receipt;
use crate::services::whatsapp::status::SessionStatus;

use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use std::sync::{Arc, OnceLock};
use tracing::warn;
use validator::Validate;
use whatsapp_rust::Jid;

crate::feature_error! {
    pub enum WhatsAppError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Unavailable,
        Internal,
    }
}

impl From<ScopeError> for WhatsAppError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => WhatsAppError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("WhatsApp scope resolution failed: {e}");
                WhatsAppError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

impl From<String> for WhatsAppError {
    fn from(value: String) -> Self {
        tracing::error!("WhatsApp internal error: {value}");
        WhatsAppError::Internal("Internal error while processing WhatsApp request".into())
    }
}

/// Manager WhatsApp wajib tersedia; fitur mati menghasilkan `503`.
fn manager(
    whatsapp: &OnceLock<Arc<WhatsAppManager>>,
) -> Result<&Arc<WhatsAppManager>, WhatsAppError> {
    whatsapp
        .get()
        .ok_or_else(|| WhatsAppError::Unavailable("WhatsApp integration is not available".into()))
}

/// Hanya OWNER / MANAGER (dan SUPER_ADMIN) yang boleh mengelola akun.
fn ensure_can_manage(auth: &AuthUser) -> Result<(), WhatsAppError> {
    match auth.parsed_role() {
        Some(Role::Owner) | Some(Role::Manager) => Ok(()),
        Some(role) if role.is_global() => Ok(()),
        _ => Err(WhatsAppError::Forbidden(
            "Forbidden: only owner or manager can manage WhatsApp accounts".into(),
        )),
    }
}

/// Normalisasi nomor WhatsApp ke digit saja tanpa `+`.
///
/// Nomor lokal Indonesia (`08…`) dipetakan ke `62…` karena JID WhatsApp
/// memakai kode negara tanpa tanda plus.
pub fn normalize_phone(raw: &str) -> Result<String, WhatsAppError> {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if !(8..=15).contains(&digits.len()) {
        return Err(WhatsAppError::Validation(
            "phone_number must contain 8-15 digits".into(),
        ));
    }
    if let Some(rest) = digits.strip_prefix('0') {
        return Ok(format!("62{rest}"));
    }
    Ok(digits)
}

fn to_jid(phone: &str) -> Result<Jid, WhatsAppError> {
    Ok(Jid::pn(normalize_phone(phone)?))
}

// ==================== PEMETAAN ====================

fn to_dto(model: entity::whatsapp_sessions::Model) -> dto::WhatsAppSession {
    dto::WhatsAppSession {
        id: model.id,
        store_id: model.store_id,
        name: model.name,
        phone_number: model.phone_number,
        status: model.status,
        is_default: model.is_default,
        enabled: model.enabled,
        push_name: model.push_name,
        last_error: model.last_error,
        last_connected_at: model.last_connected_at.map(|t| t.to_rfc3339()),
        last_disconnected_at: model.last_disconnected_at.map(|t| t.to_rfc3339()),
        created_at: model.created_at.to_rfc3339(),
        updated_at: model.updated_at.to_rfc3339(),
    }
}

fn to_log_dto(model: entity::whatsapp_message_logs::Model) -> dto::MessageLog {
    dto::MessageLog {
        id: model.id,
        store_id: model.store_id,
        session_id: model.session_id,
        transaction_id: model.transaction_id,
        customer_id: model.customer_id,
        recipient_phone: model.recipient_phone,
        message_type: model.message_type,
        message_content: model.message_content,
        status: model.status,
        error_message: model.error_message,
        whatsapp_message_id: model.whatsapp_message_id,
        created_at: model.created_at.to_rfc3339(),
        sent_at: model.sent_at.map(|t| t.to_rfc3339()),
    }
}

fn internal(context: &str, error: impl std::fmt::Display) -> WhatsAppError {
    tracing::error!("{context}: {error}");
    WhatsAppError::Internal(format!("{context} failed"))
}

/// Muat sesi lalu pastikan tokonya dalam scope user.
async fn load_session_in_scope(
    db: &DatabaseConnection,
    auth: &AuthUser,
    session_id: i32,
) -> Result<entity::whatsapp_sessions::Model, WhatsAppError> {
    let session = WhatsAppRepository::find_session(db, session_id)
        .await
        .map_err(|e| internal("Find WhatsApp account", e))?
        .ok_or_else(|| WhatsAppError::NotFound("WhatsApp account not found".into()))?;

    ensure_store_allowed(db, auth, session.store_id).await?;
    Ok(session)
}

/// Toko tunggal yang dipilih oleh scope (dipakai create/send-message).
///
/// Bila user punya beberapa toko dan tidak mengirim `store_id`, permintaan
/// ditolak alih-alih menebak toko pertama.
fn single_store(scope: crate::services::scope::StoreScope) -> Result<i32, WhatsAppError> {
    match scope.ids() {
        Some(ids) if ids.len() == 1 => Ok(ids[0]),
        _ => Err(WhatsAppError::Validation(
            "store_id is required because more than one store is accessible".into(),
        )),
    }
}

pub struct WhatsAppService;

impl WhatsAppService {
    // ==================== DAFTAR & DETAIL ====================

    pub async fn list_sessions(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto::SessionQueryParams,
    ) -> Result<dto::PaginatedSessionOutput, WhatsAppError> {
        let scope = accessible_store_scope(db, auth).await?;
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);
        let descending = !params.order_direction.eq_ignore_ascii_case("asc");

        let result = WhatsAppRepository::list_sessions(
            db,
            scope.ids(),
            &params.search,
            &params.order_by,
            descending,
            page,
            page_size,
        )
        .await
        .map_err(|e| internal("List WhatsApp accounts", e))?;

        Ok(dto::PaginatedSessionOutput {
            status: "success".into(),
            data: result.rows.into_iter().map(to_dto).collect(),
            pagination: result.pagination,
        })
    }

    pub async fn get_session(
        db: &DatabaseConnection,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<dto::WhatsAppSession, WhatsAppError> {
        Ok(to_dto(load_session_in_scope(db, auth, session_id).await?))
    }

    // ==================== BUAT / UBAH / HAPUS ====================

    pub async fn create_session(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        payload: &dto::CreateWhatsAppSessionDto,
    ) -> Result<dto::WhatsAppSession, WhatsAppError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        let scope = resolve_store_scope(db, auth, payload.store_id).await?;
        let store_id = single_store(scope)?;
        let manager = manager(whatsapp)?;

        // Slot device harus unik. Alokasikan lalu cek bentrok (mis. data
        // SQLite pernah dihapus sehingga id-nya dipakai ulang).
        let mut slot = manager
            .allocate_slot()
            .await
            .map_err(|e| internal("Allocate WhatsApp device slot", e))?;
        for _ in 0..5 {
            if !WhatsAppRepository::slot_in_use(db, slot)
                .await
                .map_err(|e| internal("Check WhatsApp device slot", e))?
            {
                break;
            }
            slot = manager
                .allocate_slot()
                .await
                .map_err(|e| internal("Allocate WhatsApp device slot", e))?;
        }

        let created =
            WhatsAppRepository::insert_session(db, store_id, &payload.name, slot, Some(auth.id))
                .await
                .map_err(|e| internal("Create WhatsApp account", e))?;

        if payload.is_default {
            WhatsAppRepository::set_default(db, store_id, created.id, true)
                .await
                .map_err(|e| internal("Set default WhatsApp account", e))?;
        }

        Self::get_session(db, auth, created.id).await
    }

    pub async fn update_session(
        db: &DatabaseConnection,
        auth: &AuthUser,
        session_id: i32,
        payload: &dto::UpdateWhatsAppSessionDto,
    ) -> Result<dto::WhatsAppSession, WhatsAppError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        let session = load_session_in_scope(db, auth, session_id).await?;

        if let Some(name) = &payload.name {
            WhatsAppRepository::update_name(db, session.id, name)
                .await
                .map_err(|e| internal("Update WhatsApp account name", e))?;
        }
        if let Some(enabled) = payload.enabled {
            WhatsAppRepository::update_enabled(db, session.id, enabled)
                .await
                .map_err(|e| internal("Update WhatsApp account state", e))?;
        }
        if let Some(is_default) = payload.is_default {
            WhatsAppRepository::set_default(db, session.store_id, session.id, is_default)
                .await
                .map_err(|e| internal("Update default WhatsApp account", e))?;
        }

        Self::get_session(db, auth, session_id).await
    }

    pub async fn delete_session(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<(), WhatsAppError> {
        ensure_can_manage(auth)?;
        let session = load_session_in_scope(db, auth, session_id).await?;
        let manager = manager(whatsapp)?;

        // Hentikan worker & hapus kredensial di SQLite.
        if let Err(e) = manager.logout(session.id, session.device_slot).await {
            warn!("Gagal menghapus slot whatsapp {}: {e}", session.device_slot);
        }

        WhatsAppRepository::delete_session(db, session.id)
            .await
            .map_err(|e| internal("Delete WhatsApp account", e))?;
        Ok(())
    }

    // ==================== KONEKSI ====================

    pub async fn connect(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<dto::ConnectResult, WhatsAppError> {
        ensure_can_manage(auth)?;
        let session = load_session_in_scope(db, auth, session_id).await?;
        let manager = manager(whatsapp)?;

        if !session.enabled {
            return Err(WhatsAppError::Conflict(
                "WhatsApp account is disabled".into(),
            ));
        }
        if SessionStatus::parse(&session.status) == SessionStatus::LoggedOut {
            return Err(WhatsAppError::Conflict(
                "WhatsApp account was logged out; restart the session to pair again".into(),
            ));
        }

        let started = manager
            .start(session.id, session.device_slot)
            .await
            .map_err(|e| internal("Connect WhatsApp account", e))?;

        let refreshed = WhatsAppRepository::find_session(db, session.id)
            .await
            .ok()
            .flatten();

        Ok(dto::ConnectResult {
            status: "success".into(),
            message: "WhatsApp connection started; scan the QR code in the dashboard".into(),
            session_id: session.id,
            session_status: refreshed
                .as_ref()
                .map(|s| s.status.clone())
                .unwrap_or_else(|| SessionStatus::Initializing.to_string()),
            already_running: !started,
            phone_number: refreshed.and_then(|s| s.phone_number),
        })
    }

    pub async fn disconnect(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<dto::ResponseOutput, WhatsAppError> {
        ensure_can_manage(auth)?;
        let session = load_session_in_scope(db, auth, session_id).await?;
        manager(whatsapp)?.stop(session.id).await;

        Ok(dto::ResponseOutput {
            status: "success".into(),
            message: "WhatsApp connection stopped".into(),
        })
    }

    pub async fn logout(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<dto::ResponseOutput, WhatsAppError> {
        ensure_can_manage(auth)?;
        let session = load_session_in_scope(db, auth, session_id).await?;
        manager(whatsapp)?
            .logout(session.id, session.device_slot)
            .await
            .map_err(|e| internal("Log out WhatsApp account", e))?;

        Ok(dto::ResponseOutput {
            status: "success".into(),
            message: "WhatsApp account logged out; pair it again to reconnect".into(),
        })
    }

    pub async fn restart(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<dto::ConnectResult, WhatsAppError> {
        ensure_can_manage(auth)?;
        let session = load_session_in_scope(db, auth, session_id).await?;
        let manager = manager(whatsapp)?;

        manager.stop(session.id).await;
        for _ in 0..50 {
            if !manager.is_running(session.id).await {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }

        manager
            .reset_slot(session.device_slot)
            .await
            .map_err(|e| internal("Reset WhatsApp session", e))?;
        WhatsAppRepository::clear_pairing(db, session.id, SessionStatus::Created.as_str())
            .await
            .map_err(|e| internal("Reset WhatsApp metadata", e))?;

        let started = manager
            .start(session.id, session.device_slot)
            .await
            .map_err(|e| internal("Restart WhatsApp account", e))?;

        Ok(dto::ConnectResult {
            status: "success".into(),
            message: "WhatsApp account restarted; scan the QR code to pair again".into(),
            session_id: session.id,
            session_status: SessionStatus::Initializing.to_string(),
            already_running: !started,
            phone_number: None,
        })
    }

    pub async fn status(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        session_id: i32,
    ) -> Result<dto::SessionStatusOutput, WhatsAppError> {
        let session = load_session_in_scope(db, auth, session_id).await?;
        let worker_running = match whatsapp.get() {
            Some(manager) => manager.is_running(session.id).await,
            None => false,
        };

        Ok(dto::SessionStatusOutput {
            status: "success".into(),
            session_id: session.id,
            session_status: session.status,
            phone_number: session.phone_number,
            last_error: session.last_error,
            worker_running,
        })
    }

    // ==================== PENGIRIMAN ====================

    /// Akun pengirim: eksplisit -> default pengaturan -> flag default -> satu-satunya.
    pub(crate) async fn resolve_sender(
        db: &DatabaseConnection,
        store_id: i32,
        requested: Option<i32>,
    ) -> Result<entity::whatsapp_sessions::Model, WhatsAppError> {
        if let Some(session_id) = requested {
            return WhatsAppRepository::find_store_session(db, store_id, session_id)
                .await
                .map_err(|e| internal("Resolve WhatsApp sender", e))?
                .ok_or_else(|| {
                    WhatsAppError::NotFound("WhatsApp account not found for this store".into())
                });
        }

        if let Some(session) = WhatsAppRepository::default_setting_session(db, store_id)
            .await
            .map_err(|e| internal("Resolve default WhatsApp sender", e))?
        {
            return Ok(session);
        }

        if let Some(session) = WhatsAppRepository::flagged_default_session(db, store_id)
            .await
            .map_err(|e| internal("Resolve default WhatsApp sender", e))?
        {
            return Ok(session);
        }

        let candidates = WhatsAppRepository::enabled_sessions(db, store_id)
            .await
            .map_err(|e| internal("List WhatsApp senders", e))?;

        match candidates.len() {
            0 => Err(WhatsAppError::NotFound(
                "No WhatsApp account configured for this store".into(),
            )),
            1 => Ok(candidates.into_iter().next().expect("len == 1")),
            _ => Err(WhatsAppError::Validation(
                "Multiple WhatsApp accounts available; specify session_id".into(),
            )),
        }
    }

    /// Kirim teks lewat worker yang sudah login, lalu perbarui log.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn deliver(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        store_id: i32,
        session: &entity::whatsapp_sessions::Model,
        recipient: String,
        message_type: &str,
        content: String,
        transaction_id: Option<i32>,
        customer_id: Option<i32>,
        created_by: Option<i32>,
    ) -> Result<entity::whatsapp_message_logs::Model, WhatsAppError> {
        let manager = manager(whatsapp)?;

        // Identitas toko di awal setiap pesan keluar.
        let content = header::apply(db, store_id, &content).await;

        // Simpan PENDING dulu agar kegagalan transport tetap terekam & bisa retry.
        let log = WhatsAppRepository::insert_log(
            db,
            store_id,
            Some(session.id),
            transaction_id,
            customer_id,
            &recipient,
            message_type,
            &content,
            created_by,
        )
        .await
        .map_err(|e| internal("Record WhatsApp message", e))?;

        let Some(client) = manager.client_if_ready(session.id).await else {
            return WhatsAppRepository::mark_failed(
                db,
                log.id,
                "WhatsApp account is not connected",
            )
            .await
            .map_err(|e| internal("Update WhatsApp message", e));
        };

        let jid = match to_jid(&recipient) {
            Ok(jid) => jid,
            Err(_) => {
                return WhatsAppRepository::mark_failed(
                    db,
                    log.id,
                    "Invalid recipient phone number",
                )
                .await
                .map_err(|e| internal("Update WhatsApp message", e));
            }
        };

        match client.send_text(jid, content).await {
            Ok(result) => {
                WhatsAppRepository::mark_sent(db, log.id, Some(result.message_id.to_string()))
                    .await
                    .map_err(|e| internal("Update WhatsApp message", e))
            }
            Err(e) => {
                let detail = e.to_string();
                warn!("Kirim WhatsApp gagal: {detail}");
                WhatsAppRepository::mark_failed(db, log.id, &detail)
                    .await
                    .map_err(|e| internal("Update WhatsApp message", e))
            }
        }
    }

    pub async fn send_receipt(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        store_id: i32,
        transaction_id: i32,
        payload: &dto::SendReceiptDto,
    ) -> Result<dto::SendResultOutput, WhatsAppError> {
        ensure_store_allowed(db, auth, store_id).await?;

        // Struk dibangun dari data order tersimpan (tanpa perhitungan ulang).
        let receipt = receipt::build_for_order(db, store_id, transaction_id)
            .await
            .map_err(|e| internal("Build receipt", e))?
            .ok_or_else(|| WhatsAppError::NotFound("Order not found in this store".into()))?;

        // Idempotensi: struk yang sudah terkirim tidak dikirim dua kali.
        if !payload.force {
            if let Some(existing) =
                WhatsAppRepository::find_sent_receipt(db, store_id, transaction_id)
                    .await
                    .map_err(|e| internal("Check WhatsApp receipt log", e))?
            {
                return Ok(dto::SendResultOutput {
                    status: "success".into(),
                    message: "Receipt has already been sent".into(),
                    log: to_log_dto(existing),
                });
            }
        }

        let session = Self::resolve_sender(db, store_id, payload.session_id).await?;

        let recipient = match &payload.phone_number {
            Some(phone) if !phone.trim().is_empty() => {
                normalize_phone(phone)?;
                phone.trim().to_string()
            }
            _ => Self::order_recipient(db, store_id, transaction_id).await?,
        };

        let log = Self::deliver(
            db,
            whatsapp,
            store_id,
            &session,
            recipient,
            "RECEIPT",
            receipt.to_message(),
            Some(transaction_id),
            None,
            Some(auth.id),
        )
        .await?;

        Ok(dto::SendResultOutput {
            status: "success".into(),
            message: if log.status == "SENT" {
                "Receipt sent via WhatsApp".into()
            } else {
                "Receipt saved but delivery failed; retry is available".into()
            },
            log: to_log_dto(log),
        })
    }

    /// Nomor tujuan struk: pelanggan order -> telepon pengiriman.
    async fn order_recipient(
        db: &DatabaseConnection,
        store_id: i32,
        order_id: i32,
    ) -> Result<String, WhatsAppError> {
        let order = entity::orders::Entity::find_by_id(order_id)
            .filter(entity::orders::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| internal("Resolve receipt recipient", e))?
            .ok_or_else(|| WhatsAppError::NotFound("Order not found in this store".into()))?;

        if let Some(customer_id) = order.customer_id {
            if let Ok(Some(customer)) = entity::customers::Entity::find_by_id(customer_id)
                .filter(entity::customers::Column::StoreId.eq(store_id))
                .one(db)
                .await
            {
                if !customer.phone.trim().is_empty() {
                    normalize_phone(&customer.phone)?;
                    return Ok(customer.phone);
                }
            }
        }

        if !order.shipping_phone.trim().is_empty() {
            normalize_phone(&order.shipping_phone)?;
            return Ok(order.shipping_phone);
        }

        Err(WhatsAppError::Validation(
            "No customer phone number available; provide phone_number".into(),
        ))
    }

    pub async fn send_message(
        db: &DatabaseConnection,
        whatsapp: &OnceLock<Arc<WhatsAppManager>>,
        auth: &AuthUser,
        payload: &dto::SendMessageDto,
    ) -> Result<dto::SendResultOutput, WhatsAppError> {
        payload.validate()?;

        let scope = resolve_store_scope(db, auth, payload.store_id).await?;
        let store_id = single_store(scope)?;

        let session = Self::resolve_sender(db, store_id, payload.session_id).await?;
        normalize_phone(&payload.phone_number)?;

        let log = Self::deliver(
            db,
            whatsapp,
            store_id,
            &session,
            payload.phone_number.trim().to_string(),
            "MANUAL",
            payload.message.clone(),
            None,
            None,
            Some(auth.id),
        )
        .await?;

        Ok(dto::SendResultOutput {
            status: "success".into(),
            message: if log.status == "SENT" {
                "Message sent".into()
            } else {
                "Message saved but delivery failed; retry is available".into()
            },
            log: to_log_dto(log),
        })
    }

    // ==================== RIWAYAT ====================

    pub async fn list_logs(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto::MessageLogQueryParams,
    ) -> Result<dto::PaginatedMessageLogOutput, WhatsAppError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);

        let result = WhatsAppRepository::list_logs(
            db,
            scope.ids(),
            params.session_id,
            params.transaction_id,
            &params.message_type,
            &params.status,
            page,
            page_size,
        )
        .await
        .map_err(|e| internal("List WhatsApp messages", e))?;

        Ok(dto::PaginatedMessageLogOutput {
            status: "success".into(),
            data: result.rows.into_iter().map(to_log_dto).collect(),
            pagination: result.pagination,
        })
    }

    // ==================== PENGATURAN ====================

    pub async fn get_settings(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<dto::WhatsAppStoreSetting, WhatsAppError> {
        ensure_store_allowed(db, auth, store_id).await?;

        let setting = WhatsAppRepository::find_settings(db, store_id)
            .await
            .map_err(|e| internal("Read WhatsApp setting", e))?;

        Ok(match setting {
            Some(model) => dto::WhatsAppStoreSetting {
                id: Some(model.id),
                store_id: model.store_id,
                receipt_enabled: model.receipt_enabled,
                sale_notification_enabled: model.sale_notification_enabled,
                refund_notification_enabled: model.refund_notification_enabled,
                default_session_id: model.default_session_id,
            },
            None => dto::WhatsAppStoreSetting {
                id: None,
                store_id,
                receipt_enabled: false,
                sale_notification_enabled: false,
                refund_notification_enabled: false,
                default_session_id: None,
            },
        })
    }

    pub async fn update_settings(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto::UpdateWhatsAppSettingDto,
    ) -> Result<dto::WhatsAppStoreSetting, WhatsAppError> {
        payload.validate()?;
        ensure_can_manage(auth)?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        if let Some(default_id) = payload.default_session_id {
            let belongs = WhatsAppRepository::find_store_session(db, payload.store_id, default_id)
                .await
                .map_err(|e| internal("Validate default WhatsApp account", e))?;
            if belongs.is_none() {
                return Err(WhatsAppError::Validation(
                    "default_session_id does not belong to this store".into(),
                ));
            }
        }

        WhatsAppRepository::upsert_settings(db, payload)
            .await
            .map_err(|e| internal("Update WhatsApp setting", e))?;

        if let Some(default_id) = payload.default_session_id {
            WhatsAppRepository::set_default(db, payload.store_id, default_id, true)
                .await
                .map_err(|e| internal("Sync default WhatsApp account", e))?;
        }

        Self::get_settings(db, auth, payload.store_id).await
    }
}

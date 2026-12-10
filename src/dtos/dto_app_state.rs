use crate::dtos::dto_spoof::AntiSpoofMeta;
use crate::redis::redis::RedisManager;
use crate::services::queue::QueuePublisher;
use crate::services::whatsapp::WhatsAppManager;
use chrono::{DateTime, Utc};
use ort::session::Session;
use sea_orm::DatabaseConnection;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub redis: RedisManager, // must derive Clone, or use Arc<RedisManager>
    pub ort_session: Arc<Mutex<Session>>,
    pub scrfd_session: Arc<Mutex<Session>>,
    pub arcface_session: Arc<Mutex<Session>>,
    pub anti_spoof_models: Arc<Mutex<Vec<(Session, AntiSpoofMeta)>>>,
    /// Manager WhatsApp (di-set sekali saat startup). `None` bila fitur
    /// dimatikan atau database SQLite gagal dibuka; endpoint mengembalikan
    /// `503` tanpa memengaruhi fitur lain.
    pub whatsapp: Arc<OnceLock<Arc<WhatsAppManager>>>,
    /// Publisher antrean broadcast/campaign/reminder. Di-set sekali saat
    /// startup setelah backend RabbitMQ/in-process dipilih.
    pub messaging: Arc<OnceLock<QueuePublisher>>,
    /// Waktu server mulai berjalan (dipakai System Monitoring).
    pub started_at: DateTime<Utc>,
}

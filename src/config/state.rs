use crate::config::models::LoadedModels;
use crate::dtos::dto_app_state::AppState;
use crate::redis::redis::RedisManager;
use chrono::Utc;
use sea_orm::DatabaseConnection;
use std::sync::{Arc, Mutex};

/// Assemble the shared application state.
///
/// Manager WhatsApp diisi belakangan lewat `set_whatsapp` karena membuka
/// database SQLite secara async (lihat `main.rs`).
pub fn build_state(db: DatabaseConnection, redis: RedisManager, models: LoadedModels) -> AppState {
    AppState {
        db,
        redis,
        ort_session: Arc::new(Mutex::new(models.ort_session)),
        arcface_session: Arc::new(Mutex::new(models.arcface_session)),
        scrfd_session: Arc::new(Mutex::new(models.scrfd_session)),
        anti_spoof_models: Arc::new(Mutex::new(vec![(
            models.anti_spoof_session,
            models.anti_spoof_meta,
        )])),
        whatsapp: Arc::new(std::sync::OnceLock::new()),
        messaging: Arc::new(std::sync::OnceLock::new()),
        started_at: Utc::now(),
    }
}

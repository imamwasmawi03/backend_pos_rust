use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::dtos::dto_register;
use crate::repositories::register_repository::RegisterRepository;
use crate::services::notification_service::NotificationService;

#[derive(Debug)]
pub enum RegisterError {
    Validation(String),
    Conflict(String),
    Internal(String),
}

impl RegisterError {
    pub fn message(&self) -> String {
        match self {
            RegisterError::Validation(m)
            | RegisterError::Conflict(m)
            | RegisterError::Internal(m) => m.clone(),
        }
    }
}

pub struct RegisterService;

impl RegisterService {
    // ==================== REGISTER USER + STORE ====================

    pub async fn register(
        db: &DatabaseConnection,
        payload: &dto_register::RegisterDto,
        hashed_password: &str,
    ) -> Result<(i32, i32), RegisterError> {
        // Validate request payload.
        payload
            .validate()
            .map_err(|e| RegisterError::Validation(format!("Validasi gagal: {:?}", e)))?;

        // Check whether email already exists.
        let email_exists = RegisterRepository::email_exists(db, &payload.email)
            .await
            .map_err(|e| {
                tracing::error!("Check registered email failed: {:?}", e);
                RegisterError::Internal("Failed to check registered email".to_string())
            })?;

        if email_exists {
            return Err(RegisterError::Conflict(
                "Email is already registered".to_string(),
            ));
        }

        // Register user and store atomically.
        let result = RegisterRepository::register(db, payload, hashed_password)
            .await
            .map_err(|e| {
                tracing::error!("Register user and store failed: {:?}", e);

                RegisterError::Internal(format!("Failed to register: {}", e))
            })?;

        // Notifikasi platform untuk seluruh SUPER_ADMIN (best-effort).
        NotificationService::notify_super_admins(
            db,
            "REGISTRANT",
            "Pendaftar baru",
            format!(
                "{} mendaftar dan membuat toko \"{}\".",
                payload.full_name.trim(),
                payload.name_store.trim()
            ),
            Some("/registrants"),
        )
        .await;

        let (user_id, store_id) = result;

        // Sambutan untuk pemilik toko yang baru mendaftar (best-effort).
        NotificationService::notify_user(
            db,
            user_id,
            "SYSTEM",
            "Selamat datang di Kasirin POS",
            format!(
                "Akun {} berhasil dibuat. Mulai atur toko \"{}\" Anda.",
                payload.email.trim(),
                payload.name_store.trim()
            ),
            Some("/dashboard"),
        )
        .await;

        Ok((user_id, store_id))
    }
}

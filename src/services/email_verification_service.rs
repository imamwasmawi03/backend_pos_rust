use chrono::{Duration, Utc};
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::{
    helpers::hash::sha256_hex,
    repositories::{
        auth_repository::AuthRepository, email_verification_repository::EmailVerificationRepository,
    },
};

/// Masa berlaku tautan verifikasi email (24 jam).
pub const VERIFY_TTL_MINUTES: i64 = 24 * 60;

/// Status akun yang menunggu verifikasi email.
pub const PENDING_STATUS: &str = "PENDING";

/// Data yang dibutuhkan handler untuk mengirim email verifikasi.
pub struct VerificationEmail {
    pub to_email: String,
    pub name: String,
    pub token: String,
}

#[derive(Debug)]
pub enum EmailVerificationError {
    InvalidToken,
    Internal(String),
}

impl EmailVerificationError {
    pub fn message(&self) -> String {
        match self {
            EmailVerificationError::InvalidToken => {
                "Tautan verifikasi tidak valid atau sudah kedaluwarsa".to_string()
            }
            EmailVerificationError::Internal(m) => m.clone(),
        }
    }
}

pub struct EmailVerificationService;

impl EmailVerificationService {
    /// Buat token verifikasi baru. Token lama milik user otomatis tidak berlaku.
    pub async fn issue_token(
        db: &DatabaseConnection,
        user_id: i32,
    ) -> Result<String, EmailVerificationError> {
        let token = Uuid::new_v4().to_string();
        let token_hash = sha256_hex(&token);
        let expires_at = (Utc::now() + Duration::minutes(VERIFY_TTL_MINUTES)).fixed_offset();

        if let Err(e) = EmailVerificationRepository::invalidate_for_user(db, user_id).await {
            tracing::warn!(
                "Email verification: invalidate old tokens failed for user_id={}: {}",
                user_id,
                e
            );
        }

        EmailVerificationRepository::create(db, user_id, &token_hash, expires_at)
            .await
            .map_err(|e| {
                tracing::error!("Email verification: create token failed: {:?}", e);
                EmailVerificationError::Internal("Failed to create verification token".to_string())
            })?;

        Ok(token)
    }

    /// Verifikasi token dan aktifkan akun. Token single-use dan punya expiry.
    pub async fn verify(
        db: &DatabaseConnection,
        token: &str,
    ) -> Result<(), EmailVerificationError> {
        let token_hash = sha256_hex(token);

        let record = EmailVerificationRepository::find_by_hash(db, &token_hash)
            .await
            .map_err(|e| {
                tracing::error!("Email verification: find token failed: {:?}", e);
                EmailVerificationError::Internal("Failed to process request".to_string())
            })?;

        let Some(record) = record else {
            return Err(EmailVerificationError::InvalidToken);
        };

        if record.used != 0 || record.expires_at <= Utc::now().fixed_offset() {
            return Err(EmailVerificationError::InvalidToken);
        }

        // Klaim token secara atomik supaya tidak bisa dipakai dua kali.
        let claimed = EmailVerificationRepository::claim(db, record.id)
            .await
            .map_err(|e| {
                tracing::error!("Email verification: claim token failed: {:?}", e);
                EmailVerificationError::Internal("Failed to process request".to_string())
            })?;

        if !claimed {
            return Err(EmailVerificationError::InvalidToken);
        }

        let activated = EmailVerificationRepository::activate_user(db, record.user_id)
            .await
            .map_err(|e| {
                tracing::error!("Email verification: activate user failed: {:?}", e);
                EmailVerificationError::Internal("Failed to activate account".to_string())
            })?;

        if activated == 0 {
            return Err(EmailVerificationError::InvalidToken);
        }

        // Token lain milik user ini juga tidak boleh dipakai lagi.
        if let Err(e) = EmailVerificationRepository::invalidate_for_user(db, record.user_id).await {
            tracing::warn!(
                "Email verification: invalidate remaining tokens failed: {}",
                e
            );
        }

        tracing::info!("Email verified for user_id={}", record.user_id);
        Ok(())
    }

    /// Minta kirim ulang tautan verifikasi. Mengembalikan `None` jika email
    /// tidak terdaftar / sudah aktif / tidak aktif, agar handler tetap membalas
    /// respons generik (anti enumerasi).
    pub async fn request_verification(
        db: &DatabaseConnection,
        email: &str,
    ) -> Result<Option<VerificationEmail>, EmailVerificationError> {
        let normalized = email.trim().to_lowercase();

        let user = AuthRepository::find_user_by_email(db, &normalized)
            .await
            .map_err(|e| {
                tracing::error!("Resend verification: find user failed: {:?}", e);
                EmailVerificationError::Internal("Failed to process request".to_string())
            })?;

        let Some(user) = user else {
            return Ok(None);
        };

        // Hanya akun yang masih menunggu verifikasi yang perlu dikirimi ulang.
        if !user.status.eq_ignore_ascii_case(PENDING_STATUS) {
            return Ok(None);
        }

        let token = Self::issue_token(db, user.id).await?;

        Ok(Some(VerificationEmail {
            to_email: user.email.clone(),
            name: user.full_name.clone(),
            token,
        }))
    }
}

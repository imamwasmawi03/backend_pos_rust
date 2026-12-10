use chrono::{Duration, Utc};
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::{
    helpers::{hash::sha256_hex, password::hash_password},
    repositories::{
        auth_repository::AuthRepository, password_reset_repository::PasswordResetRepository,
        refresh_token_repository::RefreshTokenRepository, user_repository::UserRepository,
    },
};

/// Masa berlaku token reset password.
pub const RESET_TTL_MINUTES: i64 = 15;

/// Data yang dibutuhkan handler untuk mengirim email reset.
pub struct PasswordResetEmail {
    pub to_email: String,
    pub name: String,
    pub token: String,
}

#[derive(Debug)]
pub enum PasswordResetError {
    InvalidToken,
    Internal(String),
}

impl PasswordResetError {
    pub fn message(&self) -> String {
        match self {
            PasswordResetError::InvalidToken => "Invalid or expired reset token".to_string(),
            PasswordResetError::Internal(m) => m.clone(),
        }
    }
}

pub struct PasswordResetService;

impl PasswordResetService {
    /// Minta reset password. Mengembalikan `None` jika email tidak terdaftar /
    /// tidak aktif, agar handler tetap membalas respons generik (anti enumerasi).
    pub async fn request_reset(
        db: &DatabaseConnection,
        email: &str,
    ) -> Result<Option<PasswordResetEmail>, PasswordResetError> {
        let normalized = email.trim().to_lowercase();

        let user = AuthRepository::find_user_by_email(db, &normalized)
            .await
            .map_err(|e| {
                tracing::error!("Forgot password: find user failed: {:?}", e);
                PasswordResetError::Internal("Failed to process request".to_string())
            })?;

        let Some(user) = user else {
            return Ok(None);
        };

        if user.status.eq_ignore_ascii_case("inactive") {
            return Ok(None);
        }

        let token = Uuid::new_v4().to_string();
        let token_hash = sha256_hex(&token);
        let expires_at = (Utc::now() + Duration::minutes(RESET_TTL_MINUTES)).fixed_offset();

        // Hanya token terbaru yang boleh berlaku.
        if let Err(e) = PasswordResetRepository::invalidate_for_user(db, user.id).await {
            tracing::warn!("Forgot password: invalidate old tokens failed: {}", e);
        }

        PasswordResetRepository::create(db, user.id, &token_hash, expires_at)
            .await
            .map_err(|e| {
                tracing::error!("Forgot password: create token failed: {:?}", e);
                PasswordResetError::Internal("Failed to process request".to_string())
            })?;

        Ok(Some(PasswordResetEmail {
            to_email: user.email.clone(),
            name: user.full_name.clone(),
            token,
        }))
    }

    /// Reset password memakai token. Token single-use dan punya expiry.
    pub async fn reset_password(
        db: &DatabaseConnection,
        token: &str,
        new_password: &str,
    ) -> Result<(), PasswordResetError> {
        let token_hash = sha256_hex(token);

        let record = PasswordResetRepository::find_by_hash(db, &token_hash)
            .await
            .map_err(|e| {
                tracing::error!("Reset password: find token failed: {:?}", e);
                PasswordResetError::Internal("Failed to process request".to_string())
            })?;

        let Some(record) = record else {
            return Err(PasswordResetError::InvalidToken);
        };

        if record.used != 0 || record.expires_at <= Utc::now().fixed_offset() {
            return Err(PasswordResetError::InvalidToken);
        }

        // Hash dulu supaya token tidak terpakai jika hashing gagal.
        let hashed = argon2_hash(new_password).await?;

        // Klaim token secara atomik supaya tidak bisa dipakai dua kali.
        let claimed = PasswordResetRepository::claim(db, record.id)
            .await
            .map_err(|e| {
                tracing::error!("Reset password: claim token failed: {:?}", e);
                PasswordResetError::Internal("Failed to process request".to_string())
            })?;

        if !claimed {
            return Err(PasswordResetError::InvalidToken);
        }

        UserRepository::update_password(db, record.user_id, &hashed)
            .await
            .map_err(|e| {
                tracing::error!("Reset password: update password failed: {:?}", e);
                PasswordResetError::Internal("Failed to update password".to_string())
            })?;

        // Token lain milik user ini juga tidak boleh dipakai lagi.
        if let Err(e) = PasswordResetRepository::invalidate_for_user(db, record.user_id).await {
            tracing::warn!("Reset password: invalidate remaining tokens failed: {}", e);
        }

        // Paksa login ulang: cabut semua refresh token user.
        if let Err(e) = RefreshTokenRepository::revoke_all_for_user(db, record.user_id).await {
            tracing::warn!("Reset password: revoke refresh tokens failed: {}", e);
        }

        tracing::info!("Password reset successful for user_id={}", record.user_id);
        Ok(())
    }
}

async fn argon2_hash(password: &str) -> Result<String, PasswordResetError> {
    let owned = password.to_owned();
    tokio::task::spawn_blocking(move || hash_password(&owned))
        .await
        .map_err(|e| PasswordResetError::Internal(format!("Password task failed: {}", e)))?
        .map_err(|e| PasswordResetError::Internal(format!("Password hashing failed: {}", e)))
}

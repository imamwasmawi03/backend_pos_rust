//! OTP untuk login dua langkah.
//!
//! Alur:
//! 1. `login` memverifikasi email + password lalu membuat challenge OTP.
//! 2. Kode OTP (6 digit) dikirim ke email pemilik akun.
//! 3. `verify-otp` menukar challenge + kode dengan access/refresh token.
//!
//! Kode OTP hanya disimpan sebagai hash, berumur pendek, single-use, dan
//! dibatasi jumlah percobaannya.

use chrono::{Duration, Utc};
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use entity::users;

use crate::{
    helpers::hash::sha256_hex,
    repositories::{auth_repository::AuthRepository, login_otp_repository::LoginOtpRepository},
};

/// Masa berlaku kode OTP.
pub const OTP_TTL_MINUTES: i64 = 5;

/// Jumlah percobaan salah maksimum sebelum challenge dianggap gagal.
pub const OTP_MAX_ATTEMPTS: i32 = 5;

/// Jeda minimum sebelum boleh meminta kode baru.
pub const OTP_RESEND_COOLDOWN_SECONDS: i64 = 60;

/// Data yang dibutuhkan handler untuk mengirim email OTP.
#[derive(Debug, Clone)]
pub struct OtpChallenge {
    pub challenge_id: String,
    /// Kode OTP plaintext; hanya ada di memori dan email, tidak pernah di DB.
    pub otp: String,
    pub email: String,
    pub name: String,
    pub expires_in_seconds: i64,
}

#[derive(Debug)]
pub enum LoginOtpError {
    InvalidOtp,
    Expired,
    AttemptsExceeded,
    ChallengeInvalid,
    ResendTooSoon(i64),
    Internal(String),
}

pub struct LoginOtpService;

impl LoginOtpService {
    /// Buat challenge OTP baru. OTP lama milik user otomatis tidak berlaku.
    pub async fn issue(
        db: &DatabaseConnection,
        user: &users::Model,
    ) -> Result<OtpChallenge, LoginOtpError> {
        let challenge_id = Uuid::new_v4().to_string();
        let otp = generate_otp();
        let otp_hash = hash_otp(&challenge_id, &otp);
        let expires_in_seconds = OTP_TTL_MINUTES * 60;
        let expires_at = (Utc::now() + Duration::minutes(OTP_TTL_MINUTES)).fixed_offset();

        if let Err(e) = LoginOtpRepository::invalidate_for_user(db, user.id).await {
            tracing::warn!(
                "Login OTP: invalidate old challenges failed for user_id={}: {}",
                user.id,
                e
            );
        }

        LoginOtpRepository::create(db, user.id, &challenge_id, &otp_hash, expires_at)
            .await
            .map_err(|e| {
                tracing::error!("Login OTP: create challenge failed: {}", e);
                LoginOtpError::Internal("Gagal membuat kode OTP".to_string())
            })?;

        Ok(OtpChallenge {
            challenge_id,
            otp,
            email: user.email.clone(),
            name: user.full_name.clone(),
            expires_in_seconds,
        })
    }

    /// Validasi challenge + kode OTP. Mengembalikan `user_id` bila berhasil.
    pub async fn verify(
        db: &DatabaseConnection,
        challenge_id: &str,
        otp: &str,
    ) -> Result<i32, LoginOtpError> {
        let now = Utc::now().fixed_offset();

        let record = LoginOtpRepository::find_by_challenge(db, challenge_id)
            .await
            .map_err(internal("mencari challenge OTP"))?
            .ok_or(LoginOtpError::ChallengeInvalid)?;

        if record.used != 0 {
            return Err(LoginOtpError::ChallengeInvalid);
        }

        if record.expires_at <= now {
            return Err(LoginOtpError::Expired);
        }

        if record.attempts >= OTP_MAX_ATTEMPTS {
            return Err(LoginOtpError::AttemptsExceeded);
        }

        let expected = hash_otp(&record.challenge_id, otp.trim());

        if !secure_eq(&expected, &record.otp_hash) {
            // Catat percobaan salah. Kegagalan pencatatan tidak boleh membuat
            // OTP yang salah dianggap benar, jadi cukup di-log.
            if let Err(e) = LoginOtpRepository::increment_attempts(db, record.id).await {
                tracing::error!("Login OTP: increment attempts failed: {}", e);
            }

            if record.attempts + 1 >= OTP_MAX_ATTEMPTS {
                return Err(LoginOtpError::AttemptsExceeded);
            }

            return Err(LoginOtpError::InvalidOtp);
        }

        // Klaim atomik supaya kode tidak bisa dipakai dua kali.
        let claimed = LoginOtpRepository::claim(db, record.id)
            .await
            .map_err(internal("mengklaim kode OTP"))?;

        if !claimed {
            return Err(LoginOtpError::ChallengeInvalid);
        }

        Ok(record.user_id)
    }

    /// Kirim ulang OTP untuk challenge yang masih aktif.
    pub async fn resend(
        db: &DatabaseConnection,
        challenge_id: &str,
    ) -> Result<OtpChallenge, LoginOtpError> {
        let now = Utc::now().fixed_offset();

        let record = LoginOtpRepository::find_by_challenge(db, challenge_id)
            .await
            .map_err(internal("mencari challenge OTP"))?
            .ok_or(LoginOtpError::ChallengeInvalid)?;

        if record.used != 0 {
            return Err(LoginOtpError::ChallengeInvalid);
        }

        if record.expires_at <= now {
            return Err(LoginOtpError::Expired);
        }

        if record.attempts >= OTP_MAX_ATTEMPTS {
            return Err(LoginOtpError::AttemptsExceeded);
        }

        // Jeda kirim ulang dihitung dari OTP terakhir milik user.
        if let Some(latest) = LoginOtpRepository::find_latest_for_user(db, record.user_id)
            .await
            .map_err(internal("membaca OTP terakhir"))?
        {
            if let Some(created_at) = latest.created_at {
                let elapsed = (now - created_at).num_seconds();
                if elapsed < OTP_RESEND_COOLDOWN_SECONDS {
                    return Err(LoginOtpError::ResendTooSoon(
                        OTP_RESEND_COOLDOWN_SECONDS - elapsed,
                    ));
                }
            }
        }

        let user = AuthRepository::find_user_by_id(db, record.user_id)
            .await
            .map_err(internal("membaca user pemilik OTP"))?
            .ok_or(LoginOtpError::ChallengeInvalid)?;

        Self::issue(db, &user).await
    }
}

/// Kode OTP 6 digit dengan leading zero.
fn generate_otp() -> String {
    format!("{:06}", rand::random_range(0..1_000_000u32))
}

/// Hash OTP memakai challenge sebagai salt agar tidak bisa dicocokkan dengan
/// tabel hash global. OTP berumur pendek dan dibatasi percobaannya.
fn hash_otp(challenge_id: &str, otp: &str) -> String {
    sha256_hex(&format!("{}:{}", challenge_id, otp))
}

/// Perbandingan constant-time untuk hash.
fn secure_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }

    a.as_bytes()
        .iter()
        .zip(b.as_bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

fn internal(context: &'static str) -> impl FnOnce(String) -> LoginOtpError {
    move |e| {
        tracing::error!("Login OTP: {} gagal: {}", context, e);
        LoginOtpError::Internal("Gagal memproses kode OTP".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otp_is_six_digits() {
        for _ in 0..100 {
            let otp = generate_otp();
            assert_eq!(otp.len(), 6);
            assert!(otp.chars().all(|c| c.is_ascii_digit()));
        }
    }

    #[test]
    fn hash_depends_on_challenge() {
        let otp = "123456";
        assert_eq!(hash_otp("a", otp), hash_otp("a", otp));
        assert_ne!(hash_otp("a", otp), hash_otp("b", otp));
    }

    #[test]
    fn secure_eq_rejects_different_values() {
        assert!(secure_eq("abc", "abc"));
        assert!(!secure_eq("abc", "abd"));
        assert!(!secure_eq("abc", "ab"));
    }
}

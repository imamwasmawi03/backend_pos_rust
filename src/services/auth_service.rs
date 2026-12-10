use chrono::Utc;
use entity::users;
use sea_orm::DatabaseConnection;
use tracing::{info, warn};

use crate::{
    dtos::{dto_auth, dto_refresh_token::CreateTokenDto},
    helpers::password::verify_password,
    middlewares::jwt,
    repositories::{
        auth_repository::AuthRepository, refresh_token_repository::RefreshTokenRepository,
    },
    services::login_otp_service::{LoginOtpError, LoginOtpService, OtpChallenge},
};

/// Refresh token yang baru dirotasi masih boleh dipakai ulang dalam jendela ini.
/// Menangani race normal (dua tab / dua request bersamaan) tanpa memicu "reuse detected".
/// Di luar jendela ini, pemakaian ulang dianggap token dicuri.
const REUSE_LEEWAY_SECS: i64 = 10;

#[derive(Debug)]
pub enum AuthError {
    InvalidCredentials,
    AccountInactive,
    EmailNotVerified,
    InvalidRefreshToken,
    UserNotFound,
    InvalidOtp,
    OtpExpired,
    OtpAttemptsExceeded,
    OtpChallengeInvalid,
    OtpResendTooSoon(i64),
    Forbidden(String),
    Internal(String),
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthError::InvalidCredentials => write!(f, "Invalid email or password"),
            AuthError::AccountInactive => write!(f, "Account is inactive"),
            AuthError::EmailNotVerified => write!(
                f,
                "Email belum diverifikasi. Silakan cek email Anda untuk mengaktifkan akun."
            ),
            AuthError::InvalidRefreshToken => write!(f, "Invalid refresh token"),
            AuthError::UserNotFound => write!(f, "User account no longer exists"),
            AuthError::InvalidOtp => write!(f, "Kode OTP tidak valid"),
            AuthError::OtpExpired => write!(
                f,
                "Kode OTP sudah kedaluwarsa. Silakan login ulang untuk meminta kode baru."
            ),
            AuthError::OtpAttemptsExceeded => write!(
                f,
                "Terlalu banyak percobaan OTP. Silakan login ulang untuk meminta kode baru."
            ),
            AuthError::OtpChallengeInvalid => write!(
                f,
                "Sesi OTP tidak valid atau sudah digunakan. Silakan login ulang."
            ),
            AuthError::OtpResendTooSoon(seconds) => write!(
                f,
                "Mohon tunggu {} detik sebelum meminta kode OTP baru.",
                (*seconds).max(1)
            ),
            AuthError::Forbidden(m) => write!(f, "{}", m),
            AuthError::Internal(m) => write!(f, "{}", m),
        }
    }
}

impl From<LoginOtpError> for AuthError {
    fn from(err: LoginOtpError) -> Self {
        match err {
            LoginOtpError::InvalidOtp => AuthError::InvalidOtp,
            LoginOtpError::Expired => AuthError::OtpExpired,
            LoginOtpError::AttemptsExceeded => AuthError::OtpAttemptsExceeded,
            LoginOtpError::ChallengeInvalid => AuthError::OtpChallengeInvalid,
            LoginOtpError::ResendTooSoon(seconds) => AuthError::OtpResendTooSoon(seconds),
            LoginOtpError::Internal(m) => AuthError::Internal(m),
        }
    }
}

/// Hasil login/refresh: dipakai handler untuk cookie dan response body.
pub struct AuthSession {
    pub user: dto_auth::User,
    pub access_token: String,
    pub refresh_token: String,
}

pub struct AuthService;

impl AuthService {
    /// Langkah 1 login: verifikasi email + password, lalu buat challenge OTP.
    /// Token sesi **belum** diterbitkan sampai OTP diverifikasi.
    pub async fn login(
        db: &DatabaseConnection,
        email: &str,
        password: &str,
    ) -> Result<OtpChallenge, AuthError> {
        let user = Self::authenticate(db, email, password).await?;
        let challenge = LoginOtpService::issue(db, &user).await?;

        info!("🔐 Login OTP issued for user: {}", user.email);
        Ok(challenge)
    }

    /// Langkah 2 login: tukar challenge + kode OTP dengan token sesi.
    pub async fn verify_otp(
        db: &DatabaseConnection,
        challenge_id: &str,
        otp: &str,
    ) -> Result<AuthSession, AuthError> {
        let user_id = LoginOtpService::verify(db, challenge_id, otp).await?;

        let user = AuthRepository::find_user_by_id(db, user_id)
            .await
            .map_err(AuthError::Internal)?
            .ok_or(AuthError::UserNotFound)?;

        Self::ensure_active(&user)?;

        let session = Self::issue_session(db, &user).await?;
        info!("✅ Login OTP verified for user: {}", user.email);
        Ok(session)
    }

    /// Kirim ulang kode OTP untuk challenge yang masih aktif.
    pub async fn resend_otp(
        db: &DatabaseConnection,
        challenge_id: &str,
    ) -> Result<OtpChallenge, AuthError> {
        let challenge = LoginOtpService::resend(db, challenge_id).await?;
        info!("🔁 Login OTP resent for user: {}", challenge.email);
        Ok(challenge)
    }

    /// Validasi email + password dan status akun.
    async fn authenticate(
        db: &DatabaseConnection,
        email: &str,
        password: &str,
    ) -> Result<users::Model, AuthError> {
        let user = AuthRepository::find_user_by_email(db, email)
            .await
            .map_err(AuthError::Internal)?
            .ok_or_else(|| {
                warn!("❌ Login failed: user not found for email: {}", email);
                AuthError::InvalidCredentials
            })?;

        // Argon2 itu CPU-bound, jalankan di thread blocking
        let plain = password.to_string();
        let hashed = user.password.clone();
        let valid = tokio::task::spawn_blocking(move || verify_password(&plain, &hashed))
            .await
            .map_err(|e| AuthError::Internal(format!("Password task failed: {}", e)))?
            .map_err(|e| AuthError::Internal(format!("Password verification failed: {}", e)))?;

        if !valid {
            warn!("❌ Login failed: invalid password for user: {}", user.email);
            return Err(AuthError::InvalidCredentials);
        }

        Self::ensure_active(&user)?;
        Ok(user)
    }

    /// Tolak akun yang belum terverifikasi atau tidak aktif.
    fn ensure_active(user: &users::Model) -> Result<(), AuthError> {
        if user.status.eq_ignore_ascii_case("pending") {
            warn!(
                "🚫 Login denied: email not verified for email: {}",
                user.email
            );
            return Err(AuthError::EmailNotVerified);
        }

        if user.status.eq_ignore_ascii_case("inactive") {
            warn!(
                "🚫 Login denied: account inactive for email: {}",
                user.email
            );
            return Err(AuthError::AccountInactive);
        }

        Ok(())
    }

    pub async fn refresh(
        db: &DatabaseConnection,
        refresh_token: &str,
    ) -> Result<AuthSession, AuthError> {
        // 1. Validasi tanda tangan & expiry JWT
        let token_data = jwt::decode_jwt(refresh_token.to_string()).map_err(|e| {
            warn!("❗ Refresh token validation failed: {}", e);
            AuthError::InvalidRefreshToken
        })?;

        // 2. Token harus ada di DB (dicari lewat hash-nya)
        let stored = RefreshTokenRepository::find_by_token(db, refresh_token)
            .await
            .map_err(AuthError::Internal)?
            .ok_or_else(|| {
                warn!("❗ Refresh token not found in DB");
                AuthError::InvalidRefreshToken
            })?;

        // 3. Cek status token: 0 = aktif, 1 = sudah dirotasi, 2 = dicabut
        let already_rotated = match stored.used {
            0 => false,
            2 => {
                warn!(
                    "❗ Revoked refresh token presented for user: {}",
                    token_data.claims.email
                );
                return Err(AuthError::InvalidRefreshToken);
            }
            _ => {
                let within_leeway = stored
                    .updated_at
                    .map(|t| (Utc::now().fixed_offset() - t).num_seconds() <= REUSE_LEEWAY_SECS)
                    .unwrap_or(false);

                if !within_leeway {
                    // Token lama dipakai lagi di luar jendela wajar -> kemungkinan dicuri.
                    // Cabut semua sesi user ini supaya penyerang dan pemilik sama-sama keluar.
                    warn!(
                        "🚨 Refresh token reuse detected for user: {}. Revoking all sessions.",
                        token_data.claims.email
                    );
                    RefreshTokenRepository::revoke_all_for_user(db, stored.user_id)
                        .await
                        .map_err(AuthError::Internal)?;
                    return Err(AuthError::InvalidRefreshToken);
                }
                true
            }
        };

        // 4. User masih ada dan aktif
        let user = AuthRepository::find_user_by_email(db, &token_data.claims.email)
            .await
            .map_err(AuthError::Internal)?
            .ok_or(AuthError::UserNotFound)?;

        if user.status.eq_ignore_ascii_case("pending") {
            warn!(
                "🚫 Refresh denied: email not verified for email: {}",
                user.email
            );
            return Err(AuthError::EmailNotVerified);
        }

        if user.status.eq_ignore_ascii_case("inactive") {
            warn!(
                "🚫 Refresh denied: account inactive for email: {}",
                user.email
            );
            return Err(AuthError::AccountInactive);
        }

        // 5. Rotasi atomik (WHERE used = 0). Jika kalah race, request lain sudah merotasi
        //    beberapa milidetik lalu, jadi tetap dalam leeway dan lanjut saja.
        if !already_rotated {
            RefreshTokenRepository::try_rotate(db, refresh_token)
                .await
                .map_err(AuthError::Internal)?;
        }

        let session = Self::issue_session(db, &user).await?;
        info!("🔄 Refreshed token for user: {}", user.email);
        Ok(session)
    }

    pub async fn logout(
        db: &DatabaseConnection,
        access_token: Option<String>,
        refresh_token: Option<String>,
    ) {
        match access_token {
            Some(token) => match jwt::decode_jwt(token) {
                Ok(data) => info!("🔓 Logout request from user: {}", data.claims.email),
                Err(_) => warn!("⚠️ Logout with invalid or expired access token"),
            },
            None => warn!("⚠️ Logout without Authorization header"),
        }

        match refresh_token {
            Some(token) => {
                // Dicabut (used = 2), bukan sekadar "dipakai", supaya tidak ada leeway setelah logout.
                if let Err(e) = RefreshTokenRepository::revoke(db, &token).await {
                    tracing::error!("⚠️ Failed to revoke refresh token on logout: {}", e);
                }
            }
            None => warn!("⚠️ No refresh_token cookie found during logout"),
        }
    }

    /// Buat access + refresh token, simpan HASH refresh token ke DB.
    async fn issue_session(
        db: &DatabaseConnection,
        user: &users::Model,
    ) -> Result<AuthSession, AuthError> {
        // Role wajib salah satu dari `Role::ALL`; data lama (mis. "ADMIN"/"KASIR")
        // dinormalisasi di sini. Role tak dikenal ditolak dengan pesan jelas
        // agar frontend tidak "login sukses" lalu terlempar kembali ke signin.
        let role = crate::auth::Role::parse(&user.role)
            .ok_or_else(|| {
                AuthError::Forbidden("Role akun tidak dikenali. Hubungi administrator.".to_string())
            })?
            .as_str()
            .to_string();

        let access_token =
            jwt::encode_jwt(user.id.to_string(), user.email.clone(), role.clone(), false).map_err(
                |e| AuthError::Internal(format!("Access token generation failed: {}", e)),
            )?;

        let refresh_token =
            jwt::encode_jwt(user.id.to_string(), user.email.clone(), role.clone(), true).map_err(
                |e| AuthError::Internal(format!("Refresh token generation failed: {}", e)),
            )?;

        let payload = CreateTokenDto {
            token: refresh_token.clone(),
            user_id: user.id,
            used: 0,
        };
        RefreshTokenRepository::create_refresh_token(db, &payload)
            .await
            .map_err(|e| AuthError::Internal(format!("Create refresh token failed: {}", e)))?;

        Ok(AuthSession {
            user: dto_auth::User {
                id: user.id.to_string(),
                email: user.email.clone(),
                name: user.full_name.clone(),
                role,
            },
            access_token,
            refresh_token,
        })
    }
}

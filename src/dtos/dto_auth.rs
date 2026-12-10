// use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

// Request DTO
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RequestDtoLogin {
    #[validate(email(message = "Email tidak valid"))]
    pub email: String,
    #[validate(length(min = 3, message = "Password minimal 3 karakter"))]
    pub password: String,
}
// Response DTO
#[derive(Debug, Serialize, ToSchema)]
pub struct User {
    pub id: String,
    pub email: String,
    pub name: String,
    pub role: String,
}

// Response DTO
#[derive(Debug, Serialize, ToSchema)]
pub struct LoginResponse {
    pub status: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<User>,
    pub token: Option<String>,
    pub refresh_token: Option<String>,
}
// Request DTO
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RequestDtoRefreshToken {
    #[validate(length(min = 3, message = "refresh_token minimal 3 karakter"))]
    pub refresh_token: String,
}

// ==================== LOGIN OTP ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RequestDtoVerifyOtp {
    #[validate(length(min = 10, max = 64, message = "challenge_id tidak valid"))]
    pub challenge_id: String,

    #[validate(length(min = 6, max = 6, message = "Kode OTP harus 6 digit"))]
    pub otp: String,
}

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct RequestDtoResendOtp {
    #[validate(length(min = 10, max = 64, message = "challenge_id tidak valid"))]
    pub challenge_id: String,
}

/// Respons saat OTP berhasil dibuat/dikirim.
///
/// `challenge_id` wajib dikirim balik ke endpoint verify/resend. Kode OTP
/// hanya dikirim melalui email dan tidak pernah dikembalikan di response.
#[derive(Debug, Serialize, ToSchema)]
pub struct OtpChallengeResponse {
    pub status: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub challenge_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

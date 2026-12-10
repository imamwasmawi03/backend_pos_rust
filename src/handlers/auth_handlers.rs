use axum::{
    extract::{Json, State},
    http::{header::AUTHORIZATION, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use cookie::SameSite;
use tera::Context;
use time::Duration;
use tower_cookies::{Cookie, Cookies};
use tracing::{error, warn};
use validator::Validate;

use crate::{
    dtos::{dto_app_state::AppState, dto_auth},
    services::{
        auth_service::{AuthError, AuthService, AuthSession},
        email_service::EmailService,
        login_otp_service::{OtpChallenge, OTP_TTL_MINUTES},
    },
};

fn error_status_message(e: &AuthError) -> (StatusCode, String) {
    match e {
        AuthError::InvalidCredentials => (StatusCode::UNAUTHORIZED, e.to_string()),
        AuthError::InvalidRefreshToken => (StatusCode::UNAUTHORIZED, e.to_string()),
        AuthError::UserNotFound => (StatusCode::UNAUTHORIZED, e.to_string()),
        AuthError::AccountInactive => (StatusCode::FORBIDDEN, e.to_string()),
        AuthError::EmailNotVerified => (StatusCode::FORBIDDEN, e.to_string()),
        AuthError::Forbidden(_) => (StatusCode::FORBIDDEN, e.to_string()),
        AuthError::InvalidOtp | AuthError::OtpExpired | AuthError::OtpChallengeInvalid => {
            (StatusCode::BAD_REQUEST, e.to_string())
        }
        AuthError::OtpAttemptsExceeded | AuthError::OtpResendTooSoon(_) => {
            (StatusCode::TOO_MANY_REQUESTS, e.to_string())
        }
        AuthError::Internal(detail) => {
            error!("🔥 Auth internal error: {}", detail);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error".to_string(),
            )
        }
    }
}

fn error_response(e: &AuthError) -> (StatusCode, Json<dto_auth::LoginResponse>) {
    let (status, message) = error_status_message(e);
    plain_response(status, message)
}

fn plain_response(
    status: StatusCode,
    message: String,
) -> (StatusCode, Json<dto_auth::LoginResponse>) {
    (
        status,
        Json(dto_auth::LoginResponse {
            status: if status.is_success() {
                "success"
            } else {
                "error"
            }
            .to_string(),
            message,
            user: None,
            token: None,
            refresh_token: None,
        }),
    )
}

fn session_response(
    message: &str,
    session: AuthSession,
) -> (StatusCode, Json<dto_auth::LoginResponse>) {
    (
        StatusCode::OK,
        Json(dto_auth::LoginResponse {
            status: "success".to_string(),
            message: message.to_string(),
            user: Some(session.user),
            token: Some(session.access_token),
            refresh_token: Some(session.refresh_token),
        }),
    )
}

fn otp_challenge_response(
    status: StatusCode,
    message: &str,
    challenge: Option<OtpChallenge>,
) -> (StatusCode, Json<dto_auth::OtpChallengeResponse>) {
    let (challenge_id, expires_in_seconds, email) = match challenge {
        Some(data) => (
            Some(data.challenge_id),
            Some(data.expires_in_seconds),
            Some(data.email),
        ),
        None => (None, None, None),
    };

    (
        status,
        Json(dto_auth::OtpChallengeResponse {
            status: if status.is_success() {
                "success"
            } else {
                "error"
            }
            .to_string(),
            message: message.to_string(),
            challenge_id,
            expires_in_seconds,
            email,
        }),
    )
}

fn otp_error_response(e: &AuthError) -> (StatusCode, Json<dto_auth::OtpChallengeResponse>) {
    let (status, message) = error_status_message(e);
    otp_challenge_response(status, &message, None)
}

fn set_auth_cookies(cookies: &Cookies, session: &AuthSession) {
    let secure = std::env::var("COOKIE_SECURE")
        .map(|v| v == "true")
        .unwrap_or(false);

    let mut access = Cookie::new("auth_token", session.access_token.clone());
    access.set_path("/");
    access.set_secure(secure); // true di production (HTTPS)
    access.set_http_only(true); // token tidak bisa dibaca JavaScript (anti-XSS)
    access.set_max_age(Duration::minutes(15));
    access.set_same_site(SameSite::Lax);
    cookies.add(access);

    let mut refresh = Cookie::new("refresh_token", session.refresh_token.clone());
    refresh.set_path("/");
    refresh.set_secure(secure);
    refresh.set_http_only(true);
    refresh.set_max_age(Duration::days(7));
    refresh.set_same_site(SameSite::Strict);
    cookies.add(refresh);
}

#[utoipa::path(
    post,
    path = "/api/web/auth/login",
    request_body = dto_auth::RequestDtoLogin,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Password valid; OTP sent to email", body = dto_auth::OtpChallengeResponse),
        (status = 400, description = "Validation error", body = dto_auth::OtpChallengeResponse),
        (status = 401, description = "Invalid credentials", body = dto_auth::OtpChallengeResponse),
        (status = 403, description = "Account inactive or email not verified", body = dto_auth::OtpChallengeResponse),
        (status = 500, description = "Internal server error or failed to send OTP email", body = dto_auth::OtpChallengeResponse),
    ),
    tag = "Authentication"
)]
pub async fn login_auth(
    State(state): State<AppState>,
    Json(user_data): Json<dto_auth::RequestDtoLogin>,
) -> Response {
    if let Err(errors) = user_data.validate() {
        warn!(
            "⚠️ Validation failed for email: {}. Errors: {:?}",
            user_data.email, errors
        );
        return otp_challenge_response(
            StatusCode::BAD_REQUEST,
            &format!("Validation failed: {:?}", errors),
            None,
        )
        .into_response();
    }

    match AuthService::login(&state.db, &user_data.email, &user_data.password).await {
        Ok(challenge) => {
            if let Err(e) = send_login_otp_email_async(&challenge).await {
                error!("Failed to send login OTP email: {}", e);
                return otp_challenge_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Gagal mengirim kode OTP. Silakan coba lagi.",
                    None,
                )
                .into_response();
            }

            otp_challenge_response(
                StatusCode::OK,
                "Kode OTP telah dikirim ke email Anda. Kode berlaku selama 5 menit.",
                Some(challenge),
            )
            .into_response()
        }
        Err(e) => otp_error_response(&e).into_response(),
    }
}

// ==================== VERIFY LOGIN OTP ====================

#[utoipa::path(
    post,
    path = "/api/web/auth/verify-otp",
    request_body = dto_auth::RequestDtoVerifyOtp,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "OTP verified; session issued", body = dto_auth::LoginResponse),
        (status = 400, description = "Invalid or expired OTP", body = dto_auth::LoginResponse),
        (status = 401, description = "Unauthorized", body = dto_auth::LoginResponse),
        (status = 403, description = "Account inactive or email not verified", body = dto_auth::LoginResponse),
        (status = 429, description = "Too many OTP attempts", body = dto_auth::LoginResponse),
        (status = 500, description = "Internal server error", body = dto_auth::LoginResponse),
    ),
    tag = "Authentication"
)]
pub async fn verify_login_otp(
    cookies: Cookies,
    State(state): State<AppState>,
    Json(payload): Json<dto_auth::RequestDtoVerifyOtp>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return plain_response(
            StatusCode::BAD_REQUEST,
            format!("Validation failed: {:?}", errors),
        )
        .into_response();
    }

    match AuthService::verify_otp(&state.db, &payload.challenge_id, &payload.otp).await {
        Ok(session) => {
            set_auth_cookies(&cookies, &session);
            session_response("Login successful", session).into_response()
        }
        Err(e) => error_response(&e).into_response(),
    }
}

// ==================== RESEND LOGIN OTP ====================

#[utoipa::path(
    post,
    path = "/api/web/auth/resend-otp",
    request_body = dto_auth::RequestDtoResendOtp,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "OTP resent to email", body = dto_auth::OtpChallengeResponse),
        (status = 400, description = "Invalid or expired OTP challenge", body = dto_auth::OtpChallengeResponse),
        (status = 429, description = "Resend requested too soon", body = dto_auth::OtpChallengeResponse),
        (status = 500, description = "Internal server error or failed to send OTP email", body = dto_auth::OtpChallengeResponse),
    ),
    tag = "Authentication"
)]
pub async fn resend_login_otp(
    State(state): State<AppState>,
    Json(payload): Json<dto_auth::RequestDtoResendOtp>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return otp_challenge_response(
            StatusCode::BAD_REQUEST,
            &format!("Validation failed: {:?}", errors),
            None,
        )
        .into_response();
    }

    match AuthService::resend_otp(&state.db, &payload.challenge_id).await {
        Ok(challenge) => {
            if let Err(e) = send_login_otp_email_async(&challenge).await {
                error!("Failed to resend login OTP email: {}", e);
                return otp_challenge_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Gagal mengirim kode OTP. Silakan coba lagi.",
                    None,
                )
                .into_response();
            }

            otp_challenge_response(
                StatusCode::OK,
                "Kode OTP baru telah dikirim ke email Anda.",
                Some(challenge),
            )
            .into_response()
        }
        Err(e) => otp_error_response(&e).into_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/web/auth/refresh-token",
    request_body = dto_auth::RequestDtoRefreshToken,
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Refresh-Token successfully", body = dto_auth::LoginResponse),
        (status = 400, description = "Validation error", body = dto_auth::LoginResponse),
        (status = 401, description = "Invalid refresh token", body = dto_auth::LoginResponse),
        (status = 403, description = "Account inactive", body = dto_auth::LoginResponse),
        (status = 500, description = "Internal server error", body = dto_auth::LoginResponse),
    ),
    tag = "Authentication"
)]
pub async fn refresh_token(
    cookies: Cookies,
    State(state): State<AppState>,
    payload: Option<Json<dto_auth::RequestDtoRefreshToken>>,
) -> impl IntoResponse {
    let token = cookies
        .get("refresh_token")
        .map(|c| c.value().to_string())
        .or_else(|| payload.map(|Json(p)| p.refresh_token));

    let Some(token) = token else {
        return plain_response(
            StatusCode::UNAUTHORIZED,
            "Missing refresh token".to_string(),
        );
    };

    match AuthService::refresh(&state.db, &token).await {
        Ok(session) => {
            set_auth_cookies(&cookies, &session);
            session_response("Token refreshed successfully", session)
        }
        Err(e) => error_response(&e),
    }
}

#[utoipa::path(
    post,
    path = "/api/web/auth/logout",
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Logout successfully", body = dto_auth::LoginResponse),
    ),
    tag = "Authentication"
)]
pub async fn logout_auth(
    cookies: Cookies,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let access_token = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|v| v.to_string());

    let refresh_token = cookies.get("refresh_token").map(|c| c.value().to_string());

    AuthService::logout(&state.db, access_token, refresh_token).await;

    let mut remove_access = Cookie::new("auth_token", "");
    remove_access.set_path("/");
    let mut remove_refresh = Cookie::new("refresh_token", "");
    remove_refresh.set_path("/");
    cookies.remove(remove_access);
    cookies.remove(remove_refresh);

    plain_response(StatusCode::OK, "Logged out successfully".to_string())
}

// ==================== OTP EMAIL ====================

async fn send_login_otp_email_async(challenge: &OtpChallenge) -> Result<(), String> {
    let data = challenge.clone();
    tokio::task::spawn_blocking(move || send_login_otp_email(&data))
        .await
        .map_err(|e| format!("Email task failed: {}", e))?
}

fn send_login_otp_email(data: &OtpChallenge) -> Result<(), String> {
    let smtp_user = std::env::var("SMTP_USER").unwrap_or_default();
    let smtp_pass = std::env::var("SMTP_PASS").unwrap_or_default();
    let smtp_server = std::env::var("SMTP_SERVER").unwrap_or_default();

    if smtp_user.is_empty() || smtp_pass.is_empty() || smtp_server.is_empty() {
        return Err("SMTP configuration not set".to_string());
    }

    let from_address = std::env::var("SMTP_FROM")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "noreply@sumopod.com".to_string());

    let mut context = Context::new();
    context.insert("name", &data.name);
    context.insert("otp", &data.otp);
    context.insert("ttl_minutes", &OTP_TTL_MINUTES);

    EmailService::send_email(
        &from_address,
        &data.email,
        "Kode OTP Login - Trixora",
        "email/**/*",
        "login_otp.html",
        &context,
        &smtp_user,
        &smtp_pass,
        &smtp_server,
    )
    .map_err(|e| {
        if e.contains("ownership not verified") {
            format!(
                "{} — domain pengirim '{}' belum diverifikasi. Verifikasi domain di dashboard Sumopod \
                 (DNS TXT/CNAME + SPF/DKIM) atau set SMTP_FROM ke alamat dari domain yang sudah terverifikasi.",
                e, from_address
            )
        } else {
            e
        }
    })
}

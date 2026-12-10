use crate::config::constants;
use axum::http::StatusCode;
use axum::http::{header, HeaderMap};
use chrono::{Duration, Utc};
use headers::{authorization::Bearer, Authorization, HeaderMapExt};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, TokenData, Validation};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
pub struct Claims {
    pub exp: usize,
    pub iat: usize,
    pub id: String,
    pub email: String,
    pub role: String,
    pub is_refresh: bool,
}

impl Claims {
    pub fn new(id: String, email: String, role: String, is_refresh: bool) -> Self {
        let now = Utc::now();
        let expiry = if is_refresh {
            Duration::days(7)
        } else {
            Duration::hours(1)
        };
        Claims {
            id,
            email,
            role,
            is_refresh,
            iat: now.timestamp() as usize,
            exp: (now + expiry).timestamp() as usize,
        }
    }
}

pub fn encode_jwt(
    id: String,
    email: String,
    role: String,
    is_refresh: bool,
) -> Result<String, StatusCode> {
    let claim = Claims::new(id, email, role, is_refresh);
    let secret = (*constants::TOKEN).clone();
    encode(
        &Header::default(),
        &claim,
        &EncodingKey::from_secret(secret.as_ref()),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub fn decode_jwt(token: String) -> Result<TokenData<Claims>, StatusCode> {
    let secret = (*constants::TOKEN).clone();
    decode::<Claims>(
        &token,
        &DecodingKey::from_secret(secret.as_ref()),
        &Validation::default(),
    )
    .map_err(|_| StatusCode::UNAUTHORIZED)
}

pub fn validate_refresh_token(token: &str) -> Result<String, StatusCode> {
    let token_data = decode_jwt(token.to_string())?;
    if !token_data.claims.is_refresh {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(token_data.claims.email)
}

/// Ambil access token dari request:
/// 1) header `Authorization: Bearer <token>`
/// 2) cookie `auth_token`
///
/// Satu-satunya implementasi ekstraksi token; dipakai oleh extractor
/// `AuthUser` dan middleware `guards`/`role` supaya perilakunya identik.
pub fn extract_access_token(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.typed_get::<Authorization<Bearer>>() {
        return Some(auth.token().to_string());
    }

    headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| {
            raw.split(';')
                .map(str::trim)
                .find_map(|pair| pair.strip_prefix("auth_token="))
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
}

/// Validasi access token: tandatangan, expiry, dan tolak refresh token.
/// `Ok(claims)` bila token layak dipakai untuk mengakses resource.
pub fn decode_access_token(token: String) -> Result<Claims, StatusCode> {
    let data = decode_jwt(token)?;
    if data.claims.is_refresh {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(data.claims)
}

/// Email dinormalisasi ke huruf kecil sebelum dicocokkan ke tabel `users`
/// karena email disimpan dalam bentuk lowercase.
pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

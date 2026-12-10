// src/config/api_key.rs
use axum::{
    body::Body,
    extract::Request,
    http::{header::AUTHORIZATION, HeaderName, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{dtos::dto_app_state::AppState, services::apikey_service::ApiKeyService};

/// Header resmi sesuai security scheme `api_key` di OpenAPI.
const API_KEY_HEADER: HeaderName = HeaderName::from_static("x-api-key");

/// Ambil API key dari `x-api-key`, lalu fallback ke `Authorization`
/// (mendukung `Authorization: <key>` dan `Authorization: Bearer <key>`).
fn extract_api_key(request: &Request<Body>) -> Option<String> {
    request
        .headers()
        .get(&API_KEY_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            request
                .headers()
                .get(AUTHORIZATION)
                .and_then(|value| value.to_str().ok())
                .map(|value| value.strip_prefix("Bearer ").unwrap_or(value))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
}

/// Sembunyikan sebagian key supaya aman ditulis ke log.
fn mask_key(key: &str) -> String {
    let n = key.chars().count();
    if n <= 8 {
        return "****".to_string();
    }
    let head: String = key.chars().take(4).collect();
    let tail: String = key.chars().skip(n - 4).collect();
    format!("{head}****{tail}")
}

/// API key statis untuk endpoint public, dibaca dari env `PUBLIC_API_KEY`.
/// Nilai ini sengaja dipisah dari `API_KEY`/`JWT_SECRET` agar tidak pernah
/// ikut terekspos ke frontend. Jika tidak di-set, validasi hanya lewat tabel
/// `api_keys`.
fn static_public_key() -> Option<String> {
    std::env::var("PUBLIC_API_KEY")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub async fn api_key_middleware(request: Request<Body>, next: Next) -> Result<Response, Response> {
    let method = request.method().clone();
    let path = request.uri().path().to_string();

    // AppState di-inject oleh layer `Extension` di `routes/app.rs`,
    // sama seperti middleware guard lainnya.
    let state = request
        .extensions()
        .get::<AppState>()
        .cloned()
        .ok_or_else(|| {
            tracing::error!("[api_key] AppState tidak tersedia di request extension");
            (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error").into_response()
        })?;

    tracing::debug!("[api_key] incoming {} {}", method, path);

    // Ambil API key dari header `x-api-key` (sesuai OpenAPI), lalu fallback
    // ke `Authorization: <api-key>` atau `Authorization: Bearer <api-key>`.
    let api_key = extract_api_key(&request).ok_or_else(|| {
        tracing::warn!(
            "[api_key] header x-api-key/Authorization kosong: {} {}",
            method,
            path
        );
        (
            StatusCode::UNAUTHORIZED,
            "Missing or invalid API key header",
        )
            .into_response()
    })?;

    let masked = mask_key(&api_key);
    tracing::debug!("[api_key] key diterima: {} (len={})", masked, api_key.len());

    // API key statis untuk route public (dipakai frontend).
    if static_public_key().as_deref() == Some(api_key.as_str()) {
        tracing::debug!("[api_key] key public statis cocok: {} {}", method, path);
        return Ok(next.run(request).await);
    }

    // Cari API key lewat service.
    let found = ApiKeyService::find_by_api_key(&state.db, &api_key)
        .await
        .map_err(|e| {
            tracing::error!("[api_key] query DB gagal untuk {}: {:?}", masked, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate API key",
            )
                .into_response()
        })?;

    let api_key_data = match found {
        Some(data) => {
            tracing::info!(
                "[api_key] DATA DITEMUKAN key={} id={} ip_address={} status_active={}",
                masked,
                data.id,
                data.ip_address,
                data.status_active
            );
            data
        }
        None => {
            tracing::warn!(
                "[api_key] DATA TIDAK DITEMUKAN key={} ({} {})",
                masked,
                method,
                path
            );
            return Err((StatusCode::UNAUTHORIZED, "Invalid API key").into_response());
        }
    };

    // Pastikan API key aktif.
    if api_key_data.status_active != "Y" {
        tracing::warn!(
            "[api_key] key nonaktif id={} status_active={}",
            api_key_data.id,
            api_key_data.status_active
        );
        return Err((StatusCode::FORBIDDEN, "API key is inactive").into_response());
    }

    tracing::debug!(
        "[api_key] lolos validasi id={} -> {} {}",
        api_key_data.id,
        method,
        path
    );
    Ok(next.run(request).await)
}

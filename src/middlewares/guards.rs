use axum::{
    body::Body,
    http::{Request, StatusCode},
    middleware::Next,
    response::Response,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

use super::api_error::APIError;
use crate::auth::AuthUser;
use crate::dtos::dto_app_state::AppState;
use crate::middlewares::jwt;
use crate::repositories::feature_repository::FeatureRepository;
use crate::services::scope::accessible_owner_ids;

/// Prefix path yang tetap boleh diakses tanpa langganan aktif.
///
/// Endpoint langganan, pengelolaan platform (SUPER_ADMIN), dan fitur akun
/// (profil, keamanan, notifikasi, pengaduan) tidak boleh ikut terblokir agar
/// owner masih bisa memilih paket atau mengurus akunnya.
const SUBSCRIPTION_EXEMPT_PREFIXES: [&str; 8] = [
    "/api/web/subscribe",
    "/api/web/admin",
    "/api/web/super-admin",
    "/api/web/auth",
    "/api/web/user",
    "/api/web/apikey",
    "/api/web/notification",
    "/api/web/complaint",
];

fn is_subscription_exempt(path: &str) -> bool {
    SUBSCRIPTION_EXEMPT_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
}

/// Metode yang hanya membaca data (mode read-only).
///
/// Saat langganan tidak aktif, owner tetap boleh melihat data & laporan;
/// yang diblokir hanya operasi yang mengubah data. Ini supaya data POS tidak
/// "hilang" dari pandangan saat masa langganan berakhir.
fn is_read_only_method(method: &axum::http::Method) -> bool {
    matches!(*method, axum::http::Method::GET | axum::http::Method::HEAD)
}

/// Pastikan akun (owner dari user terautentikasi) memiliki langganan aktif.
///
/// - `SUPER_ADMIN` -> lolos (mengelola platform, bukan tenant).
/// - `OWNER` -> cek langganan miliknya sendiri.
/// - `MANAGER` / `CASHIER` / `EMPLOYEE` -> cek langganan owner dari toko
///   tempat ia ditempatkan; cukup salah satu owner aktif.
/// - Role tak dikenal / tanpa toko -> ditolak.
async fn ensure_active_subscription(
    state: &AppState,
    identity: &entity::users::Model,
) -> Result<(), APIError> {
    let auth = AuthUser {
        id: identity.id,
        email: identity.email.clone(),
        role: identity.role.clone(),
    };

    if auth.is_global_scope() {
        return Ok(());
    }

    let owner_ids = accessible_owner_ids(&state.db, &auth)
        .await
        .map_err(|err| {
            tracing::error!("[guard] resolve owner scope gagal: {}", err);
            APIError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error",
                Some(50),
            )
        })?
        .unwrap_or_default();

    for owner_id in owner_ids {
        let active = FeatureRepository::has_active_subscription(&state.db, owner_id)
            .await
            .map_err(|err| {
                tracing::error!("[guard] cek langganan gagal: {}", err);
                APIError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Internal server error",
                    Some(50),
                )
            })?;
        if active {
            return Ok(());
        }
    }

    Err(APIError::new(
        StatusCode::FORBIDDEN,
        "Langganan tidak aktif. Silakan pilih paket langganan untuk menggunakan fitur ini.",
        Some(44),
    ))
}

pub async fn guard(mut req: Request<Body>, next: Next) -> Result<Response, APIError> {
    // Preflight tidak membawa token, loloskan
    if req.method() == axum::http::Method::OPTIONS {
        return Ok(next.run(req).await);
    }

    let state = req.extensions().get::<AppState>().cloned().ok_or_else(|| {
        APIError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Internal server error",
            Some(50),
        )
    })?;

    let token = jwt::extract_access_token(req.headers())
        .ok_or_else(|| APIError::new(StatusCode::UNAUTHORIZED, "No auth token found", Some(40)))?;

    // Tolak refresh token sebagai access token.
    let claims = jwt::decode_access_token(token)
        .map_err(|_| APIError::new(StatusCode::UNAUTHORIZED, "Unauthorized", Some(41)))?;

    let identity = entity::users::Entity::find()
        .filter(entity::users::Column::Email.eq(jwt::normalize_email(&claims.email)))
        .one(&state.db)
        .await
        .map_err(|err| {
            // Detail DB hanya ke log, bukan ke response.
            tracing::error!("[guard] lookup identity gagal: {}", err);
            APIError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error",
                Some(50),
            )
        })?
        .ok_or_else(|| APIError::new(StatusCode::UNAUTHORIZED, "Unauthorized", Some(41)))?;

    // Gate langganan: owner tanpa langganan aktif masuk mode read-only
    // (GET/HEAD tetap dilayani) dan hanya diblokir saat mengubah data.
    // Endpoint langganan/akun dikecualikan agar tetap bisa dipakai.
    if !is_subscription_exempt(req.uri().path()) && !is_read_only_method(req.method()) {
        ensure_active_subscription(&state, &identity).await?;
    }

    req.extensions_mut().insert(identity);
    Ok(next.run(req).await)
}

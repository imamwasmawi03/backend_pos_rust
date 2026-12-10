use axum::{
    body::Body,
    http::{Request, StatusCode},
    middleware::Next,
    response::Response,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

use super::{api_error::APIError, jwt};
use crate::dtos::dto_app_state::AppState;

/// Middleware role guard: verifikasi token & role, lalu sisipkan `users::Model`
/// ke request extensions (sama seperti `guards::guard`).
///
/// Menggunakan koneksi DB dari `AppState` (di-inject oleh `Extension`)
/// supaya tidak membuka koneksi baru setiap request.
pub fn role_guard(
    allowed_roles: Vec<&'static str>,
) -> impl Fn(Request<Body>, Next) -> futures::future::BoxFuture<'static, Result<Response, APIError>>
       + Clone
       + Send
       + Sync
       + 'static {
    move |req, next| {
        let allowed_roles = allowed_roles.clone();
        Box::pin(async move {
            // Preflight CORS tidak membawa token.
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

            let token = jwt::extract_access_token(req.headers()).ok_or_else(|| {
                APIError::new(StatusCode::UNAUTHORIZED, "No auth token found", Some(40))
            })?;

            // `decode_access_token` sekaligus menolak refresh token.
            let claim = jwt::decode_access_token(token)
                .map_err(|_| APIError::new(StatusCode::UNAUTHORIZED, "Unauthorized", Some(41)))?;

            // SUPER_ADMIN boleh akses semua route.
            let has_access = claim.role.eq_ignore_ascii_case("SUPER_ADMIN") || {
                let role = crate::auth::Role::parse(&claim.role).ok_or_else(|| {
                    APIError::new(StatusCode::UNAUTHORIZED, "Unauthorized", Some(41))
                })?;
                allowed_roles
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(role.as_str()))
            };

            if !has_access {
                return Err(APIError::new(
                    StatusCode::FORBIDDEN,
                    "Forbidden: insufficient role",
                    Some(43),
                ));
            }

            // Pastikan user masih ada (dipakai handler sebagai identity).
            let identity = entity::users::Entity::find()
                .filter(entity::users::Column::Email.eq(jwt::normalize_email(&claim.email)))
                .one(&state.db)
                .await
                .map_err(|err| {
                    tracing::error!("[role_guard] lookup identity gagal: {}", err);
                    APIError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Internal server error",
                        Some(50),
                    )
                })?
                .ok_or_else(|| APIError::new(StatusCode::UNAUTHORIZED, "Unauthorized", Some(41)))?;

            let mut req = req;
            req.extensions_mut().insert(identity);
            Ok(next.run(req).await)
        })
    }
}

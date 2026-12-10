use axum::{
    body::Body,
    http::{Request, StatusCode},
    middleware::Next,
    response::Response,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

use super::api_error::APIError;
use crate::dtos::dto_app_state::AppState;
use crate::middlewares::jwt;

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

    req.extensions_mut().insert(identity);
    Ok(next.run(req).await)
}

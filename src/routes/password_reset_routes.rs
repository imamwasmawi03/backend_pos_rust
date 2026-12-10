use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, response::IntoResponse, routing::post,
    Json, Router,
};
use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::password_reset_handlers;
use crate::helpers::security::security_headers;

pub fn password_reset_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(30))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    let mut router = Router::new()
        // POST /api/web/auth/forgot-password
        .route(
            "/api/web/auth/forgot-password",
            post(password_reset_handlers::forgot_password),
        )
        // POST /api/web/auth/reset-password
        .route(
            "/api/web/auth/reset-password",
            post(password_reset_handlers::reset_password),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

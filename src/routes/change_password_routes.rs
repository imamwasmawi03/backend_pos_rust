use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, response::IntoResponse, routing::patch,
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::change_password_handlers;
use crate::helpers::security::security_headers;

pub fn change_password_routes() -> Router<AppState> {
    // Batasi percobaan tebak kata sandi lama.
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(10))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    let mut router = Router::new()
        // PATCH /api/web/auth/change-password (user yang sedang login)
        .route(
            "/api/web/auth/change-password",
            patch(change_password_handlers::change_password),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

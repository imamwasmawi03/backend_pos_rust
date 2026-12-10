use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, response::IntoResponse, routing::get, Json,
    Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::landing_handlers;
use crate::helpers::security::security_headers;

/// Endpoint publik untuk halaman landing.
///
/// Tetap memakai API key (`x-api-key`) seperti endpoint publik lain, tetapi
/// tidak memerlukan JWT karena dapat diakses sebelum login.
pub fn public_landing_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    let mut router = Router::new()
        // GET /api/web/public/plans
        .route("/api/web/public/plans", get(landing_handlers::get_plans))
        // GET /api/web/public/stores
        .route("/api/web/public/stores", get(landing_handlers::get_stores))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

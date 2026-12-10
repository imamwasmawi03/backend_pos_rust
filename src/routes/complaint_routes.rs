use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, middleware, response::IntoResponse,
    routing::get, Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::complaint_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// Role yang boleh membuat & melihat tiket pengaduan miliknya.
const COMPLAINT_ROLES: [&str; 3] = ["OWNER", "MANAGER", "CASHIER"];

pub fn complaint_routes() -> Router<AppState> {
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
        // GET /api/web/complaints
        .route(
            "/api/web/complaints",
            get(complaint_handlers::get_my_complaints)
                .layer(middleware::from_fn(role_guard(COMPLAINT_ROLES.to_vec()))),
        )
        // POST /api/web/complaints
        .route(
            "/api/web/complaints",
            axum::routing::post(complaint_handlers::create_complaint)
                .layer(middleware::from_fn(role_guard(COMPLAINT_ROLES.to_vec()))),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

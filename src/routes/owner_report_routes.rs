use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, middleware, response::IntoResponse,
    routing::get, Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::owner_report_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn owner_report_routes() -> Router<AppState> {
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
        // GET /api/web/owner-report
        .route(
            "/api/web/owner-report",
            get(owner_report_handlers::get_owner_report),
        )
        // GET /api/web/owner-report/inventory-valuation
        .route(
            "/api/web/owner-report/inventory-valuation",
            get(owner_report_handlers::get_inventory_valuation),
        )
        // Khusus OWNER (SUPER_ADMIN otomatis diizinkan role_guard).
        .layer(middleware::from_fn(role_guard(vec!["OWNER"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

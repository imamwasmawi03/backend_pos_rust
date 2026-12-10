use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, middleware, response::IntoResponse,
    routing::get, Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::dashboard_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn dashboard_routes() -> Router<AppState> {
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
        // GET /api/web/dashboard/summary
        .route(
            "/api/web/dashboard/summary",
            get(dashboard_handlers::get_summary),
        )
        // GET /api/web/dashboard/store-performance
        .route(
            "/api/web/dashboard/store-performance",
            get(dashboard_handlers::get_store_performance),
        )
        // GET /api/web/dashboard/sales-trend
        .route(
            "/api/web/dashboard/sales-trend",
            get(dashboard_handlers::get_sales_trend),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

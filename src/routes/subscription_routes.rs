use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, post, put},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::subscription_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn subscription_routes() -> Router<AppState> {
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
        // GET /api/web/subscribe/plans
        .route(
            "/api/web/subscribe/plans",
            get(subscription_handlers::get_plans),
        )
        // GET /api/web/subscribe
        .route(
            "/api/web/subscribe",
            get(subscription_handlers::get_overview),
        )
        // GET /api/web/subscribe/qris — QRIS dinamis modal pembayaran
        .route(
            "/api/web/subscribe/qris",
            get(subscription_handlers::get_subscribe_qris),
        )
        // POST /api/web/subscribe
        .route("/api/web/subscribe", post(subscription_handlers::subscribe))
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

/// Endpoint pengelolaan paket langganan — khusus SUPER_ADMIN.
///
/// `role_guard` sudah menolak role lain, dan handler memverifikasi ulang
/// identitas sebagai lapis kedua.
pub fn subscription_plan_admin_routes() -> Router<AppState> {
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
        .route(
            "/api/web/admin/subscription-plans",
            get(subscription_handlers::get_admin_plans)
                .post(subscription_handlers::create_admin_plan),
        )
        .route(
            "/api/web/admin/subscription-plans/{id}",
            put(subscription_handlers::update_admin_plan)
                .delete(subscription_handlers::delete_admin_plan),
        )
        .layer(middleware::from_fn(role_guard(vec!["SUPER_ADMIN"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

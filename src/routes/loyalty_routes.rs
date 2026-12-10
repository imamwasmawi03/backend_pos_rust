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
use crate::handlers::loyalty_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// Batas konkurensi. Dibuat per router karena layer tower tidak di-clone.
macro_rules! rate_limiter {
    () => {{
        ServiceBuilder::new()
            .layer(ConcurrencyLimitLayer::new(60))
            .layer(HandleErrorLayer::new(|_| async {
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
                )
                    .into_response()
            }))
    }};
}

pub fn loyalty_routes() -> Router<AppState> {
    // Baca: seluruh role toko (POS butuh saldo point saat checkout).
    // Lingkup owner tetap ditegakkan di service.
    let mut read_routes = Router::new()
        .route(
            "/api/web/loyalty/members",
            get(loyalty_handlers::get_members),
        )
        .route(
            "/api/web/loyalty/members/summary",
            get(loyalty_handlers::get_member_summary),
        )
        .route(
            "/api/web/loyalty/members/{id}",
            get(loyalty_handlers::get_member),
        )
        .route(
            "/api/web/loyalty/members/{id}/checkout-info",
            get(loyalty_handlers::get_member_checkout_info),
        )
        .route(
            "/api/web/loyalty/points",
            get(loyalty_handlers::get_point_history),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(rate_limiter!());

    // Pengaturan loyalty: OWNER saja (aturan berlaku untuk semua tokonya).
    let mut settings_routes = Router::new()
        .route(
            "/api/web/loyalty/settings",
            get(loyalty_handlers::get_loyalty_settings)
                .put(loyalty_handlers::update_loyalty_settings),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER"])))
        .layer(rate_limiter!());

    // Kelola member: OWNER & MANAGER.
    let mut write_routes = Router::new()
        .route(
            "/api/web/loyalty/members",
            post(loyalty_handlers::create_member),
        )
        .route(
            "/api/web/loyalty/members/{id}",
            put(loyalty_handlers::update_member).delete(loyalty_handlers::delete_member),
        )
        .route(
            "/api/web/loyalty/members/{id}/adjust-points",
            post(loyalty_handlers::adjust_member_points),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter!());

    // Audit loyalty: OWNER & MANAGER.
    let mut audit_routes = Router::new()
        .route(
            "/api/web/loyalty/audit-logs",
            get(loyalty_handlers::get_loyalty_audit_logs),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter!());

    for header_layer in security_headers() {
        read_routes = read_routes.layer(header_layer.clone());
        settings_routes = settings_routes.layer(header_layer.clone());
        write_routes = write_routes.layer(header_layer.clone());
        audit_routes = audit_routes.layer(header_layer);
    }

    read_routes
        .merge(settings_routes)
        .merge(write_routes)
        .merge(audit_routes)
        .merge(OpenApiRouter::new())
}

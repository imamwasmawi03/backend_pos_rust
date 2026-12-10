use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::return_handlers;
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

pub fn return_routes() -> Router<AppState> {
    // Semua role toko boleh membuat retur dan melihat riwayat.
    let mut staff = Router::new()
        .route(
            "/api/web/returns",
            get(return_handlers::get_all_returns).post(return_handlers::create_return),
        )
        .route(
            "/api/web/returns/invoice/{invoice_number}",
            get(return_handlers::lookup_invoice),
        )
        .route("/api/web/returns/{id}", get(return_handlers::get_return))
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(rate_limiter!());

    // Persetujuan retur adalah kewenangan manager ke atas.
    let mut manager = Router::new()
        .route(
            "/api/web/returns/{id}/approve",
            post(return_handlers::approve_return),
        )
        .route(
            "/api/web/returns/{id}/reject",
            post(return_handlers::reject_return),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter!());

    // Audit log hanya untuk owner/manager.
    let mut audit = Router::new()
        .route("/api/web/audit-logs", get(return_handlers::get_audit_logs))
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter!());

    for header_layer in security_headers() {
        staff = staff.layer(header_layer.clone());
        manager = manager.layer(header_layer.clone());
        audit = audit.layer(header_layer);
    }

    staff
        .merge(manager)
        .merge(audit)
        .merge(OpenApiRouter::new())
}

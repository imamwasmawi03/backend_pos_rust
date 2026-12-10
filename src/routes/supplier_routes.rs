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
use crate::handlers::supplier_handlers;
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

pub fn supplier_routes() -> Router<AppState> {
    // Baca: semua role toko (master supplier dipakai saat transaksi/pembelian).
    // Lingkup owner tetap ditegakkan di service.
    let mut read_routes = Router::new()
        .route(
            "/api/web/supplier",
            get(supplier_handlers::get_all_suppliers),
        )
        .route(
            "/api/web/supplier/summary",
            get(supplier_handlers::get_supplier_summary),
        )
        .route(
            "/api/web/supplier/{id}",
            get(supplier_handlers::get_supplier_by_id),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(rate_limiter!());

    // Tulis: OWNER & MANAGER. Manager tetap dibatasi ke owner tokonya.
    let mut write_routes = Router::new()
        .route(
            "/api/web/supplier",
            post(supplier_handlers::create_supplier),
        )
        .route(
            "/api/web/supplier/{id}",
            axum::routing::put(supplier_handlers::update_supplier)
                .delete(supplier_handlers::delete_supplier),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter!());

    for header_layer in security_headers() {
        read_routes = read_routes.layer(header_layer.clone());
        write_routes = write_routes.layer(header_layer);
    }

    read_routes.merge(write_routes).merge(OpenApiRouter::new())
}

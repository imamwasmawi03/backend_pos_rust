use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, put},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::store_setting_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn store_setting_routes() -> Router<AppState> {
    let read_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    let write_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(30))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    // Baca pengaturan: semua role toko (POS butuh pajak untuk menghitung total).
    let mut read_router = Router::new()
        .route(
            "/api/web/store-setting",
            get(store_setting_handlers::get_store_setting),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(read_limiter);

    // Ubah pengaturan: hanya OWNER.
    let mut write_router = Router::new()
        .route(
            "/api/web/store-setting",
            put(store_setting_handlers::update_store_setting),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER"])))
        .layer(write_limiter);

    for header_layer in security_headers() {
        read_router = read_router.layer(header_layer.clone());
        write_router = write_router.layer(header_layer);
    }

    read_router.merge(write_router).merge(OpenApiRouter::new())
}

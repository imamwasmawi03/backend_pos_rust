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

use crate::dtos::dto_app_state::AppState;
use crate::handlers::whatsapp_order_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

macro_rules! concurrency_limiter {
    ($limit:expr) => {
        ServiceBuilder::new()
            .layer(HandleErrorLayer::new(|_| async {
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
                )
                    .into_response()
            }))
            .layer(ConcurrencyLimitLayer::new($limit))
    };
}

/// Endpoint order dari chat WhatsApp.
///
/// - Baca daftar: semua role toko (dibatasi scope di service).
/// - Konfirmasi/batal: OWNER / MANAGER / SUPER_ADMIN.
pub fn whatsapp_order_routes() -> Router<AppState> {
    let read_router = Router::new()
        .route(
            "/api/web/whatsapp/orders",
            get(whatsapp_order_handlers::list_orders),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "SUPER_ADMIN",
            "OWNER",
            "MANAGER",
            "CASHIER",
        ])))
        .layer(concurrency_limiter!(60));

    let manage_router = Router::new()
        .route(
            "/api/web/whatsapp/orders/{order_id}/confirm",
            post(whatsapp_order_handlers::confirm_order),
        )
        .route(
            "/api/web/whatsapp/orders/{order_id}/cancel",
            post(whatsapp_order_handlers::cancel_order),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "SUPER_ADMIN",
            "OWNER",
            "MANAGER",
        ])))
        .layer(concurrency_limiter!(20));

    let mut router = read_router.merge(manage_router);
    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router
}

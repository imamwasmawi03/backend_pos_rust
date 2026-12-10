use axum::{
    error_handling::HandleErrorLayer, extract::DefaultBodyLimit, http::StatusCode, middleware,
    response::IntoResponse, routing::get, Json, Router,
};
use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::store_qris_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// Pengaturan QRIS dinamis per toko. Hanya OWNER (SUPER_ADMIN bypass role
/// guard) yang boleh membaca/mengubah; data di-scope lewat `store_id` di
/// service.
pub fn store_qris_routes() -> Router<AppState> {
    apply_guards(
        Router::new().route(
            "/api/web/store-qris",
            get(store_qris_handlers::get_store_qris)
                .post(store_qris_handlers::upload_store_qris)
                .put(store_qris_handlers::update_store_qris)
                .delete(store_qris_handlers::delete_store_qris),
        ),
        vec!["OWNER"],
    )
}

/// QR dinamis untuk modal pembayaran kasir (POS). Kasir, manager, dan owner
/// pada toko yang dapat diakses boleh membacanya.
pub fn store_qris_pos_routes() -> Router<AppState> {
    apply_guards(
        Router::new().route(
            "/api/web/store-qris/qr",
            get(store_qris_handlers::get_store_qris_qr),
        ),
        vec!["OWNER", "MANAGER", "CASHIER"],
    )
}

fn apply_guards(router: Router<AppState>, roles: Vec<&'static str>) -> Router<AppState> {
    let router = router
        .layer(middleware::from_fn(role_guard(roles)))
        // Gambar QRIS boleh sampai 5 MB; beri ruang untuk overhead multipart.
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024))
        .layer(
            ServiceBuilder::new()
                .layer(HandleErrorLayer::new(|_| async {
                    (
                        StatusCode::TOO_MANY_REQUESTS,
                        Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
                    )
                        .into_response()
                }))
                .layer(ConcurrencyLimitLayer::new(20)),
        );

    let mut router = router;
    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router
}

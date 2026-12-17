use axum::{
    error_handling::HandleErrorLayer, extract::DefaultBodyLimit, http::StatusCode, middleware,
    response::IntoResponse, routing::get, Json, Router,
};
use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::platform_qris_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// QRIS dinamis platform untuk pembayaran langganan — khusus SUPER_ADMIN.
///
/// SUPER_ADMIN mengunggah satu gambar QRIS statis milik platform; owner lalu
/// melihat QR dinamis dengan nominal tagihan paket pada modal `/subscribe`.
pub fn platform_qris_admin_routes() -> Router<AppState> {
    let router = Router::new()
        .route(
            "/api/web/admin/subscription-qris",
            get(platform_qris_handlers::get_platform_qris)
                .post(platform_qris_handlers::upload_platform_qris)
                .put(platform_qris_handlers::update_platform_qris)
                .delete(platform_qris_handlers::delete_platform_qris),
        )
        .layer(middleware::from_fn(role_guard(vec!["SUPER_ADMIN"])))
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

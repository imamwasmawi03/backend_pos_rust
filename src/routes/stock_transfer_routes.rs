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
use crate::handlers::stock_transfer_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn stock_transfer_routes() -> Router<AppState> {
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
        // GET  /api/web/stock-transfers -> daftar dokumen transfer
        // POST /api/web/stock-transfers -> buat dokumen transfer (PENDING)
        .route(
            "/api/web/stock-transfers",
            get(stock_transfer_handlers::get_all_stock_transfers)
                .post(stock_transfer_handlers::create_stock_transfer),
        )
        // GET /api/web/stock-transfers/{id} -> detail dokumen
        .route(
            "/api/web/stock-transfers/{id}",
            get(stock_transfer_handlers::get_stock_transfer),
        )
        // POST /api/web/stock-transfers/{id}/send -> kirim (kurangi stok asal)
        .route(
            "/api/web/stock-transfers/{id}/send",
            post(stock_transfer_handlers::send_stock_transfer),
        )
        // POST /api/web/stock-transfers/{id}/receive -> terima (tambah stok tujuan)
        .route(
            "/api/web/stock-transfers/{id}/receive",
            post(stock_transfer_handlers::receive_stock_transfer),
        )
        // POST /api/web/stock-transfers/{id}/cancel -> batalkan (belum dikirim)
        .route(
            "/api/web/stock-transfers/{id}/cancel",
            post(stock_transfer_handlers::cancel_stock_transfer),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

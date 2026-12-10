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
use crate::handlers::stock_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn stock_routes() -> Router<AppState> {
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
        // GET  /api/web/stock  -> daftar stok per toko
        // POST /api/web/stock  -> tambah stok (upsert)
        .route(
            "/api/web/stock",
            get(stock_handlers::get_all_stocks).post(stock_handlers::add_stock),
        )
        // POST /api/web/stock/reduce -> kurangi stok (SALE/DAMAGED/EXPIRED/LOST)
        .route("/api/web/stock/reduce", post(stock_handlers::reduce_stock))
        // POST /api/web/stock/adjust -> stok opname
        .route("/api/web/stock/adjust", post(stock_handlers::adjust_stock))
        // PUT /api/web/stock/min -> ubah batas stok minimum
        .route("/api/web/stock/min", put(stock_handlers::update_min_stock))
        // GET /api/web/stock/movements -> riwayat pergerakan stok
        .route(
            "/api/web/stock/movements",
            get(stock_handlers::get_movements),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

use axum::{
    error_handling::HandleErrorLayer,
    extract::DefaultBodyLimit,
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
use crate::handlers::product_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn product_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    // Baca: OWNER/MANAGER/CASHIER (lingkup owner tetap ditegakkan di service).
    let read_routes = Router::new()
        .route("/api/web/product", get(product_handlers::get_all_products))
        .route(
            "/api/web/product/{id}",
            get(product_handlers::get_product_by_id),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])));

    // Tulis: hanya OWNER. Store tidak boleh membuat/mengubah master product.
    let write_routes = Router::new()
        .route("/api/web/product", post(product_handlers::create_product))
        .route(
            "/api/web/product/{id}",
            put(product_handlers::update_product).delete(product_handlers::delete_product),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER"])))
        // Create/update dapat menerima upload gambar produk.
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024));

    let mut router = read_routes.merge(write_routes).layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

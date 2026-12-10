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
use crate::handlers::store_product_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn store_product_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    // POS & manajemen: produk yang di-assign ke toko.
    let read_routes = Router::new()
        .route(
            "/api/web/store-product",
            get(store_product_handlers::get_all_store_products),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])));

    // Assignment + harga khusus toko: OWNER (semua toko miliknya) dan
    // MANAGER (toko tempat ia ditempatkan).
    let write_routes = Router::new()
        .route(
            "/api/web/store-product/assign",
            post(store_product_handlers::assign_store_product),
        )
        .route(
            "/api/web/store-product/assign/bulk",
            post(store_product_handlers::bulk_assign_store_products),
        )
        .route(
            "/api/web/store-product/{id}",
            put(store_product_handlers::update_store_product)
                .delete(store_product_handlers::unassign_store_product),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])));

    let mut router = read_routes.merge(write_routes).layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

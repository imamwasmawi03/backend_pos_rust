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
use crate::handlers::cart_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn cart_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "error", "message": "Server is busy" })),
            )
                .into_response()
        }));

    let mut router = Router::new()
        // POST   /api/web/cart        -> buat cart baru
        // GET    /api/web/cart        -> daftar cart
        .route(
            "/api/web/cart",
            post(cart_handlers::create_cart).get(cart_handlers::get_all_carts),
        )
        // GET    /api/web/cart/{id}   -> detail cart + item + total
        // DELETE /api/web/cart/{id}   -> hapus cart
        .route(
            "/api/web/cart/{id}",
            get(cart_handlers::get_cart_by_id).delete(cart_handlers::delete_cart),
        )
        // POST   /api/web/cart/{id}/items -> tambah produk ke cart
        // DELETE /api/web/cart/{id}/items -> kosongkan cart
        .route(
            "/api/web/cart/{id}/items",
            post(cart_handlers::add_cart_item).delete(cart_handlers::clear_cart),
        )
        // PUT    /api/web/cart/{id}/items/{item_id} -> ubah qty
        // DELETE /api/web/cart/{id}/items/{item_id} -> hapus satu item
        .route(
            "/api/web/cart/{id}/items/{item_id}",
            put(cart_handlers::update_cart_item_qty).delete(cart_handlers::remove_cart_item),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

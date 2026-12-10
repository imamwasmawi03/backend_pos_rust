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
use crate::handlers::category_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn category_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    // Baca: OWNER/MANAGER/CASHIER. Kategori master dipakai semua toko owner.
    let read_routes = Router::new()
        .route(
            "/api/web/category",
            get(category_handlers::get_all_categories),
        )
        .route(
            "/api/web/category/{id}",
            get(category_handlers::get_category_by_id),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])));

    // Tulis: hanya OWNER.
    let write_routes = Router::new()
        .route(
            "/api/web/category",
            post(category_handlers::create_category),
        )
        .route(
            "/api/web/category/{id}",
            put(category_handlers::update_category).delete(category_handlers::delete_category),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER"])));

    let mut router = read_routes.merge(write_routes).layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

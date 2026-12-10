use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{delete, get, post, put},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::store_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn store_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    // Daftar toko harus bisa dibaca semua role (header/dropdown toko),
    // sedangkan perubahan data toko tetap khusus OWNER & MANAGER.
    let mut router = Router::new()
        // GET /api/web/store
        .route(
            "/api/web/store",
            get(store_handlers::get_all_stores).layer(middleware::from_fn(role_guard(vec![
                "OWNER", "MANAGER", "CASHIER", "EMPLOYEE",
            ]))),
        )
        // POST /api/web/store
        .route(
            "/api/web/store",
            post(store_handlers::create_store)
                .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"]))),
        )
        // PUT /api/web/store/{id}
        .route(
            "/api/web/store/{id}",
            put(store_handlers::update_store)
                .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"]))),
        )
        // DELETE /api/web/store/{id}
        .route(
            "/api/web/store/{id}",
            delete(store_handlers::delete_store)
                .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"]))),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

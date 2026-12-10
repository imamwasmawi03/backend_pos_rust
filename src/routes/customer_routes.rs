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
use crate::handlers::customer_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn customer_routes() -> Router<AppState> {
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
        // GET /api/web/customer
        .route(
            "/api/web/customer",
            get(customer_handlers::get_all_customers),
        )
        // POST /api/web/customer
        .route(
            "/api/web/customer",
            post(customer_handlers::create_customer),
        )
        // GET /api/web/customer/{id}
        .route(
            "/api/web/customer/{id}",
            get(customer_handlers::get_customer_by_id),
        )
        // PUT /api/web/customer/{id}
        .route(
            "/api/web/customer/{id}",
            put(customer_handlers::update_customer),
        )
        // DELETE /api/web/customer/{id}
        .route(
            "/api/web/customer/{id}",
            delete(customer_handlers::delete_customer),
        )
        // OWNER + MANAGER + CASHIER; batas toko ditegakkan di service.
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

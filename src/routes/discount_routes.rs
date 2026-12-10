use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, patch, post, put},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::discount_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn discount_routes() -> Router<AppState> {
    let read_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    let write_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(30))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    // Baca: OWNER/MANAGER (settings) dan CASHIER (POS).
    let mut read_router = Router::new()
        .route(
            "/api/web/discount",
            get(discount_handlers::get_all_discounts),
        )
        .route(
            "/api/web/discount/{id}",
            get(discount_handlers::get_discount),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(read_limiter);

    // Tulis: hanya OWNER.
    let mut write_router = Router::new()
        .route(
            "/api/web/discount",
            post(discount_handlers::create_discount),
        )
        .route(
            "/api/web/discount/{id}",
            put(discount_handlers::update_discount).delete(discount_handlers::delete_discount),
        )
        .route(
            "/api/web/discount/{id}/active",
            patch(discount_handlers::update_discount_active),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(write_limiter);

    for header_layer in security_headers() {
        read_router = read_router.layer(header_layer.clone());
        write_router = write_router.layer(header_layer);
    }

    read_router.merge(write_router).merge(OpenApiRouter::new())
}

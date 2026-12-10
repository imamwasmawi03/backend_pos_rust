use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, patch},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::payment_method_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn payment_method_routes() -> Router<AppState> {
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
        // GET /api/web/payment-method
        .route(
            "/api/web/payment-method",
            get(payment_method_handlers::get_all_payment_methods),
        )
        // PATCH /api/web/payment-method/{id}  (ubah status aktif)
        .route(
            "/api/web/payment-method/{id}",
            patch(payment_method_handlers::update_payment_method),
        )
        // Bisa dipakai OWNER/MANAGER (settings) maupun CASHIER (POS).
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

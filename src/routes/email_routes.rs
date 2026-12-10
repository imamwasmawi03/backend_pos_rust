use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, response::IntoResponse, routing::post,
    Json, Router,
};
use serde_json::json;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::email_handlers;
use crate::helpers;

use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use tower_cookies::CookieManagerLayer;
use utoipa_axum::router::OpenApiRouter;

pub fn email_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60)) // Max 60 concurrent requests
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    let router = Router::new()
        .route("/api/web/email", post(email_handlers::send_email_handler))
        .layer(CookieManagerLayer::new())
        // API key untuk route public dipasang sekali di `routes/app.rs`.
        // .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter);
    // .layer(cors);

    let mut secured_router = router;
    for header_layer in helpers::security::security_headers() {
        secured_router = secured_router.layer(header_layer);
    }
    secured_router.merge(OpenApiRouter::new())
}

use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{delete, get, post, put},
    Json, Router,
};
use serde_json::json;

use crate::handlers::apikey_handlers;
use tower_cookies::CookieManagerLayer;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::helpers;
use crate::middlewares::role::role_guard;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;

pub fn apikey_routes() -> Router<AppState> {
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
        .route("/api/web/apikey", get(apikey_handlers::get_all_apikeys))
        .route("/api/web/apikey", post(apikey_handlers::create_apikey))
        .route("/api/web/apikey/{id}", put(apikey_handlers::update_apikey))
        .route(
            "/api/web/apikey/{id}",
            delete(apikey_handlers::delete_apikey),
        )
        .layer(CookieManagerLayer::new())
        .layer(middleware::from_fn(role_guard(vec!["OWNER"]))) // API key management typically requires admin privileges
        .layer(rate_limiter);
    // .layer(cors);

    let mut secured_router = router;
    for header_layer in helpers::security::security_headers() {
        secured_router = secured_router.layer(header_layer);
    }
    secured_router.merge(OpenApiRouter::new())
}

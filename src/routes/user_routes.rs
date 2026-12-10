use crate::dtos::dto_app_state::AppState;
use crate::handlers::user_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;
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

pub fn user_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60)) // Max 60 concurrent requests
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    let mut router = Router::new()
        .route("/api/web/user", get(user_handlers::get_all_users))
        .route("/api/web/user", post(user_handlers::create_user))
        .route("/api/web/user/{id}", put(user_handlers::update_user))
        .route("/api/web/user/{id}", delete(user_handlers::delete_user))
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

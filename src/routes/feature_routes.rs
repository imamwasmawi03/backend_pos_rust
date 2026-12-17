use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, put},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::feature_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// `GET /api/web/subscribe/features` — fitur aktif milik owner sesuai paket.
pub fn feature_routes() -> Router<AppState> {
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
        .route(
            "/api/web/subscribe/features",
            get(feature_handlers::get_active_features),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

/// Pengelolaan katalog fitur & pemetaan fitur ke paket — khusus SUPER_ADMIN.
pub fn feature_admin_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(30))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    let mut router = Router::new()
        .route(
            "/api/web/admin/features",
            get(feature_handlers::get_features).post(feature_handlers::create_feature),
        )
        .route(
            "/api/web/admin/features/{id}",
            put(feature_handlers::update_feature).delete(feature_handlers::delete_feature),
        )
        .route(
            "/api/web/admin/subscription-plans/{id}/features",
            get(feature_handlers::get_plan_features).put(feature_handlers::update_plan_features),
        )
        .layer(middleware::from_fn(role_guard(vec!["SUPER_ADMIN"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, response::IntoResponse, routing::post,
    Router,
};
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::auth_handlers;
use crate::helpers::security::security_headers;

pub fn refresh_token_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(HandleErrorLayer::new(|_| async {
            StatusCode::TOO_MANY_REQUESTS.into_response()
        }))
        .layer(ConcurrencyLimitLayer::new(60));

    let mut router = Router::new()
        .route(
            "/api/web/auth/refresh-token",
            post(auth_handlers::refresh_token),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

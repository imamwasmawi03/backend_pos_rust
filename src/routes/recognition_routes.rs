use axum::{
    error_handling::HandleErrorLayer, extract::DefaultBodyLimit, http::StatusCode, middleware,
    response::IntoResponse, routing::post, Router,
};
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use tower_cookies::CookieManagerLayer;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::recognition_handlers;
use crate::handlers::spoofing_handlers;
use crate::helpers;
use crate::middlewares::role::role_guard;

pub fn recognition_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(HandleErrorLayer::new(|_| async {
            StatusCode::TOO_MANY_REQUESTS.into_response()
        }))
        .layer(ConcurrencyLimitLayer::new(60));

    let mut router = Router::new()
        .route(
            "/api/web/face-anti-spoofing",
            post(spoofing_handlers::face_anti_spoofing),
        )
        .route("/api/web/face-enroll", post(recognition_handlers::enroll))
        .route("/api/web/face-verify", post(recognition_handlers::verify))
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024)) // 10 MB untuk upload gambar
        .layer(CookieManagerLayer::new())
        // Face enroll/verify: semua role toko yang sudah login.
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER", "EMPLOYEE",
        ])))
        .layer(rate_limiter);
    // .layer(cors);

    for header_layer in helpers::security::security_headers() {
        router = router.layer(header_layer);
    }
    router
}

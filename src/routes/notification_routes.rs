use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, patch, post},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::notification_handlers;
use crate::helpers::security::security_headers;

/// Notification center untuk seluruh user yang sudah login.
///
/// Setiap user hanya melihat & mengubah notifikasi miliknya sendiri
/// (`notifications.user_id = auth.id`). Middleware autentikasi dipasang
/// global pada router utama.
pub fn notification_routes() -> Router<AppState> {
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
        // GET /api/web/notifications
        .route(
            "/api/web/notifications",
            get(notification_handlers::get_notifications),
        )
        // GET /api/web/notifications/unread-count
        .route(
            "/api/web/notifications/unread-count",
            get(notification_handlers::get_unread_count),
        )
        // POST /api/web/notifications/read-all
        .route(
            "/api/web/notifications/read-all",
            post(notification_handlers::mark_all_notifications_read),
        )
        // PATCH /api/web/notifications/{id}/read
        .route(
            "/api/web/notifications/{id}/read",
            patch(notification_handlers::mark_notification_read),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router
}

use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, patch, post},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::{
    complaint_handlers, database_backup_handlers, notification_handlers, subscription_handlers,
    super_admin_handlers,
};
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// Endpoint data platform — khusus SUPER_ADMIN.
pub fn super_admin_routes() -> Router<AppState> {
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
        // GET /api/web/super-admin/summary
        .route(
            "/api/web/super-admin/summary",
            get(super_admin_handlers::get_summary),
        )
        // GET /api/web/super-admin/registrants
        .route(
            "/api/web/super-admin/registrants",
            get(super_admin_handlers::get_registrants),
        )
        // GET /api/web/super-admin/stores
        .route(
            "/api/web/super-admin/stores",
            get(super_admin_handlers::get_registered_stores),
        )
        // GET /api/web/super-admin/subscribers
        .route(
            "/api/web/super-admin/subscribers",
            get(super_admin_handlers::get_subscribers),
        )
        // PATCH /api/web/super-admin/subscriptions/{id}/confirm
        .route(
            "/api/web/super-admin/subscriptions/{id}/confirm",
            patch(subscription_handlers::confirm_subscription),
        )
        // GET /api/web/super-admin/transactions
        .route(
            "/api/web/super-admin/transactions",
            get(super_admin_handlers::get_transaction_overview),
        )
        // GET /api/web/super-admin/system-monitoring
        .route(
            "/api/web/super-admin/system-monitoring",
            get(super_admin_handlers::get_system_monitoring),
        )
        // GET /api/web/super-admin/complaints
        .route(
            "/api/web/super-admin/complaints",
            get(complaint_handlers::get_all_complaints),
        )
        // PATCH /api/web/super-admin/complaints/{id}
        .route(
            "/api/web/super-admin/complaints/{id}",
            patch(complaint_handlers::update_complaint),
        )
        // POST /api/web/super-admin/notifications/broadcast
        .route(
            "/api/web/super-admin/notifications/broadcast",
            post(notification_handlers::broadcast_notification),
        )
        // GET /api/web/super-admin/database-backups
        // POST /api/web/super-admin/database-backups
        .route(
            "/api/web/super-admin/database-backups",
            get(database_backup_handlers::list_backups)
                .post(database_backup_handlers::create_backup),
        )
        // GET /api/web/super-admin/database-backups/{file_name}
        // DELETE /api/web/super-admin/database-backups/{file_name}
        .route(
            "/api/web/super-admin/database-backups/{file_name}",
            get(database_backup_handlers::download_backup)
                .delete(database_backup_handlers::delete_backup),
        )
        .layer(middleware::from_fn(role_guard(vec!["SUPER_ADMIN"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

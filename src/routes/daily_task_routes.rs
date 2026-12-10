use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{delete, get, patch, post, put},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::daily_task_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// Semua role toko boleh melihat tugas; selain OWNER hanya melihat tugas
/// sendiri / tugas bersama (diatur di service).
const READ_ROLES: [&str; 4] = ["OWNER", "MANAGER", "CASHIER", "EMPLOYEE"];

/// Membuat / mengubah / menghapus tugas hanya untuk pengelola toko.
const MANAGE_ROLES: [&str; 3] = ["OWNER", "MANAGER", "CASHIER"];

pub fn daily_task_routes() -> Router<AppState> {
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
        // GET /api/web/daily-task
        .route(
            "/api/web/daily-task",
            get(daily_task_handlers::get_all_daily_tasks)
                .layer(middleware::from_fn(role_guard(READ_ROLES.to_vec()))),
        )
        // POST /api/web/daily-task
        .route(
            "/api/web/daily-task",
            post(daily_task_handlers::create_daily_task)
                .layer(middleware::from_fn(role_guard(MANAGE_ROLES.to_vec()))),
        )
        // PATCH /api/web/daily-task/{id}/status
        .route(
            "/api/web/daily-task/{id}/status",
            patch(daily_task_handlers::update_daily_task_status)
                .layer(middleware::from_fn(role_guard(READ_ROLES.to_vec()))),
        )
        // PUT /api/web/daily-task/{id}
        .route(
            "/api/web/daily-task/{id}",
            put(daily_task_handlers::update_daily_task)
                .layer(middleware::from_fn(role_guard(MANAGE_ROLES.to_vec()))),
        )
        // DELETE /api/web/daily-task/{id}
        .route(
            "/api/web/daily-task/{id}",
            delete(daily_task_handlers::delete_daily_task)
                .layer(middleware::from_fn(role_guard(MANAGE_ROLES.to_vec()))),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

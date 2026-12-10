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

use crate::dtos::dto_app_state::AppState;
use crate::handlers::attendance_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// Semua role toko boleh melihat presensi; selain OWNER pembatasan ke data
/// milik akun sendiri diatur di service.
const READ_ROLES: [&str; 4] = ["OWNER", "MANAGER", "CASHIER", "EMPLOYEE"];

/// Input/koreksi presensi staf hanya untuk pengelola toko.
const MANAGE_ROLES: [&str; 3] = ["OWNER", "MANAGER", "CASHIER"];

pub fn attendance_routes() -> Router<AppState> {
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
        // GET /api/web/attendance
        .route(
            "/api/web/attendance",
            get(attendance_handlers::get_all_attendances)
                .layer(middleware::from_fn(role_guard(READ_ROLES.to_vec()))),
        )
        // POST /api/web/attendance
        .route(
            "/api/web/attendance",
            post(attendance_handlers::create_attendance)
                .layer(middleware::from_fn(role_guard(MANAGE_ROLES.to_vec()))),
        )
        // POST /api/web/attendance/check-in
        .route(
            "/api/web/attendance/check-in",
            post(attendance_handlers::check_in)
                .layer(middleware::from_fn(role_guard(READ_ROLES.to_vec()))),
        )
        // POST /api/web/attendance/check-out
        .route(
            "/api/web/attendance/check-out",
            post(attendance_handlers::check_out)
                .layer(middleware::from_fn(role_guard(READ_ROLES.to_vec()))),
        )
        // PUT /api/web/attendance/{id}
        .route(
            "/api/web/attendance/{id}",
            put(attendance_handlers::update_attendance)
                .layer(middleware::from_fn(role_guard(MANAGE_ROLES.to_vec()))),
        )
        // DELETE /api/web/attendance/{id}
        .route(
            "/api/web/attendance/{id}",
            delete(attendance_handlers::delete_attendance)
                .layer(middleware::from_fn(role_guard(MANAGE_ROLES.to_vec()))),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

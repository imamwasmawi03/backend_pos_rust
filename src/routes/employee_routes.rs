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
use crate::handlers::employee_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn employee_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    // Data karyawan dibaca juga oleh CASHIER (mis. memilih karyawan pada
    // presensi/tugas harian), sedangkan perubahan data tetap OWNER & MANAGER.
    let mut router = Router::new()
        // GET /api/web/employee
        .route(
            "/api/web/employee",
            get(employee_handlers::get_all_employees).layer(middleware::from_fn(role_guard(vec![
                "OWNER", "MANAGER", "CASHIER",
            ]))),
        )
        // POST /api/web/employee
        .route(
            "/api/web/employee",
            post(employee_handlers::create_employee)
                .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"]))),
        )
        // GET /api/web/employee/{id}
        .route(
            "/api/web/employee/{id}",
            get(employee_handlers::get_employee_by_id).layer(middleware::from_fn(role_guard(
                vec!["OWNER", "MANAGER", "CASHIER"],
            ))),
        )
        // PUT /api/web/employee/{id}
        .route(
            "/api/web/employee/{id}",
            put(employee_handlers::update_employee)
                .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"]))),
        )
        // DELETE /api/web/employee/{id}
        .route(
            "/api/web/employee/{id}",
            delete(employee_handlers::delete_employee)
                .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"]))),
        )
        // PUT /api/web/employee/{employee_id}/store/{store_id}
        .route(
            "/api/web/employee/{employee_id}/store/{store_id}",
            put(employee_handlers::update_store_employee)
                .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"]))),
        )
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

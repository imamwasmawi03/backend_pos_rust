use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::cash_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn cash_routes() -> Router<AppState> {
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
        // GET /api/web/cash-register
        .route(
            "/api/web/cash-register",
            get(cash_handlers::get_cash_registers),
        )
        // GET /api/web/cash-session
        .route(
            "/api/web/cash-session",
            get(cash_handlers::get_cash_sessions),
        )
        // POST /api/web/cash-session/open
        .route(
            "/api/web/cash-session/open",
            post(cash_handlers::open_cash_session),
        )
        // GET /api/web/cash-session/active
        .route(
            "/api/web/cash-session/active",
            get(cash_handlers::get_active_cash_session),
        )
        // GET /api/web/cash-session/{id}
        .route(
            "/api/web/cash-session/{id}",
            get(cash_handlers::get_cash_session),
        )
        // POST /api/web/cash-session/{id}/close
        .route(
            "/api/web/cash-session/{id}/close",
            post(cash_handlers::close_cash_session),
        )
        // GET /api/web/cash-session/{id}/report
        .route(
            "/api/web/cash-session/{id}/report",
            get(cash_handlers::get_cash_session_report),
        )
        // GET, POST /api/web/cash-transaction
        .route(
            "/api/web/cash-transaction",
            get(cash_handlers::get_cash_transactions).post(cash_handlers::create_cash_transaction),
        )
        // GET /api/web/cash-report
        .route("/api/web/cash-report", get(cash_handlers::get_cash_report))
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

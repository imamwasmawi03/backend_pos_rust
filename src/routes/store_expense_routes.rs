use axum::{
    error_handling::HandleErrorLayer, http::StatusCode, middleware, response::IntoResponse,
    routing::get, Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::store_expense_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

pub fn store_expense_routes() -> Router<AppState> {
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
        // GET, POST /api/web/store-expense
        .route(
            "/api/web/store-expense",
            get(store_expense_handlers::get_all_store_expenses)
                .post(store_expense_handlers::create_store_expense),
        )
        // GET /api/web/store-expense/summary
        .route(
            "/api/web/store-expense/summary",
            get(store_expense_handlers::get_store_expense_summary),
        )
        // GET, PUT, DELETE /api/web/store-expense/{id}
        .route(
            "/api/web/store-expense/{id}",
            get(store_expense_handlers::get_store_expense)
                .put(store_expense_handlers::update_store_expense)
                .delete(store_expense_handlers::delete_store_expense),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])))
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

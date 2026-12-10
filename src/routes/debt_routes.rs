use axum::{
    error_handling::HandleErrorLayer,
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, post, put},
    Json, Router,
};

use serde_json::json;
use tower::limit::ConcurrencyLimitLayer;
use tower::ServiceBuilder;
use utoipa_axum::router::OpenApiRouter;

use crate::dtos::dto_app_state::AppState;
use crate::handlers::debt_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// Endpoint hutang pelanggan (piutang/kasbon) & pembayaran cicilan.
pub fn debt_routes() -> Router<AppState> {
    let rate_limiter = ServiceBuilder::new()
        .layer(ConcurrencyLimitLayer::new(60))
        .layer(HandleErrorLayer::new(|_| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
            )
                .into_response()
        }));

    // Baca: OWNER/MANAGER/CASHIER (kasir perlu melihat hutang pelanggan).
    let read_routes = Router::new()
        .route("/api/web/debt", get(debt_handlers::get_all_debts))
        .route(
            "/api/web/debt/summary",
            get(debt_handlers::get_debt_summary),
        )
        .route("/api/web/debt/{id}", get(debt_handlers::get_debt_by_id))
        .route(
            "/api/web/debt/{id}/payment",
            get(debt_handlers::list_debt_payments),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])));

    // Membuat/mengubah/menghapus hutang: OWNER & MANAGER.
    let manage_routes = Router::new()
        .route("/api/web/debt", post(debt_handlers::create_debt))
        .route(
            "/api/web/debt/{id}",
            put(debt_handlers::update_debt).delete(debt_handlers::delete_debt),
        )
        .layer(middleware::from_fn(role_guard(vec!["OWNER", "MANAGER"])));

    // Mencatat pembayaran/cicilan: kasir boleh menerima setoran hutang.
    let payment_routes = Router::new()
        .route(
            "/api/web/debt/{id}/payment",
            post(debt_handlers::record_debt_payment),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "OWNER", "MANAGER", "CASHIER",
        ])));

    let mut router = read_routes
        .merge(manage_routes)
        .merge(payment_routes)
        .layer(rate_limiter);

    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router.merge(OpenApiRouter::new())
}

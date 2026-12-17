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

use crate::dtos::dto_app_state::AppState;
use crate::handlers::whatsapp_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

/// Batas konkurensi per kelompok endpoint + respons 429 seragam.
///
/// Mengembalikan `ServiceBuilder` tanpa anotasi tipe eksplisit agar mengikuti
/// tipe internal `tower`.
macro_rules! concurrency_limiter {
    ($limit:expr) => {
        ServiceBuilder::new()
            .layer(HandleErrorLayer::new(|_| async {
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(json!({ "status": "error", "message": "Rate limit exceeded" })),
                )
                    .into_response()
            }))
            .layer(ConcurrencyLimitLayer::new($limit))
    };
}

/// Endpoint integrasi WhatsApp.
///
/// - Akun & koneksi: OWNER / MANAGER / SUPER_ADMIN.
/// - Kirim struk & pesan: OWNER / MANAGER / CASHIER (tenant-scoped).
/// - Riwayat & pengaturan baca: semua role toko.
///
/// Otorisasi tenant **tidak** bergantung pada guard role saja: service tetap
/// memvalidasi `store_id`/`session_id` terhadap scope user.
pub fn whatsapp_routes() -> Router<AppState> {
    let read_router = Router::new()
        .route(
            "/api/web/whatsapp/sessions",
            get(whatsapp_handlers::list_sessions),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}",
            get(whatsapp_handlers::get_session),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}/status",
            get(whatsapp_handlers::session_status),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}/ws",
            get(crate::services::whatsapp::ws::session_ws),
        )
        .route(
            "/api/web/whatsapp/message-logs",
            get(whatsapp_handlers::list_logs),
        )
        .route(
            "/api/web/stores/{store_id}/whatsapp/settings",
            get(whatsapp_handlers::get_settings),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "SUPER_ADMIN",
            "OWNER",
            "MANAGER",
            "CASHIER",
        ])))
        .layer(concurrency_limiter!(60));

    let manage_router = Router::new()
        .route(
            "/api/web/whatsapp/sessions",
            post(whatsapp_handlers::create_session),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}",
            put(whatsapp_handlers::update_session),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}",
            delete(whatsapp_handlers::delete_session),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}/connect",
            post(whatsapp_handlers::connect_session),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}/disconnect",
            post(whatsapp_handlers::disconnect_session),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}/logout",
            post(whatsapp_handlers::logout_session),
        )
        .route(
            "/api/web/whatsapp/sessions/{session_id}/restart",
            post(whatsapp_handlers::restart_session),
        )
        .route(
            "/api/web/stores/{store_id}/whatsapp/settings",
            put(whatsapp_handlers::update_settings),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "SUPER_ADMIN",
            "OWNER",
            "MANAGER",
        ])))
        .layer(concurrency_limiter!(20));

    let send_router = Router::new()
        .route(
            "/api/web/stores/{store_id}/whatsapp/send-receipt/{transaction_id}",
            post(whatsapp_handlers::send_receipt),
        )
        .route(
            "/api/web/whatsapp/send-message",
            post(whatsapp_handlers::send_message),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "SUPER_ADMIN",
            "OWNER",
            "MANAGER",
            "CASHIER",
        ])))
        .layer(concurrency_limiter!(20));

    let mut router = read_router.merge(manage_router).merge(send_router);
    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router
}

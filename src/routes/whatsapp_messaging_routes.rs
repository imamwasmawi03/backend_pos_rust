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
use crate::handlers::whatsapp_messaging_handlers;
use crate::helpers::security::security_headers;
use crate::middlewares::role::role_guard;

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

/// Endpoint template, broadcast, campaign, dan reminder WhatsApp.
///
/// - Baca (daftar/detail/penerima): semua role toko.
/// - Kelola (buat/ubah/hapus/kirim/batal): OWNER / MANAGER / SUPER_ADMIN.
///
/// Otorisasi tenant tetap divalidasi di service terhadap scope user.
pub fn whatsapp_messaging_routes() -> Router<AppState> {
    let read_router = Router::new()
        .route(
            "/api/web/whatsapp/templates",
            get(whatsapp_messaging_handlers::list_templates),
        )
        .route(
            "/api/web/whatsapp/templates/{template_id}",
            get(whatsapp_messaging_handlers::get_template),
        )
        .route(
            "/api/web/whatsapp/broadcasts",
            get(whatsapp_messaging_handlers::list_broadcasts),
        )
        .route(
            "/api/web/whatsapp/broadcasts/{broadcast_id}",
            get(whatsapp_messaging_handlers::get_broadcast),
        )
        .route(
            "/api/web/whatsapp/broadcasts/{broadcast_id}/recipients",
            get(whatsapp_messaging_handlers::list_broadcast_recipients),
        )
        .route(
            "/api/web/whatsapp/campaigns",
            get(whatsapp_messaging_handlers::list_campaigns),
        )
        .route(
            "/api/web/whatsapp/campaigns/{campaign_id}",
            get(whatsapp_messaging_handlers::get_campaign),
        )
        .route(
            "/api/web/whatsapp/campaigns/{campaign_id}/recipients",
            get(whatsapp_messaging_handlers::list_campaign_recipients),
        )
        .route(
            "/api/web/whatsapp/reminders",
            get(whatsapp_messaging_handlers::list_reminders),
        )
        .route(
            "/api/web/whatsapp/reminders/{reminder_id}",
            get(whatsapp_messaging_handlers::get_reminder),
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
            "/api/web/whatsapp/templates",
            post(whatsapp_messaging_handlers::create_template),
        )
        .route(
            "/api/web/whatsapp/templates/{template_id}",
            put(whatsapp_messaging_handlers::update_template),
        )
        .route(
            "/api/web/whatsapp/templates/{template_id}",
            delete(whatsapp_messaging_handlers::delete_template),
        )
        .route(
            "/api/web/whatsapp/broadcasts",
            post(whatsapp_messaging_handlers::create_broadcast),
        )
        .route(
            "/api/web/whatsapp/broadcasts/{broadcast_id}",
            delete(whatsapp_messaging_handlers::delete_broadcast),
        )
        .route(
            "/api/web/whatsapp/broadcasts/{broadcast_id}/send",
            post(whatsapp_messaging_handlers::send_broadcast),
        )
        .route(
            "/api/web/whatsapp/broadcasts/{broadcast_id}/cancel",
            post(whatsapp_messaging_handlers::cancel_broadcast),
        )
        .route(
            "/api/web/whatsapp/campaigns",
            post(whatsapp_messaging_handlers::create_campaign),
        )
        .route(
            "/api/web/whatsapp/campaigns/{campaign_id}",
            delete(whatsapp_messaging_handlers::delete_campaign),
        )
        .route(
            "/api/web/whatsapp/campaigns/{campaign_id}/send",
            post(whatsapp_messaging_handlers::send_campaign),
        )
        .route(
            "/api/web/whatsapp/campaigns/{campaign_id}/cancel",
            post(whatsapp_messaging_handlers::cancel_campaign),
        )
        .route(
            "/api/web/whatsapp/reminders",
            post(whatsapp_messaging_handlers::create_reminder),
        )
        .route(
            "/api/web/whatsapp/reminders/{reminder_id}",
            put(whatsapp_messaging_handlers::update_reminder),
        )
        .route(
            "/api/web/whatsapp/reminders/{reminder_id}",
            delete(whatsapp_messaging_handlers::delete_reminder),
        )
        .route(
            "/api/web/whatsapp/reminders/{reminder_id}/send",
            post(whatsapp_messaging_handlers::send_reminder),
        )
        .route(
            "/api/web/whatsapp/reminders/{reminder_id}/cancel",
            post(whatsapp_messaging_handlers::cancel_reminder),
        )
        .layer(middleware::from_fn(role_guard(vec![
            "SUPER_ADMIN",
            "OWNER",
            "MANAGER",
        ])))
        .layer(concurrency_limiter!(20));

    let mut router = read_router.merge(manage_router);
    for header_layer in security_headers() {
        router = router.layer(header_layer);
    }
    router
}

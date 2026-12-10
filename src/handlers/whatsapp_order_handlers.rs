//! Endpoint order yang masuk lewat chat WhatsApp.
//!
//! Handler hanya meneruskan `AuthUser` ke service; kepemilikan toko dan izin
//! role divalidasi di lapisan service.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_whatsapp_order as dto},
    handlers::api_error::ServiceError,
    services::whatsapp_order_service::WhatsAppOrderService,
};

fn respond<T: serde::Serialize>(result: Result<T, impl ServiceError>) -> Response {
    match result {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err(error) => error.to_app_error().into_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/orders",
    params(dto::WhatsAppOrderQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar order WhatsApp", body = dto::WhatsAppOrderListOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
    ),
    tag = "WhatsApp Orders",
)]
pub async fn list_orders(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::WhatsAppOrderQueryParams>,
) -> Response {
    respond(WhatsAppOrderService::list_orders(&state.db, &user, &params).await)
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/orders/{order_id}/confirm",
    params(("order_id" = i32, Path, description = "ID order POS")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Order WhatsApp dikonfirmasi", body = dto::WhatsAppOrderResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Order WhatsApp tidak ditemukan"),
        (status = 409, description = "Order sudah dibatalkan"),
    ),
    tag = "WhatsApp Orders",
)]
pub async fn confirm_order(
    user: AuthUser,
    State(state): State<AppState>,
    Path(order_id): Path<i32>,
) -> Response {
    respond(
        WhatsAppOrderService::confirm_order(&state.db, &user, order_id, state.whatsapp.get()).await,
    )
}

#[utoipa::path(
    post,
    path = "/api/web/whatsapp/orders/{order_id}/cancel",
    params(("order_id" = i32, Path, description = "ID order POS")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Order WhatsApp dibatalkan", body = dto::WhatsAppOrderResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Order WhatsApp tidak ditemukan"),
        (status = 409, description = "Order sudah dibayar"),
    ),
    tag = "WhatsApp Orders",
)]
pub async fn cancel_order(
    user: AuthUser,
    State(state): State<AppState>,
    Path(order_id): Path<i32>,
) -> Response {
    respond(WhatsAppOrderService::cancel_order(&state.db, &user, order_id).await)
}

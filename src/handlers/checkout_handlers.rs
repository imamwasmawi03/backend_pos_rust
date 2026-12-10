use axum::{
    extract::{Json, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_checkout},
    handlers::api_error::ServiceError,
    services::checkout_service::CheckoutService,
};

// ==================== CHECKOUT ====================

#[utoipa::path(
    post,
    path = "/api/web/checkout",
    request_body = dto_checkout::CheckoutDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Checkout successful", body = dto_checkout::CheckoutResponse),
        (status = 400, description = "Validation error", body = dto_checkout::CheckoutResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Cart or product not found", body = dto_checkout::CheckoutResponse),
        (status = 409, description = "Checkout conflict, such as insufficient stock or payment", body = dto_checkout::CheckoutResponse),
        (status = 500, description = "Internal server error", body = dto_checkout::CheckoutResponse),
    ),
    tag = "Checkout",
)]
pub async fn checkout(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_checkout::CheckoutDto>,
) -> Response {
    // Identitas kasir berasal dari token, bukan dari `payload.user_id`.
    match CheckoutService::checkout(&state.db, &user, &payload).await {
        Ok(checkout) => (
            StatusCode::CREATED,
            Json(dto_checkout::CheckoutResponse {
                status: "success".to_string(),
                message: "Checkout successful".to_string(),
                data: Some(checkout),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Checkout failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

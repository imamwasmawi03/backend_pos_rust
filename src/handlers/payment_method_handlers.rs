use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_payment_method,
    handlers::api_error::ServiceError, services::payment_method_service::PaymentMethodService,
};

// ==================== GET ALL PAYMENT METHODS ====================

#[utoipa::path(
    get,
    path = "/api/web/payment-method",
    params(dto_payment_method::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List all payment methods (status aktif per toko)", body = dto_payment_method::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden: store is not within your access scope"),
        (status = 500, description = "Internal server error", body = dto_payment_method::PaginatedOutput),
    ),
    tag = "Payment Method",
)]
pub async fn get_all_payment_methods(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_payment_method::QueryParams>,
) -> Response {
    match PaymentMethodService::list(&state.db, &user, &params).await {
        Ok((methods, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_payment_method::PaginatedOutput {
                status: "success".to_string(),
                data: methods,
                pagination: dto_payment_method::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get payment methods failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE PAYMENT METHOD ACTIVE STATUS ====================

#[utoipa::path(
    patch,
    path = "/api/web/payment-method/{id}",
    params(("id" = i32, Path, description = "Payment Method ID")),
    request_body = dto_payment_method::UpdatePaymentMethodDto,
    params(
        ("id" = i32, Path, description = "Payment Method ID"),
        ("store_id" = i32, Query, description = "Toko yang statusnya diubah"),
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Payment method updated successfully", body = dto_payment_method::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden: store is not within your access scope"),
        (status = 404, description = "Payment method not found", body = dto_payment_method::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_payment_method::ResponseUpdateOutput),
    ),
    tag = "Payment Method",
)]
pub async fn update_payment_method(
    user: AuthUser,
    Path(id): Path<i32>,
    Query(query): Query<dto_payment_method::UpdateQueryParams>,
    State(state): State<AppState>,
    Json(payload): Json<dto_payment_method::UpdatePaymentMethodDto>,
) -> Response {
    match PaymentMethodService::set_active(&state.db, &user, query.store_id, id, payload.is_active)
        .await
    {
        Ok(method) => (
            StatusCode::OK,
            Json(dto_payment_method::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Payment method updated successfully".to_string(),
                payment_method: Some(method),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update payment method failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

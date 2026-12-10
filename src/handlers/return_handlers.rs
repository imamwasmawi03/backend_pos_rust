use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_return},
    handlers::api_error::ServiceError,
    services::return_service::ReturnService,
};

fn return_ok(status: StatusCode, message: &str, data: dto_return::SalesReturn) -> Response {
    (
        status,
        Json(dto_return::ReturnOutput {
            status: "success".to_string(),
            message: message.to_string(),
            data: Some(data),
        }),
    )
        .into_response()
}

// ==================== INVOICE LOOKUP ====================

#[utoipa::path(
    get,
    path = "/api/web/returns/invoice/{invoice_number}",
    params(
        ("invoice_number" = String, Path, description = "Nomor invoice (order number) atau ID order"),
    ),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Invoice detail with returnable items", body = dto_return::InvoiceLookupOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Invoice not found"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Return & Refund",
)]
pub async fn lookup_invoice(
    user: AuthUser,
    State(state): State<AppState>,
    Path(invoice_number): Path<String>,
) -> Response {
    match ReturnService::lookup_invoice(&state.db, &user, &invoice_number).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_return::InvoiceLookupOutput {
                status: "success".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Lookup invoice for return failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CREATE ====================

#[utoipa::path(
    post,
    path = "/api/web/returns",
    request_body = dto_return::CreateReturnDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Return request created (PENDING approval)", body = dto_return::ReturnOutput),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Invoice not found"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Return & Refund",
)]
pub async fn create_return(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_return::CreateReturnDto>,
) -> Response {
    match ReturnService::create(&state.db, &user, &payload).await {
        Ok(data) => return_ok(
            StatusCode::CREATED,
            "Return request created successfully and is waiting for manager approval",
            data,
        ),
        Err(e) => {
            tracing::error!("Create return failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== LIST ====================

#[utoipa::path(
    get,
    path = "/api/web/returns",
    params(dto_return::ReturnQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List return & refund history", body = dto_return::PaginatedReturnOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Return & Refund",
)]
pub async fn get_all_returns(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_return::ReturnQueryParams>,
) -> Response {
    match ReturnService::list(&state.db, &user, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_return::PaginatedReturnOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get returns failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET ONE ====================

#[utoipa::path(
    get,
    path = "/api/web/returns/{id}",
    params(("id" = i32, Path, description = "Return ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Return detail", body = dto_return::ReturnOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Return not found"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Return & Refund",
)]
pub async fn get_return(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    match ReturnService::get(&state.db, &user, id).await {
        Ok(data) => return_ok(StatusCode::OK, "Return retrieved successfully", data),
        Err(e) => {
            tracing::error!("Get return failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== APPROVE ====================

#[utoipa::path(
    post,
    path = "/api/web/returns/{id}/approve",
    params(("id" = i32, Path, description = "Return ID")),
    request_body = dto_return::ApproveReturnDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Return approved: stock updated and refund recorded", body = dto_return::ReturnOutput),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden (manager only)"),
        (status = 404, description = "Return not found"),
        (status = 409, description = "Return is not PENDING"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Return & Refund",
)]
pub async fn approve_return(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_return::ApproveReturnDto>,
) -> Response {
    match ReturnService::approve(&state.db, &user, id, &payload).await {
        Ok(data) => return_ok(StatusCode::OK, "Return approved successfully", data),
        Err(e) => {
            tracing::error!("Approve return failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== REJECT ====================

#[utoipa::path(
    post,
    path = "/api/web/returns/{id}/reject",
    params(("id" = i32, Path, description = "Return ID")),
    request_body = dto_return::RejectReturnDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Return rejected", body = dto_return::ReturnOutput),
        (status = 400, description = "Validation error"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden (manager only)"),
        (status = 404, description = "Return not found"),
        (status = 409, description = "Return is not PENDING"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Return & Refund",
)]
pub async fn reject_return(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto_return::RejectReturnDto>,
) -> Response {
    match ReturnService::reject(&state.db, &user, id, &payload).await {
        Ok(data) => return_ok(StatusCode::OK, "Return rejected successfully", data),
        Err(e) => {
            tracing::error!("Reject return failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== AUDIT LOG ====================

#[utoipa::path(
    get,
    path = "/api/web/audit-logs",
    params(dto_return::AuditLogQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Audit log history", body = dto_return::PaginatedAuditLogOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Return & Refund",
)]
pub async fn get_audit_logs(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_return::AuditLogQueryParams>,
) -> Response {
    match ReturnService::audit_logs(&state.db, &user, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_return::PaginatedAuditLogOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get audit logs failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

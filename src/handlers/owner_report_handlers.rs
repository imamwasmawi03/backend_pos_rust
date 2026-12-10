use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser,
    dtos::dto_app_state::AppState,
    dtos::dto_owner_report,
    services::owner_report_service::{OwnerReportError, OwnerReportService},
};

/// Pemetaan error laporan owner ke HTTP status + body standar.
fn owner_report_error(e: OwnerReportError) -> Response {
    match e {
        OwnerReportError::Validation(m) => crate::handlers::api_error::AppError::Validation(m),
        OwnerReportError::Forbidden(m) => crate::handlers::api_error::AppError::Forbidden(m),
        OwnerReportError::Internal(m) => {
            tracing::error!("Owner report internal error: {}", m);
            crate::handlers::api_error::AppError::Internal(
                "Owner report request failed".to_string(),
            )
        }
    }
    .into_response()
}

// ==================== LAPORAN KONSOLIDASI ====================

#[utoipa::path(
    get,
    path = "/api/web/owner-report",
    params(dto_owner_report::OwnerReportParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Consolidated owner report", body = dto_owner_report::ResponseOwnerReport),
        (status = 400, description = "Validation error", body = dto_owner_report::ResponseOwnerReport),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_owner_report::ResponseOwnerReport),
    ),
    tag = "Owner Report",
)]
pub async fn get_owner_report(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_owner_report::OwnerReportParams>,
) -> Response {
    match OwnerReportService::get_owner_report(
        &state.db,
        &user,
        params.store_id,
        params.start_date,
        params.end_date,
        params.days,
    )
    .await
    {
        Ok(report) => (
            StatusCode::OK,
            Json(dto_owner_report::ResponseOwnerReport {
                status: "success".to_string(),
                message: "Owner report retrieved successfully".to_string(),
                data: Some(report),
            }),
        )
            .into_response(),
        Err(e) => owner_report_error(e),
    }
}

// ==================== VALUASI STOK ====================

#[utoipa::path(
    get,
    path = "/api/web/owner-report/inventory-valuation",
    params(dto_owner_report::InventoryValuationParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Inventory valuation", body = dto_owner_report::ResponseInventoryValuation),
        (status = 400, description = "Validation error", body = dto_owner_report::ResponseInventoryValuation),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_owner_report::ResponseInventoryValuation),
    ),
    tag = "Owner Report",
)]
pub async fn get_inventory_valuation(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_owner_report::InventoryValuationParams>,
) -> Response {
    match OwnerReportService::get_inventory_valuation(&state.db, &user, params.store_id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_owner_report::ResponseInventoryValuation {
                status: "success".to_string(),
                message: "Inventory valuation retrieved successfully".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => owner_report_error(e),
    }
}

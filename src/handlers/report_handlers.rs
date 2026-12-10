use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser,
    dtos::dto_app_state::AppState,
    dtos::dto_report,
    services::report_service::{ReportError, ReportService},
};

/// Pemetaan error report ke HTTP status + body standar.
fn report_error(e: ReportError) -> Response {
    tracing::error!("Report request failed: {:?}", e);

    match e {
        ReportError::Validation(m) => crate::handlers::api_error::AppError::Validation(m),
        ReportError::Internal(_) => {
            crate::handlers::api_error::AppError::Internal("Report request failed".to_string())
        }
    }
    .into_response()
}

// ==================== GET REPORT ====================

#[utoipa::path(
    get,
    path = "/api/web/report",
    params(dto_report::SummaryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Sales report", body = dto_report::ResponseReport),
        (status = 400, description = "Validation error", body = dto_report::ResponseReport),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_report::ResponseReport),
    ),
    tag = "Report",
)]
pub async fn get_report(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_report::SummaryParams>,
) -> Response {
    let owner_id = user.owner_scope();

    match ReportService::get_report(
        &state.db,
        owner_id,
        params.store_id,
        params.start_date,
        params.end_date,
        params.days,
    )
    .await
    {
        Ok(report) => (
            StatusCode::OK,
            Json(dto_report::ResponseReport {
                status: "success".to_string(),
                message: "Report retrieved successfully".to_string(),
                data: Some(report),
            }),
        )
            .into_response(),
        Err(e) => report_error(e),
    }
}

// ==================== GET TRANSACTIONS ====================

#[utoipa::path(
    get,
    path = "/api/web/report/transactions",
    params(dto_report::TransactionsParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Report transactions", body = dto_report::ResponseTransactions),
        (status = 400, description = "Validation error", body = dto_report::ResponseTransactions),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_report::ResponseTransactions),
    ),
    tag = "Report",
)]
pub async fn get_transactions(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_report::TransactionsParams>,
) -> Response {
    let owner_id = user.owner_scope();
    let page = params.page.max(1);
    let page_size = params.page_size.clamp(1, 100);

    match ReportService::get_transactions(
        &state.db,
        owner_id,
        params.store_id,
        params.start_date,
        params.end_date,
        params.days,
        &params.search,
        params.payment_method_id.as_deref(),
        page,
        page_size,
    )
    .await
    {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_report::ResponseTransactions {
                status: "success".to_string(),
                message: "Report transactions retrieved successfully".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => report_error(e),
    }
}

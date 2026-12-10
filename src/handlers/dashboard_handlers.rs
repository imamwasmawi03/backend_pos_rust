use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_dashboard,
    services::dashboard_service::DashboardService,
};

/// Pemetaan error dashboard ke HTTP status + body standar.
fn dashboard_error(e: crate::services::dashboard_service::DashboardError) -> Response {
    use crate::services::dashboard_service::DashboardError;

    tracing::error!("Dashboard request failed: {:?}", e);

    match e {
        DashboardError::Validation(m) => crate::handlers::api_error::AppError::Validation(m),
        DashboardError::Internal(_) => {
            crate::handlers::api_error::AppError::Internal("Dashboard request failed".to_string())
        }
    }
    .into_response()
}

// ==================== GET SUMMARY ====================

#[utoipa::path(
    get,
    path = "/api/web/dashboard/summary",
    params(dto_dashboard::SummaryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Dashboard summary", body = dto_dashboard::ResponseSummary),
        (status = 400, description = "Validation error", body = dto_dashboard::ResponseSummary),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_dashboard::ResponseSummary),
    ),
    tag = "Dashboard",
)]
pub async fn get_summary(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_dashboard::SummaryParams>,
) -> Response {
    // SUPER_ADMIN/ADMIN melihat semua toko; OWNER hanya toko miliknya.
    let owner_id = user.owner_scope();

    match DashboardService::get_summary(
        &state.db,
        owner_id,
        params.store_id,
        params.start_date,
        params.end_date,
    )
    .await
    {
        Ok(summary) => (
            StatusCode::OK,
            Json(dto_dashboard::ResponseSummary {
                status: "success".to_string(),
                message: "Dashboard summary retrieved successfully".to_string(),
                data: Some(summary),
            }),
        )
            .into_response(),
        Err(e) => dashboard_error(e),
    }
}

// ==================== GET STORE PERFORMANCE ====================

#[utoipa::path(
    get,
    path = "/api/web/dashboard/store-performance",
    params(dto_dashboard::SummaryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Store performance list", body = dto_dashboard::ResponseStorePerformance),
        (status = 400, description = "Validation error", body = dto_dashboard::ResponseStorePerformance),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_dashboard::ResponseStorePerformance),
    ),
    tag = "Dashboard",
)]
pub async fn get_store_performance(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_dashboard::SummaryParams>,
) -> Response {
    let owner_id = user.owner_scope();

    match DashboardService::get_store_performance(
        &state.db,
        owner_id,
        params.store_id,
        params.start_date,
        params.end_date,
    )
    .await
    {
        Ok(rows) => (
            StatusCode::OK,
            Json(dto_dashboard::ResponseStorePerformance {
                status: "success".to_string(),
                message: "Store performance retrieved successfully".to_string(),
                data: Some(rows),
            }),
        )
            .into_response(),
        Err(e) => dashboard_error(e),
    }
}

// ==================== GET SALES TREND ====================

#[utoipa::path(
    get,
    path = "/api/web/dashboard/sales-trend",
    params(dto_dashboard::SalesTrendParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daily sales trend", body = dto_dashboard::ResponseSalesTrend),
        (status = 400, description = "Validation error", body = dto_dashboard::ResponseSalesTrend),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_dashboard::ResponseSalesTrend),
    ),
    tag = "Dashboard",
)]
pub async fn get_sales_trend(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_dashboard::SalesTrendParams>,
) -> Response {
    // Batas toko wajib berasal dari identitas, bukan hanya dari query string.
    let owner_id = user.owner_scope();

    match DashboardService::get_sales_trend(
        &state.db,
        owner_id,
        params.store_id,
        params.start_date,
        params.end_date,
    )
    .await
    {
        Ok(trend) => (
            StatusCode::OK,
            Json(dto_dashboard::ResponseSalesTrend {
                status: "success".to_string(),
                message: "Sales trend retrieved successfully".to_string(),
                data: Some(trend),
            }),
        )
            .into_response(),
        Err(e) => dashboard_error(e),
    }
}

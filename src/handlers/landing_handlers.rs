use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};

use crate::{
    dtos::dto_app_state::AppState,
    dtos::dto_landing as dto,
    dtos::dto_subscription,
    services::landing_service::{LandingError, LandingService},
};

fn status_from(_error: &LandingError) -> StatusCode {
    StatusCode::INTERNAL_SERVER_ERROR
}

// ==================== PLANS ====================

#[utoipa::path(
    get,
    path = "/api/web/public/plans",
    security(("api_key" = [])),
    responses(
        (status = 200, description = "Daftar paket langganan aktif", body = dto_subscription::ResponsePlans),
        (status = 401, description = "API key tidak valid"),
        (status = 500, description = "Internal server error", body = dto_subscription::ResponsePlans),
    ),
    tag = "Public Landing",
)]
pub async fn get_plans(State(state): State<AppState>) -> impl IntoResponse {
    match LandingService::list_plans(&state.db).await {
        Ok(plans) => (
            StatusCode::OK,
            Json(dto_subscription::ResponsePlans {
                status: "success".to_string(),
                message: "Plans retrieved successfully".to_string(),
                data: plans,
            }),
        ),
        Err(error) => (
            status_from(&error),
            Json(dto_subscription::ResponsePlans {
                status: "error".to_string(),
                message: error.message(),
                data: Vec::new(),
            }),
        ),
    }
}

// ==================== STORES ====================

#[utoipa::path(
    get,
    path = "/api/web/public/stores",
    security(("api_key" = [])),
    params(dto::PublicStoresQuery),
    responses(
        (status = 200, description = "Daftar toko terbaru untuk landing", body = dto::ResponsePublicStores),
        (status = 400, description = "Query tidak valid"),
        (status = 401, description = "API key tidak valid"),
        (status = 500, description = "Internal server error", body = dto::ResponsePublicStores),
    ),
    tag = "Public Landing",
)]
pub async fn get_stores(
    State(state): State<AppState>,
    Query(params): Query<dto::PublicStoresQuery>,
) -> impl IntoResponse {
    match LandingService::list_stores(&state.db, params.limit).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponsePublicStores {
                status: "success".to_string(),
                message: "Stores retrieved successfully".to_string(),
                data,
            }),
        ),
        Err(error) => (
            status_from(&error),
            Json(dto::ResponsePublicStores {
                status: "error".to_string(),
                message: error.message(),
                data: dto::PublicStores {
                    total: 0,
                    stores: Vec::new(),
                },
            }),
        ),
    }
}

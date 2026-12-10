use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use validator::Validate;

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_store_setting,
    handlers::api_error::ServiceError, services::store_setting_service::StoreSettingService,
};

// ==================== GET STORE SETTING ====================

#[utoipa::path(
    get,
    path = "/api/web/store-setting",
    params(dto_store_setting::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Store setting (default bila belum ada)", body = dto_store_setting::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_store_setting::ResponseOutput),
    ),
    tag = "Store Setting",
)]
pub async fn get_store_setting(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_store_setting::QueryParams>,
) -> Response {
    match StoreSettingService::get(&state.db, &user, params.store_id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_store_setting::ResponseOutput {
                status: "success".to_string(),
                message: "Store setting fetched successfully".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get store setting failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE STORE SETTING ====================

#[utoipa::path(
    put,
    path = "/api/web/store-setting",
    request_body = dto_store_setting::UpdateStoreSettingDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Store setting updated successfully", body = dto_store_setting::ResponseOutput),
        (status = 400, description = "Validation error", body = dto_store_setting::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_store_setting::ResponseOutput),
    ),
    tag = "Store Setting",
)]
pub async fn update_store_setting(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_store_setting::UpdateStoreSettingDto>,
) -> Response {
    if let Err(errors) = payload.validate() {
        return crate::handlers::api_error::AppError::from(errors).into_response();
    }

    match StoreSettingService::update(&state.db, &user, &payload).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto_store_setting::ResponseOutput {
                status: "success".to_string(),
                message: "Store setting updated successfully".to_string(),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update store setting failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser,
    dtos::dto_app_state::AppState,
    dtos::dto_feature as dto,
    services::feature_service::{FeatureError, FeatureService},
};

/// Petakan error service ke HTTP status code.
fn status_from(e: &FeatureError) -> StatusCode {
    match e {
        FeatureError::Validation(_) => StatusCode::BAD_REQUEST,
        FeatureError::NotFound(_) => StatusCode::NOT_FOUND,
        FeatureError::Conflict(_) => StatusCode::CONFLICT,
        FeatureError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// Endpoint pengelolaan fitur hanya untuk SUPER_ADMIN (lapis kedua setelah
/// `role_guard` di route).
fn require_super_admin(user: &AuthUser) -> Result<(), crate::handlers::api_error::AppError> {
    if user.is_global_scope() {
        Ok(())
    } else {
        Err(crate::handlers::api_error::AppError::Forbidden(
            "Forbidden: hanya SUPER_ADMIN yang dapat mengelola fitur langganan".to_string(),
        ))
    }
}

// ==================== ADMIN: LIST FEATURES ====================

#[utoipa::path(
    get,
    path = "/api/web/admin/features",
    params(dto::FeatureQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar katalog fitur", body = dto::ResponseFeatureList),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error", body = dto::ResponseFeatureList),
    ),
    tag = "Feature",
)]
pub async fn get_features(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::FeatureQueryParams>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match FeatureService::list_features(&state.db, &params).await {
        Ok(features) => (
            StatusCode::OK,
            Json(dto::ResponseFeatureList {
                status: "success".to_string(),
                message: "Daftar fitur berhasil diambil".to_string(),
                data: features,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("List features failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseFeatureList {
                    status: "error".to_string(),
                    message: e.message(),
                    data: Vec::new(),
                }),
            )
                .into_response()
        }
    }
}

// ==================== ADMIN: CREATE FEATURE ====================

#[utoipa::path(
    post,
    path = "/api/web/admin/features",
    request_body = dto::CreateFeatureDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Fitur dibuat", body = dto::ResponseFeature),
        (status = 400, description = "Validation error", body = dto::ResponseMessage),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 409, description = "Kode fitur sudah digunakan", body = dto::ResponseMessage),
        (status = 500, description = "Internal server error", body = dto::ResponseMessage),
    ),
    tag = "Feature",
)]
pub async fn create_feature(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::CreateFeatureDto>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match FeatureService::create_feature(&state.db, &payload).await {
        Ok(feature) => (
            StatusCode::CREATED,
            Json(dto::ResponseFeature {
                status: "success".to_string(),
                message: format!("Fitur '{}' berhasil dibuat", feature.name),
                data: Some(feature),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create feature failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseFeature {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// ==================== ADMIN: UPDATE FEATURE ====================

#[utoipa::path(
    put,
    path = "/api/web/admin/features/{id}",
    params(("id" = i32, Path, description = "Feature ID")),
    request_body = dto::UpdateFeatureDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Fitur diperbarui", body = dto::ResponseFeature),
        (status = 400, description = "Validation error", body = dto::ResponseMessage),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Fitur tidak ditemukan", body = dto::ResponseMessage),
        (status = 500, description = "Internal server error", body = dto::ResponseMessage),
    ),
    tag = "Feature",
)]
pub async fn update_feature(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto::UpdateFeatureDto>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match FeatureService::update_feature(&state.db, id, &payload).await {
        Ok(feature) => (
            StatusCode::OK,
            Json(dto::ResponseFeature {
                status: "success".to_string(),
                message: format!("Fitur '{}' berhasil diperbarui", feature.name),
                data: Some(feature),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update feature failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseFeature {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// ==================== ADMIN: DEACTIVATE FEATURE ====================

#[utoipa::path(
    delete,
    path = "/api/web/admin/features/{id}",
    params(("id" = i32, Path, description = "Feature ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Fitur dinonaktifkan", body = dto::ResponseMessage),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Fitur tidak ditemukan", body = dto::ResponseMessage),
        (status = 500, description = "Internal server error", body = dto::ResponseMessage),
    ),
    tag = "Feature",
)]
pub async fn delete_feature(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match FeatureService::deactivate_feature(&state.db, id).await {
        Ok(feature) => (
            StatusCode::OK,
            Json(dto::ResponseMessage {
                status: "success".to_string(),
                message: format!("Fitur '{}' berhasil dinonaktifkan", feature.name),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Deactivate feature failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseMessage {
                    status: "error".to_string(),
                    message: e.message(),
                }),
            )
                .into_response()
        }
    }
}

// ==================== ADMIN: GET PLAN FEATURES ====================

#[utoipa::path(
    get,
    path = "/api/web/admin/subscription-plans/{id}/features",
    params(("id" = i32, Path, description = "Subscription plan ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Fitur yang terpasang pada paket", body = dto::ResponsePlanFeatures),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Paket tidak ditemukan", body = dto::ResponsePlanFeatures),
        (status = 500, description = "Internal server error", body = dto::ResponsePlanFeatures),
    ),
    tag = "Feature",
)]
pub async fn get_plan_features(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match FeatureService::get_plan_features(&state.db, id).await {
        Ok(features) => (
            StatusCode::OK,
            Json(dto::ResponsePlanFeatures {
                status: "success".to_string(),
                message: "Fitur paket berhasil diambil".to_string(),
                data: Some(features),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get plan features failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponsePlanFeatures {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// ==================== ADMIN: UPDATE PLAN FEATURES ====================

#[utoipa::path(
    put,
    path = "/api/web/admin/subscription-plans/{id}/features",
    params(("id" = i32, Path, description = "Subscription plan ID")),
    request_body = dto::UpdatePlanFeaturesDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Fitur paket berhasil diganti", body = dto::ResponsePlanFeatures),
        (status = 400, description = "Validation error", body = dto::ResponsePlanFeatures),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Paket/fitur tidak ditemukan", body = dto::ResponsePlanFeatures),
        (status = 500, description = "Internal server error", body = dto::ResponsePlanFeatures),
    ),
    tag = "Feature",
)]
pub async fn update_plan_features(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto::UpdatePlanFeaturesDto>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match FeatureService::update_plan_features(&state.db, id, &payload).await {
        Ok(features) => (
            StatusCode::OK,
            Json(dto::ResponsePlanFeatures {
                status: "success".to_string(),
                message: format!("Fitur paket '{}' berhasil diperbarui", features.plan_name),
                data: Some(features),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update plan features failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponsePlanFeatures {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// ==================== OWNER: ACTIVE FEATURES ====================

#[utoipa::path(
    get,
    path = "/api/web/subscribe/features",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Fitur aktif sesuai paket langganan", body = dto::ResponseActiveFeatures),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto::ResponseActiveFeatures),
    ),
    tag = "Feature",
)]
pub async fn get_active_features(user: AuthUser, State(state): State<AppState>) -> Response {
    let owner_id = user.owner_scope();

    match FeatureService::get_active_features(&state.db, owner_id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseActiveFeatures {
                status: "success".to_string(),
                message: "Fitur aktif berhasil diambil".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get active features failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseActiveFeatures {
                    status: "error".to_string(),
                    message: e.message(),
                    data: dto::ActiveFeatureOverview {
                        plan_id: None,
                        plan_name: None,
                        billing_cycle: None,
                        period_end: None,
                        features: Vec::new(),
                    },
                }),
            )
                .into_response()
        }
    }
}

use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser,
    dtos::dto_app_state::AppState,
    dtos::dto_platform_qris as qris_dto,
    dtos::dto_subscription as dto,
    services::subscription_service::{SubscriptionError, SubscriptionService},
};

/// Petakan error service ke HTTP status code.
fn status_from(e: &SubscriptionError) -> StatusCode {
    match e {
        SubscriptionError::Validation(_) => StatusCode::BAD_REQUEST,
        SubscriptionError::NotFound(_) => StatusCode::NOT_FOUND,
        SubscriptionError::Conflict(_) => StatusCode::CONFLICT,
        SubscriptionError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// Endpoint pengelolaan paket hanya untuk SUPER_ADMIN (lapis kedua setelah
/// `role_guard` di route).
fn require_super_admin(user: &AuthUser) -> Result<(), crate::handlers::api_error::AppError> {
    if user.is_global_scope() {
        Ok(())
    } else {
        Err(crate::handlers::api_error::AppError::Forbidden(
            "Forbidden: hanya SUPER_ADMIN yang dapat mengelola paket langganan".to_string(),
        ))
    }
}

// ==================== LIST PLANS ====================

#[utoipa::path(
    get,
    path = "/api/web/subscribe/plans",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar paket langganan", body = dto::ResponsePlans),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto::ResponsePlans),
    ),
    tag = "Subscribe",
)]
pub async fn get_plans(State(state): State<AppState>) -> impl IntoResponse {
    match SubscriptionService::list_plans(&state.db).await {
        Ok(plans) => (
            StatusCode::OK,
            Json(dto::ResponsePlans {
                status: "success".to_string(),
                message: "Plans retrieved successfully".to_string(),
                data: plans,
            }),
        ),
        Err(e) => (
            status_from(&e),
            Json(dto::ResponsePlans {
                status: "error".to_string(),
                message: e.message(),
                data: Vec::new(),
            }),
        ),
    }
}

// ==================== OVERVIEW ====================

#[utoipa::path(
    get,
    path = "/api/web/subscribe",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Paket aktif & riwayat tagihan", body = dto::ResponseOverview),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto::ResponseOverview),
    ),
    tag = "Subscribe",
)]
pub async fn get_overview(user: AuthUser, State(state): State<AppState>) -> impl IntoResponse {
    let owner_id = user.owner_scope();

    match SubscriptionService::get_overview(&state.db, owner_id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseOverview {
                status: "success".to_string(),
                message: "Subscription retrieved successfully".to_string(),
                data: Some(data),
            }),
        ),
        Err(e) => {
            tracing::error!("Get subscription overview failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseOverview {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
        }
    }
}

// ==================== SUBSCRIBE ====================

#[utoipa::path(
    post,
    path = "/api/web/subscribe",
    request_body = dto::SubscribeDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Paket baru diaktifkan & tagihan dibuat", body = dto::ResponseSubscribe),
        (status = 400, description = "Validation error", body = dto::ResponseSubscribe),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Paket tidak ditemukan", body = dto::ResponseSubscribe),
        (status = 500, description = "Internal server error", body = dto::ResponseSubscribe),
    ),
    tag = "Subscribe",
)]
pub async fn subscribe(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::SubscribeDto>,
) -> impl IntoResponse {
    let owner_id = user.owner_scope();

    match SubscriptionService::subscribe(&state.db, owner_id, &payload).await {
        Ok(result) => {
            let message = match &result.current {
                Some(current) => format!(
                    "Paket {} ({}) berhasil diaktifkan",
                    current.plan_name, current.billing_cycle
                ),
                None => format!(
                    "Tagihan {} dibuat. Selesaikan pembayaran QRIS; paket aktif setelah dikonfirmasi admin.",
                    result.invoice.invoice_number
                ),
            };
            (
                StatusCode::CREATED,
                Json(dto::ResponseSubscribe {
                    status: "success".to_string(),
                    message,
                    data: Some(result),
                }),
            )
        }
        Err(e) => {
            tracing::error!("Subscribe failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseSubscribe {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
        }
    }
}

// ==================== KONFIRMASI PEMBAYARAN (SUPER_ADMIN) ====================

#[utoipa::path(
    patch,
    path = "/api/web/super-admin/subscriptions/{id}/confirm",
    params(("id" = i32, Path, description = "ID tagihan langganan")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Pembayaran dikonfirmasi & paket diaktifkan", body = dto::ResponseConfirmSubscription),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Tagihan tidak ditemukan", body = dto::ResponseConfirmSubscription),
        (status = 500, description = "Internal server error", body = dto::ResponseConfirmSubscription),
    ),
    tag = "Super Admin",
)]
pub async fn confirm_subscription(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SubscriptionService::confirm(&state.db, id).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseConfirmSubscription {
                status: "success".to_string(),
                message: format!(
                    "Pembayaran dikonfirmasi. Paket {} ({}) aktif sampai {}.",
                    data.plan_name,
                    data.billing_cycle,
                    &data.period_end[..10]
                ),
                data: Some(data),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Confirm subscription failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseConfirmSubscription {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// ==================== QRIS PEMBAYARAN (/subscribe) ====================

#[utoipa::path(
    get,
    path = "/api/web/subscribe/qris",
    params(qris_dto::SubscribeQrisQuery),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "QRIS dinamis untuk modal pembayaran (data null bila QRIS belum aktif)", body = qris_dto::ResponseSubscribeQris),
        (status = 400, description = "Periode tidak valid", body = qris_dto::ResponseSubscribeQris),
        (status = 401, description = "Unauthorized"),
        (status = 404, description = "Paket tidak ditemukan", body = qris_dto::ResponseSubscribeQris),
        (status = 500, description = "Internal server error", body = qris_dto::ResponseSubscribeQris),
    ),
    tag = "Subscribe",
)]
pub async fn get_subscribe_qris(
    _user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<qris_dto::SubscribeQrisQuery>,
) -> impl IntoResponse {
    match SubscriptionService::qris_preview(&state.db, &params.plan_id, &params.billing_cycle).await
    {
        Ok(Some(data)) => (
            StatusCode::OK,
            Json(qris_dto::ResponseSubscribeQris {
                status: "success".to_string(),
                message: "QRIS dinamis pembayaran langganan berhasil dibuat".to_string(),
                data: Some(data),
            }),
        ),
        Ok(None) => (
            StatusCode::OK,
            Json(qris_dto::ResponseSubscribeQris {
                status: "success".to_string(),
                message: "QRIS dinamis pembayaran langganan belum tersedia".to_string(),
                data: None,
            }),
        ),
        Err(e) => {
            tracing::error!("Get subscription QRIS failed: {:?}", e);
            (
                status_from(&e),
                Json(qris_dto::ResponseSubscribeQris {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
        }
    }
}

// ==================== ADMIN: LIST PLANS ====================

#[utoipa::path(
    get,
    path = "/api/web/admin/subscription-plans",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar seluruh paket langganan (termasuk non-aktif)", body = dto::ResponseAdminPlans),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error", body = dto::ResponseAdminPlans),
    ),
    tag = "Subscribe",
)]
pub async fn get_admin_plans(user: AuthUser, State(state): State<AppState>) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SubscriptionService::admin_list_plans(&state.db).await {
        Ok(plans) => (
            StatusCode::OK,
            Json(dto::ResponseAdminPlans {
                status: "success".to_string(),
                message: "Daftar paket langganan berhasil diambil".to_string(),
                data: plans,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Admin list subscription plans failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseAdminPlans {
                    status: "error".to_string(),
                    message: e.message(),
                    data: Vec::new(),
                }),
            )
                .into_response()
        }
    }
}

// ==================== ADMIN: CREATE PLAN ====================

#[utoipa::path(
    post,
    path = "/api/web/admin/subscription-plans",
    request_body = dto::CreatePlanDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Paket langganan dibuat", body = dto::ResponseAdminPlan),
        (status = 400, description = "Validation error", body = dto::ResponsePlanMessage),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 409, description = "Kode paket sudah digunakan", body = dto::ResponsePlanMessage),
        (status = 500, description = "Internal server error", body = dto::ResponsePlanMessage),
    ),
    tag = "Subscribe",
)]
pub async fn create_admin_plan(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto::CreatePlanDto>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SubscriptionService::admin_create_plan(&state.db, &payload).await {
        Ok(plan) => (
            StatusCode::CREATED,
            Json(dto::ResponseAdminPlan {
                status: "success".to_string(),
                message: format!("Paket '{}' berhasil dibuat", plan.name),
                data: Some(plan),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create subscription plan failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseAdminPlan {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// ==================== ADMIN: UPDATE PLAN ====================

#[utoipa::path(
    put,
    path = "/api/web/admin/subscription-plans/{id}",
    params(("id" = i32, Path, description = "Subscription plan ID")),
    request_body = dto::UpdatePlanDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Paket langganan diperbarui", body = dto::ResponseAdminPlan),
        (status = 400, description = "Validation error", body = dto::ResponsePlanMessage),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Paket tidak ditemukan", body = dto::ResponsePlanMessage),
        (status = 500, description = "Internal server error", body = dto::ResponsePlanMessage),
    ),
    tag = "Subscribe",
)]
pub async fn update_admin_plan(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
    Json(payload): Json<dto::UpdatePlanDto>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SubscriptionService::admin_update_plan(&state.db, id, &payload).await {
        Ok(plan) => (
            StatusCode::OK,
            Json(dto::ResponseAdminPlan {
                status: "success".to_string(),
                message: format!("Paket '{}' berhasil diperbarui", plan.name),
                data: Some(plan),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update subscription plan failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponseAdminPlan {
                    status: "error".to_string(),
                    message: e.message(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// ==================== ADMIN: DEACTIVATE PLAN ====================

#[utoipa::path(
    delete,
    path = "/api/web/admin/subscription-plans/{id}",
    params(("id" = i32, Path, description = "Subscription plan ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Paket langganan dinonaktifkan", body = dto::ResponsePlanMessage),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Paket tidak ditemukan", body = dto::ResponsePlanMessage),
        (status = 500, description = "Internal server error", body = dto::ResponsePlanMessage),
    ),
    tag = "Subscribe",
)]
pub async fn delete_admin_plan(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i32>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SubscriptionService::admin_deactivate_plan(&state.db, id).await {
        Ok(plan) => (
            StatusCode::OK,
            Json(dto::ResponsePlanMessage {
                status: "success".to_string(),
                message: format!("Paket '{}' berhasil dinonaktifkan", plan.name),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Deactivate subscription plan failed: {:?}", e);
            (
                status_from(&e),
                Json(dto::ResponsePlanMessage {
                    status: "error".to_string(),
                    message: e.message(),
                }),
            )
                .into_response()
        }
    }
}

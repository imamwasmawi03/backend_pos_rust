use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_super_admin as dto},
    handlers::api_error::{AppError, ServiceError},
    services::super_admin_service::SuperAdminService,
};

/// Lapis kedua setelah `role_guard` di route.
pub(crate) fn require_super_admin(user: &AuthUser) -> Result<(), AppError> {
    if user.is_global_scope() {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Forbidden: hanya SUPER_ADMIN yang dapat mengakses data platform".to_string(),
        ))
    }
}

// ==================== SUMMARY ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/summary",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Ringkasan platform untuk dashboard SUPER_ADMIN", body = dto::ResponseSummary),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Super Admin",
)]
pub async fn get_summary(user: AuthUser, State(state): State<AppState>) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SuperAdminService::summary(&state.db).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseSummary {
                status: "success".to_string(),
                message: "Ringkasan platform berhasil diambil".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get super admin summary failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== REGISTRANTS ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/registrants",
    params(dto::RegistrantQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar akun pendaftar (OWNER)", body = dto::ResponseRegistrants),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Super Admin",
)]
pub async fn get_registrants(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::RegistrantQueryParams>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SuperAdminService::list_registrants(&state.db, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto::ResponseRegistrants {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get super admin registrants failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== REGISTERED STORES ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/stores",
    params(dto::StoreQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar toko terdaftar lintas tenant", body = dto::ResponseStores),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Super Admin",
)]
pub async fn get_registered_stores(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::StoreQueryParams>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SuperAdminService::list_stores(&state.db, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto::ResponseStores {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get super admin stores failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== SUBSCRIBERS ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/subscribers",
    params(dto::SubscriberQueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar owner yang berlangganan beserta paket aktifnya", body = dto::ResponseSubscribers),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Super Admin",
)]
pub async fn get_subscribers(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto::SubscriberQueryParams>,
) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SuperAdminService::list_subscribers(&state.db, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto::ResponseSubscribers {
                status: "success".to_string(),
                message: "Daftar pelanggan berlangganan berhasil diambil".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get super admin subscribers failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== TRANSACTION OVERVIEW ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/transactions",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Ringkasan transaksi global seluruh toko", body = dto::ResponseTransactionOverview),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Super Admin",
)]
pub async fn get_transaction_overview(user: AuthUser, State(state): State<AppState>) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    match SuperAdminService::transaction_overview(&state.db).await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseTransactionOverview {
                status: "success".to_string(),
                message: "Ringkasan transaksi global berhasil diambil".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get super admin transaction overview failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== SYSTEM MONITORING ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/system-monitoring",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Status server, API, database, Redis, dan error sistem", body = dto::ResponseSystemMonitoring),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Super Admin",
)]
pub async fn get_system_monitoring(user: AuthUser, State(state): State<AppState>) -> Response {
    if let Err(e) = require_super_admin(&user) {
        return e.into_response();
    }

    let data =
        SuperAdminService::system_monitoring(&state.db, &state.redis, state.started_at).await;
    (
        StatusCode::OK,
        Json(dto::ResponseSystemMonitoring {
            status: "success".to_string(),
            message: "Status sistem berhasil diambil".to_string(),
            data,
        }),
    )
        .into_response()
}

use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_supplier,
    handlers::api_error::ServiceError, services::supplier_service::SupplierService,
};

/// Header opsional `x-store-id` (konteks toko aktif) — dipakai MANAGER untuk
/// menentukan owner supplier dan untuk mengisi `store_id` pada audit log.
fn header_store_id(headers: &axum::http::HeaderMap) -> Option<i32> {
    headers
        .get("x-store-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<i32>().ok())
}

// ==================== CREATE SUPPLIER ====================

#[utoipa::path(
    post,
    path = "/api/web/supplier",
    request_body = dto_supplier::CreateSupplierDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Supplier created successfully", body = dto_supplier::ResponseSupplierOutput),
        (status = 400, description = "Validation error", body = dto_supplier::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 409, description = "Supplier code already used", body = dto_supplier::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_supplier::ResponseOutput),
    ),
    tag = "Supplier",
)]
pub async fn create_supplier(
    user: AuthUser,
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(payload): Json<dto_supplier::CreateSupplierDto>,
) -> Response {
    let store_id = payload.store_id.or_else(|| header_store_id(&headers));

    match SupplierService::create(&state.db, &user, store_id, &payload).await {
        Ok(supplier) => (
            StatusCode::CREATED,
            Json(dto_supplier::ResponseSupplierOutput {
                status: "success".to_string(),
                message: "Supplier created successfully".to_string(),
                supplier: Some(supplier),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create supplier failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET ALL SUPPLIERS ====================

#[utoipa::path(
    get,
    path = "/api/web/supplier",
    params(dto_supplier::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List suppliers in scope", body = dto_supplier::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_supplier::PaginatedOutput),
    ),
    tag = "Supplier",
)]
pub async fn get_all_suppliers(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_supplier::QueryParams>,
) -> Response {
    match SupplierService::list(&state.db, &user, &params).await {
        Ok((suppliers, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_supplier::PaginatedOutput {
                status: "success".to_string(),
                data: suppliers,
                pagination: dto_supplier::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get suppliers failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET SUPPLIER BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/supplier/{id}",
    params(("id" = i32, Path, description = "Supplier ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Supplier retrieved successfully", body = dto_supplier::ResponseSupplierOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Supplier not found", body = dto_supplier::ResponseSupplierOutput),
        (status = 500, description = "Internal server error", body = dto_supplier::ResponseSupplierOutput),
    ),
    tag = "Supplier",
)]
pub async fn get_supplier_by_id(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match SupplierService::get_by_id(&state.db, &user, id).await {
        Ok(supplier) => (
            StatusCode::OK,
            Json(dto_supplier::ResponseSupplierOutput {
                status: "success".to_string(),
                message: "Supplier retrieved successfully".to_string(),
                supplier: Some(supplier),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get supplier by ID failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE SUPPLIER ====================

#[utoipa::path(
    put,
    path = "/api/web/supplier/{id}",
    params(("id" = i32, Path, description = "Supplier ID")),
    request_body = dto_supplier::UpdateSupplierDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Supplier updated successfully", body = dto_supplier::ResponseSupplierOutput),
        (status = 400, description = "Validation error", body = dto_supplier::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Supplier not found", body = dto_supplier::ResponseOutput),
        (status = 409, description = "Supplier code already used", body = dto_supplier::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_supplier::ResponseOutput),
    ),
    tag = "Supplier",
)]
pub async fn update_supplier(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(payload): Json<dto_supplier::UpdateSupplierDto>,
) -> Response {
    let store_id = header_store_id(&headers);

    match SupplierService::update(&state.db, &user, store_id, id, &payload).await {
        Ok(supplier) => (
            StatusCode::OK,
            Json(dto_supplier::ResponseSupplierOutput {
                status: "success".to_string(),
                message: "Supplier updated successfully".to_string(),
                supplier: Some(supplier),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update supplier failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE SUPPLIER ====================

#[utoipa::path(
    delete,
    path = "/api/web/supplier/{id}",
    params(("id" = i32, Path, description = "Supplier ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Supplier deleted successfully", body = dto_supplier::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Supplier not found", body = dto_supplier::ResponseOutput),
        (status = 409, description = "Supplier still referenced", body = dto_supplier::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_supplier::ResponseOutput),
    ),
    tag = "Supplier",
)]
pub async fn delete_supplier(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Response {
    let store_id = header_store_id(&headers);

    match SupplierService::delete(&state.db, &user, store_id, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_supplier::ResponseOutput {
                status: "success".to_string(),
                message: "Supplier deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete supplier failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== SUPPLIER SUMMARY ====================

#[utoipa::path(
    get,
    path = "/api/web/supplier/summary",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Supplier counts for the current owner scope", body = dto_supplier::SupplierSummaryOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Supplier",
)]
pub async fn get_supplier_summary(user: AuthUser, State(state): State<AppState>) -> Response {
    match SupplierService::summary(&state.db, &user).await {
        Ok(summary) => (
            StatusCode::OK,
            Json(dto_supplier::SupplierSummaryOutput {
                status: "success".to_string(),
                data: summary,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get supplier summary failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

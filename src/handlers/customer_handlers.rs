use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_customer,
    handlers::api_error::ServiceError, services::customer_service::CustomerService,
};

// ==================== CREATE CUSTOMER ====================

#[utoipa::path(
    post,
    path = "/api/web/customer",
    request_body = dto_customer::CreateCustomerDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Customer created successfully", body = dto_customer::ResponseOutput),
        (status = 400, description = "Validation error", body = dto_customer::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_customer::ResponseOutput),
    ),
    tag = "Customer",
)]
pub async fn create_customer(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_customer::CreateCustomerDto>,
) -> Response {
    match CustomerService::create(&state.db, &user, &payload).await {
        Ok(()) => (
            StatusCode::CREATED,
            Json(dto_customer::ResponseOutput {
                status: "success".to_string(),
                message: "Customer created successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create customer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE CUSTOMER ====================

#[utoipa::path(
    put,
    path = "/api/web/customer/{id}",
    params(("id" = i32, Path, description = "Customer ID")),
    request_body = dto_customer::UpdateCustomerDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Customer updated successfully", body = dto_customer::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_customer::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Customer not found", body = dto_customer::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_customer::ResponseUpdateOutput),
    ),
    tag = "Customer",
)]
pub async fn update_customer(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_customer::UpdateCustomerDto>,
) -> Response {
    match CustomerService::update(&state.db, &user, id, &payload).await {
        Ok(customer) => (
            StatusCode::OK,
            Json(dto_customer::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Customer updated successfully".to_string(),
                customer: Some(customer),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update customer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE CUSTOMER ====================

#[utoipa::path(
    delete,
    path = "/api/web/customer/{id}",
    params(("id" = i32, Path, description = "Customer ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Customer deleted successfully", body = dto_customer::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Customer not found", body = dto_customer::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_customer::ResponseOutput),
    ),
    tag = "Customer",
)]
pub async fn delete_customer(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match CustomerService::delete(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_customer::ResponseOutput {
                status: "success".to_string(),
                message: "Customer deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete customer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET ALL CUSTOMERS ====================

#[utoipa::path(
    get,
    path = "/api/web/customer",
    params(dto_customer::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List all customers", body = dto_customer::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_customer::PaginatedOutput),
    ),
    tag = "Customer",
)]
pub async fn get_all_customers(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_customer::QueryParams>,
) -> Response {
    match CustomerService::list(&state.db, &user, &params).await {
        Ok((customers, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_customer::PaginatedOutput {
                status: "success".to_string(),
                data: customers,
                pagination: dto_customer::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get customers failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET CUSTOMER BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/customer/{id}",
    params(("id" = i32, Path, description = "Customer ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Customer detail", body = dto_customer::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Customer not found", body = dto_customer::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_customer::ResponseUpdateOutput),
    ),
    tag = "Customer",
)]
pub async fn get_customer_by_id(
    user: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match CustomerService::get_by_id(&state.db, &user, id).await {
        Ok(customer) => (
            StatusCode::OK,
            Json(dto_customer::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Customer retrieved successfully".to_string(),
                customer: Some(customer),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get customer failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

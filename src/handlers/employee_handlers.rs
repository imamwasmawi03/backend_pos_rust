use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser, dtos::dto_app_state::AppState, dtos::dto_employee,
    handlers::api_error::ServiceError, services::employee_service::EmployeeService,
};

// ==================== CREATE EMPLOYEE ====================

#[utoipa::path(
    post,
    path = "/api/web/employee",
    request_body = dto_employee::CreateEmployeeDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Employee created successfully", body = dto_employee::ResponseOutput),
        (status = 400, description = "Validation error", body = dto_employee::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 409, description = "Email already used", body = dto_employee::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_employee::ResponseOutput),
    ),
    tag = "Employee",
)]
pub async fn create_employee(
    user: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_employee::CreateEmployeeDto>,
) -> Response {
    // Akun login karyawan dibuat service dari email + password yang dikirim.
    match EmployeeService::create(&state.db, &user, &payload).await {
        Ok(()) => (
            StatusCode::CREATED,
            Json(dto_employee::ResponseOutput {
                status: "success".to_string(),
                message: "Employee created successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create employee failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE EMPLOYEE ====================

#[utoipa::path(
    put,
    path = "/api/web/employee/{id}",
    params(("id" = i64, Path, description = "Employee ID")),
    request_body = dto_employee::UpdateEmployeeDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Employee updated successfully", body = dto_employee::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_employee::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Employee not found", body = dto_employee::ResponseUpdateOutput),
        (status = 409, description = "Email already used", body = dto_employee::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_employee::ResponseUpdateOutput),
    ),
    tag = "Employee",
)]
pub async fn update_employee(
    user: AuthUser,
    Path(id): Path<i64>,
    State(state): State<AppState>,
    Json(payload): Json<dto_employee::UpdateEmployeeDto>,
) -> Response {
    match EmployeeService::update(&state.db, &user, id, &payload).await {
        Ok(employee) => (
            StatusCode::OK,
            Json(dto_employee::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Employee updated successfully".to_string(),
                employee: Some(employee),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update employee failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE EMPLOYEE STORE ROLE ====================

#[utoipa::path(
    put,
    path = "/api/web/employee/{employee_id}/store/{store_id}",
    params(
        ("employee_id" = i64, Path, description = "Employee ID"),
        ("store_id" = i64, Path, description = "Store ID")
    ),
    request_body = dto_employee::UpdateStoreEmployeeDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Employee store assignment updated", body = dto_employee::ResponseOutput),
        (status = 400, description = "Validation error", body = dto_employee::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Employee store assignment not found", body = dto_employee::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_employee::ResponseOutput),
    ),
    tag = "Employee",
)]
pub async fn update_store_employee(
    user: AuthUser,
    Path((employee_id, store_id)): Path<(i64, i64)>,
    State(state): State<AppState>,
    Json(payload): Json<dto_employee::UpdateStoreEmployeeDto>,
) -> Response {
    match EmployeeService::update_store_employee(&state.db, &user, employee_id, store_id, &payload)
        .await
    {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_employee::ResponseOutput {
                status: "success".to_string(),
                message: "Employee store assignment updated successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update employee store assignment failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE EMPLOYEE ====================

#[utoipa::path(
    delete,
    path = "/api/web/employee/{id}",
    params(("id" = i64, Path, description = "Employee ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Employee deleted successfully", body = dto_employee::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Employee not found", body = dto_employee::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_employee::ResponseOutput),
    ),
    tag = "Employee",
)]
pub async fn delete_employee(
    user: AuthUser,
    Path(id): Path<i64>,
    State(state): State<AppState>,
) -> Response {
    match EmployeeService::delete(&state.db, &user, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_employee::ResponseOutput {
                status: "success".to_string(),
                message: "Employee deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete employee failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET ALL EMPLOYEES ====================

#[utoipa::path(
    get,
    path = "/api/web/employee",
    params(dto_employee::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List all employees", body = dto_employee::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 500, description = "Internal server error", body = dto_employee::PaginatedOutput),
    ),
    tag = "Employee",
)]
pub async fn get_all_employees(
    user: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_employee::QueryParams>,
) -> Response {
    match EmployeeService::list(&state.db, &user, &params).await {
        Ok((employees, total_items, total_pages)) => (
            StatusCode::OK,
            Json(dto_employee::PaginatedOutput {
                status: "success".to_string(),
                data: employees,
                pagination: dto_employee::PaginationMeta {
                    current_page: params.page.max(1),
                    page_size: params.page_size.clamp(1, 100),
                    total_items,
                    total_pages,
                },
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get employees failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== GET EMPLOYEE BY ID ====================

#[utoipa::path(
    get,
    path = "/api/web/employee/{id}",
    params(("id" = i64, Path, description = "Employee ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Employee retrieved successfully", body = dto_employee::ResponseUpdateOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Employee not found", body = dto_employee::ResponseUpdateOutput),
        (status = 500, description = "Internal server error", body = dto_employee::ResponseUpdateOutput),
    ),
    tag = "Employee",
)]
pub async fn get_employee_by_id(
    user: AuthUser,
    Path(id): Path<i64>,
    State(state): State<AppState>,
) -> Response {
    match EmployeeService::get_by_id(&state.db, &user, id, None).await {
        Ok(employee) => (
            StatusCode::OK,
            Json(dto_employee::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Employee retrieved successfully".to_string(),
                employee: Some(employee),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get employee by ID failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

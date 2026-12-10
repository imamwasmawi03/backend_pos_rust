use axum::{
    extract::{Json, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{
    auth::AuthUser,
    dtos::{dto_app_state::AppState, dto_daily_task},
    handlers::api_error::ServiceError,
    services::daily_task_service::DailyTaskService,
};

// ==================== GET ALL ====================

#[utoipa::path(
    get,
    path = "/api/web/daily-task",
    params(dto_daily_task::QueryParams),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Tasks retrieved successfully", body = dto_daily_task::PaginatedOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 500, description = "Internal server error", body = dto_daily_task::ResponseOutput),
    ),
    tag = "Daily Task",
)]
pub async fn get_all_daily_tasks(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(params): Query<dto_daily_task::QueryParams>,
) -> Response {
    match DailyTaskService::list(&state.db, &auth, &params).await {
        Ok((data, pagination)) => (
            StatusCode::OK,
            Json(dto_daily_task::PaginatedOutput {
                status: "success".to_string(),
                data,
                pagination,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Get daily tasks failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== CREATE ====================

#[utoipa::path(
    post,
    path = "/api/web/daily-task",
    request_body = dto_daily_task::CreateDailyTaskDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Task created successfully", body = dto_daily_task::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_daily_task::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Assignee not found", body = dto_daily_task::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_daily_task::ResponseOutput),
    ),
    tag = "Daily Task",
)]
pub async fn create_daily_task(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<dto_daily_task::CreateDailyTaskDto>,
) -> Response {
    match DailyTaskService::create(&state.db, &auth, &payload).await {
        Ok(task) => (
            StatusCode::CREATED,
            Json(dto_daily_task::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Task created successfully".to_string(),
                task: Some(task),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Create daily task failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE ====================

#[utoipa::path(
    put,
    path = "/api/web/daily-task/{id}",
    params(("id" = i32, Path, description = "Task ID")),
    request_body = dto_daily_task::UpdateDailyTaskDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Task updated successfully", body = dto_daily_task::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_daily_task::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Task not found", body = dto_daily_task::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_daily_task::ResponseOutput),
    ),
    tag = "Daily Task",
)]
pub async fn update_daily_task(
    auth: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_daily_task::UpdateDailyTaskDto>,
) -> Response {
    match DailyTaskService::update(&state.db, &auth, id, &payload).await {
        Ok(task) => (
            StatusCode::OK,
            Json(dto_daily_task::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Task updated successfully".to_string(),
                task: Some(task),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update daily task failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== UPDATE STATUS ====================

#[utoipa::path(
    patch,
    path = "/api/web/daily-task/{id}/status",
    params(("id" = i32, Path, description = "Task ID")),
    request_body = dto_daily_task::UpdateDailyTaskStatusDto,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Task status updated", body = dto_daily_task::ResponseUpdateOutput),
        (status = 400, description = "Validation error", body = dto_daily_task::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Task not found", body = dto_daily_task::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_daily_task::ResponseOutput),
    ),
    tag = "Daily Task",
)]
pub async fn update_daily_task_status(
    auth: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
    Json(payload): Json<dto_daily_task::UpdateDailyTaskStatusDto>,
) -> Response {
    match DailyTaskService::update_status(&state.db, &auth, id, &payload).await {
        Ok(task) => (
            StatusCode::OK,
            Json(dto_daily_task::ResponseUpdateOutput {
                status: "success".to_string(),
                message: "Task status updated successfully".to_string(),
                task: Some(task),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Update daily task status failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

// ==================== DELETE ====================

#[utoipa::path(
    delete,
    path = "/api/web/daily-task/{id}",
    params(("id" = i32, Path, description = "Task ID")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Task deleted successfully", body = dto_daily_task::ResponseOutput),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Task not found", body = dto_daily_task::ResponseOutput),
        (status = 500, description = "Internal server error", body = dto_daily_task::ResponseOutput),
    ),
    tag = "Daily Task",
)]
pub async fn delete_daily_task(
    auth: AuthUser,
    Path(id): Path<i32>,
    State(state): State<AppState>,
) -> Response {
    match DailyTaskService::delete(&state.db, &auth, id).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto_daily_task::ResponseOutput {
                status: "success".to_string(),
                message: "Task deleted successfully".to_string(),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Delete daily task failed: {:?}", e);
            e.to_app_error().into_response()
        }
    }
}

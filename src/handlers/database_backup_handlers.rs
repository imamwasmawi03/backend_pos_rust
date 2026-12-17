use axum::{
    body::Body,
    extract::Path,
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use tokio_util::io::ReaderStream;

use crate::{
    auth::AuthUser,
    dtos::dto_database_backup as dto,
    handlers::api_error::ServiceError,
    handlers::super_admin_handlers::require_super_admin,
    services::database_backup_service::{DatabaseBackupError, DatabaseBackupService},
};

fn error_response(error: DatabaseBackupError) -> Response {
    tracing::error!("Database backup request failed: {:?}", error);
    error.to_app_error().into_response()
}

// ==================== CREATE ====================

#[utoipa::path(
    post,
    path = "/api/web/super-admin/database-backups",
    security(("bearer_auth" = [])),
    responses(
        (status = 201, description = "Backup database berhasil dibuat", body = dto::ResponseBackup),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 409, description = "Proses backup lain sedang berjalan"),
        (status = 503, description = "pg_dump tidak tersedia"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Database Backup",
)]
pub async fn create_backup(user: AuthUser) -> Response {
    if let Err(error) = require_super_admin(&user) {
        return error.into_response();
    }

    match DatabaseBackupService::create_backup(&user).await {
        Ok(data) => (
            StatusCode::CREATED,
            Json(dto::ResponseBackup {
                status: "success".to_string(),
                message: "Backup database berhasil dibuat".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

// ==================== LIST ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/database-backups",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Daftar berkas backup database", body = dto::ResponseBackupList),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Database Backup",
)]
pub async fn list_backups(user: AuthUser) -> Response {
    if let Err(error) = require_super_admin(&user) {
        return error.into_response();
    }

    match DatabaseBackupService::list_backups().await {
        Ok(data) => (
            StatusCode::OK,
            Json(dto::ResponseBackupList {
                status: "success".to_string(),
                message: "Daftar backup database berhasil diambil".to_string(),
                data,
            }),
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

// ==================== DOWNLOAD ====================

#[utoipa::path(
    get,
    path = "/api/web/super-admin/database-backups/{file_name}",
    params(("file_name" = String, Path, description = "Nama berkas backup")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Berkas backup database (application/octet-stream)"),
        (status = 400, description = "Nama berkas tidak valid"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Berkas backup tidak ditemukan"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Database Backup",
)]
pub async fn download_backup(user: AuthUser, Path(file_name): Path<String>) -> Response {
    if let Err(error) = require_super_admin(&user) {
        return error.into_response();
    }

    match DatabaseBackupService::open_backup(&file_name).await {
        Ok((file, item)) => {
            let content_disposition = match HeaderValue::from_str(&format!(
                "attachment; filename=\"{}\"",
                item.file_name
            )) {
                Ok(value) => value,
                Err(_) => {
                    return error_response(DatabaseBackupError::Internal(
                        "Nama berkas backup tidak dapat dipakai".to_string(),
                    ));
                }
            };

            let content_length = match HeaderValue::from_str(&item.size_bytes.to_string()) {
                Ok(value) => value,
                Err(_) => {
                    return error_response(DatabaseBackupError::Internal(
                        "Ukuran berkas backup tidak valid".to_string(),
                    ));
                }
            };

            let mut response = Response::new(Body::from_stream(ReaderStream::new(file)));
            *response.status_mut() = StatusCode::OK;
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            );
            response
                .headers_mut()
                .insert(header::CONTENT_DISPOSITION, content_disposition);
            response
                .headers_mut()
                .insert(header::CONTENT_LENGTH, content_length);

            tracing::info!(
                actor_id = user.id,
                actor_email = %user.email,
                file_name = %item.file_name,
                "Database backup downloaded"
            );

            response
        }
        Err(error) => error_response(error),
    }
}

// ==================== DELETE ====================

#[utoipa::path(
    delete,
    path = "/api/web/super-admin/database-backups/{file_name}",
    params(("file_name" = String, Path, description = "Nama berkas backup")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Berkas backup berhasil dihapus", body = dto::ResponseBackupDeleted),
        (status = 400, description = "Nama berkas tidak valid"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Hanya SUPER_ADMIN"),
        (status = 404, description = "Berkas backup tidak ditemukan"),
        (status = 500, description = "Internal server error"),
    ),
    tag = "Database Backup",
)]
pub async fn delete_backup(user: AuthUser, Path(file_name): Path<String>) -> Response {
    if let Err(error) = require_super_admin(&user) {
        return error.into_response();
    }

    match DatabaseBackupService::delete_backup(&user, &file_name).await {
        Ok(()) => (
            StatusCode::OK,
            Json(dto::ResponseBackupDeleted {
                status: "success".to_string(),
                message: "Berkas backup berhasil dihapus".to_string(),
                file_name,
            }),
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

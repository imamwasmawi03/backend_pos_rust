//! Model error API tunggal.
//!
//! Semua error yang keluar ke klien memakai bentuk yang sama:
//!
//! ```json
//! { "status": "error", "message": "..." }
//! ```
//!
//! Detail internal (SQL, credential, dsb.) hanya ditulis ke log,
//! tidak pernah dikirim ke klien.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::ValidationErrors;

/// Body error standar.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ErrorBody {
    pub status: String,
    pub message: String,
}

/// Jenis error aplikasi yang dipetakan konsisten ke HTTP status.
#[derive(Debug, Clone)]
pub enum AppError {
    /// Input tidak valid (400).
    Validation(String),
    /// Belum terautentikasi (401).
    Unauthorized(String),
    /// Terautentikasi tapi tidak punya izin (403).
    Forbidden(String),
    /// Data tidak ditemukan (404).
    NotFound(String),
    /// Konflik state / unique constraint (409).
    Conflict(String),
    /// Terlalu banyak request (429).
    TooManyRequests(String),
    /// Service tidak tersedia / overload (503).
    Unavailable(String),
    /// Error internal; pesan asli hanya di-log (500).
    Internal(String),
}

impl AppError {
    pub fn status(&self) -> StatusCode {
        match self {
            AppError::Validation(_) => StatusCode::BAD_REQUEST,
            AppError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            AppError::Forbidden(_) => StatusCode::FORBIDDEN,
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::TooManyRequests(_) => StatusCode::TOO_MANY_REQUESTS,
            AppError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// Pesan yang aman ditampilkan ke klien.
    pub fn message(&self) -> String {
        match self {
            AppError::Internal(_) => "Internal server error".to_string(),
            other => other.detail(),
        }
    }

    /// Pesan lengkap (dipakai internal/log).
    pub fn detail(&self) -> String {
        match self {
            AppError::Validation(m)
            | AppError::Unauthorized(m)
            | AppError::Forbidden(m)
            | AppError::NotFound(m)
            | AppError::Conflict(m)
            | AppError::TooManyRequests(m)
            | AppError::Unavailable(m)
            | AppError::Internal(m) => m.clone(),
        }
    }

    pub fn internal(context: impl std::fmt::Display, e: impl std::fmt::Display) -> Self {
        tracing::error!("[internal] {}: {}", context, e);
        AppError::Internal(e.to_string())
    }

    pub fn internal_msg(message: impl Into<String>) -> Self {
        AppError::Internal(message.into())
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.detail())
    }
}

impl std::error::Error for AppError {}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();

        // Detail internal hanya ke log; klien menerima pesan generik.
        if matches!(self, AppError::Internal(_)) {
            tracing::error!("[api-error] 500: {}", self.detail());
        }

        (
            status,
            Json(ErrorBody {
                status: "error".to_string(),
                message: self.message(),
            }),
        )
            .into_response()
    }
}

impl From<ValidationErrors> for AppError {
    fn from(errors: ValidationErrors) -> Self {
        AppError::Validation(format!("Validasi gagal: {:?}", errors))
    }
}

impl From<sea_orm::DbErr> for AppError {
    fn from(err: sea_orm::DbErr) -> Self {
        AppError::internal("database", err)
    }
}

impl From<String> for AppError {
    fn from(err: String) -> Self {
        AppError::internal_msg(err)
    }
}

impl From<&str> for AppError {
    fn from(err: &str) -> Self {
        AppError::internal_msg(err.to_string())
    }
}

/// Pemetaan error yang sudah dipakai service per fitur
/// (`XError::Validation/NotFound/Forbidden/Conflict/Internal`)
/// agar tidak perlu menulis `status_from` di setiap handler.
pub trait ServiceError: std::fmt::Debug {
    fn kind(&self) -> ErrorKind;

    fn detail(&self) -> String;

    /// Konversi ke [`AppError`]. Default hanya butuh [`ServiceError::kind`].
    fn into_app_error(self) -> AppError
    where
        Self: Sized,
    {
        let detail = self.detail();
        match self.kind() {
            ErrorKind::Validation => AppError::Validation(detail),
            ErrorKind::Unauthorized => AppError::Unauthorized(detail),
            ErrorKind::Forbidden => AppError::Forbidden(detail),
            ErrorKind::NotFound => AppError::NotFound(detail),
            ErrorKind::Conflict => AppError::Conflict(detail),
            ErrorKind::Unavailable => AppError::Unavailable(detail),
            ErrorKind::Internal => AppError::Internal(detail),
        }
    }

    fn to_app_error(&self) -> AppError {
        let detail = self.detail();
        match self.kind() {
            ErrorKind::Validation => AppError::Validation(detail),
            ErrorKind::Unauthorized => AppError::Unauthorized(detail),
            ErrorKind::Forbidden => AppError::Forbidden(detail),
            ErrorKind::NotFound => AppError::NotFound(detail),
            ErrorKind::Conflict => AppError::Conflict(detail),
            ErrorKind::Unavailable => AppError::Unavailable(detail),
            ErrorKind::Internal => AppError::Internal(detail),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Validation,
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict,
    Unavailable,
    Internal,
}

/// Macro pembantu untuk mendefinisikan enum error fitur secara seragam
/// sekaligus mengimplementasikan [`ServiceError`].
///
/// ```ignore
/// feature_error! {
///     pub enum StoreError {
///         Validation,
///         NotFound,
///         Conflict,
///         Forbidden,
///         Internal,
///     }
/// }
/// ```
#[macro_export]
macro_rules! feature_error {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($variant:ident),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug)]
        pub enum $name {
            $($variant(String)),*
        }

        impl $name {
            /// Pesan lengkap (dipakai untuk log / response non-internal).
            pub fn message(&self) -> String {
                match self {
                    $(
                        $name::$variant(m) => m.clone(),
                    )*
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}", self.message())
            }
        }

        impl $crate::handlers::api_error::ServiceError for $name {
            fn kind(&self) -> $crate::handlers::api_error::ErrorKind {
                match self {
                    $(
                        $name::$variant(_) => $crate::handlers::api_error::ErrorKind::$variant,
                    )*
                }
            }

            fn detail(&self) -> String {
                self.message()
            }
        }

        // Validasi payload DTO otomatis menjadi varian `Validation`.
        //
        // Catatan: semua enum yang dibuat lewat makro ini wajib memiliki
        // varian `Validation` (lihat `feature_error!`), karena service yang
        // memakai `payload.validate()?` membutuhkannya.
        impl From<validator::ValidationErrors> for $name {
            fn from(errors: validator::ValidationErrors) -> Self {
                $name::Validation(format!("Validasi gagal: {:?}", errors))
            }
        }
    };
}

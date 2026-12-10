use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// Error middleware (auth/role/api-key). Status code tetap dipakai,
/// tetapi body mengikuti format error standar:
/// `{ "status": "error", "message": "..." }` plus metadata opsional.
#[derive(Debug)]
pub struct APIError {
    pub message: String,
    pub status_code: StatusCode,
    pub error_code: Option<i8>,
}

impl APIError {
    pub fn new(
        status_code: StatusCode,
        message: impl Into<String>,
        error_code: Option<i8>,
    ) -> Self {
        Self {
            message: message.into(),
            status_code,
            error_code,
        }
    }
}

impl IntoResponse for APIError {
    fn into_response(self) -> Response {
        (
            self.status_code,
            Json(json!({
                "status": "error",
                "message": self.message,
                "error_code": self.error_code,
            })),
        )
            .into_response()
    }
}

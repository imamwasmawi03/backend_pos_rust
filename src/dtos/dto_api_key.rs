use serde::{Deserialize, Serialize};
use utoipa::IntoParams;
use utoipa::ToSchema;
use validator::Validate;

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct CreateApiKeyDto {
    #[validate(length(min = 10, message = "API Key must be at least 10 characters"))]
    pub api_key_value: String,

    #[validate(length(min = 7, message = "IP Address must be valid"))]
    pub ip_address: String,

    #[validate(length(min = 1, message = "Status Active must be provided"))]
    pub status_active: String,
}

#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
pub struct UpdateApiKeyDto {
    #[validate(length(min = 10, message = "API Key must be at least 10 characters"))]
    pub api_key_value: String,

    #[validate(length(min = 7, message = "IP Address must be valid"))]
    pub ip_address: String,

    #[validate(length(min = 1, message = "Status Active must be provided"))]
    pub status_active: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ManageApiKey {
    pub id: i32,
    pub api_key_value: String,
    pub ip_address: String,
    pub status_active: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<ManageApiKey>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apikey: Option<ManageApiKey>,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    #[serde(default)]
    pub page: usize,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub order_by: String, // "api_key", "ip_address", "created_at", etc.
    #[serde(default)]
    pub order_direction: String, // "asc" or "desc"
}

fn default_page_size() -> usize {
    10
}

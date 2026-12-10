use serde::Deserialize;
use serde::Serialize;
use utoipa::{IntoParams, ToSchema};

// ==================== UPDATE PAYMENT METHOD DTO ====================

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdatePaymentMethodDto {
    /// Status aktif: true = aktif.
    pub is_active: bool,
}

// ==================== PAYMENT METHOD RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct PaymentMethod {
    pub id: i32,
    pub name: String,
    pub code: String,
    pub description: String,
    /// Status aktif untuk toko yang diminta: "Y" / "N".
    pub is_active: String,
}

// ==================== RESPONSE OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_method: Option<PaymentMethod>,
}

// ==================== PAGINATED OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<PaymentMethod>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub current_page: usize,
    pub page_size: usize,
    pub total_items: usize,
    pub total_pages: usize,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    #[serde(default)]
    pub search: String,

    #[serde(default)]
    pub order_by: String,

    #[serde(default)]
    pub order_direction: String,

    /// Hanya tampilkan metode pembayaran aktif (is_active = true).
    #[serde(default)]
    pub only_active: bool,

    /// Toko yang status aktifnya dipakai (wajib).
    pub store_id: i32,
}

// ==================== UPDATE QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct UpdateQueryParams {
    /// Toko yang status aktifnya diubah (wajib).
    pub store_id: i32,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

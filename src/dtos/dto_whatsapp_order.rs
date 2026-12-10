//! DTO order yang masuk lewat WhatsApp.
//!
//! Hanya order hasil percakapan WhatsApp yang dikembalikan di sini; order POS
//! biasa tetap memakai endpoint `/api/web/order`.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::dtos::dto_category::PaginationMeta;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = WhatsAppOrderItem)]
pub struct WhatsAppOrderItemData {
    pub id: i32,
    pub product_id: i32,
    pub product_name: String,
    #[schema(value_type = Option<String>)]
    pub price: Option<Decimal>,
    pub qty: i32,
    #[schema(value_type = Option<String>)]
    pub subtotal: Option<Decimal>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = WhatsAppOrder)]
pub struct WhatsAppOrderData {
    pub id: i32,
    pub order_id: i32,
    pub store_id: i32,
    pub session_id: i32,
    pub customer_id: Option<i32>,
    pub phone_number: String,
    pub push_name: Option<String>,
    pub order_number: String,
    pub status: String,
    pub payment_status: String,
    #[schema(value_type = Option<String>)]
    pub subtotal: Option<Decimal>,
    #[schema(value_type = Option<String>)]
    pub total: Option<Decimal>,
    pub items: Vec<WhatsAppOrderItemData>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct WhatsAppOrderQueryParams {
    #[serde(default = "default_page")]
    pub page: usize,

    #[serde(default = "default_page_size")]
    pub page_size: usize,

    #[serde(default)]
    pub search: String,

    /// PENDING | COMPLETED | CANCELLED
    #[serde(default)]
    pub status: String,

    /// Filter toko. Bila kosong, semua toko yang boleh diakses dipakai.
    pub store_id: Option<i32>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WhatsAppOrderListOutput {
    pub status: String,
    pub data: Vec<WhatsAppOrderData>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WhatsAppOrderResponse {
    pub status: String,
    pub message: String,
    pub data: WhatsAppOrderData,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WhatsAppOrderMessageOutput {
    pub status: String,
    pub message: String,
}

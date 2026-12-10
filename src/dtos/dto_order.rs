use sea_orm::prelude::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

// PaginationMeta dipakai bersama dengan category agar nama schema tidak bentrok.
pub use crate::dtos::dto_category::PaginationMeta;

// ==================== ORDER ITEM RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = WebOrderItem)]
pub struct OrderItem {
    pub id: i32,
    pub order_id: i32,
    pub product_id: i32,
    pub product_name: String,

    #[schema(value_type = Option<String>)]
    pub price: Option<Decimal>,

    pub qty: i32,

    #[schema(value_type = Option<String>)]
    pub subtotal: Option<Decimal>,

    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

// ==================== ORDER RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = WebOrder)]
pub struct Order {
    pub id: i32,
    pub user_id: i32,
    pub store_id: i32,
    pub order_number: String,
    pub status: String,

    #[schema(value_type = Option<String>)]
    pub subtotal: Option<Decimal>,

    #[schema(value_type = Option<String>)]
    pub shipping_cost: Option<Decimal>,

    #[schema(value_type = Option<String>)]
    pub discount: Option<Decimal>,

    pub discount_id: Option<i32>,
    pub discount_name: Option<String>,

    pub customer_id: Option<i32>,

    #[schema(value_type = Option<String>)]
    pub member_discount: Option<Decimal>,

    pub membership_tier_name: Option<String>,

    #[schema(value_type = Option<String>)]
    pub points_earned: Option<Decimal>,

    #[schema(value_type = Option<String>)]
    pub tax_amount: Option<Decimal>,

    #[schema(value_type = Option<String>)]
    pub service_charge: Option<Decimal>,

    #[schema(value_type = Option<String>)]
    pub total: Option<Decimal>,

    pub shipping_name: String,
    pub shipping_phone: String,
    pub shipping_address: String,
    pub payment_method_id: String,
    pub payment_status: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub items: Vec<OrderItem>,
}

// ==================== PAGINATION ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct OrderPaginatedOutput {
    pub status: String,
    pub data: Vec<Order>,
    pub pagination: PaginationMeta,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
#[into_params(parameter_in = Query)]
#[schema(as = WebOrderQueryParams)]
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

    /// ID toko untuk memfilter data
    pub store_id: Option<i32>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

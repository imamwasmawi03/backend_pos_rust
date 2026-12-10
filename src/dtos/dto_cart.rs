use rust_decimal::Decimal;
use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== REQUEST ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateCartDto {
    #[validate(range(min = 1))]
    pub store_id: i32,
    #[validate(range(min = 1))]
    pub user_id: i32,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct CartQueryParams {
    pub store_id: Option<i32>,
    pub user_id: Option<i32>,
    pub page: Option<u64>,
    pub page_size: Option<u64>,
}

/// Tambah produk ke cart. Jika produk sudah ada di cart, qty ditambahkan.
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct AddCartItemDto {
    #[validate(range(min = 1))]
    pub product_id: i32,
    #[validate(range(min = 1))]
    pub qty: i32,
    /// Harga satuan (opsional). Jika kosong, harga lama dipertahankan.
    #[schema(value_type = Option<f64>)]
    pub price: Option<Decimal>,
}

/// Ubah qty item di cart (qty baru, bukan penambahan).
#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateCartItemQtyDto {
    #[validate(range(min = 1))]
    pub qty: i32,
}

// ==================== DATA ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct Cart {
    pub id: i32,
    pub store_id: i32,
    pub user_id: i32,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub created_at: Option<DateTimeWithTimeZone>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub updated_at: Option<DateTimeWithTimeZone>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CartItem {
    pub id: i32,
    pub store_id: i32,
    pub cart_id: i32,
    pub product_id: i32,
    pub product_name: String,
    /// Gambar master product (opsional).
    pub image_url: Option<String>,
    pub qty: i32,
    #[schema(value_type = Option<f64>)]
    pub price: Option<Decimal>,
    /// qty x price
    #[schema(value_type = f64)]
    pub subtotal: Decimal,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub created_at: Option<DateTimeWithTimeZone>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub updated_at: Option<DateTimeWithTimeZone>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CartWithItems {
    pub cart: Cart,
    pub items: Vec<CartItem>,
    pub total_items: usize,
    pub total_qty: i32,
    #[schema(value_type = f64)]
    pub total_price: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub page: u64,
    pub page_size: u64,
    pub total_items: u64,
    pub total_pages: u64,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct CartResponse {
    pub status: String,
    pub message: String,
    pub data: Option<Cart>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CartListResponse {
    pub status: String,
    pub message: String,
    pub data: Vec<Cart>,
    pub pagination: PaginationMeta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CartDetailResponse {
    pub status: String,
    pub message: String,
    pub data: Option<CartWithItems>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CartItemResponse {
    pub status: String,
    pub message: String,
    pub data: Option<CartItem>,
}

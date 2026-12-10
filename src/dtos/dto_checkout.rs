use chrono::{DateTime, FixedOffset, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use validator::Validate;

use crate::dtos::dto_debt;

// =========================
// CHECKOUT REQUEST
// =========================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CheckoutDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    #[validate(range(min = 1, message = "user_id must be greater than 0"))]
    pub user_id: i32,

    #[validate(length(min = 1, message = "Shipping name is required"))]
    pub shipping_name: String,

    #[serde(default)]
    pub shipping_phone: String,

    #[serde(default)]
    pub shipping_address: String,

    #[validate(length(min = 1, message = "Payment method is required"))]
    pub payment_method_id: String,

    #[serde(default)]
    pub shipping_cost: Option<Decimal>,

    #[serde(default)]
    pub discount: Option<Decimal>,

    /// Diskon dari aturan toko. Bila diisi, backend menghitung `discount`
    /// sendiri dan mengabaikan nilai `discount` manual di atas.
    #[serde(default)]
    pub discount_id: Option<i32>,

    /// Pajak (PPN) yang dihitung frontend dari pengaturan toko.
    #[serde(default)]
    pub tax_amount: Option<Decimal>,

    /// Biaya layanan yang dihitung frontend dari pengaturan toko.
    #[serde(default)]
    pub service_charge: Option<Decimal>,

    /// Amount of cash received from the customer, if applicable.
    #[serde(default)]
    pub paid_amount: Option<Decimal>,

    /// Optional cart ID to identify the cart being checked out.
    pub cart_id: Option<i32>,

    /// Pelanggan yang terhubung ke transaksi. Bila pelanggan adalah member,
    /// backend otomatis menghitung diskon tier dan menambah poin.
    #[serde(default)]
    pub customer_id: Option<i32>,

    /// Point yang ingin ditukar (redeem). Hanya berlaku untuk member aktif.
    /// Backend memvalidasi saldo & minimum redeem; nilai yang tidak dikirim
    /// berarti tidak ada redeem. `use_all_points = true` memakai seluruh saldo
    /// yang memenuhi syarat.
    #[serde(default)]
    pub points_to_redeem: Option<Decimal>,

    #[serde(default)]
    pub use_all_points: Option<bool>,

    /// Tandai checkout sebagai hutang/kasbon pelanggan. Wajib `customer_id`.
    /// `paid_amount` diperlakukan sebagai DP (boleh 0); sisanya menjadi hutang
    /// dengan `order_id` tertaut ke transaksi ini.
    #[serde(default)]
    pub create_debt: Option<bool>,

    #[serde(default)]
    pub debt_due_date: Option<NaiveDate>,

    /// Rencana jumlah cicilan (opsional, informasi).
    #[serde(default)]
    pub debt_installment_count: Option<i32>,

    /// Rencana nominal per cicilan (opsional, informasi).
    #[serde(default)]
    pub debt_installment_amount: Option<Decimal>,

    #[serde(default)]
    pub debt_note: Option<String>,
}

// =========================
// CHECKOUT ITEM REQUEST
// =========================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CheckoutItemDto {
    #[validate(range(min = 1, message = "product_id must be greater than 0"))]
    pub product_id: i32,

    #[validate(range(min = 1, message = "qty must be at least 1"))]
    pub qty: i32,
}

// =========================
// ORDER
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct Order {
    pub id: i32,
    pub user_id: i32,
    pub store_id: i32,
    pub order_number: String,
    pub status: String,
    pub subtotal: Option<Decimal>,
    pub shipping_cost: Option<Decimal>,
    pub discount: Option<Decimal>,
    pub discount_id: Option<i32>,
    pub discount_name: Option<String>,

    pub customer_id: Option<i32>,
    #[schema(value_type = Option<String>)]
    pub member_discount: Option<Decimal>,
    pub membership_tier_name: Option<String>,
    #[schema(value_type = Option<String>)]
    pub points_earned: Option<Decimal>,
    /// Point yang ditukar pada transaksi ini.
    #[schema(value_type = Option<String>)]
    pub points_redeemed: Option<Decimal>,
    /// Potongan rupiah dari penukaran point.
    #[schema(value_type = Option<String>)]
    pub redeem_discount: Option<Decimal>,
    /// Saldo point member setelah transaksi (bila ada member).
    #[schema(value_type = Option<String>)]
    pub points_balance: Option<Decimal>,

    #[schema(value_type = Option<String>)]
    pub tax_amount: Option<Decimal>,
    #[schema(value_type = Option<String>)]
    pub service_charge: Option<Decimal>,
    pub total: Option<Decimal>,
    pub shipping_name: String,
    pub shipping_phone: String,
    pub shipping_address: String,
    pub payment_method_id: String,
    pub payment_status: String,
    pub created_at: Option<DateTime<FixedOffset>>,
    pub updated_at: Option<DateTime<FixedOffset>>,
}

// =========================
// ORDER ITEM
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct OrderItem {
    pub id: i32,
    pub order_id: i32,
    pub product_id: i32,
    pub product_name: String,
    pub price: Option<Decimal>,
    pub qty: i32,
    pub subtotal: Option<Decimal>,
    /// Nominal diskon produk/grup untuk baris ini (informasi).
    #[schema(value_type = Option<String>)]
    pub discount_amount: Option<Decimal>,
    pub discount_id: Option<i32>,
    pub discount_name: Option<String>,
    pub created_at: Option<DateTime<FixedOffset>>,
    pub updated_at: Option<DateTime<FixedOffset>>,
}

// =========================
// PAYMENT
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct Payment {
    pub id: i32,
    pub order_id: i32,
    pub payment_method_id: String,
    pub amount: Option<Decimal>,
    pub paid_amount: Option<Decimal>,
    pub change_amount: Option<Decimal>,
    pub reference_number: String,
    pub status: String,
    pub paid_at: Option<DateTime<FixedOffset>>,
    pub created_by: i32,
    pub created_at: Option<DateTime<FixedOffset>>,
    pub updated_at: Option<DateTime<FixedOffset>>,
}

// =========================
// CHECKOUT DETAIL
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckoutDetail {
    pub order: Order,
    pub items: Vec<OrderItem>,
    pub payment: Option<Payment>,

    /// Hutang yang dibuat otomatis bila checkout memakai mode hutang/kasbon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debt: Option<dto_debt::Debt>,
}

// =========================
// CHECKOUT RESPONSE
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckoutResponse {
    pub status: String,
    pub message: String,
    pub data: Option<CheckoutDetail>,
}

// =========================
// ORDER RESPONSE
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct OrderResponse {
    pub status: String,
    pub message: String,
    pub data: Option<Order>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrderDetailResponse {
    pub status: String,
    pub message: String,
    pub data: Option<CheckoutDetail>,
}

// =========================
// ORDER LIST RESPONSE
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct OrderListResponse {
    pub status: String,
    pub message: String,
    pub data: Vec<Order>,
    pub pagination: PaginationMeta,
}

// =========================
// PAYMENT RESPONSE
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct PaymentResponse {
    pub status: String,
    pub message: String,
    pub data: Option<Payment>,
}

// =========================
// PAGINATION
// =========================

#[derive(Debug, Serialize, ToSchema)]
pub struct PaginationMeta {
    pub page: u64,
    pub page_size: u64,
    pub total_items: u64,
    pub total_pages: u64,
}

// =========================
// ORDER QUERY PARAMS
// =========================

#[derive(Debug, Deserialize, ToSchema)]
pub struct OrderQueryParams {
    pub page: Option<u64>,
    pub page_size: Option<u64>,
    pub store_id: Option<i32>,
    pub user_id: Option<i32>,
    pub status: Option<String>,
    pub payment_status: Option<String>,
    pub search: Option<String>,
}

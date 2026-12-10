use chrono::{DateTime, FixedOffset};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

// ==================== GROUP INPUT / OUTPUT ====================

/// Anggota grup diskon: produk langsung atau kategori (yang diperlakukan
/// sebagai grup produk).
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct DiscountGroupItemDto {
    /// "PRODUCT" atau "CATEGORY"
    pub item_type: String,
    pub product_id: Option<i32>,
    pub category_id: Option<i32>,
}

/// Definisi grup produk yang ikut kena diskon (`scope = "GROUP"`).
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, Validate)]
pub struct DiscountGroupDto {
    #[validate(length(
        min = 1,
        max = 100,
        message = "Group name must be between 1 and 100 characters"
    ))]
    pub name: String,
    #[serde(default)]
    pub items: Vec<DiscountGroupItemDto>,
}

// ==================== CREATE ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateDiscountDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    #[validate(length(
        min = 1,
        max = 100,
        message = "Discount name must be between 1 and 100 characters"
    ))]
    pub name: String,

    /// "ORDER" (total belanja), "PRODUCT" (satu produk), atau "GROUP" (grup produk).
    /// Bila kosong dianggap "ORDER".
    #[serde(default)]
    pub scope: Option<String>,

    /// Produk sasaran untuk `scope = "PRODUCT"`.
    #[serde(default)]
    pub product_id: Option<i32>,

    /// Grup produk untuk `scope = "GROUP"`.
    #[serde(default)]
    #[validate(nested)]
    pub groups: Vec<DiscountGroupDto>,

    /// "PERCENTAGE" atau "FIXED"
    pub discount_type: String,

    /// Persen (0-100) untuk PERCENTAGE, nominal rupiah untuk FIXED.
    pub value: Decimal,

    #[serde(default)]
    pub min_purchase: Option<Decimal>,

    /// Batas maksimal potongan (hanya untuk PERCENTAGE).
    #[serde(default)]
    pub max_discount: Option<Decimal>,

    #[serde(default)]
    pub start_date: Option<DateTime<FixedOffset>>,

    #[serde(default)]
    pub end_date: Option<DateTime<FixedOffset>>,

    #[serde(default)]
    pub is_active: Option<bool>,
}

// ==================== UPDATE ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateDiscountDto {
    #[validate(length(
        min = 1,
        max = 100,
        message = "Discount name must be between 1 and 100 characters"
    ))]
    pub name: String,

    /// "ORDER", "PRODUCT", atau "GROUP". Bila kosong mempertahankan cakupan lama.
    #[serde(default)]
    pub scope: Option<String>,

    #[serde(default)]
    pub product_id: Option<i32>,

    /// Bila `Some`, seluruh grup diskon diganti dengan daftar ini.
    /// Bila `None`, grup lama dipertahankan.
    #[serde(default)]
    #[validate(nested)]
    pub groups: Option<Vec<DiscountGroupDto>>,

    /// "PERCENTAGE" atau "FIXED"
    pub discount_type: String,

    pub value: Decimal,

    #[serde(default)]
    pub min_purchase: Option<Decimal>,

    #[serde(default)]
    pub max_discount: Option<Decimal>,

    #[serde(default)]
    pub start_date: Option<DateTime<FixedOffset>>,

    #[serde(default)]
    pub end_date: Option<DateTime<FixedOffset>>,

    pub is_active: bool,
}

// ==================== UPDATE ACTIVE ONLY ====================

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateDiscountActiveDto {
    pub is_active: bool,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Discount)]
pub struct Discount {
    pub id: i32,
    pub store_id: i32,
    pub name: String,
    /// "ORDER", "PRODUCT", atau "GROUP"
    pub scope: String,
    pub product_id: Option<i32>,
    pub discount_type: String,
    #[schema(value_type = String)]
    pub value: Decimal,
    #[schema(value_type = String)]
    pub min_purchase: Decimal,
    #[schema(value_type = Option<String>)]
    pub max_discount: Option<Decimal>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub is_active: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    /// Grup produk (hanya terisi untuk `scope = "GROUP"`).
    pub groups: Vec<DiscountGroupDto>,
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

    pub store_id: Option<i32>,

    /// Filter cakupan diskon: "ORDER", "PRODUCT", atau "GROUP".
    pub scope: Option<String>,

    /// Hanya diskon aktif (dipakai POS).
    pub only_active: Option<bool>,

    /// Hanya diskon dengan minimal belanja <= nilai ini (dipakai POS).
    pub max_min_purchase: Option<Decimal>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

// ==================== OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = DiscountMessage)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = DiscountUpdateOutput)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub discount: Option<Discount>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = PaginatedDiscountOutput)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<Discount>,
    pub pagination: PaginationMeta,
}

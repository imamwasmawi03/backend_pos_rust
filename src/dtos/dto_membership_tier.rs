use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

use crate::dtos::dto_category::PaginationMeta;

// ==================== CREATE ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct CreateMembershipTierDto {
    /// Legacy: toko asal. Diabaikan; tier bersifat owner-level.
    #[serde(default)]
    pub store_id: Option<i32>,

    /// Hanya SUPER_ADMIN yang boleh memilih owner tujuan.
    #[serde(default)]
    #[validate(range(min = 1, message = "owner_id must be greater than 0"))]
    pub owner_id: Option<i32>,

    #[validate(length(
        min = 1,
        max = 100,
        message = "Tier name must be between 1 and 100 characters"
    ))]
    pub name: String,

    /// Minimal poin untuk otomatis masuk tier ini.
    #[serde(default)]
    pub min_points: Option<Decimal>,

    /// Diskon member dalam persen (0-100).
    pub discount_percent: Decimal,

    #[serde(default)]
    pub is_active: Option<bool>,
}

// ==================== UPDATE ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateMembershipTierDto {
    #[validate(length(
        min = 1,
        max = 100,
        message = "Tier name must be between 1 and 100 characters"
    ))]
    pub name: String,

    #[serde(default)]
    pub min_points: Option<Decimal>,

    pub discount_percent: Decimal,

    pub is_active: bool,
}

// ==================== UPDATE ACTIVE ONLY ====================

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateMembershipTierActiveDto {
    pub is_active: bool,
}

// ==================== RESPONSE ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = MembershipTier)]
pub struct MembershipTier {
    pub id: i32,
    /// Pemilik tier (berlaku untuk semua toko milik owner ini).
    pub owner_id: i32,
    pub name: String,
    #[schema(value_type = String)]
    pub min_points: Decimal,
    #[schema(value_type = String)]
    pub discount_percent: Decimal,
    pub is_active: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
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

    /// Filter owner (hanya SUPER_ADMIN; OWNER selalu memakai identitas token).
    pub owner_id: Option<i32>,

    /// Hanya tier aktif (dipakai POS).
    pub only_active: Option<bool>,
}

fn default_page() -> usize {
    1
}

fn default_page_size() -> usize {
    10
}

// ==================== OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = MembershipTierMessage)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = MembershipTierUpdateOutput)]
pub struct ResponseUpdateOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub membership_tier: Option<MembershipTier>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = PaginatedMembershipTierOutput)]
pub struct PaginatedOutput {
    pub status: String,
    pub data: Vec<MembershipTier>,
    pub pagination: PaginationMeta,
}

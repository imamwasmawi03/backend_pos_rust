use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use validator::Validate;

// ==================== STORE SETTING (PAJAK & STRUK) ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct StoreSetting {
    /// Null bila toko belum pernah menyimpan pengaturan (nilai default).
    pub id: Option<i32>,
    pub store_id: i32,
    pub tax_enabled: bool,
    /// Persen PPN, mis. 11.0
    pub tax_rate: f64,
    pub service_enabled: bool,
    /// Persen biaya layanan, mis. 5.0
    pub service_rate: f64,
    /// "58mm" atau "80mm"
    pub paper_size: String,
    pub receipt_footer: Option<String>,
    pub show_logo: bool,
    // Notifikasi
    pub low_stock_alert: bool,
    pub low_stock_limit: i32,
    pub daily_report: bool,
    pub new_order_sound: bool,
}

// ==================== UPDATE DTO ====================

#[derive(Debug, Deserialize, Validate, ToSchema)]
pub struct UpdateStoreSettingDto {
    #[validate(range(min = 1, message = "store_id must be greater than 0"))]
    pub store_id: i32,

    pub tax_enabled: bool,

    #[validate(range(min = 0.0, max = 100.0, message = "tax_rate must be between 0 and 100"))]
    pub tax_rate: f64,

    pub service_enabled: bool,

    #[validate(range(
        min = 0.0,
        max = 100.0,
        message = "service_rate must be between 0 and 100"
    ))]
    pub service_rate: f64,

    #[validate(length(max = 10, message = "paper_size is too long"))]
    pub paper_size: String,

    #[validate(length(max = 500, message = "receipt_footer is too long"))]
    pub receipt_footer: Option<String>,

    pub show_logo: bool,

    // Notifikasi
    pub low_stock_alert: bool,

    #[validate(range(
        min = 0,
        max = 100_000,
        message = "low_stock_limit must be between 0 and 100000"
    ))]
    pub low_stock_limit: i32,

    pub daily_report: bool,

    pub new_order_sound: bool,
}

// ==================== QUERY PARAMS ====================

#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct QueryParams {
    /// ID toko (wajib).
    pub store_id: i32,
}

// ==================== RESPONSE OUTPUT ====================

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseOutput {
    pub status: String,
    pub message: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<StoreSetting>,
}

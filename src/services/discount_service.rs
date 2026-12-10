use chrono::{DateTime, FixedOffset, Utc};
use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_discount;
use crate::repositories::discount_repository::{
    DiscountRepository, SCOPE_GROUP, SCOPE_ORDER, SCOPE_PRODUCT,
};
use crate::services::scope::{ensure_store_allowed, resolve_store_scope, ScopeError};

const NOT_FOUND_MSG: &str = "Discount not found";

crate::feature_error! {
    pub enum DiscountError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for DiscountError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => DiscountError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Discount scope resolution failed: {}", e);
                DiscountError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct DiscountService;

impl DiscountService {
    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_discount::QueryParams,
    ) -> Result<(Vec<dto_discount::Discount>, PaginationMeta), DiscountError> {
        let requested = params.store_id;
        let scope = resolve_store_scope(db, auth, requested).await?;
        let allowed = scope.ids();

        // Nonaktifkan otomatis diskon yang sudah melewati tanggal berakhir.
        // Kegagalan sweep tidak boleh menggagalkan pembacaan daftar.
        if let Err(e) = DiscountRepository::deactivate_expired(db, allowed.as_deref()).await {
            tracing::warn!("Auto-deactivate expired discounts failed: {:?}", e);
        }

        DiscountRepository::get_all(db, params, allowed.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get discounts failed: {:?}", e);
                DiscountError::Internal("Failed to get discounts".to_string())
            })
    }

    // ==================== GET BY ID ====================

    pub async fn get(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_discount::Discount, DiscountError> {
        let discount = DiscountRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get discount failed: {:?}", e);
                DiscountError::Internal("Failed to get discount".to_string())
            })?
            .ok_or_else(|| DiscountError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, discount.store_id).await?;

        Ok(discount)
    }

    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_discount::CreateDiscountDto,
    ) -> Result<dto_discount::Discount, DiscountError> {
        payload.validate()?;
        ensure_store_allowed(db, auth, payload.store_id).await?;

        let kind = Self::normalize_type(&payload.discount_type)?;
        let scope = Self::normalize_scope(payload.scope.as_deref())?;
        Self::validate_rule(
            &kind,
            payload.value,
            payload.min_purchase.unwrap_or(Decimal::ZERO),
            payload.max_discount,
            payload.start_date,
            payload.end_date,
        )?;
        Self::validate_scope(&scope, payload.product_id, Some(&payload.groups))?;

        DiscountRepository::create(db, payload, &kind, &scope)
            .await
            .map_err(|e| {
                tracing::error!("Create discount failed: {:?}", e);
                DiscountError::Internal("Failed to create discount".to_string())
            })
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_discount::UpdateDiscountDto,
    ) -> Result<dto_discount::Discount, DiscountError> {
        payload.validate()?;

        // Pastikan diskon ada dan toko pemiliknya boleh diakses.
        // store_id tidak bisa diubah: aturan tetap milik toko yang sama.
        let existing = Self::get(db, auth, id).await?;

        let kind = Self::normalize_type(&payload.discount_type)?;
        // Bila scope tidak dikirim, pertahankan cakupan lama.
        let scope = match payload.scope.as_deref() {
            Some(s) if !s.trim().is_empty() => Self::normalize_scope(Some(s))?,
            _ => existing.scope,
        };
        Self::validate_rule(
            &kind,
            payload.value,
            payload.min_purchase.unwrap_or(Decimal::ZERO),
            payload.max_discount,
            payload.start_date,
            payload.end_date,
        )?;
        let product_id = payload.product_id.or(existing.product_id);
        Self::validate_scope(&scope, product_id, payload.groups.as_deref())?;

        DiscountRepository::update(db, id, payload, &kind, &scope)
            .await
            .map_err(|e| {
                tracing::error!("Update discount failed: {:?}", e);
                DiscountError::Internal("Failed to update discount".to_string())
            })
    }

    // ==================== SET ACTIVE ====================

    pub async fn set_active(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        is_active: bool,
    ) -> Result<dto_discount::Discount, DiscountError> {
        let discount = Self::get(db, auth, id).await?;

        // Diskon yang periode berlakunya sudah lewat tidak boleh diaktifkan lagi.
        if is_active && Self::is_expired(&discount) {
            return Err(DiscountError::Validation(
                "Discount has expired and cannot be activated again".to_string(),
            ));
        }

        DiscountRepository::set_active(db, id, is_active)
            .await
            .map_err(|e| {
                tracing::error!("Update discount status failed: {:?}", e);
                DiscountError::Internal("Failed to update discount status".to_string())
            })
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), DiscountError> {
        Self::get(db, auth, id).await?;

        let deleted = DiscountRepository::delete(db, id).await.map_err(|e| {
            tracing::error!("Delete discount failed: {:?}", e);
            DiscountError::Internal("Failed to delete discount".to_string())
        })?;

        if deleted == 0 {
            return Err(DiscountError::NotFound(NOT_FOUND_MSG.to_string()));
        }

        Ok(())
    }

    // ==================== HELPERS ====================

    /// `true` bila `end_date` diskon sudah lewat.
    fn is_expired(discount: &dto_discount::Discount) -> bool {
        discount
            .end_date
            .as_deref()
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .is_some_and(|end| end < Utc::now())
    }

    fn normalize_type(raw: &str) -> Result<String, DiscountError> {
        match raw.trim().to_uppercase().as_str() {
            "PERCENTAGE" | "PERCENT" => Ok("PERCENTAGE".to_string()),
            "FIXED" | "NOMINAL" => Ok("FIXED".to_string()),
            _ => Err(DiscountError::Validation(
                "Discount type must be PERCENTAGE or FIXED".to_string(),
            )),
        }
    }

    /// Normalisasi cakupan diskon. Kosong = "ORDER" (perilaku lama).
    fn normalize_scope(raw: Option<&str>) -> Result<String, DiscountError> {
        match raw.map(|s| s.trim().to_uppercase()).as_deref() {
            None | Some("") | Some(SCOPE_ORDER) => Ok(SCOPE_ORDER.to_string()),
            Some(SCOPE_PRODUCT) => Ok(SCOPE_PRODUCT.to_string()),
            Some(SCOPE_GROUP) => Ok(SCOPE_GROUP.to_string()),
            _ => Err(DiscountError::Validation(
                "Discount scope must be ORDER, PRODUCT, or GROUP".to_string(),
            )),
        }
    }

    /// Pastikan data sasaran sesuai cakupan: PRODUCT butuh product_id,
    /// GROUP butuh grup berisi item yang valid.
    fn validate_scope(
        scope: &str,
        product_id: Option<i32>,
        groups: Option<&[dto_discount::DiscountGroupDto]>,
    ) -> Result<(), DiscountError> {
        match scope {
            SCOPE_PRODUCT => {
                if product_id.is_none_or(|id| id <= 0) {
                    return Err(DiscountError::Validation(
                        "product_id is required for a PRODUCT discount".to_string(),
                    ));
                }
            }
            SCOPE_GROUP => {
                let Some(groups) = groups else {
                    return Ok(());
                };
                if groups.is_empty() {
                    return Err(DiscountError::Validation(
                        "A GROUP discount needs at least one product group".to_string(),
                    ));
                }
                for group in groups {
                    if group.items.is_empty() {
                        return Err(DiscountError::Validation(format!(
                            "Group '{}' has no products or categories",
                            group.name
                        )));
                    }
                    for item in &group.items {
                        match item.item_type.trim().to_uppercase().as_str() {
                            "PRODUCT" if item.product_id.is_some_and(|id| id > 0) => {}
                            "CATEGORY" if item.category_id.is_some_and(|id| id > 0) => {}
                            "PRODUCT" | "CATEGORY" => {
                                return Err(DiscountError::Validation(
                                    "Group item must have product_id (PRODUCT) or category_id (CATEGORY)"
                                        .to_string(),
                                ));
                            }
                            _ => {
                                return Err(DiscountError::Validation(
                                    "Group item_type must be PRODUCT or CATEGORY".to_string(),
                                ));
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        Ok(())
    }

    fn validate_rule(
        kind: &str,
        value: Decimal,
        min_purchase: Decimal,
        max_discount: Option<Decimal>,
        start_date: Option<DateTime<FixedOffset>>,
        end_date: Option<DateTime<FixedOffset>>,
    ) -> Result<(), DiscountError> {
        if value <= Decimal::ZERO {
            return Err(DiscountError::Validation(
                "Discount value must be greater than 0".to_string(),
            ));
        }

        if kind == "PERCENTAGE" && value > Decimal::from(100) {
            return Err(DiscountError::Validation(
                "Percentage discount cannot exceed 100".to_string(),
            ));
        }

        if min_purchase < Decimal::ZERO {
            return Err(DiscountError::Validation(
                "Minimum purchase cannot be negative".to_string(),
            ));
        }

        if let Some(cap) = max_discount {
            if cap <= Decimal::ZERO {
                return Err(DiscountError::Validation(
                    "Maximum discount must be greater than 0".to_string(),
                ));
            }
        }

        if let (Some(start), Some(end)) = (start_date, end_date) {
            if end < start {
                return Err(DiscountError::Validation(
                    "End date must be after start date".to_string(),
                ));
            }
        }

        Ok(())
    }
}

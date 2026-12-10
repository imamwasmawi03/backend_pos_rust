use chrono::Utc;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
};

use entity::store_settings;

use crate::dtos::dto_store_setting;

// Nilai default bila toko belum menyimpan pengaturan.
const DEFAULT_TAX_ENABLED: bool = true;
const DEFAULT_TAX_RATE: f64 = 11.0;
const DEFAULT_SERVICE_ENABLED: bool = false;
const DEFAULT_SERVICE_RATE: f64 = 0.0;
const DEFAULT_PAPER_SIZE: &str = "58mm";
const DEFAULT_RECEIPT_FOOTER: &str = "Terima kasih sudah berbelanja!";
const DEFAULT_SHOW_LOGO: bool = true;
const DEFAULT_LOW_STOCK_ALERT: bool = true;
const DEFAULT_LOW_STOCK_LIMIT: i32 = 10;
const DEFAULT_DAILY_REPORT: bool = true;
const DEFAULT_NEW_ORDER_SOUND: bool = false;

pub struct StoreSettingRepository;

impl StoreSettingRepository {
    // ==================== GET BY STORE ====================

    pub async fn get_by_store(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<dto_store_setting::StoreSetting, String> {
        let existing = store_settings::Entity::find()
            .filter(store_settings::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(match existing {
            Some(model) => Self::to_dto(model),
            None => Self::default_for(store_id),
        })
    }

    // ==================== UPSERT ====================

    pub async fn upsert(
        db: &DatabaseConnection,
        payload: &dto_store_setting::UpdateStoreSettingDto,
    ) -> Result<dto_store_setting::StoreSetting, String> {
        let now = Utc::now().into();
        let tax_rate = Self::decimal_or_zero(payload.tax_rate);
        let service_rate = Self::decimal_or_zero(payload.service_rate);

        let existing = store_settings::Entity::find()
            .filter(store_settings::Column::StoreId.eq(payload.store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        let saved = match existing {
            Some(model) => {
                let mut active: store_settings::ActiveModel = model.into();
                active.tax_enabled = ActiveValue::Set(payload.tax_enabled);
                active.tax_rate = ActiveValue::Set(tax_rate);
                active.service_enabled = ActiveValue::Set(payload.service_enabled);
                active.service_rate = ActiveValue::Set(service_rate);
                active.paper_size = ActiveValue::Set(payload.paper_size.clone());
                active.receipt_footer = ActiveValue::Set(payload.receipt_footer.clone());
                active.show_logo = ActiveValue::Set(payload.show_logo);
                active.low_stock_alert = ActiveValue::Set(payload.low_stock_alert);
                active.low_stock_limit = ActiveValue::Set(payload.low_stock_limit);
                active.daily_report = ActiveValue::Set(payload.daily_report);
                active.new_order_sound = ActiveValue::Set(payload.new_order_sound);
                active.updated_at = ActiveValue::Set(now);

                active.update(db).await.map_err(|e| e.to_string())?
            }
            None => {
                let active = store_settings::ActiveModel {
                    id: ActiveValue::NotSet,
                    store_id: ActiveValue::Set(payload.store_id),
                    tax_enabled: ActiveValue::Set(payload.tax_enabled),
                    tax_rate: ActiveValue::Set(tax_rate),
                    service_enabled: ActiveValue::Set(payload.service_enabled),
                    service_rate: ActiveValue::Set(service_rate),
                    paper_size: ActiveValue::Set(payload.paper_size.clone()),
                    receipt_footer: ActiveValue::Set(payload.receipt_footer.clone()),
                    show_logo: ActiveValue::Set(payload.show_logo),
                    low_stock_alert: ActiveValue::Set(payload.low_stock_alert),
                    low_stock_limit: ActiveValue::Set(payload.low_stock_limit),
                    daily_report: ActiveValue::Set(payload.daily_report),
                    new_order_sound: ActiveValue::Set(payload.new_order_sound),
                    created_at: ActiveValue::Set(now),
                    updated_at: ActiveValue::Set(now),
                };

                active.insert(db).await.map_err(|e| e.to_string())?
            }
        };

        Ok(Self::to_dto(saved))
    }

    // ==================== HELPERS ====================

    fn decimal_or_zero(value: f64) -> sea_orm::prelude::Decimal {
        rust_decimal::Decimal::from_f64(value).unwrap_or_default()
    }

    fn to_dto(model: store_settings::Model) -> dto_store_setting::StoreSetting {
        dto_store_setting::StoreSetting {
            id: Some(model.id),
            store_id: model.store_id,
            tax_enabled: model.tax_enabled,
            tax_rate: model.tax_rate.to_f64().unwrap_or(DEFAULT_TAX_RATE),
            service_enabled: model.service_enabled,
            service_rate: model.service_rate.to_f64().unwrap_or(DEFAULT_SERVICE_RATE),
            paper_size: model.paper_size,
            receipt_footer: model.receipt_footer,
            show_logo: model.show_logo,
            low_stock_alert: model.low_stock_alert,
            low_stock_limit: model.low_stock_limit,
            daily_report: model.daily_report,
            new_order_sound: model.new_order_sound,
        }
    }

    fn default_for(store_id: i32) -> dto_store_setting::StoreSetting {
        dto_store_setting::StoreSetting {
            id: None,
            store_id,
            tax_enabled: DEFAULT_TAX_ENABLED,
            tax_rate: DEFAULT_TAX_RATE,
            service_enabled: DEFAULT_SERVICE_ENABLED,
            service_rate: DEFAULT_SERVICE_RATE,
            paper_size: DEFAULT_PAPER_SIZE.to_string(),
            receipt_footer: Some(DEFAULT_RECEIPT_FOOTER.to_string()),
            show_logo: DEFAULT_SHOW_LOGO,
            low_stock_alert: DEFAULT_LOW_STOCK_ALERT,
            low_stock_limit: DEFAULT_LOW_STOCK_LIMIT,
            daily_report: DEFAULT_DAILY_REPORT,
            new_order_sound: DEFAULT_NEW_ORDER_SOUND,
        }
    }
}

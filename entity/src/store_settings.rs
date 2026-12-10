//! `SeaORM` Entity untuk pengaturan pajak & struk per toko.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "store_settings")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(unique)]
    pub store_id: i32,
    pub tax_enabled: bool,
    pub tax_rate: Decimal,
    pub service_enabled: bool,
    pub service_rate: Decimal,
    pub paper_size: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub receipt_footer: Option<String>,
    pub show_logo: bool,
    pub low_stock_alert: bool,
    pub low_stock_limit: i32,
    pub daily_report: bool,
    pub new_order_sound: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

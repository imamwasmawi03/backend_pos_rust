//! `SeaORM` Entity untuk kampanye WhatsApp per toko.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "whatsapp_campaigns")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub store_id: i32,
    #[sea_orm(column_type = "String(StringLen::N(100))")]
    pub name: String,
    pub template_id: Option<i32>,
    #[sea_orm(column_type = "Text")]
    pub message_body: String,
    /// ALL | MEMBERS | BIRTHDAY | INACTIVE | CUSTOM
    #[sea_orm(column_type = "String(StringLen::N(24))")]
    pub audience: String,
    /// DRAFT | SCHEDULED | RUNNING | PAUSED | COMPLETED | CANCELLED
    #[sea_orm(column_type = "String(StringLen::N(16))")]
    pub status: String,
    pub session_id: Option<i32>,
    pub scheduled_at: Option<DateTimeWithTimeZone>,
    pub throttle_per_minute: i32,
    pub total_recipients: i32,
    pub sent_count: i32,
    pub failed_count: i32,
    pub last_run_at: Option<DateTimeWithTimeZone>,
    pub created_by: Option<i32>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

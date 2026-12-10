//! `SeaORM` Entity untuk penerima kampanye WhatsApp.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "whatsapp_campaign_recipients")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub campaign_id: i32,
    pub store_id: i32,
    pub customer_id: Option<i32>,
    #[sea_orm(column_type = "String(StringLen::N(32))")]
    pub phone_number: String,
    /// PENDING | QUEUED | SENT | FAILED | SKIPPED
    #[sea_orm(column_type = "String(StringLen::N(16))")]
    pub status: String,
    pub attempts: i32,
    #[sea_orm(column_type = "String(StringLen::N(255))", nullable)]
    pub error_message: Option<String>,
    pub message_log_id: Option<i32>,
    pub sent_at: Option<DateTimeWithTimeZone>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

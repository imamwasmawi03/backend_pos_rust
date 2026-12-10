//! `SeaORM` Entity untuk pengingat (reminder) WhatsApp per pelanggan.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "whatsapp_reminders")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub store_id: i32,
    pub customer_id: Option<i32>,
    #[sea_orm(column_type = "String(StringLen::N(32))")]
    pub phone_number: String,
    pub template_id: Option<i32>,
    #[sea_orm(column_type = "Text")]
    pub message_body: String,
    pub remind_at: DateTimeWithTimeZone,
    /// SCHEDULED | QUEUED | SENT | FAILED | CANCELLED
    #[sea_orm(column_type = "String(StringLen::N(16))")]
    pub status: String,
    /// NONE | DAILY | WEEKLY | MONTHLY
    #[sea_orm(column_type = "String(StringLen::N(16))")]
    pub recurrence: String,
    pub attempts: i32,
    #[sea_orm(column_type = "String(StringLen::N(255))", nullable)]
    pub error_message: Option<String>,
    pub message_log_id: Option<i32>,
    pub sent_at: Option<DateTimeWithTimeZone>,
    pub created_by: Option<i32>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

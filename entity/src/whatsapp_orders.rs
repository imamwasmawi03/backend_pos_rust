//! `SeaORM` Entity penaut order POS ke asal percakapan WhatsApp.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "whatsapp_orders")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(unique)]
    pub order_id: i32,
    pub store_id: i32,
    pub session_id: i32,
    pub conversation_id: Option<i32>,
    pub customer_id: Option<i32>,
    #[sea_orm(column_type = "String(StringLen::N(32))")]
    pub phone_number: String,
    /// JID lengkap percakapan asal (`user@server`, mis. `…@lid`).
    #[sea_orm(column_type = "String(StringLen::N(64))", nullable)]
    pub chat_jid: Option<String>,
    #[sea_orm(column_type = "String(StringLen::N(100))", nullable)]
    pub push_name: Option<String>,
    pub created_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

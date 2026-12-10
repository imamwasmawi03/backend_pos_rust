//! `SeaORM` Entity untuk keranjang sementara order WhatsApp.
//!
//! Satu baris per `(session_id, phone_number)`. Disimpan hanya selama pelanggan
//! menyusun pesanan; baris dihapus setelah pesanan dibuat atau dibatalkan.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "whatsapp_order_conversations")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub store_id: i32,
    pub session_id: i32,
    #[sea_orm(column_type = "String(StringLen::N(32))")]
    pub phone_number: String,
    #[sea_orm(column_type = "String(StringLen::N(100))", nullable)]
    pub push_name: Option<String>,
    pub customer_id: Option<i32>,
    /// DRAFT | AWAITING_CONFIRMATION
    #[sea_orm(column_type = "String(StringLen::N(24))")]
    pub state: String,
    /// Snapshot keranjang: `[{product_id,name,price,qty}]`.
    #[sea_orm(column_type = "JsonBinary", nullable)]
    pub draft_items: Option<Json>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

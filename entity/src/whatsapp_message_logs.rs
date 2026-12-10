//! `SeaORM` Entity untuk riwayat pesan WhatsApp yang dikirim aplikasi.
//!
//! Hanya pesan **keluar** yang dicatat (struk, notifikasi, pesan manual)
//! agar kasir/owner bisa melihat status kirim dan melakukan retry.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "whatsapp_message_logs")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub store_id: i32,
    /// Akun WhatsApp yang dipakai. `null` bila akun sudah dihapus.
    pub session_id: Option<i32>,
    /// Order sumber; null untuk pesan manual (bukan struk).
    pub transaction_id: Option<i32>,
    pub customer_id: Option<i32>,
    #[sea_orm(column_type = "String(StringLen::N(32))")]
    pub recipient_phone: String,
    /// RECEIPT | NOTIFICATION | MANUAL
    #[sea_orm(column_type = "String(StringLen::N(24))")]
    pub message_type: String,
    #[sea_orm(column_type = "Text")]
    pub message_content: String,
    /// PENDING | SENT | FAILED
    #[sea_orm(column_type = "String(StringLen::N(16))")]
    pub status: String,
    #[sea_orm(column_type = "String(StringLen::N(255))", nullable)]
    pub error_message: Option<String>,
    #[sea_orm(column_type = "String(StringLen::N(128))", nullable)]
    pub whatsapp_message_id: Option<String>,
    pub created_by: Option<i32>,
    pub created_at: DateTimeWithTimeZone,
    pub sent_at: Option<DateTimeWithTimeZone>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

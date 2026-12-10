//! `SeaORM` Entity untuk pengaturan notifikasi WhatsApp per toko.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "whatsapp_store_settings")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(unique)]
    pub store_id: i32,
    /// Kirim struk WhatsApp setelah checkout.
    pub receipt_enabled: bool,
    /// Notifikasi transaksi baru.
    pub sale_notification_enabled: bool,
    /// Notifikasi refund/retur.
    pub refund_notification_enabled: bool,
    /// Akun WhatsApp default bila pemanggil tidak menentukan akun.
    pub default_session_id: Option<i32>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

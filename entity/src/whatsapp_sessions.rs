//! `SeaORM` Entity untuk akun WhatsApp per toko.
//!
//! Satu baris = satu akun WhatsApp (device tertaut) milik sebuah toko.
//! Kredensial pairing **tidak** disimpan di PostgreSQL; kolom
//! `device_slot` hanya menunjuk slot di database SQLite milik
//! `whatsapp-rust`. Kredensial tidak pernah diekspos lewat REST.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "whatsapp_sessions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub store_id: i32,
    #[sea_orm(column_type = "String(StringLen::N(100))")]
    pub name: String,
    /// Nomor WhatsApp (E.164 tanpa `+`), terisi setelah pairing sukses.
    #[sea_orm(column_type = "String(StringLen::N(32))", nullable)]
    pub phone_number: Option<String>,
    /// CREATED | INITIALIZING | WAITING_FOR_QR | CONNECTING | CONNECTED |
    /// DISCONNECTED | RECONNECTING | LOGGED_OUT | ERROR
    #[sea_orm(column_type = "String(StringLen::N(24))")]
    pub status: String,
    /// Slot device pada database SQLite `whatsapp-rust` (bukan kredensial).
    pub device_slot: i32,
    pub is_default: bool,
    pub enabled: bool,
    #[sea_orm(column_type = "String(StringLen::N(100))", nullable)]
    pub push_name: Option<String>,
    #[sea_orm(column_type = "String(StringLen::N(32))", nullable)]
    pub last_error: Option<String>,
    pub last_connected_at: Option<DateTimeWithTimeZone>,
    pub last_disconnected_at: Option<DateTimeWithTimeZone>,
    /// User yang mendaftarkan akun ini (jejak audit).
    pub created_by: Option<i32>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

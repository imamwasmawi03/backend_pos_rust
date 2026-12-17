//! `SeaORM` Entity untuk QRIS dinamis platform (pembayaran langganan).
//!
//! Tabel ini bersifat singleton: hanya SUPER_ADMIN yang mengelola satu baris
//! QRIS statis, lalu sistem membuat QR dinamis sesuai nominal tagihan.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "platform_qris_settings")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(column_type = "String(StringLen::N(255))", nullable)]
    pub image_url: Option<String>,
    /// Payload QRIS statis hasil decode gambar (EMVCo).
    #[sea_orm(column_type = "Text", nullable)]
    pub payload: Option<String>,
    #[sea_orm(column_type = "String(StringLen::N(150))", nullable)]
    pub merchant_name: Option<String>,
    /// Bila nonaktif, QRIS langganan tidak dibuatkan untuk owner.
    pub is_active: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

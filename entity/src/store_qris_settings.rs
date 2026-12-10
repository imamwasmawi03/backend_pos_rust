//! `SeaORM` Entity untuk pengaturan QRIS dinamis per toko.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "store_qris_settings")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(unique)]
    pub store_id: i32,
    #[sea_orm(column_type = "String(StringLen::N(255))", nullable)]
    pub image_url: Option<String>,
    /// Payload QRIS statis hasil decode gambar (EMVCo).
    #[sea_orm(column_type = "Text", nullable)]
    pub payload: Option<String>,
    #[sea_orm(column_type = "String(StringLen::N(150))", nullable)]
    pub merchant_name: Option<String>,
    pub is_active: bool,
    /// Tampilkan QR dinamis pada modal pembayaran kasir (POS).
    pub pos_enabled: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

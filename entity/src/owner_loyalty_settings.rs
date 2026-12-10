//! `SeaORM` Entity untuk pengaturan loyalty program milik OWNER.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "owner_loyalty_settings")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    /// Satu baris per owner.
    pub owner_id: i32,
    /// Loyalty program aktif untuk owner ini.
    pub loyalty_enabled: bool,
    /// 1 point untuk setiap `earn_rate` rupiah.
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub earn_rate: Decimal,
    /// Nilai rupiah dari 1 point saat redeem.
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub redeem_value: Decimal,
    /// Minimum point yang boleh ditukar per transaksi.
    #[sea_orm(column_type = "Decimal(Some((14, 0)))")]
    pub min_redeem: Decimal,
    /// Masa berlaku point (hari). `None` = tanpa kedaluwarsa.
    pub expiry_days: Option<i32>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

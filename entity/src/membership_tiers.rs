//! `SeaORM` Entity untuk tingkatan member per owner.
//!
//! Tier berlaku untuk seluruh toko milik owner yang sama.
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "membership_tiers")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub owner_id: i32,
    pub name: String,
    #[sea_orm(column_type = "Decimal(Some((14, 0)))")]
    pub min_points: Decimal,
    #[sea_orm(column_type = "Decimal(Some((6, 2)))")]
    pub discount_percent: Decimal,
    pub is_active: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

//! `SeaORM` Entity untuk aturan diskon per toko.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "discounts")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub store_id: i32,
    pub name: String,
    /// "PERCENTAGE" atau "FIXED"
    pub discount_type: String,
    /// Cakupan diskon: "ORDER" (total belanja), "PRODUCT" (satu produk),
    /// atau "GROUP" (grup produk lewat `discount_product_groups`).
    #[sea_orm(column_type = "String(StringLen::N(20))")]
    pub scope: String,
    /// Produk sasaran bila `scope = "PRODUCT"`.
    pub product_id: Option<i32>,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub value: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub min_purchase: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))", nullable)]
    pub max_discount: Option<Decimal>,
    pub start_date: Option<DateTimeWithTimeZone>,
    pub end_date: Option<DateTimeWithTimeZone>,
    pub is_active: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(has_many = "super::discount_product_groups::Entity")]
    ProductGroups,
}

impl Related<super::discount_product_groups::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::ProductGroups.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

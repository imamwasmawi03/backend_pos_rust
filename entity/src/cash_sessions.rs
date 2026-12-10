//! `SeaORM` Entity untuk sesi kas (cash session) per kasir per toko.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "cash_sessions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub store_id: i32,
    pub cash_register_id: i32,
    /// Kasir pemilik sesi.
    pub cashier_id: i32,
    /// `OPEN` atau `CLOSED`.
    pub status: String,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub opening_cash: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub total_cash_sales: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub total_cash_in: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub total_cash_out: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub total_expense: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))")]
    pub total_refund: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))", nullable)]
    pub expected_cash: Option<Decimal>,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))", nullable)]
    pub actual_cash: Option<Decimal>,
    #[sea_orm(column_type = "Decimal(Some((14, 2)))", nullable)]
    pub cash_difference: Option<Decimal>,
    pub opened_at: DateTimeWithTimeZone,
    pub closed_at: Option<DateTimeWithTimeZone>,
    pub closed_by: Option<i32>,
    #[sea_orm(column_type = "Text", nullable)]
    pub notes: Option<String>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::stores::Entity",
        from = "Column::StoreId",
        to = "super::stores::Column::Id",
        on_update = "Cascade",
        on_delete = "Cascade"
    )]
    Stores,
    #[sea_orm(
        belongs_to = "super::cash_registers::Entity",
        from = "Column::CashRegisterId",
        to = "super::cash_registers::Column::Id",
        on_update = "Cascade",
        on_delete = "Restrict"
    )]
    CashRegisters,
    #[sea_orm(
        belongs_to = "super::users::Entity",
        from = "Column::CashierId",
        to = "super::users::Column::Id",
        on_update = "Cascade",
        on_delete = "Restrict"
    )]
    Cashier,
    #[sea_orm(has_many = "super::cash_transactions::Entity")]
    CashTransactions,
}

impl Related<super::stores::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Stores.def()
    }
}

impl Related<super::cash_registers::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::CashRegisters.def()
    }
}

impl Related<super::users::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Cashier.def()
    }
}

impl Related<super::cash_transactions::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::CashTransactions.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

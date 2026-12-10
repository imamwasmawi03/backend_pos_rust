//! `SeaORM` Entity untuk buku besar point loyalty member.
//!
//! Append-only: setiap perolehan, penukaran, penyesuaian, dan pembatalan point
//! dicatat di sini. Saldo aktif ada di `customers.points` dan selalu diubah di
//! transaksi database yang sama dengan insert baris ledger ini.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "loyalty_points")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub owner_id: i32,
    pub customer_id: i32,
    pub store_id: Option<i32>,
    /// EARN | REDEEM | ADJUSTMENT | REVERSAL
    pub transaction_type: String,
    /// Selalu positif; arah mengikuti `transaction_type`.
    #[sea_orm(column_type = "Decimal(Some((14, 0)))")]
    pub points: Decimal,
    /// ORDER | RETURN | MANUAL | EXPIRE
    pub reference_type: Option<String>,
    pub reference_id: Option<i32>,
    pub order_id: Option<i32>,
    pub order_number: Option<String>,
    #[sea_orm(column_type = "Decimal(Some((14, 0)))")]
    pub balance_before: Decimal,
    #[sea_orm(column_type = "Decimal(Some((14, 0)))")]
    pub balance_after: Decimal,
    #[sea_orm(column_type = "Text", nullable)]
    pub description: Option<String>,
    pub created_by: Option<i32>,
    pub expires_at: Option<DateTimeWithTimeZone>,
    pub created_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

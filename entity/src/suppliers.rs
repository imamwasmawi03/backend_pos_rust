//! `SeaORM` Entity untuk master data supplier (milik OWNER, lintas toko).

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "suppliers")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    /// Pemilik master data (role OWNER).
    pub owner_id: i32,
    /// Toko tempat supplier pertama didaftarkan (informasi asal, bukan batas akses).
    pub store_id: Option<i32>,
    pub code: String,
    pub name: String,
    pub contact_person: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub address: Option<String>,
    pub city: Option<String>,
    pub tax_number: Option<String>,
    /// Termin pembayaran dalam hari. `None` = tunai/langsung.
    pub payment_term_days: Option<i32>,
    pub bank_account: Option<String>,
    pub is_active: bool,
    #[sea_orm(column_type = "Text", nullable)]
    pub notes: Option<String>,
    pub created_by: Option<i32>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

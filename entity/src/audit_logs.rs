//! `SeaORM` Entity untuk audit log aksi sensitif (append-only).

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "audit_logs")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    /// Modul, mis. RETURN, STOCK, CASH.
    pub module: String,
    /// Aksi, mis. CREATE, APPROVE, REJECT.
    pub action: String,
    /// Jenis entity, mis. RETURN, ORDER, STOCK_MOVEMENT.
    pub entity_type: String,
    pub entity_id: Option<i32>,
    pub store_id: Option<i32>,
    pub user_id: i32,
    #[sea_orm(column_type = "Text", nullable)]
    pub description: Option<String>,
    #[sea_orm(column_type = "JsonBinary", nullable)]
    pub metadata: Option<Json>,
    pub created_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

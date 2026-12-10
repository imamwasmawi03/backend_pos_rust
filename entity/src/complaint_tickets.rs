//! `SeaORM` Entity untuk tiket pengaduan pengguna ke SUPER_ADMIN.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "complaint_tickets")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    /// Nomor tiket yang ditampilkan ke pengguna, mis. `TKT-20261203-AB12CD`.
    pub ticket_number: String,
    /// Pelapor (`users.id`).
    pub user_id: i32,
    /// Toko terkait; `None` berarti pengaduan umum.
    pub store_id: Option<i32>,
    pub subject: String,
    /// TECHNICAL | BILLING | FEATURE | OTHER
    pub category: String,
    /// LOW | MEDIUM | HIGH
    pub priority: String,
    #[sea_orm(column_type = "Text")]
    pub description: String,
    /// OPEN | IN_PROGRESS | RESOLVED | CLOSED
    pub status: String,
    /// Tanggapan/penyelesaian dari SUPER_ADMIN.
    #[sea_orm(column_type = "Text", nullable)]
    pub admin_response: Option<String>,
    /// SUPER_ADMIN yang menindaklanjuti.
    pub handled_by: Option<i32>,
    pub handled_at: Option<DateTimeWithTimeZone>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

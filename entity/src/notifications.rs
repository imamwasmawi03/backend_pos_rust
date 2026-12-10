//! `SeaORM` Entity untuk notifikasi pengguna (dipakai notification center).
//!
//! Saat ini notifikasi dibuat untuk seluruh akun SUPER_ADMIN ketika ada
//! aktivitas platform: pendaftar baru, toko baru, pengaduan baru, dan
//! pembelian langganan. Status baca disimpan per akun penerima.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "notifications")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    /// Penerima notifikasi (`users.id`).
    pub user_id: i32,
    /// Jenis notifikasi: COMPLAINT | REGISTRANT | STORE | SUBSCRIPTION.
    pub kind: String,
    pub title: String,
    #[sea_orm(column_type = "Text")]
    pub message: String,
    /// Tujuan saat notifikasi diklik, mis. `/complaints`.
    #[sea_orm(column_type = "Text", nullable)]
    pub link: Option<String>,
    pub is_read: bool,
    pub read_at: Option<DateTimeWithTimeZone>,
    pub created_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

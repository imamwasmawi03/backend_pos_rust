//! `SeaORM` Entity for login OTP challenges.
//!
//! OTP disimpan sebagai hash (SHA-256 dari challenge + kode) sehingga kode
//! plaintext tidak pernah tersimpan di database.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(schema_name = "public", table_name = "login_otp_tokens")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub user_id: i32,
    /// Challenge publik yang dikirim ke client saat login.
    pub challenge_id: String,
    pub otp_hash: String,
    pub expires_at: DateTimeWithTimeZone,
    pub used: i32,
    pub attempts: i32,
    pub created_at: Option<DateTimeWithTimeZone>,
    pub updated_at: Option<DateTimeWithTimeZone>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

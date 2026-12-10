use chrono::{DateTime, FixedOffset, Utc};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait,
    QueryFilter,
};

use entity::{email_verification_tokens, users};

pub struct EmailVerificationRepository;

impl EmailVerificationRepository {
    pub async fn create(
        db: &DatabaseConnection,
        user_id: i32,
        token_hash: &str,
        expires_at: DateTime<FixedOffset>,
    ) -> Result<(), String> {
        let now = Utc::now().fixed_offset();

        let model = email_verification_tokens::ActiveModel {
            user_id: ActiveValue::Set(user_id),
            token_hash: ActiveValue::Set(token_hash.to_string()),
            expires_at: ActiveValue::Set(expires_at),
            used: ActiveValue::Set(0),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        };

        model.insert(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn find_by_hash(
        db: &DatabaseConnection,
        token_hash: &str,
    ) -> Result<Option<email_verification_tokens::Model>, String> {
        email_verification_tokens::Entity::find()
            .filter(email_verification_tokens::Column::TokenHash.eq(token_hash))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Tandai semua token aktif milik user sebagai sudah dipakai (single-use).
    pub async fn invalidate_for_user(db: &DatabaseConnection, user_id: i32) -> Result<u64, String> {
        let res = email_verification_tokens::Entity::update_many()
            .col_expr(email_verification_tokens::Column::Used, Expr::value(1))
            .col_expr(
                email_verification_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(email_verification_tokens::Column::UserId.eq(user_id))
            .filter(email_verification_tokens::Column::Used.eq(0))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(res.rows_affected)
    }

    /// Klaim token secara atomik (used 0 -> 1).
    /// Ok(true)  = berhasil diklaim
    /// Ok(false) = sudah dipakai / tidak ditemukan
    pub async fn claim(db: &DatabaseConnection, id: i32) -> Result<bool, String> {
        let res = email_verification_tokens::Entity::update_many()
            .col_expr(email_verification_tokens::Column::Used, Expr::value(1))
            .col_expr(
                email_verification_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(email_verification_tokens::Column::Id.eq(id))
            .filter(email_verification_tokens::Column::Used.eq(0))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(res.rows_affected == 1)
    }

    /// Aktifkan akun setelah email berhasil diverifikasi.
    pub async fn activate_user(db: &DatabaseConnection, user_id: i32) -> Result<u64, String> {
        let res = users::Entity::update_many()
            .col_expr(users::Column::Status, Expr::value("ACTIVE"))
            .col_expr(
                users::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(users::Column::Id.eq(user_id))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(res.rows_affected)
    }
}

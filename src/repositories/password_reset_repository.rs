use chrono::{DateTime, FixedOffset, Utc};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait,
    QueryFilter,
};

use entity::password_reset_tokens;

pub struct PasswordResetRepository;

impl PasswordResetRepository {
    pub async fn create(
        db: &DatabaseConnection,
        user_id: i32,
        token_hash: &str,
        expires_at: DateTime<FixedOffset>,
    ) -> Result<(), String> {
        let now = Utc::now().fixed_offset();

        let model = password_reset_tokens::ActiveModel {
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
    ) -> Result<Option<password_reset_tokens::Model>, String> {
        password_reset_tokens::Entity::find()
            .filter(password_reset_tokens::Column::TokenHash.eq(token_hash))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Tandai semua token aktif milik user sebagai sudah dipakai.
    pub async fn invalidate_for_user(db: &DatabaseConnection, user_id: i32) -> Result<u64, String> {
        let res = password_reset_tokens::Entity::update_many()
            .col_expr(password_reset_tokens::Column::Used, Expr::value(1))
            .col_expr(
                password_reset_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(password_reset_tokens::Column::UserId.eq(user_id))
            .filter(password_reset_tokens::Column::Used.eq(0))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(res.rows_affected)
    }

    /// Klaim token secara atomik (used 0 -> 1).
    /// Ok(true)  = berhasil diklaim
    /// Ok(false) = sudah dipakai / tidak ditemukan
    pub async fn claim(db: &DatabaseConnection, id: i32) -> Result<bool, String> {
        let res = password_reset_tokens::Entity::update_many()
            .col_expr(password_reset_tokens::Column::Used, Expr::value(1))
            .col_expr(
                password_reset_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(password_reset_tokens::Column::Id.eq(id))
            .filter(password_reset_tokens::Column::Used.eq(0))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(res.rows_affected == 1)
    }
}

use chrono::{DateTime, FixedOffset, Utc};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait,
    ExprTrait, QueryFilter, QueryOrder,
};

use entity::login_otp_tokens;

pub struct LoginOtpRepository;

impl LoginOtpRepository {
    pub async fn create(
        db: &DatabaseConnection,
        user_id: i32,
        challenge_id: &str,
        otp_hash: &str,
        expires_at: DateTime<FixedOffset>,
    ) -> Result<(), String> {
        let now = Utc::now().fixed_offset();

        login_otp_tokens::ActiveModel {
            user_id: ActiveValue::Set(user_id),
            challenge_id: ActiveValue::Set(challenge_id.to_string()),
            otp_hash: ActiveValue::Set(otp_hash.to_string()),
            expires_at: ActiveValue::Set(expires_at),
            used: ActiveValue::Set(0),
            attempts: ActiveValue::Set(0),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Tandai semua OTP aktif milik user sebagai sudah dipakai (single-use).
    pub async fn invalidate_for_user(db: &DatabaseConnection, user_id: i32) -> Result<u64, String> {
        let res = login_otp_tokens::Entity::update_many()
            .col_expr(login_otp_tokens::Column::Used, Expr::value(1))
            .col_expr(
                login_otp_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(login_otp_tokens::Column::UserId.eq(user_id))
            .filter(login_otp_tokens::Column::Used.eq(0))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(res.rows_affected)
    }

    pub async fn find_by_challenge(
        db: &DatabaseConnection,
        challenge_id: &str,
    ) -> Result<Option<login_otp_tokens::Model>, String> {
        login_otp_tokens::Entity::find()
            .filter(login_otp_tokens::Column::ChallengeId.eq(challenge_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// OTP terakhir milik user, dipakai untuk menegakkan jeda kirim ulang.
    pub async fn find_latest_for_user(
        db: &DatabaseConnection,
        user_id: i32,
    ) -> Result<Option<login_otp_tokens::Model>, String> {
        login_otp_tokens::Entity::find()
            .filter(login_otp_tokens::Column::UserId.eq(user_id))
            .order_by_desc(login_otp_tokens::Column::CreatedAt)
            .order_by_desc(login_otp_tokens::Column::Id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Klaim OTP secara atomik (used 0 -> 1) hanya jika belum kedaluwarsa.
    /// `Ok(true)` = berhasil diklaim, `Ok(false)` = sudah dipakai/kedaluwarsa.
    pub async fn claim(db: &DatabaseConnection, id: i32) -> Result<bool, String> {
        let now = Utc::now().fixed_offset();

        let res = login_otp_tokens::Entity::update_many()
            .col_expr(login_otp_tokens::Column::Used, Expr::value(1))
            .col_expr(login_otp_tokens::Column::UpdatedAt, Expr::value(now))
            .filter(login_otp_tokens::Column::Id.eq(id))
            .filter(login_otp_tokens::Column::Used.eq(0))
            .filter(login_otp_tokens::Column::ExpiresAt.gt(now))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(res.rows_affected == 1)
    }

    /// Tambah hitungan percobaan OTP salah secara atomik.
    pub async fn increment_attempts(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        let res = login_otp_tokens::Entity::update_many()
            .col_expr(
                login_otp_tokens::Column::Attempts,
                Expr::col(login_otp_tokens::Column::Attempts).add(1),
            )
            .col_expr(
                login_otp_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(login_otp_tokens::Column::Id.eq(id))
            .filter(login_otp_tokens::Column::Used.eq(0))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(res.rows_affected)
    }
}

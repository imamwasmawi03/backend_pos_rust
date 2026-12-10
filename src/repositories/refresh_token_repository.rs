// Cargo.toml: sha2 = "0.10"
use crate::dtos::dto_refresh_token;
use chrono::{Duration, Utc};
use entity::refresh_tokens;
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait,
    QueryFilter,
};
use sha2::{Digest, Sha256};
use std::fmt::Write;

// Arti kolom `used`:
//   0 = aktif (belum dipakai)
//   1 = sudah dirotasi (dipakai untuk refresh)
//   2 = dicabut (logout / terdeteksi reuse)

/// Database hanya menyimpan hash SHA-256 (hex, 64 karakter) dari refresh token,
/// jadi kebocoran database tidak langsung memberi penyerang token yang bisa dipakai.
/// SHA-256 cukup karena refresh token berentropi tinggi (JWT bertanda tangan),
/// berbeda dengan password yang butuh hash lambat seperti Argon2.
fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let bytes: &[u8] = digest.as_ref();
    bytes.iter().fold(String::with_capacity(64), |mut out, b| {
        let _ = write!(out, "{:02x}", b);
        out
    })
}

pub struct RefreshTokenRepository;

impl RefreshTokenRepository {
    /// Simpan HASH token. Mengembalikan token asli (bukan hash) agar dikirim ke klien.
    pub async fn create_refresh_token(
        db: &DatabaseConnection,
        payload: &dto_refresh_token::CreateTokenDto,
    ) -> Result<String, String> {
        let now = Utc::now().fixed_offset();
        let token_model = refresh_tokens::ActiveModel {
            token: ActiveValue::Set(hash_token(&payload.token)),
            user_id: ActiveValue::Set(payload.user_id),
            used: ActiveValue::Set(payload.used),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        };
        token_model.insert(db).await.map_err(|e| e.to_string())?;
        Ok(payload.token.clone())
    }

    /// Cari berdasarkan token mentah dari klien (di-hash dulu sebelum query).
    pub async fn find_by_token(
        db: &DatabaseConnection,
        token: &str,
    ) -> Result<Option<refresh_tokens::Model>, String> {
        refresh_tokens::Entity::find()
            .filter(refresh_tokens::Column::Token.eq(hash_token(token)))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Rotasi atomik: ubah used 0 -> 1 hanya jika token masih aktif.
    /// Ok(true)  = kita yang berhasil merotasi
    /// Ok(false) = sudah ada request lain yang merotasi lebih dulu (race)
    pub async fn try_rotate(db: &DatabaseConnection, token: &str) -> Result<bool, String> {
        let res = refresh_tokens::Entity::update_many()
            .col_expr(refresh_tokens::Column::Used, Expr::value(1))
            .col_expr(
                refresh_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(refresh_tokens::Column::Token.eq(hash_token(token)))
            .filter(refresh_tokens::Column::Used.eq(0))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(res.rows_affected == 1)
    }

    /// Cabut satu token (dipakai saat logout).
    pub async fn revoke(db: &DatabaseConnection, token: &str) -> Result<(), String> {
        refresh_tokens::Entity::update_many()
            .col_expr(refresh_tokens::Column::Used, Expr::value(2))
            .col_expr(
                refresh_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(refresh_tokens::Column::Token.eq(hash_token(token)))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Cabut SEMUA refresh token milik user (dipakai saat reuse terdeteksi).
    /// Tipe `user_id` mengikuti tipe kolom di entity (i32/i64/dll).
    pub async fn revoke_all_for_user(
        db: &DatabaseConnection,
        user_id: impl Into<sea_orm::Value>,
    ) -> Result<(), String> {
        refresh_tokens::Entity::update_many()
            .col_expr(refresh_tokens::Column::Used, Expr::value(2))
            .col_expr(
                refresh_tokens::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(refresh_tokens::Column::UserId.eq(user_id))
            .filter(refresh_tokens::Column::Used.ne(2))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Hapus token lama supaya tabel tidak membengkak.
    /// Panggil berkala (misalnya tiap jam lewat tokio::time::interval) dengan keep_days = 8
    /// (refresh token berlaku 7 hari). Mengembalikan jumlah baris yang dihapus.
    pub async fn purge_old(db: &DatabaseConnection, keep_days: i64) -> Result<u64, String> {
        let cutoff = (Utc::now() - Duration::days(keep_days)).fixed_offset();
        let res = refresh_tokens::Entity::delete_many()
            .filter(refresh_tokens::Column::CreatedAt.lt(cutoff))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(res.rows_affected)
    }
}

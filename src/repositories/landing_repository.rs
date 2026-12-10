//! Query baca-saja untuk halaman landing publik.
//!
//! Hanya kolom yang aman untuk pengunjung anonim yang diambil. Jangan
//! menambahkan data pemilik, email, atau nomor kontak ke modul ini.

use sea_orm::{DatabaseConnection, EntityTrait, PaginatorTrait, QueryOrder, QuerySelect};

use entity::stores;

use crate::dtos::dto_landing as dto;

fn db_err(e: sea_orm::DbErr) -> String {
    e.to_string()
}

pub struct LandingRepository;

impl LandingRepository {
    /// Toko terbaru untuk ditampilkan di landing.
    pub async fn list_recent_stores(
        db: &DatabaseConnection,
        limit: u64,
    ) -> Result<Vec<dto::PublicStoreItem>, String> {
        let models = stores::Entity::find()
            .order_by_desc(stores::Column::CreatedAt)
            .order_by_desc(stores::Column::Id)
            .limit(limit)
            .all(db)
            .await
            .map_err(db_err)?;

        Ok(models
            .into_iter()
            .map(|store| dto::PublicStoreItem {
                id: store.id,
                name_store: store.name_store,
                addres_store: store.addres_store,
                created_at: store.created_at.map(|date| date.to_rfc3339()),
            })
            .collect())
    }

    /// Jumlah seluruh toko terdaftar.
    pub async fn count_stores(db: &DatabaseConnection) -> Result<i64, String> {
        stores::Entity::find()
            .count(db)
            .await
            .map(|count| count as i64)
            .map_err(db_err)
    }
}

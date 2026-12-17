//! Repository QRIS dinamis platform (singleton) untuk pembayaran langganan.

use chrono::Utc;
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, QueryOrder, Set};

use entity::platform_qris_settings;

pub struct PlatformQrisRepository;

impl PlatformQrisRepository {
    /// Satu-satunya baris pengaturan QRIS platform.
    pub async fn get(
        db: &DatabaseConnection,
    ) -> Result<Option<platform_qris_settings::Model>, String> {
        platform_qris_settings::Entity::find()
            .order_by_asc(platform_qris_settings::Column::Id)
            .one(db)
            .await
            .map_err(|error| error.to_string())
    }

    /// Simpan (atau ganti) gambar & payload QRIS platform.
    ///
    /// Upload baru otomatis mengaktifkan QRIS agar langsung bisa dipakai pada
    /// modal pembayaran langganan.
    pub async fn upsert(
        db: &DatabaseConnection,
        image_url: Option<&str>,
        payload: &str,
        merchant_name: Option<&str>,
    ) -> Result<platform_qris_settings::Model, String> {
        let now = Utc::now().fixed_offset();

        match Self::get(db).await? {
            Some(existing) => {
                let mut active: platform_qris_settings::ActiveModel = existing.into();
                active.image_url = Set(image_url.map(str::to_string));
                active.payload = Set(Some(payload.to_string()));
                active.merchant_name = Set(merchant_name.map(str::to_string));
                active.is_active = Set(true);
                active.updated_at = Set(now);

                active.update(db).await.map_err(|error| error.to_string())
            }
            None => {
                let active = platform_qris_settings::ActiveModel {
                    image_url: Set(image_url.map(str::to_string)),
                    payload: Set(Some(payload.to_string())),
                    merchant_name: Set(merchant_name.map(str::to_string)),
                    is_active: Set(true),
                    created_at: Set(now),
                    updated_at: Set(now),
                    ..Default::default()
                };

                active.insert(db).await.map_err(|error| error.to_string())
            }
        }
    }

    /// Aktif/nonaktifkan QRIS tanpa mengubah gambar.
    pub async fn update_active(
        db: &DatabaseConnection,
        is_active: bool,
    ) -> Result<Option<platform_qris_settings::Model>, String> {
        let Some(existing) = Self::get(db).await? else {
            return Ok(None);
        };

        let mut active: platform_qris_settings::ActiveModel = existing.into();
        active.is_active = Set(is_active);
        active.updated_at = Set(Utc::now().fixed_offset());

        active
            .update(db)
            .await
            .map(Some)
            .map_err(|error| error.to_string())
    }

    /// Hapus pengaturan QRIS platform (gambar lama dihapus oleh service).
    pub async fn delete(
        db: &DatabaseConnection,
    ) -> Result<Option<platform_qris_settings::Model>, String> {
        let Some(existing) = Self::get(db).await? else {
            return Ok(None);
        };

        platform_qris_settings::Entity::delete_by_id(existing.id)
            .exec(db)
            .await
            .map_err(|error| error.to_string())?;

        Ok(Some(existing))
    }
}

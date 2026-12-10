//! Repository pengaturan QRIS dinamis per toko.

use chrono::Utc;
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use entity::store_qris_settings;

pub struct StoreQrisRepository;

impl StoreQrisRepository {
    pub async fn get_by_store(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<Option<store_qris_settings::Model>, String> {
        store_qris_settings::Entity::find()
            .filter(store_qris_settings::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|error| error.to_string())
    }

    /// Simpan (atau ganti) gambar & payload QRIS. Satu baris per toko.
    pub async fn upsert(
        db: &DatabaseConnection,
        store_id: i32,
        image_url: Option<&str>,
        payload: &str,
        merchant_name: Option<&str>,
    ) -> Result<store_qris_settings::Model, String> {
        use sea_orm::sea_query::OnConflict;

        let now = Utc::now().fixed_offset();
        let active = store_qris_settings::ActiveModel {
            store_id: Set(store_id),
            image_url: Set(image_url.map(str::to_string)),
            payload: Set(Some(payload.to_string())),
            merchant_name: Set(merchant_name.map(str::to_string)),
            is_active: Set(true),
            pos_enabled: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        };

        store_qris_settings::Entity::insert(active)
            .on_conflict(
                OnConflict::column(store_qris_settings::Column::StoreId)
                    .update_columns([
                        store_qris_settings::Column::ImageUrl,
                        store_qris_settings::Column::Payload,
                        store_qris_settings::Column::MerchantName,
                        store_qris_settings::Column::IsActive,
                        store_qris_settings::Column::UpdatedAt,
                    ])
                    .to_owned(),
            )
            .exec_with_returning(db)
            .await
            .map_err(|error| error.to_string())
    }

    pub async fn update_flags(
        db: &DatabaseConnection,
        store_id: i32,
        is_active: bool,
        pos_enabled: bool,
    ) -> Result<Option<store_qris_settings::Model>, String> {
        let Some(existing) = Self::get_by_store(db, store_id).await? else {
            return Ok(None);
        };

        let mut active: store_qris_settings::ActiveModel = existing.into();
        active.is_active = Set(is_active);
        active.pos_enabled = Set(pos_enabled);
        active.updated_at = Set(Utc::now().fixed_offset());

        active
            .update(db)
            .await
            .map(Some)
            .map_err(|error| error.to_string())
    }

    pub async fn delete(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<Option<store_qris_settings::Model>, String> {
        let Some(existing) = Self::get_by_store(db, store_id).await? else {
            return Ok(None);
        };

        store_qris_settings::Entity::delete_by_id(existing.id)
            .exec(db)
            .await
            .map_err(|error| error.to_string())?;

        Ok(Some(existing))
    }
}

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, DeleteResult,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
};

use chrono::Utc;
use entity::stores;

use crate::dtos::dto_store;

pub struct StoreRepository;

impl StoreRepository {
    // ==================== CREATE STORE ====================

    pub async fn create_store(
        db: &DatabaseConnection,
        owner_id: i32,
        payload: &dto_store::CreateStoreDto,
    ) -> Result<(), String> {
        let now = Utc::now().into();

        let store_model = stores::ActiveModel {
            owner_id: ActiveValue::Set(owner_id),
            name_store: ActiveValue::Set(payload.name_store.clone()),
            addres_store: ActiveValue::Set(payload.addres_store.clone()),
            number_store: ActiveValue::Set(payload.number_store.clone()),
            logo_store: ActiveValue::Set(payload.logo_store.clone()),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        };

        store_model.insert(db).await.map_err(|e| e.to_string())?;

        Ok(())
    }

    // ==================== DELETE STORE ====================
    // Hanya menghapus toko yang berada dalam lingkup user (`allowed`).

    pub async fn delete_store(
        db: &DatabaseConnection,
        id: i32,
        allowed: Option<&[i32]>,
    ) -> Result<u64, String> {
        if let Some(ids) = allowed {
            if ids.is_empty() {
                return Ok(0);
            }
        }

        let result: DeleteResult = stores::Entity::delete_many()
            .filter(stores::Column::Id.eq(id))
            .filter(
                Condition::all()
                    .add_option(allowed.map(|ids| stores::Column::Id.is_in(ids.to_vec()))),
            )
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(result.rows_affected)
    }

    // ==================== UPDATE STORE ====================
    // Hanya memperbarui toko yang berada dalam lingkup user (`allowed`).

    pub async fn update_store(
        db: &DatabaseConnection,
        id: i32,
        allowed: Option<&[i32]>,
        payload: &dto_store::UpdateStoreDto,
    ) -> Result<dto_store::Store, String> {
        if let Some(ids) = allowed {
            if ids.is_empty() {
                return Err("Store not found".to_string());
            }
        }

        let existing_store = stores::Entity::find_by_id(id)
            .filter(
                Condition::all()
                    .add_option(allowed.map(|ids| stores::Column::Id.is_in(ids.to_vec()))),
            )
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Store not found".to_string())?;

        let mut store_model: stores::ActiveModel = existing_store.into();

        // UpdateStoreDto fields are plain Strings, so set them directly.
        store_model.name_store = ActiveValue::Set(payload.name_store.clone());
        store_model.addres_store = ActiveValue::Set(payload.addres_store.clone());
        store_model.number_store = ActiveValue::Set(payload.number_store.clone());
        store_model.logo_store = ActiveValue::Set(payload.logo_store.clone());
        store_model.updated_at = ActiveValue::Set(Some(Utc::now().into()));

        let updated = store_model.update(db).await.map_err(|e| e.to_string())?;

        Ok(Self::to_dto(updated))
    }

    // ==================== GET ALL STORES (PAGINATION) ====================

    pub async fn get_all_stores(
        db: &DatabaseConnection,
        params: &dto_store::QueryParams,
        allowed: Option<&[i32]>,
    ) -> Result<(Vec<dto_store::Store>, usize, usize), String> {
        // Tanpa toko yang diizinkan -> hasil kosong (bukan semua toko).
        if let Some(ids) = allowed {
            if ids.is_empty() {
                return Ok((Vec::new(), 0, 0));
            }
        }

        let mut query = stores::Entity::find();

        // Search by store name, address, or number.
        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(stores::Column::NameStore.contains(&params.search))
                    .add(stores::Column::AddresStore.contains(&params.search))
                    .add(stores::Column::NumberStore.contains(&params.search)),
            );
        }

        // Batasi ke toko dalam lingkup pemanggil (diturunkan dari token).
        if let Some(ids) = allowed {
            query = query.filter(stores::Column::Id.is_in(ids.to_vec()));
        }

        // Sorting direction.
        let order_direction = if params.order_direction.to_lowercase() == "desc" {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        // Sorting column.
        query = match params.order_by.to_lowercase().as_str() {
            "name" | "name_store" => query.order_by(stores::Column::NameStore, order_direction),
            "address" | "addres_store" => {
                query.order_by(stores::Column::AddresStore, order_direction)
            }
            "number" | "number_store" => {
                query.order_by(stores::Column::NumberStore, order_direction)
            }
            "owner_id" => query.order_by(stores::Column::OwnerId, order_direction),
            "created_at" => query.order_by(stores::Column::CreatedAt, order_direction),
            "updated_at" => query.order_by(stores::Column::UpdatedAt, order_direction),
            _ => query.order_by_asc(stores::Column::Id),
        };

        // Pagination.
        let page_size = params.page_size.clamp(1, 100) as u64;

        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;

        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let current_page = params.page.max(1);

        let stores = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(Self::to_dto)
            .collect::<Vec<_>>();

        Ok((stores, total_items, total_pages))
    }

    // ==================== GET STORE IDS BY OWNER ====================
    // Daftar ID toko milik owner (atau semua toko bila owner_id = None).
    // Dipakai untuk membatasi laporan/dashboard sesuai kepemilikan.

    pub async fn get_id_by_owner(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
    ) -> Result<Vec<i32>, String> {
        let query = stores::Entity::find()
            .select_only()
            .column(stores::Column::Id)
            .filter(Condition::all().add_option(owner_id.map(|id| stores::Column::OwnerId.eq(id))));

        query
            .into_tuple::<i32>()
            .all(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== GET ALL STORES (NO FILTER) ====================
    // Returns every store regardless of owner. Do not expose this
    // through a public handler.

    pub async fn get_all(db: &DatabaseConnection) -> Result<Vec<dto_store::Store>, String> {
        let stores = stores::Entity::find()
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(Self::to_dto)
            .collect::<Vec<_>>();

        Ok(stores)
    }

    // ==================== HELPER: MODEL -> DTO ====================

    fn to_dto(store: stores::Model) -> dto_store::Store {
        dto_store::Store {
            id: store.id,
            owner_id: store.owner_id,
            name_store: store.name_store,
            addres_store: store.addres_store,
            number_store: store.number_store,
            logo_store: store.logo_store,
            created_at: store.created_at.map(|v| v.to_string()).unwrap_or_default(),
            updated_at: store.updated_at.map(|v| v.to_string()).unwrap_or_default(),
        }
    }
}

use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder,
};

use chrono::Utc;

use entity::{payment_methods, store_payment_methods};

use crate::dtos::dto_payment_method;

pub struct PaymentMethodRepository;

impl PaymentMethodRepository {
    /// Status aktif metode untuk toko tertentu; default ke status master
    /// (`payment_methods.is_active`) bila baris per toko belum ada.
    pub async fn is_active_for_store(
        db: &DatabaseConnection,
        store_id: i32,
        payment_method_id: i32,
    ) -> Result<Option<bool>, String> {
        if Self::master_exists(db, payment_method_id).await? {
            Self::resolve_store_active(db, store_id, payment_method_id).await
        } else {
            Ok(None)
        }
    }

    // ==================== UPDATE ACTIVE STATUS (PER TOKO) ====================

    pub async fn update_is_active(
        db: &DatabaseConnection,
        store_id: i32,
        id: i32,
        is_active: bool,
    ) -> Result<Option<dto_payment_method::PaymentMethod>, String> {
        let existing = Self::master_exists(db, id).await?;
        if !existing {
            return Ok(None);
        }

        let now = Utc::now().into();
        let current = store_payment_methods::Entity::find()
            .filter(store_payment_methods::Column::StoreId.eq(store_id))
            .filter(store_payment_methods::Column::PaymentMethodId.eq(id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        match current {
            Some(model) => {
                let mut active: store_payment_methods::ActiveModel = model.into();
                active.is_active = ActiveValue::Set(is_active);
                active.updated_at = ActiveValue::Set(now);
                active.update(db).await.map_err(|e| e.to_string())?;
            }
            None => {
                let active = store_payment_methods::ActiveModel {
                    id: ActiveValue::NotSet,
                    store_id: ActiveValue::Set(store_id),
                    payment_method_id: ActiveValue::Set(id),
                    is_active: ActiveValue::Set(is_active),
                    created_at: ActiveValue::Set(now),
                    updated_at: ActiveValue::Set(now),
                };
                active.insert(db).await.map_err(|e| e.to_string())?;
            }
        }

        let method = payment_methods::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .map(|m| Self::to_dto(m, is_active));

        Ok(method)
    }

    // ==================== GET ALL PAYMENT METHODS (PAGINATION) ====================

    pub async fn get_all_payment_methods(
        db: &DatabaseConnection,
        params: &dto_payment_method::QueryParams,
    ) -> Result<(Vec<dto_payment_method::PaymentMethod>, usize, usize), String> {
        let mut query = payment_methods::Entity::find();

        // Search by name, code, atau deskripsi.
        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(payment_methods::Column::Name.contains(&params.search))
                    .add(payment_methods::Column::Code.contains(&params.search))
                    .add(payment_methods::Column::Description.contains(&params.search)),
            );
        }

        // Sorting direction.
        let order_direction = if params.order_direction.to_lowercase() == "desc" {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        // Sorting column.
        query = match params.order_by.to_lowercase().as_str() {
            "name" => query.order_by(payment_methods::Column::Name, order_direction),
            "code" => query.order_by(payment_methods::Column::Code, order_direction),
            "created_at" => query.order_by(payment_methods::Column::CreatedAt, order_direction),
            "updated_at" => query.order_by(payment_methods::Column::UpdatedAt, order_direction),
            _ => query.order_by_asc(payment_methods::Column::Id),
        };

        // Pemetaan status aktif toko: payment_method_id -> is_active.
        let store_active: std::collections::HashMap<i32, bool> =
            store_payment_methods::Entity::find()
                .filter(store_payment_methods::Column::StoreId.eq(params.store_id))
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|m| (m.payment_method_id, m.is_active))
                .collect();

        // Pagination.
        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);

        // Filter "hanya aktif" memakai status per toko, sehingga dilakukan
        // setelah data master diambil (daftar master berukuran kecil).
        if params.only_active {
            let all = query
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter(|m| Self::active_from_map(&store_active, m))
                .collect::<Vec<_>>();

            let total_items = all.len();
            let total_pages = if total_items == 0 {
                0
            } else {
                (total_items + page_size as usize - 1) / page_size as usize
            };
            let start = ((current_page - 1) as u64 * page_size) as usize;

            let methods = all
                .into_iter()
                .skip(start)
                .take(page_size as usize)
                .map(|m| {
                    let active = Self::active_from_map(&store_active, &m);
                    Self::to_dto(m, active)
                })
                .collect::<Vec<_>>();

            return Ok((methods, total_items, total_pages));
        }

        let paginator = query.paginate(db, page_size);
        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let methods = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|m| {
                let active = Self::active_from_map(&store_active, &m);
                Self::to_dto(m, active)
            })
            .collect::<Vec<_>>();

        Ok((methods, total_items, total_pages))
    }

    // ==================== HELPERS ====================

    async fn master_exists(db: &DatabaseConnection, id: i32) -> Result<bool, String> {
        payment_methods::Entity::find_by_id(id)
            .one(db)
            .await
            .map(|m| m.is_some())
            .map_err(|e| e.to_string())
    }

    async fn resolve_store_active(
        db: &DatabaseConnection,
        store_id: i32,
        payment_method_id: i32,
    ) -> Result<Option<bool>, String> {
        let row = store_payment_methods::Entity::find()
            .filter(store_payment_methods::Column::StoreId.eq(store_id))
            .filter(store_payment_methods::Column::PaymentMethodId.eq(payment_method_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(Some(match row {
            Some(model) => model.is_active,
            None => {
                let master = payment_methods::Entity::find_by_id(payment_method_id)
                    .one(db)
                    .await
                    .map_err(|e| e.to_string())?;
                master
                    .map(|m| Self::parse_active(&m.is_active))
                    .unwrap_or(false)
            }
        }))
    }

    /// Konversi kolom text `is_active` master ("Y"/"true"/"1").
    fn parse_active(raw: &str) -> bool {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "y" | "yes" | "true" | "1"
        )
    }

    fn active_from_map(
        map: &std::collections::HashMap<i32, bool>,
        model: &payment_methods::Model,
    ) -> bool {
        map.get(&model.id)
            .copied()
            .unwrap_or_else(|| Self::parse_active(&model.is_active))
    }

    fn to_dto(model: payment_methods::Model, active: bool) -> dto_payment_method::PaymentMethod {
        dto_payment_method::PaymentMethod {
            id: model.id,
            name: model.name,
            code: model.code,
            description: model.description,
            is_active: if active { "Y" } else { "N" }.to_string(),
        }
    }
}

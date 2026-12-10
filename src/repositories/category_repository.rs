use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, DeleteResult,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
};

use chrono::Utc;
use entity::categories;

use crate::dtos::dto_category;

pub struct CategoryRepository;

impl CategoryRepository {
    // ==================== CREATE CATEGORY ====================
    //
    // Master category dimiliki OWNER, dapat dipakai semua toko milik owner
    // yang sama. Hierarki parent/subcategory disimpan di `parent_id`.

    pub async fn create_category(
        db: &DatabaseConnection,
        owner_id: i32,
        payload: &dto_category::CreateCategoryDto,
    ) -> Result<dto_category::Category, String> {
        let now = Utc::now().into();

        let category_model = categories::ActiveModel {
            id: ActiveValue::NotSet,
            category: ActiveValue::Set(payload.category.clone()),
            status: ActiveValue::Set(payload.status.clone()),
            store_id: ActiveValue::Set(None),
            owner_id: ActiveValue::Set(Some(owner_id)),
            parent_id: ActiveValue::Set(payload.parent_id),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        };

        let created = category_model.insert(db).await.map_err(|e| e.to_string())?;

        Ok(Self::to_dto(created))
    }

    // ==================== DELETE CATEGORY ====================

    pub async fn delete_category(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        let result: DeleteResult = categories::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(result.rows_affected)
    }

    /// Kategori masih punya subcategory.
    pub async fn has_children(db: &DatabaseConnection, id: i32) -> Result<bool, String> {
        Ok(categories::Entity::find()
            .filter(categories::Column::ParentId.eq(id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .is_some())
    }

    /// Kategori masih dipakai master product.
    pub async fn has_products(db: &DatabaseConnection, id: i32) -> Result<bool, String> {
        Ok(entity::products::Entity::find()
            .filter(entity::products::Column::CategoryId.eq(id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .is_some())
    }

    /// Deteksi siklus: `candidate_parent` tidak boleh `id` itu sendiri atau
    /// turunannya.
    pub async fn is_descendant(
        db: &DatabaseConnection,
        id: i32,
        candidate_parent: i32,
    ) -> Result<bool, String> {
        let mut current = Some(candidate_parent);
        let mut guard = 0;

        while let Some(current_id) = current {
            if current_id == id {
                return Ok(true);
            }

            guard += 1;
            if guard > 100 {
                // Data korup / siklus yang sudah ada: anggap tidak aman.
                return Ok(true);
            }

            current = categories::Entity::find_by_id(current_id)
                .one(db)
                .await
                .map_err(|e| e.to_string())?
                .and_then(|c| c.parent_id);
        }

        Ok(false)
    }

    // ==================== UPDATE CATEGORY ====================

    pub async fn update_category(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_category::UpdateCategoryDto,
    ) -> Result<dto_category::Category, String> {
        let existing_category = categories::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Category not found".to_string())?;

        let mut category_model: categories::ActiveModel = existing_category.into();

        category_model.category = ActiveValue::Set(payload.category.clone());

        category_model.status = ActiveValue::Set(payload.status.clone());

        category_model.parent_id = ActiveValue::Set(payload.parent_id);

        category_model.updated_at = ActiveValue::Set(Some(Utc::now().into()));

        let updated = category_model.update(db).await.map_err(|e| e.to_string())?;

        Ok(Self::to_dto(updated))
    }

    // ==================== GET ALL CATEGORIES (PAGINATION) ====================

    pub async fn get_all_categories(
        db: &DatabaseConnection,
        params: &dto_category::QueryParams,
        allowed_owner_ids: Option<&[i32]>,
        filter_owner_id: Option<i32>,
    ) -> Result<(Vec<dto_category::Category>, usize, usize), String> {
        let mut query = categories::Entity::find();

        // Batas kepemilikan: `None` = tanpa batas (SUPER_ADMIN).
        if let Some(ids) = allowed_owner_ids {
            query = query.filter(categories::Column::OwnerId.is_in(ids.to_vec()));
        }

        if let Some(owner_id) = filter_owner_id {
            query = query.filter(categories::Column::OwnerId.eq(owner_id));
        }

        // Search by category name or status.
        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(categories::Column::Category.contains(&params.search))
                    .add(categories::Column::Status.contains(&params.search)),
            );
        }

        if let Some(parent_id) = params.parent_id {
            query = query.filter(categories::Column::ParentId.eq(parent_id));
        }

        // Sorting direction.
        let order_direction = if params.order_direction.to_lowercase() == "desc" {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        // Sorting column.
        query = match params.order_by.to_lowercase().as_str() {
            "category" => query.order_by(categories::Column::Category, order_direction),
            "status" => query.order_by(categories::Column::Status, order_direction),
            "parent_id" => query.order_by(categories::Column::ParentId, order_direction),
            "created_at" => query.order_by(categories::Column::CreatedAt, order_direction),
            "updated_at" => query.order_by(categories::Column::UpdatedAt, order_direction),
            _ => query.order_by_asc(categories::Column::Id),
        };

        // Pagination.
        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);

        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;

        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let categories = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(Self::to_dto)
            .collect::<Vec<_>>();

        Ok((categories, total_items, total_pages))
    }

    // ==================== GET CATEGORY BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_category::Category>, String> {
        let category = categories::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .map(Self::to_dto);

        Ok(category)
    }

    // ==================== HELPER: MODEL -> DTO ====================

    fn to_dto(category: categories::Model) -> dto_category::Category {
        dto_category::Category {
            id: category.id,
            category: category.category,
            status: category.status,
            store_id: category.store_id,
            owner_id: category.owner_id,
            parent_id: category.parent_id,
            created_at: category.created_at.map(|v| v.to_rfc3339()),
            updated_at: category.updated_at.map(|v| v.to_rfc3339()),
        }
    }
}

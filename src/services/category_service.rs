use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_category;
use crate::repositories::category_repository::CategoryRepository;
use crate::services::scope::{accessible_owner_ids, ensure_store_allowed, ScopeError};

const NOT_FOUND_MSG: &str = "Category not found";

crate::feature_error! {
    pub enum CategoryError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for CategoryError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => CategoryError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Category scope resolution failed: {}", e);
                CategoryError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct CategoryService;

impl CategoryService {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_category::CreateCategoryDto,
    ) -> Result<dto_category::Category, CategoryError> {
        payload.validate()?;

        let owner_id = resolve_write_owner(auth, payload.owner_id)?;

        if let Some(parent_id) = payload.parent_id {
            ensure_parent_owned(db, parent_id, owner_id).await?;
        }

        CategoryRepository::create_category(db, owner_id, payload)
            .await
            .map_err(|e| {
                tracing::error!("Create category failed: {:?}", e);
                CategoryError::Internal("Failed to create category".to_string())
            })
    }

    // ==================== LIST (PAGINATION) ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_category::QueryParams,
    ) -> Result<(Vec<dto_category::Category>, usize, usize), CategoryError> {
        let allowed_owners = accessible_owner_ids(db, auth).await.map_err(|e| {
            tracing::error!("Resolve owner scope failed: {}", e);
            CategoryError::Internal("Failed to resolve owner scope".to_string())
        })?;

        // `store_id` legacy: validasi akses toko, tetapi kategori tetap
        // dikembalikan pada level owner (dipakai semua toko owner tersebut).
        if let Some(store_id) = params.store_id {
            let store_id = i32::try_from(store_id)
                .map_err(|_| CategoryError::Validation("store_id is out of range".to_string()))?;
            ensure_store_allowed(db, auth, store_id).await?;
        }

        let filter_owner = if auth.is_global_scope() {
            params.owner_id
        } else {
            None
        };

        CategoryRepository::get_all_categories(db, params, allowed_owners.as_deref(), filter_owner)
            .await
            .map_err(|e| {
                tracing::error!("Get all categories failed: {:?}", e);
                CategoryError::Internal("Failed to get categories".to_string())
            })
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_category::Category, CategoryError> {
        let found = CategoryRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get category by ID failed: {:?}", e);
                CategoryError::Internal("Failed to get category".to_string())
            })?
            .ok_or_else(|| CategoryError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_owner_readable(db, auth, found.owner_id).await?;

        Ok(found)
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_category::UpdateCategoryDto,
    ) -> Result<dto_category::Category, CategoryError> {
        payload.validate()?;

        let existing = CategoryRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get category by ID failed: {:?}", e);
                CategoryError::Internal("Failed to get category".to_string())
            })?
            .ok_or_else(|| CategoryError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_write_owner(auth, existing.owner_id)?;

        let owner_id = existing.owner_id.ok_or_else(|| {
            CategoryError::Conflict(
                "Category has no owner; run data migration before editing".to_string(),
            )
        })?;

        if let Some(parent_id) = payload.parent_id {
            if parent_id == id {
                return Err(CategoryError::Validation(
                    "Category cannot be its own parent".to_string(),
                ));
            }

            ensure_parent_owned(db, parent_id, owner_id).await?;

            let creates_cycle = CategoryRepository::is_descendant(db, id, parent_id)
                .await
                .map_err(|e| {
                    tracing::error!("Check category hierarchy failed: {}", e);
                    CategoryError::Internal("Failed to validate category hierarchy".to_string())
                })?;

            if creates_cycle {
                return Err(CategoryError::Validation(
                    "Parent category would create a cycle".to_string(),
                ));
            }
        }

        CategoryRepository::update_category(db, id, payload)
            .await
            .map_err(|e| {
                tracing::error!("Update category failed: {:?}", e);
                if e == NOT_FOUND_MSG {
                    CategoryError::NotFound(e)
                } else {
                    CategoryError::Internal("Failed to update category".to_string())
                }
            })
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), CategoryError> {
        let existing = CategoryRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get category by ID failed: {:?}", e);
                CategoryError::Internal("Failed to get category".to_string())
            })?
            .ok_or_else(|| CategoryError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_write_owner(auth, existing.owner_id)?;

        if CategoryRepository::has_children(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Check category children failed: {}", e);
                CategoryError::Internal("Failed to delete category".to_string())
            })?
        {
            return Err(CategoryError::Conflict(
                "Category still has subcategories; move or delete them first".to_string(),
            ));
        }

        if CategoryRepository::has_products(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Check category products failed: {}", e);
                CategoryError::Internal("Failed to delete category".to_string())
            })?
        {
            return Err(CategoryError::Conflict(
                "Category is still used by products".to_string(),
            ));
        }

        match CategoryRepository::delete_category(db, id).await {
            Ok(0) => Err(CategoryError::NotFound(NOT_FOUND_MSG.to_string())),
            Ok(_) => Ok(()),
            Err(e) => {
                tracing::error!("Delete category failed: {:?}", e);
                Err(CategoryError::Internal(
                    "Failed to delete category".to_string(),
                ))
            }
        }
    }
}

// ==================== HELPERS ====================

fn resolve_write_owner(
    auth: &AuthUser,
    requested_owner_id: Option<i32>,
) -> Result<i32, CategoryError> {
    if auth.is_global_scope() {
        return requested_owner_id.ok_or_else(|| {
            CategoryError::Validation("owner_id is required for SUPER_ADMIN".to_string())
        });
    }

    if auth.is_owner() {
        return Ok(auth.id);
    }

    Err(CategoryError::Forbidden(
        "Forbidden: only OWNER can manage master categories".to_string(),
    ))
}

fn ensure_write_owner(auth: &AuthUser, owner_id: Option<i32>) -> Result<(), CategoryError> {
    if auth.is_global_scope() {
        return Ok(());
    }

    if auth.is_owner() && owner_id == Some(auth.id) {
        return Ok(());
    }

    Err(CategoryError::Forbidden(
        "Forbidden: category belongs to another owner".to_string(),
    ))
}

async fn ensure_owner_readable(
    db: &DatabaseConnection,
    auth: &AuthUser,
    owner_id: Option<i32>,
) -> Result<(), CategoryError> {
    let allowed = accessible_owner_ids(db, auth).await.map_err(|e| {
        tracing::error!("Resolve owner scope failed: {}", e);
        CategoryError::Internal("Failed to resolve owner scope".to_string())
    })?;

    match allowed {
        None => Ok(()),
        Some(ids) => {
            if owner_id.is_some_and(|id| ids.contains(&id)) {
                Ok(())
            } else {
                Err(CategoryError::Forbidden(
                    "Forbidden: category is outside your access scope".to_string(),
                ))
            }
        }
    }
}

async fn ensure_parent_owned(
    db: &DatabaseConnection,
    parent_id: i32,
    owner_id: i32,
) -> Result<(), CategoryError> {
    let parent = CategoryRepository::get_by_id(db, parent_id)
        .await
        .map_err(|e| {
            tracing::error!("Get parent category failed: {}", e);
            CategoryError::Internal("Failed to validate parent category".to_string())
        })?
        .ok_or_else(|| CategoryError::Validation("Parent category not found".to_string()))?;

    if parent.owner_id != Some(owner_id) {
        return Err(CategoryError::Validation(
            "Parent category does not belong to this owner".to_string(),
        ));
    }

    Ok(())
}

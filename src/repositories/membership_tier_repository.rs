use chrono::Utc;
use rust_decimal::Decimal;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, ConnectionTrait, DatabaseConnection, DbErr,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
};

use entity::membership_tiers;

use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_membership_tier;

/// Default tier untuk owner baru / owner yang belum punya aturan member.
pub const DEFAULT_TIERS: [(&str, i64, i64); 3] =
    [("Member", 0, 5), ("Gold", 500, 10), ("Platinum", 2000, 15)];

pub struct MembershipTierRepository;

impl MembershipTierRepository {
    // ==================== DEFAULT TIERS ====================

    /// Buat tier default hanya bila owner belum memiliki tier sama sekali.
    pub async fn ensure_defaults<C: ConnectionTrait>(db: &C, owner_id: i32) -> Result<(), DbErr> {
        let existing = membership_tiers::Entity::find()
            .filter(membership_tiers::Column::OwnerId.eq(owner_id))
            .count(db)
            .await?;

        if existing > 0 {
            return Ok(());
        }

        let now = Utc::now().fixed_offset();

        for (name, min_points, discount_percent) in DEFAULT_TIERS {
            membership_tiers::ActiveModel {
                id: ActiveValue::NotSet,
                owner_id: ActiveValue::Set(owner_id),
                name: ActiveValue::Set(name.to_string()),
                min_points: ActiveValue::Set(Decimal::from(min_points)),
                discount_percent: ActiveValue::Set(Decimal::from(discount_percent)),
                is_active: ActiveValue::Set(true),
                created_at: ActiveValue::Set(now),
                updated_at: ActiveValue::Set(now),
            }
            .insert(db)
            .await?;
        }

        Ok(())
    }

    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        owner_id: i32,
        payload: &dto_membership_tier::CreateMembershipTierDto,
    ) -> Result<dto_membership_tier::MembershipTier, String> {
        let now = Utc::now().fixed_offset();

        let model = membership_tiers::ActiveModel {
            id: ActiveValue::NotSet,
            owner_id: ActiveValue::Set(owner_id),
            name: ActiveValue::Set(payload.name.trim().to_string()),
            min_points: ActiveValue::Set(payload.min_points.unwrap_or(Decimal::ZERO)),
            discount_percent: ActiveValue::Set(payload.discount_percent),
            is_active: ActiveValue::Set(payload.is_active.unwrap_or(true)),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())?;

        Ok(Self::to_dto(model))
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_membership_tier::UpdateMembershipTierDto,
    ) -> Result<dto_membership_tier::MembershipTier, String> {
        let existing = membership_tiers::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Membership tier not found".to_string())?;

        let mut model: membership_tiers::ActiveModel = existing.into();
        model.name = ActiveValue::Set(payload.name.trim().to_string());
        model.min_points = ActiveValue::Set(payload.min_points.unwrap_or(Decimal::ZERO));
        model.discount_percent = ActiveValue::Set(payload.discount_percent);
        model.is_active = ActiveValue::Set(payload.is_active);
        model.updated_at = ActiveValue::Set(Utc::now().fixed_offset());

        let updated = model.update(db).await.map_err(|e| e.to_string())?;

        Ok(Self::to_dto(updated))
    }

    // ==================== SET ACTIVE ====================

    pub async fn set_active(
        db: &DatabaseConnection,
        id: i32,
        is_active: bool,
    ) -> Result<dto_membership_tier::MembershipTier, String> {
        let existing = membership_tiers::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Membership tier not found".to_string())?;

        let mut model: membership_tiers::ActiveModel = existing.into();
        model.is_active = ActiveValue::Set(is_active);
        model.updated_at = ActiveValue::Set(Utc::now().fixed_offset());

        let updated = model.update(db).await.map_err(|e| e.to_string())?;

        Ok(Self::to_dto(updated))
    }

    // ==================== DELETE ====================

    pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        let deleted = membership_tiers::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(deleted.rows_affected)
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_membership_tier::MembershipTier>, String> {
        let model = membership_tiers::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(model.map(Self::to_dto))
    }

    // ==================== GET ALL ====================

    pub async fn get_all(
        db: &DatabaseConnection,
        params: &dto_membership_tier::QueryParams,
        allowed_owner_ids: Option<&[i32]>,
        filter_owner: Option<i32>,
    ) -> Result<(Vec<dto_membership_tier::MembershipTier>, PaginationMeta), String> {
        let mut query = membership_tiers::Entity::find();

        if let Some(ids) = allowed_owner_ids {
            if ids.is_empty() {
                return Ok((Vec::new(), Self::empty_pagination(params)));
            }
            query = query.filter(membership_tiers::Column::OwnerId.is_in(ids.to_vec()));
        }

        if let Some(owner_id) = filter_owner {
            query = query.filter(membership_tiers::Column::OwnerId.eq(owner_id));
        }

        if params.only_active.unwrap_or(false) {
            query = query.filter(membership_tiers::Column::IsActive.eq(true));
        }

        if !params.search.trim().is_empty() {
            let search = params.search.trim();
            query = query.filter(membership_tiers::Column::Name.contains(search));
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "name" => query.order_by(membership_tiers::Column::Name, direction),
            "min_points" => query.order_by(membership_tiers::Column::MinPoints, direction),
            "discount_percent" => {
                query.order_by(membership_tiers::Column::DiscountPercent, direction)
            }
            "created_at" => query.order_by(membership_tiers::Column::CreatedAt, direction),
            "updated_at" => query.order_by(membership_tiers::Column::UpdatedAt, direction),
            _ => query.order_by_asc(membership_tiers::Column::MinPoints),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let data = models.into_iter().map(Self::to_dto).collect();

        Ok((
            data,
            PaginationMeta {
                current_page,
                page_size: page_size as usize,
                total_items,
                total_pages,
            },
        ))
    }

    // ==================== RESOLVE TIER ====================

    /// Apakah owner sudah punya tier dengan nama tersebut.
    pub async fn name_exists<C: ConnectionTrait>(
        db: &C,
        owner_id: i32,
        name: &str,
        exclude_id: Option<i32>,
    ) -> Result<bool, DbErr> {
        let mut query = membership_tiers::Entity::find()
            .filter(membership_tiers::Column::OwnerId.eq(owner_id))
            .filter(membership_tiers::Column::Name.eq(name));

        if let Some(id) = exclude_id {
            query = query.filter(membership_tiers::Column::Id.ne(id));
        }

        Ok(query.count(db).await? > 0)
    }

    // ==================== HELPERS ====================

    fn empty_pagination(params: &dto_membership_tier::QueryParams) -> PaginationMeta {
        PaginationMeta {
            current_page: params.page.max(1),
            page_size: params.page_size.clamp(1, 100),
            total_items: 0,
            total_pages: 0,
        }
    }

    fn to_dto(model: membership_tiers::Model) -> dto_membership_tier::MembershipTier {
        dto_membership_tier::MembershipTier {
            id: model.id,
            owner_id: model.owner_id,
            name: model.name,
            min_points: model.min_points,
            discount_percent: model.discount_percent,
            is_active: model.is_active,
            created_at: Some(model.created_at.to_rfc3339()),
            updated_at: Some(model.updated_at.to_rfc3339()),
        }
    }
}

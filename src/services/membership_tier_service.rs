use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_membership_tier;
use crate::repositories::membership_tier_repository::MembershipTierRepository;
use crate::services::scope::{
    accessible_owner_ids, ensure_store_allowed, store_owner_id, ScopeError,
};

const NOT_FOUND_MSG: &str = "Membership tier not found";

crate::feature_error! {
    pub enum MembershipTierError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for MembershipTierError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => {
                MembershipTierError::Forbidden(denied.message().to_string())
            }
            ScopeError::Internal(e) => {
                tracing::error!("Membership tier scope resolution failed: {}", e);
                MembershipTierError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

fn internal<E: std::fmt::Display>(context: &'static str) -> impl FnOnce(E) -> MembershipTierError {
    move |e| {
        tracing::error!("{} failed: {}", context, e);
        MembershipTierError::Internal(format!("Failed to {}", context))
    }
}

pub struct MembershipTierService;

impl MembershipTierService {
    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_membership_tier::QueryParams,
    ) -> Result<(Vec<dto_membership_tier::MembershipTier>, PaginationMeta), MembershipTierError>
    {
        let allowed_owners = accessible_owner_ids(db, auth)
            .await
            .map_err(internal("resolve owner scope"))?;

        // `store_id` dipertahankan agar UI/POS yang sudah memakai konteks toko
        // tetap berjalan; nilainya diterjemahkan ke owner pemilik toko.
        let filter_owner = match params.store_id {
            Some(store_id) => {
                ensure_store_allowed(db, auth, store_id).await?;
                Some(
                    store_owner_id(db, store_id)
                        .await
                        .map_err(internal("resolve store owner"))?
                        .ok_or_else(|| {
                            MembershipTierError::NotFound("Store not found".to_string())
                        })?,
                )
            }
            None if auth.is_global_scope() => params.owner_id,
            None => None,
        };

        // Owner yang dibuka otomatis mendapat tier default bila belum punya.
        if let Some(owner_id) = filter_owner {
            MembershipTierRepository::ensure_defaults(db, owner_id)
                .await
                .map_err(internal("initialize membership tiers"))?;
        }

        MembershipTierRepository::get_all(db, params, allowed_owners.as_deref(), filter_owner)
            .await
            .map_err(internal("get membership tiers"))
    }

    // ==================== GET BY ID ====================

    pub async fn get(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_membership_tier::MembershipTier, MembershipTierError> {
        let tier = MembershipTierRepository::get_by_id(db, id)
            .await
            .map_err(internal("get membership tier"))?
            .ok_or_else(|| MembershipTierError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_owner_readable(db, auth, tier.owner_id).await?;

        Ok(tier)
    }

    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_membership_tier::CreateMembershipTierDto,
    ) -> Result<dto_membership_tier::MembershipTier, MembershipTierError> {
        payload.validate()?;

        let owner_id = resolve_write_owner(db, auth, payload.owner_id, payload.store_id).await?;

        let min_points = payload.min_points.unwrap_or(Decimal::ZERO);
        Self::validate_rule(&payload.name, min_points, payload.discount_percent)?;
        ensure_name_available(db, owner_id, &payload.name, None).await?;

        MembershipTierRepository::create(db, owner_id, payload)
            .await
            .map_err(internal("create membership tier"))
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_membership_tier::UpdateMembershipTierDto,
    ) -> Result<dto_membership_tier::MembershipTier, MembershipTierError> {
        payload.validate()?;

        // Pastikan tier ada dan owner-nya boleh diakses.
        let existing = Self::get(db, auth, id).await?;
        ensure_owner_writable(db, auth, existing.owner_id).await?;

        let min_points = payload.min_points.unwrap_or(Decimal::ZERO);
        Self::validate_rule(&payload.name, min_points, payload.discount_percent)?;
        ensure_name_available(db, existing.owner_id, &payload.name, Some(id)).await?;

        MembershipTierRepository::update(db, id, payload)
            .await
            .map_err(internal("update membership tier"))
    }

    // ==================== SET ACTIVE ====================

    pub async fn set_active(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        is_active: bool,
    ) -> Result<dto_membership_tier::MembershipTier, MembershipTierError> {
        let existing = Self::get(db, auth, id).await?;
        ensure_owner_writable(db, auth, existing.owner_id).await?;

        MembershipTierRepository::set_active(db, id, is_active)
            .await
            .map_err(internal("update membership tier status"))
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), MembershipTierError> {
        let existing = Self::get(db, auth, id).await?;
        ensure_owner_writable(db, auth, existing.owner_id).await?;

        let deleted = MembershipTierRepository::delete(db, id)
            .await
            .map_err(internal("delete membership tier"))?;

        if deleted == 0 {
            return Err(MembershipTierError::NotFound(NOT_FOUND_MSG.to_string()));
        }

        Ok(())
    }

    // ==================== HELPERS ====================

    fn validate_rule(
        name: &str,
        min_points: Decimal,
        discount_percent: Decimal,
    ) -> Result<(), MembershipTierError> {
        if name.trim().is_empty() {
            return Err(MembershipTierError::Validation(
                "Tier name cannot be empty".to_string(),
            ));
        }

        if min_points < Decimal::ZERO {
            return Err(MembershipTierError::Validation(
                "Minimum points cannot be negative".to_string(),
            ));
        }

        if discount_percent < Decimal::ZERO || discount_percent > Decimal::from(100) {
            return Err(MembershipTierError::Validation(
                "Discount percent must be between 0 and 100".to_string(),
            ));
        }

        Ok(())
    }
}

/// Owner tujuan saat membuat tier. OWNER selalu memakai identitas token;
/// MANAGER memakai owner dari toko yang dipilih; SUPER_ADMIN wajib menyebut
/// `owner_id` (atau `store_id` sebagai cadangan).
async fn resolve_write_owner(
    db: &DatabaseConnection,
    auth: &AuthUser,
    requested_owner_id: Option<i32>,
    requested_store_id: Option<i32>,
) -> Result<i32, MembershipTierError> {
    if auth.is_global_scope() {
        if let Some(owner_id) = requested_owner_id {
            return Ok(owner_id);
        }
        if let Some(store_id) = requested_store_id {
            return store_owner_id(db, store_id)
                .await
                .map_err(internal("resolve store owner"))?
                .ok_or_else(|| MembershipTierError::NotFound("Store not found".to_string()));
        }
        return Err(MembershipTierError::Validation(
            "owner_id is required for SUPER_ADMIN".to_string(),
        ));
    }

    if auth.is_owner() {
        return Ok(auth.id);
    }

    if matches!(auth.parsed_role(), Some(Role::Manager)) {
        let store_id = requested_store_id.ok_or_else(|| {
            MembershipTierError::Validation("store_id is required for this account".to_string())
        })?;
        ensure_store_allowed(db, auth, store_id).await?;
        return store_owner_id(db, store_id)
            .await
            .map_err(internal("resolve store owner"))?
            .ok_or_else(|| MembershipTierError::NotFound("Store not found".to_string()));
    }

    Err(MembershipTierError::Forbidden(
        "Forbidden: only OWNER or MANAGER can manage membership tiers".to_string(),
    ))
}

/// Pastikan tier milik owner yang bisa dibaca user.
async fn ensure_owner_readable(
    db: &DatabaseConnection,
    auth: &AuthUser,
    owner_id: i32,
) -> Result<(), MembershipTierError> {
    let allowed = accessible_owner_ids(db, auth)
        .await
        .map_err(internal("resolve owner scope"))?;

    match allowed {
        None => Ok(()),
        Some(ids) if ids.contains(&owner_id) => Ok(()),
        Some(_) => Err(MembershipTierError::Forbidden(
            "Forbidden: membership tier is outside your access scope".to_string(),
        )),
    }
}

/// Pastikan user boleh mengubah tier milik owner ini.
async fn ensure_owner_writable(
    db: &DatabaseConnection,
    auth: &AuthUser,
    owner_id: i32,
) -> Result<(), MembershipTierError> {
    if !matches!(
        auth.parsed_role(),
        Some(Role::SuperAdmin) | Some(Role::Owner) | Some(Role::Manager)
    ) {
        return Err(MembershipTierError::Forbidden(
            "Forbidden: only OWNER or MANAGER can manage membership tiers".to_string(),
        ));
    }

    if auth.is_global_scope() {
        return Ok(());
    }

    let allowed = accessible_owner_ids(db, auth)
        .await
        .map_err(internal("resolve owner scope"))?;

    if allowed.is_some_and(|ids| ids.contains(&owner_id)) {
        Ok(())
    } else {
        Err(MembershipTierError::Forbidden(
            "Forbidden: membership tier belongs to another owner".to_string(),
        ))
    }
}

/// Nama tier unik per owner (juga dijaga unique index di database).
async fn ensure_name_available(
    db: &DatabaseConnection,
    owner_id: i32,
    name: &str,
    exclude_id: Option<i32>,
) -> Result<(), MembershipTierError> {
    let name = name.trim();

    let exists = MembershipTierRepository::name_exists(db, owner_id, name, exclude_id)
        .await
        .map_err(internal("check membership tier name"))?;

    if exists {
        return Err(MembershipTierError::Conflict(format!(
            "Tier name \"{}\" is already used by this owner",
            name
        )));
    }

    Ok(())
}

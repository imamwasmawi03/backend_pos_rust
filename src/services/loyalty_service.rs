use rust_decimal::Decimal;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter};
use validator::Validate;

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_loyalty::{self, POINT_TYPE_ADJUSTMENT, REFERENCE_MANUAL};
use crate::repositories::loyalty_repository::{
    resolve_owner_tier_by_points, LedgerDirection, LedgerEntry, LoyaltyRepository,
};
use crate::repositories::membership_tier_repository::MembershipTierRepository;
use crate::services::scope::{
    accessible_owner_ids, accessible_store_scope, ensure_store_allowed, store_owner_id, ScopeError,
};

const MEMBER_NOT_FOUND: &str = "Member not found";

crate::feature_error! {
    pub enum LoyaltyError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for LoyaltyError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => LoyaltyError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Loyalty scope resolution failed: {}", e);
                LoyaltyError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct LoyaltyService;

impl LoyaltyService {
    // ==================== PENGATURAN ====================

    pub async fn get_settings(
        db: &DatabaseConnection,
        auth: &AuthUser,
    ) -> Result<dto_loyalty::LoyaltySettings, LoyaltyError> {
        let owner_id = resolve_manage_owner(db, auth, None, None).await?;
        let model = LoyaltyRepository::ensure_settings(db, owner_id)
            .await
            .map_err(internal("get loyalty settings"))?;

        Ok(to_settings(model))
    }

    pub async fn update_settings(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_loyalty::UpdateLoyaltySettingsDto,
    ) -> Result<dto_loyalty::LoyaltySettings, LoyaltyError> {
        payload.validate()?;
        let owner_id = resolve_manage_owner(db, auth, None, None).await?;

        if payload.earn_rate <= Decimal::ZERO {
            return Err(LoyaltyError::Validation(
                "earn_rate must be greater than 0".to_string(),
            ));
        }

        if payload.redeem_value <= Decimal::ZERO {
            return Err(LoyaltyError::Validation(
                "redeem_value must be greater than 0".to_string(),
            ));
        }

        if payload.min_redeem < Decimal::ZERO {
            return Err(LoyaltyError::Validation(
                "min_redeem cannot be negative".to_string(),
            ));
        }

        if payload.earn_rate > Decimal::from(dto_loyalty::MAX_EARN_RATE) {
            return Err(LoyaltyError::Validation(format!(
                "earn_rate must be at most {}",
                dto_loyalty::MAX_EARN_RATE
            )));
        }

        if payload.redeem_value > Decimal::from(dto_loyalty::MAX_REDEEM_VALUE) {
            return Err(LoyaltyError::Validation(format!(
                "redeem_value must be at most {}",
                dto_loyalty::MAX_REDEEM_VALUE
            )));
        }

        let model = LoyaltyRepository::update_settings(db, owner_id, payload)
            .await
            .map_err(internal("update loyalty settings"))?;

        audit(
            db,
            "UPDATE_SETTINGS",
            auth,
            None,
            None,
            owner_id,
            Some("Loyalty settings updated".to_string()),
            Some(serde_json::json!({
                "loyalty_enabled": model.loyalty_enabled,
                "earn_rate": model.earn_rate.to_string(),
                "redeem_value": model.redeem_value.to_string(),
                "min_redeem": model.min_redeem.to_string(),
                "expiry_days": model.expiry_days,
            })),
        )
        .await;

        Ok(to_settings(model))
    }

    // ==================== MEMBER ====================

    pub async fn create_member(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_loyalty::CreateMemberDto,
    ) -> Result<dto_loyalty::Member, LoyaltyError> {
        payload.validate()?;

        let owner_id = resolve_manage_owner(db, auth, payload.store_id, payload.owner_id).await?;

        // Toko asal: konteks request, atau toko pertama milik owner.
        let store_id = match payload.store_id {
            Some(store_id) => {
                ensure_owner_store(db, owner_id, store_id).await?;
                store_id
            }
            None => first_owner_store(db, owner_id, auth).await?,
        };

        // Tier manual harus milik owner yang sama dan aktif.
        if let Some(tier_id) = payload.membership_tier_id {
            if crate::repositories::loyalty_repository::find_owner_tier(db, owner_id, tier_id)
                .await
                .map_err(internal("check member tier"))?
                .is_none()
            {
                return Err(LoyaltyError::Validation(
                    "membership_tier_id is not an active tier of this owner".to_string(),
                ));
            }
        }

        // Tier default bila tidak dipilih: buat tier bawaan owner lalu petakan.
        MembershipTierRepository::ensure_defaults(db, owner_id)
            .await
            .map_err(|e| internal("prepare default tiers")(e.to_string()))?;

        let created = LoyaltyRepository::create_member(db, owner_id, store_id, auth.id, payload)
            .await
            .map_err(|e| {
                if LoyaltyRepository::is_duplicate_membership(&e) {
                    LoyaltyError::Conflict(
                        "Membership number is already used by another member".to_string(),
                    )
                } else {
                    map_member_error(e, "create member")
                }
            })?;

        // Tanpa tier manual: pilih tier berdasarkan point awal.
        let created = if payload.membership_tier_id.is_none() {
            let points = created.points.unwrap_or(Decimal::ZERO);
            match resolve_owner_tier_by_points(db, owner_id, points)
                .await
                .map_err(internal("resolve default tier"))?
            {
                Some(tier) => {
                    use sea_orm::{ActiveModelTrait, ActiveValue};
                    let mut active: entity::customers::ActiveModel = created.into();
                    active.membership_tier_id = ActiveValue::Set(Some(tier.id));
                    active
                        .update(db)
                        .await
                        .map_err(|e| internal("apply default tier")(e.to_string()))?
                }
                None => created,
            }
        } else {
            created
        };

        audit(
            db,
            "CREATE_MEMBER",
            auth,
            Some(store_id),
            Some(created.id),
            owner_id,
            Some(format!("Member {} created", created.name)),
            Some(serde_json::json!({
                "membership_number": created.membership_number,
                "name": created.name,
            })),
        )
        .await;

        single_member(db, created).await
    }

    pub async fn list_members(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_loyalty::MemberQueryParams,
    ) -> Result<(Vec<dto_loyalty::Member>, usize, usize), LoyaltyError> {
        let allowed = accessible_owner_ids(db, auth)
            .await
            .map_err(internal("resolve owner scope"))?;

        LoyaltyRepository::list_members(db, params, allowed.as_deref(), params.owner_id)
            .await
            .map_err(internal("list members"))
    }

    pub async fn member_summary(
        db: &DatabaseConnection,
        auth: &AuthUser,
    ) -> Result<dto_loyalty::MemberSummary, LoyaltyError> {
        let allowed = accessible_owner_ids(db, auth)
            .await
            .map_err(internal("resolve owner scope"))?;

        LoyaltyRepository::member_summary(db, allowed.as_deref(), None)
            .await
            .map_err(internal("member summary"))
    }

    pub async fn get_member(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_loyalty::Member, LoyaltyError> {
        let model = load_readable_member(db, auth, id).await?;
        single_member(db, model).await
    }

    pub async fn update_member(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_loyalty::UpdateMemberDto,
    ) -> Result<dto_loyalty::Member, LoyaltyError> {
        payload.validate()?;

        let existing = load_writable_member(db, auth, None, id).await?;
        let owner_id = existing
            .owner_id
            .ok_or_else(|| LoyaltyError::Internal("Member has no owner".to_string()))?;

        if let Some(Some(tier_id)) = payload.membership_tier_id {
            if crate::repositories::loyalty_repository::find_owner_tier(db, owner_id, tier_id)
                .await
                .map_err(internal("check member tier"))?
                .is_none()
            {
                return Err(LoyaltyError::Validation(
                    "membership_tier_id is not an active tier of this owner".to_string(),
                ));
            }
        }

        let updated = LoyaltyRepository::update_member(db, owner_id, existing, payload)
            .await
            .map_err(|e| {
                if LoyaltyRepository::is_duplicate_membership(&e) {
                    LoyaltyError::Conflict(
                        "Membership number is already used by another member".to_string(),
                    )
                } else {
                    map_member_error(e, "update member")
                }
            })?;

        audit(
            db,
            "UPDATE_MEMBER",
            auth,
            Some(updated.store_id),
            Some(updated.id),
            owner_id,
            Some(format!("Member {} updated", updated.name)),
            Some(serde_json::json!({ "fields": changed_member_fields(payload) })),
        )
        .await;

        single_member(db, updated).await
    }

    pub async fn delete_member(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), LoyaltyError> {
        let existing = load_writable_member(db, auth, None, id).await?;

        if existing.points.unwrap_or(Decimal::ZERO) > Decimal::ZERO {
            return Err(LoyaltyError::Conflict(
                "Member still has point balance; adjust points to 0 or deactivate instead of deleting"
                    .to_string(),
            ));
        }

        let has_history = existing.id > 0
            && entity::loyalty_points::Entity::find()
                .filter(entity::loyalty_points::Column::CustomerId.eq(existing.id))
                .count(db)
                .await
                .map_err(|e| internal("check point history")(e.to_string()))?
                > 0;

        if has_history {
            return Err(LoyaltyError::Conflict(
                "Member has point history and cannot be deleted; deactivate the member instead"
                    .to_string(),
            ));
        }

        match crate::repositories::customer_repository::CustomerRepository::delete_customer(db, id)
            .await
        {
            Ok(0) => Err(LoyaltyError::NotFound(MEMBER_NOT_FOUND.to_string())),
            Ok(_) => {
                audit(
                    db,
                    "DELETE_MEMBER",
                    auth,
                    Some(existing.store_id),
                    Some(existing.id),
                    existing.owner_id.unwrap_or(auth.id),
                    Some("Member deleted".to_string()),
                    Some(serde_json::json!({
                        "membership_number": existing.membership_number,
                        "name": existing.name,
                    })),
                )
                .await;
                Ok(())
            }
            Err(e) => Err(internal("delete member")(e)),
        }
    }

    // ==================== RIWAYAT & ADJUSTMENT ====================

    pub async fn point_history(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_loyalty::PointHistoryQueryParams,
    ) -> Result<(Vec<dto_loyalty::PointHistoryItem>, usize, usize), LoyaltyError> {
        // Riwayat selalu dibatasi ke owner yang bisa diakses user.
        let allowed = accessible_owner_ids(db, auth)
            .await
            .map_err(internal("resolve owner scope"))?;

        LoyaltyRepository::list_point_history(db, params, allowed.as_deref())
            .await
            .map_err(internal("list point history"))
    }

    pub async fn adjust_points(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_loyalty::AdjustPointDto,
    ) -> Result<dto_loyalty::Member, LoyaltyError> {
        payload.validate()?;

        if payload.points == Decimal::ZERO {
            return Err(LoyaltyError::Validation(
                "points must not be zero".to_string(),
            ));
        }

        let existing = load_writable_member(db, auth, payload.store_id, id).await?;
        let owner_id = existing
            .owner_id
            .ok_or_else(|| LoyaltyError::Internal("Member has no owner".to_string()))?;

        let points = payload.points.round_dp(0);
        if points != payload.points {
            return Err(LoyaltyError::Validation(
                "points must be a whole number".to_string(),
            ));
        }

        let direction = if points > Decimal::ZERO {
            LedgerDirection::Credit
        } else {
            LedgerDirection::Debit
        };

        let outcome = LoyaltyRepository::record(
            db,
            LedgerEntry {
                owner_id,
                customer_id: existing.id,
                store_id: payload.store_id.or(Some(existing.store_id)),
                transaction_type: POINT_TYPE_ADJUSTMENT,
                direction,
                points: points.abs(),
                reference_type: Some(REFERENCE_MANUAL),
                reference_id: None,
                order_id: None,
                order_number: None,
                description: Some(format!("Manual adjustment: {}", payload.reason.trim())),
                created_by: Some(auth.id),
                expires_at: None,
            },
        )
        .await
        .map_err(map_member_error_with("adjust points"))?;

        // Penyesuaian negatif yang melebihi saldo tetap dicatat sebagian;
        // beri tahu pemanggil agar selisihnya tidak dianggap hilang.
        if outcome.shortfall > Decimal::ZERO {
            tracing::warn!(
                "Point adjustment for member {} requested {} but only {} could be debited",
                existing.id,
                points.abs(),
                outcome.balance_before
            );
        }

        audit(
            db,
            "ADJUST_POINTS",
            auth,
            payload.store_id.or(Some(existing.store_id)),
            Some(existing.id),
            owner_id,
            Some(format!(
                "Point adjusted {} (reason: {})",
                points,
                payload.reason.trim()
            )),
            Some(serde_json::json!({
                "delta": points.to_string(),
                "booked": if points > Decimal::ZERO {
                    outcome.balance_after - outcome.balance_before
                } else {
                    outcome.balance_before - outcome.balance_after
                }
                .to_string(),
                "shortfall": outcome.shortfall.to_string(),
                "balance_before": outcome.balance_before.to_string(),
                "balance_after": outcome.balance_after.to_string(),
                "reason": payload.reason.trim(),
            })),
        )
        .await;

        let refreshed = LoyaltyRepository::get_customer(db, existing.id)
            .await
            .map_err(internal("reload member"))?
            .ok_or_else(|| LoyaltyError::NotFound(MEMBER_NOT_FOUND.to_string()))?;

        single_member(db, refreshed).await
    }

    // ==================== POS: INFO MEMBER ====================

    /// Ringkasan member untuk halaman checkout POS.
    pub async fn checkout_info(
        db: &DatabaseConnection,
        auth: &AuthUser,
        customer_id: i32,
        store_id: i32,
        amount_hint: Option<Decimal>,
    ) -> Result<dto_loyalty::MemberCheckoutInfo, LoyaltyError> {
        // Kasir hanya boleh melihat member yang bisa dipakai di tokonya.
        ensure_store_allowed(db, auth, store_id).await?;

        let customer = LoyaltyRepository::get_customer(db, customer_id)
            .await
            .map_err(internal("load member"))?
            .ok_or_else(|| LoyaltyError::NotFound(MEMBER_NOT_FOUND.to_string()))?;

        // Member lintas toko: pastikan pemilik member sama dengan pemilik toko.
        let store_owner = store_owner_id(db, store_id)
            .await
            .map_err(internal("resolve store owner"))?;

        if customer.owner_id.is_none() || customer.owner_id != store_owner {
            return Err(LoyaltyError::NotFound(MEMBER_NOT_FOUND.to_string()));
        }

        let owner_id = customer.owner_id.unwrap_or_default();
        let settings = LoyaltyRepository::ensure_settings(db, owner_id)
            .await
            .map_err(internal("load loyalty settings"))?;

        let is_active = customer.is_active.eq_ignore_ascii_case("true");
        let points = customer.points.unwrap_or(Decimal::ZERO);
        let amount = amount_hint.unwrap_or(Decimal::ZERO).max(Decimal::ZERO);

        let earn_enabled = settings.loyalty_enabled && customer.is_member && is_active;
        let estimated_earn = if earn_enabled && settings.earn_rate > Decimal::ZERO {
            (amount / settings.earn_rate).floor()
        } else {
            Decimal::ZERO
        };

        let (max_redeemable, blocked) = if !settings.loyalty_enabled {
            (
                Decimal::ZERO,
                Some("Loyalty program is disabled by the owner".to_string()),
            )
        } else if !customer.is_member {
            (Decimal::ZERO, Some("Customer is not a member".to_string()))
        } else if !is_active {
            (Decimal::ZERO, Some("Member is inactive".to_string()))
        } else if points < settings.min_redeem {
            (
                Decimal::ZERO,
                Some(format!("Minimum redeem is {} points", settings.min_redeem)),
            )
        } else {
            (points, None)
        };

        Ok(dto_loyalty::MemberCheckoutInfo {
            customer_id: customer.id,
            name: customer.name,
            membership_number: customer.membership_number,
            is_member: customer.is_member,
            is_active,
            loyalty_enabled: settings.loyalty_enabled,
            points,
            min_redeem: settings.min_redeem,
            redeem_value: settings.redeem_value,
            earn_rate: settings.earn_rate,
            estimated_earn,
            max_redeemable,
            max_discount: max_redeemable * settings.redeem_value,
            redeem_blocked_reason: blocked,
        })
    }

    // ==================== AUDIT ====================

    pub async fn audit_logs(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_loyalty::PointHistoryQueryParams,
    ) -> Result<(Vec<dto_loyalty::LoyaltyAuditLog>, usize, usize), LoyaltyError> {
        let scope = accessible_store_scope(db, auth)
            .await
            .map_err(internal("resolve store scope"))?;

        LoyaltyRepository::list_audit(db, params, scope.ids().as_deref())
            .await
            .map_err(internal("list loyalty audit"))
    }
}

// ==================== HELPERS ====================

fn to_settings(model: entity::owner_loyalty_settings::Model) -> dto_loyalty::LoyaltySettings {
    dto_loyalty::LoyaltySettings {
        id: model.id,
        owner_id: model.owner_id,
        loyalty_enabled: model.loyalty_enabled,
        earn_rate: model.earn_rate,
        redeem_value: model.redeem_value,
        min_redeem: model.min_redeem,
        expiry_days: model.expiry_days,
        created_at: model.created_at.to_rfc3339(),
        updated_at: model.updated_at.to_rfc3339(),
    }
}

async fn single_member(
    db: &DatabaseConnection,
    model: entity::customers::Model,
) -> Result<dto_loyalty::Member, LoyaltyError> {
    LoyaltyRepository::to_member_dtos(db, vec![model])
        .await
        .map_err(internal("map member"))?
        .into_iter()
        .next()
        .ok_or_else(|| LoyaltyError::NotFound(MEMBER_NOT_FOUND.to_string()))
}

/// Owner tujuan operasi tulis (pengaturan/member).
///
/// - `SUPER_ADMIN` wajib `owner_id`.
/// - `OWNER` memakai identitas token.
/// - `MANAGER` diturunkan dari owner toko yang sedang aktif.
async fn resolve_manage_owner(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: Option<i32>,
    requested_owner_id: Option<i32>,
) -> Result<i32, LoyaltyError> {
    {
        if auth.is_global_scope() {
            return match requested_owner_id.or(store_id) {
                Some(owner_id) => Ok(owner_id),
                None => Err(LoyaltyError::Validation(
                    "owner_id is required for SUPER_ADMIN".to_string(),
                )),
            };
        }

        if auth.is_owner() {
            if let Some(store_id) = store_id {
                ensure_store_allowed(db, auth, store_id).await?;
            }
            return Ok(auth.id);
        }

        match auth.parsed_role() {
            Some(Role::Manager) => {
                let store_id = store_id.ok_or_else(|| {
                    LoyaltyError::Validation("store_id is required for this account".to_string())
                })?;
                ensure_store_allowed(db, auth, store_id).await?;
                store_owner_id(db, store_id)
                    .await
                    .map_err(internal("resolve store owner"))?
                    .ok_or_else(|| {
                        LoyaltyError::Internal(
                            "Store has no owner; cannot resolve member owner".to_string(),
                        )
                    })
            }
            _ => Err(LoyaltyError::Forbidden(
                "Forbidden: only OWNER or MANAGER can manage members".to_string(),
            )),
        }
    }
}

async fn ensure_owner_store(
    db: &DatabaseConnection,
    owner_id: i32,
    store_id: i32,
) -> Result<(), LoyaltyError> {
    match store_owner_id(db, store_id)
        .await
        .map_err(internal("resolve store owner"))?
    {
        Some(id) if id == owner_id => Ok(()),
        _ => Err(LoyaltyError::Forbidden(
            "Forbidden: store does not belong to this owner".to_string(),
        )),
    }
}

async fn first_owner_store(
    db: &DatabaseConnection,
    owner_id: i32,
    auth: &AuthUser,
) -> Result<i32, LoyaltyError> {
    // MANAGER/CASHIER: pakai toko tempat ia bertugas.
    let scope = accessible_store_scope(db, auth)
        .await
        .map_err(internal("resolve store scope"))?;

    if let Some(ids) = scope.ids() {
        if let Some(first) = ids.first() {
            return Ok(*first);
        }
    }

    entity::stores::Entity::find()
        .filter(entity::stores::Column::OwnerId.eq(owner_id))
        .one(db)
        .await
        .map_err(|e| internal("find owner store")(e.to_string()))?
        .map(|s| s.id)
        .ok_or_else(|| {
            LoyaltyError::Validation(
                "owner has no store; a store is required to register a member".to_string(),
            )
        })
}

/// Member yang boleh dibaca user (lingkup owner).
async fn load_readable_member(
    db: &DatabaseConnection,
    auth: &AuthUser,
    id: i32,
) -> Result<entity::customers::Model, LoyaltyError> {
    let model = LoyaltyRepository::get_customer(db, id)
        .await
        .map_err(internal("load member"))?
        .ok_or_else(|| LoyaltyError::NotFound(MEMBER_NOT_FOUND.to_string()))?;

    let allowed = accessible_owner_ids(db, auth)
        .await
        .map_err(internal("resolve owner scope"))?;

    let owner_id = model
        .owner_id
        .ok_or_else(|| LoyaltyError::NotFound(MEMBER_NOT_FOUND.to_string()))?;

    match allowed {
        None => Ok(model),
        Some(ids) if ids.contains(&owner_id) => Ok(model),
        Some(_) => Err(LoyaltyError::Forbidden(
            "Forbidden: member belongs to another owner".to_string(),
        )),
    }
}

/// Member yang boleh diubah user (OWNER/MANAGER dalam lingkup owner).
async fn load_writable_member(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: Option<i32>,
    id: i32,
) -> Result<entity::customers::Model, LoyaltyError> {
    let model = load_readable_member(db, auth, id).await?;

    if auth.is_global_scope() || auth.is_owner() {
        return Ok(model);
    }

    let owner_id = model
        .owner_id
        .ok_or_else(|| LoyaltyError::NotFound(MEMBER_NOT_FOUND.to_string()))?;

    let scoped_owner = resolve_manage_owner(db, auth, store_id, None).await?;
    if scoped_owner != owner_id {
        return Err(LoyaltyError::Forbidden(
            "Forbidden: member belongs to another owner".to_string(),
        ));
    }

    Ok(model)
}

fn changed_member_fields(payload: &dto_loyalty::UpdateMemberDto) -> Vec<&'static str> {
    let mut fields = Vec::new();
    let mut push = |sent: bool, name: &'static str| {
        if sent {
            fields.push(name);
        }
    };

    push(payload.name.is_some(), "name");
    push(payload.phone.is_some(), "phone");
    push(payload.email.is_some(), "email");
    push(payload.address.is_some(), "address");
    push(payload.gender.is_some(), "gender");
    push(payload.member_notes.is_some(), "member_notes");
    push(payload.is_active.is_some(), "is_active");
    push(payload.membership_tier_id.is_some(), "membership_tier_id");
    push(payload.membership_number.is_some(), "membership_number");
    fields
}

#[allow(clippy::too_many_arguments)]
async fn audit(
    db: &DatabaseConnection,
    action: &str,
    auth: &AuthUser,
    store_id: Option<i32>,
    entity_id: Option<i32>,
    owner_id: i32,
    description: Option<String>,
    metadata: Option<serde_json::Value>,
) {
    if let Err(e) = LoyaltyRepository::insert_audit(
        db,
        crate::repositories::loyalty_repository::AuditLogEntry {
            module: crate::repositories::loyalty_repository::AUDIT_MODULE,
            action,
            entity_type: "MEMBER",
            entity_id,
            store_id,
            user_id: auth.id,
            description,
            metadata: Some(serde_json::json!({
                "owner_id": owner_id,
                "changes": metadata,
            })),
        },
    )
    .await
    {
        tracing::error!("Write loyalty audit log failed ({}): {}", action, e);
    }
}

fn internal(context: &'static str) -> impl FnOnce(String) -> LoyaltyError {
    move |e| {
        tracing::error!("Loyalty {} failed: {}", context, e);
        LoyaltyError::Internal(format!("Failed to {}", context))
    }
}

fn map_member_error(error: String, context: &'static str) -> LoyaltyError {
    if LoyaltyRepository::is_duplicate_membership(&error) {
        return LoyaltyError::Conflict(
            "Membership number is already used by another member".to_string(),
        );
    }
    if error.contains("already used") || error.contains("already exists") {
        return LoyaltyError::Conflict(error);
    }
    if error.contains("cannot be negative")
        || error.contains("cannot be empty")
        || error.contains("no store")
    {
        return LoyaltyError::Validation(error);
    }
    tracing::error!("Loyalty {} failed: {}", context, error);
    LoyaltyError::Internal(format!("Failed to {}", context))
}

fn map_member_error_with(context: &'static str) -> impl FnOnce(String) -> LoyaltyError {
    move |e| map_member_error(e, context)
}

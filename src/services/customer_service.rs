use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_customer;
use crate::repositories::customer_repository::CustomerRepository;
use crate::services::scope::{
    accessible_owner_ids, ensure_store_allowed, resolve_store_scope, store_owner_id, ScopeError,
};

const NOT_FOUND_MSG: &str = "Customer not found";

crate::feature_error! {
    pub enum CustomerError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for CustomerError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => CustomerError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Customer scope resolution failed: {}", e);
                CustomerError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct CustomerService;

/// Owner penanggung jawab data member untuk sebuah toko.
///
/// Hanya pemanggil dengan cakupan manajemen (OWNER di tokonya, MANAGER toko,
/// atau SUPER_ADMIN) yang boleh mendaftarkan pelanggan sebagai member, karena
/// member, saldo point, dan riwayat point dimiliki owner (lintas toko).
async fn management_owner_id(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: i32,
) -> Result<Option<i32>, CustomerError> {
    let allowed = accessible_owner_ids(db, auth).await.map_err(|e| {
        tracing::error!("Member owner scope resolution failed: {}", e);
        CustomerError::Internal("Failed to resolve store scope".to_string())
    })?;

    let owner = store_owner_id(db, store_id).await.map_err(|e| {
        tracing::error!("Resolve store owner failed: {}", e);
        CustomerError::Internal("Failed to resolve store scope".to_string())
    })?;

    match (owner, allowed) {
        (Some(owner), None) => Ok(Some(owner)),
        (Some(owner), Some(ids)) if ids.contains(&owner) => Ok(Some(owner)),
        (Some(_), Some(_)) => Err(CustomerError::Forbidden(
            "You cannot register a member for this store".to_string(),
        )),
        (None, _) => Err(CustomerError::Internal(
            "Store owner is not configured".to_string(),
        )),
    }
}

impl CustomerService {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_customer::CreateCustomerDto,
    ) -> Result<(), CustomerError> {
        payload.validate()?;

        // store_id dari body wajib milik pemanggil.
        ensure_store_allowed(db, auth, payload.store_id).await?;

        let member_owner_id = if payload.is_member.unwrap_or(false) {
            management_owner_id(db, auth, payload.store_id).await?
        } else {
            None
        };

        let created = CustomerRepository::create_customer_with_owner(db, payload, member_owner_id)
            .await
            .map_err(|e| {
                tracing::error!("Create customer failed: {:?}", e);
                CustomerError::Internal("Failed to create customer".to_string())
            })?;

        // Tier default sesuai saldo point bila tier tidak dipilih.
        if created.is_member && created.membership_tier_id.is_none() {
            if let Some(owner) = member_owner_id {
                if let Ok(Some(tier)) =
                    crate::repositories::loyalty_repository::resolve_owner_tier_by_points(
                        db,
                        owner,
                        created.points.unwrap_or_default(),
                    )
                    .await
                {
                    use sea_orm::{ActiveModelTrait, ActiveValue};
                    let mut active: entity::customers::ActiveModel = created.into();
                    active.membership_tier_id = ActiveValue::Set(Some(tier.id));
                    if let Err(e) = active.update(db).await {
                        tracing::warn!("Apply default member tier failed: {}", e);
                    }
                }
            }
        }

        Ok(())
    }

    // ==================== LIST (PAGINATION) ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_customer::QueryParams,
    ) -> Result<(Vec<dto_customer::Customer>, usize, usize), CustomerError> {
        let scope = resolve_store_scope(db, auth, params.store_id.map(|v| v as i32)).await?;
        let store_ids = scope.ids();

        CustomerRepository::get_all_customers(db, params, store_ids.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get all customers failed: {:?}", e);
                CustomerError::Internal("Failed to get customers".to_string())
            })
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_customer::Customer, CustomerError> {
        let found = CustomerRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get customer by ID failed: {:?}", e);
                CustomerError::Internal("Failed to get customer".to_string())
            })?
            .ok_or_else(|| CustomerError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, found.store_id).await?;

        Ok(found)
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
        payload: &dto_customer::UpdateCustomerDto,
    ) -> Result<dto_customer::Customer, CustomerError> {
        payload.validate()?;

        let existing = CustomerRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get customer by ID failed: {:?}", e);
                CustomerError::Internal("Failed to get customer".to_string())
            })?
            .ok_or_else(|| CustomerError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, existing.store_id).await?;

        let mut payload: dto_customer::UpdateCustomerDto = (*payload).clone();
        let activating = payload.is_member.unwrap_or(false);
        // Menonaktifkan member: kosongkan data keanggotaan agar tidak tampil
        // sebagai member tanpa nomor.
        if !activating {
            payload.membership_tier_id = None;
        }

        let member_owner_id = if activating {
            management_owner_id(db, auth, existing.store_id).await?
        } else {
            None
        };

        CustomerRepository::update_customer_with_owner(db, id, &payload, member_owner_id)
            .await
            .map_err(|e| {
                tracing::error!("Update customer failed: {:?}", e);
                if e == NOT_FOUND_MSG {
                    CustomerError::NotFound(e)
                } else {
                    CustomerError::Internal("Failed to update customer".to_string())
                }
            })
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), CustomerError> {
        let existing = CustomerRepository::get_by_id(db, id)
            .await
            .map_err(|e| {
                tracing::error!("Get customer by ID failed: {:?}", e);
                CustomerError::Internal("Failed to get customer".to_string())
            })?
            .ok_or_else(|| CustomerError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, existing.store_id).await?;

        match CustomerRepository::delete_customer(db, id).await {
            Ok(0) => Err(CustomerError::NotFound(NOT_FOUND_MSG.to_string())),
            Ok(_) => Ok(()),
            Err(e) => {
                tracing::error!("Delete customer failed: {:?}", e);
                Err(CustomerError::Internal(
                    "Failed to delete customer".to_string(),
                ))
            }
        }
    }
}

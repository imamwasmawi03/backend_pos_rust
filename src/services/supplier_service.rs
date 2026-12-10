use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_supplier;
use crate::repositories::supplier_repository::SupplierRepository;
use crate::services::scope::{
    accessible_owner_ids, ensure_store_allowed, store_owner_id, ScopeError,
};

const NOT_FOUND_MSG: &str = "Supplier not found";
const FORBIDDEN_MANAGE_MSG: &str = "Forbidden: only OWNER or MANAGER can manage suppliers";

crate::feature_error! {
    pub enum SupplierError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for SupplierError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => SupplierError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Supplier scope resolution failed: {}", e);
                SupplierError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct SupplierService;

impl SupplierService {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: Option<i32>,
        payload: &dto_supplier::CreateSupplierDto,
    ) -> Result<dto_supplier::Supplier, SupplierError> {
        payload.validate()?;
        ensure_can_manage(auth)?;
        validate_payment_term(payload.payment_term_days)?;

        // OWNER/MANAGER: owner diturunkan dari toko yang sedang aktif; tanpa
        // konteks toko, OWNER memakai identitasnya sendiri.
        let owner_id = resolve_write_owner(db, auth, store_id, payload.owner_id).await?;

        if let Some(code) = SupplierRepository::find_by_code(db, owner_id, &payload.code, None)
            .await
            .map_err(internal("check supplier code"))?
        {
            return Err(SupplierError::Conflict(format!(
                "Supplier code \"{}\" is already used",
                code.code
            )));
        }

        let created = SupplierRepository::create_supplier(db, owner_id, auth.id, payload)
            .await
            .map_err(|e| map_db_error(e, "create supplier"))?;

        audit(
            db,
            "CREATE",
            auth,
            store_id,
            created.id,
            created.owner_id,
            Some(format!("Supplier {} created", created.name)),
            Some(serde_json::json!({ "code": created.code, "name": created.name })),
        )
        .await;

        Ok(created)
    }

    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_supplier::QueryParams,
    ) -> Result<(Vec<dto_supplier::Supplier>, usize, usize), SupplierError> {
        let allowed_owners = accessible_owner_ids(db, auth)
            .await
            .map_err(internal("resolve owner scope"))?;

        // `owner_id` hanya boleh dipakai SUPER_ADMIN untuk memfilter tenant.
        let filter_owner = if auth.is_global_scope() {
            params.owner_id
        } else {
            None
        };

        SupplierRepository::get_all_suppliers(db, params, allowed_owners.as_deref(), filter_owner)
            .await
            .map_err(internal("get suppliers"))
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i32,
    ) -> Result<dto_supplier::Supplier, SupplierError> {
        let found = SupplierRepository::get_by_id(db, id)
            .await
            .map_err(internal("get supplier by id"))?
            .ok_or_else(|| SupplierError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_owner_readable(db, auth, found.owner_id).await?;

        Ok(found)
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: Option<i32>,
        id: i32,
        payload: &dto_supplier::UpdateSupplierDto,
    ) -> Result<dto_supplier::Supplier, SupplierError> {
        payload.validate()?;
        ensure_can_manage(auth)?;

        if let Some(term) = payload.payment_term_days {
            validate_payment_term(term)?;
        }

        let existing = SupplierRepository::get_model(db, id)
            .await
            .map_err(internal("get supplier by id"))?
            .ok_or_else(|| SupplierError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_write_owner(db, auth, store_id, existing.owner_id).await?;

        if let Some(code) = payload.code.as_deref() {
            if let Some(duplicate) =
                SupplierRepository::find_by_code(db, existing.owner_id, code, Some(id))
                    .await
                    .map_err(internal("check supplier code"))?
            {
                return Err(SupplierError::Conflict(format!(
                    "Supplier code \"{}\" is already used",
                    duplicate.code
                )));
            }
        }

        let updated = SupplierRepository::update_supplier(db, existing, payload)
            .await
            .map_err(|e| map_db_error(e, "update supplier"))?;

        // Catat nama field yang berubah tanpa menuliskan seluruh payload.
        let changed = changed_fields(payload);
        audit(
            db,
            "UPDATE",
            auth,
            store_id,
            updated.id,
            updated.owner_id,
            Some(format!("Supplier {} updated", updated.name)),
            Some(serde_json::json!({ "code": updated.code, "fields": changed })),
        )
        .await;

        Ok(updated)
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: Option<i32>,
        id: i32,
    ) -> Result<(), SupplierError> {
        ensure_can_manage(auth)?;

        let existing = SupplierRepository::get_model(db, id)
            .await
            .map_err(internal("get supplier by id"))?
            .ok_or_else(|| SupplierError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_write_owner(db, auth, store_id, existing.owner_id).await?;

        let removed = SupplierRepository::delete_supplier(db, id)
            .await
            .map_err(|e| map_db_error(e, "delete supplier"))?;

        if !removed {
            return Err(SupplierError::NotFound(NOT_FOUND_MSG.to_string()));
        }

        audit(
            db,
            "DELETE",
            auth,
            store_id,
            existing.id,
            existing.owner_id,
            None,
            Some(serde_json::json!({
                "code": existing.code,
                "name": existing.name,
            })),
        )
        .await;

        Ok(())
    }

    // ==================== SUMMARY ====================

    pub async fn summary(
        db: &DatabaseConnection,
        auth: &AuthUser,
    ) -> Result<dto_supplier::SupplierSummary, SupplierError> {
        let allowed_owners = accessible_owner_ids(db, auth)
            .await
            .map_err(internal("resolve owner scope"))?;

        SupplierRepository::count_scope(db, allowed_owners.as_deref())
            .await
            .map_err(internal("get supplier summary"))
    }
}

// ==================== HELPERS ====================

/// Hanya OWNER & MANAGER yang boleh menulis master supplier.
fn ensure_can_manage(auth: &AuthUser) -> Result<(), SupplierError> {
    match auth.parsed_role() {
        Some(Role::Owner) | Some(Role::Manager) => Ok(()),
        _ => Err(SupplierError::Forbidden(FORBIDDEN_MANAGE_MSG.to_string())),
    }
}

/// Owner tujuan master data.
///
/// - `SUPER_ADMIN` wajib menyebut `owner_id`.
/// - `OWNER` selalu memakai identitas token.
/// - `MANAGER` diturunkan dari owner toko yang sedang aktif (wajib konteks toko
///   yang valid), karena master supplier milik owner, bukan milik manager.
async fn resolve_write_owner(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: Option<i32>,
    requested_owner_id: Option<i32>,
) -> Result<i32, SupplierError> {
    if auth.is_global_scope() {
        return requested_owner_id.ok_or_else(|| {
            SupplierError::Validation("owner_id is required for SUPER_ADMIN".to_string())
        });
    }

    if auth.is_owner() {
        if let Some(store_id) = store_id {
            ensure_store_allowed(db, auth, store_id).await?;
        }
        return Ok(auth.id);
    }

    // MANAGER: harus menulis atas nama toko tempat ia bertugas.
    let store_id = store_id.ok_or_else(|| {
        SupplierError::Validation(
            "store_id is required: supplier is registered for the store you manage".to_string(),
        )
    })?;

    ensure_store_allowed(db, auth, store_id).await?;

    store_owner_id(db, store_id)
        .await
        .map_err(internal("resolve store owner"))?
        .ok_or_else(|| {
            SupplierError::Internal("Store has no owner; cannot resolve supplier owner".to_string())
        })
}

/// Pastikan user boleh mengubah/menghapus supplier milik `owner_id`.
async fn ensure_write_owner(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: Option<i32>,
    owner_id: i32,
) -> Result<(), SupplierError> {
    if auth.is_global_scope() {
        return Ok(());
    }

    if auth.is_owner() {
        return if owner_id == auth.id {
            Ok(())
        } else {
            Err(SupplierError::Forbidden(
                "Forbidden: supplier belongs to another owner".to_string(),
            ))
        };
    }

    // MANAGER: hanya supplier milik owner toko tempat ia bertugas.
    match resolve_write_owner(db, auth, store_id, None).await {
        Ok(scoped_owner) if scoped_owner == owner_id => Ok(()),
        Ok(_) => Err(SupplierError::Forbidden(
            "Forbidden: supplier belongs to another owner".to_string(),
        )),
        Err(SupplierError::Validation(_)) => Err(SupplierError::Validation(
            "store_id is required to manage this supplier".to_string(),
        )),
        Err(other) => Err(other),
    }
}

/// Pastikan user boleh membaca supplier milik `owner_id`.
async fn ensure_owner_readable(
    db: &DatabaseConnection,
    auth: &AuthUser,
    owner_id: i32,
) -> Result<(), SupplierError> {
    let allowed = accessible_owner_ids(db, auth)
        .await
        .map_err(internal("resolve owner scope"))?;

    match allowed {
        None => Ok(()),
        Some(ids) if ids.contains(&owner_id) => Ok(()),
        Some(_) => Err(SupplierError::Forbidden(
            "Forbidden: supplier is outside your access scope".to_string(),
        )),
    }
}

fn validate_payment_term(term: Option<i32>) -> Result<(), SupplierError> {
    if let Some(days) = term {
        if !(0..=dto_supplier::MAX_PAYMENT_TERM_DAYS).contains(&days) {
            return Err(SupplierError::Validation(format!(
                "payment_term_days must be between 0 and {}",
                dto_supplier::MAX_PAYMENT_TERM_DAYS
            )));
        }
    }
    Ok(())
}

/// Nama field yang dikirim pada update (tanpa menyimpan nilai sensitif).
fn changed_fields(payload: &dto_supplier::UpdateSupplierDto) -> Vec<&'static str> {
    let mut fields = Vec::new();
    let mut push = |sent: bool, name: &'static str| {
        if sent {
            fields.push(name);
        }
    };

    push(payload.code.is_some(), "code");
    push(payload.name.is_some(), "name");
    push(payload.contact_person.is_some(), "contact_person");
    push(payload.phone.is_some(), "phone");
    push(payload.email.is_some(), "email");
    push(payload.address.is_some(), "address");
    push(payload.city.is_some(), "city");
    push(payload.tax_number.is_some(), "tax_number");
    push(payload.payment_term_days.is_some(), "payment_term_days");
    push(payload.bank_account.is_some(), "bank_account");
    push(payload.is_active.is_some(), "is_active");
    push(payload.notes.is_some(), "notes");

    fields
}

/// Tulis audit log terbaik-usaha: kegagalan audit tidak membatalkan operasi
/// (data sudah tersimpan) tetapi selalu dicatat di log server.
#[allow(clippy::too_many_arguments)]
async fn audit(
    db: &DatabaseConnection,
    action: &str,
    auth: &AuthUser,
    store_id: Option<i32>,
    entity_id: i32,
    owner_id: i32,
    description: Option<String>,
    metadata: Option<serde_json::Value>,
) {
    if let Err(e) = SupplierRepository::insert_audit(
        db,
        action,
        entity_id,
        owner_id,
        store_id,
        auth.id,
        description,
        metadata,
    )
    .await
    {
        tracing::error!("Write supplier audit log failed ({}): {}", action, e);
    }
}

fn internal(context: &'static str) -> impl FnOnce(String) -> SupplierError {
    move |e| {
        tracing::error!("Supplier {} failed: {}", context, e);
        SupplierError::Internal(format!("Failed to {}", context))
    }
}

fn map_db_error(error: String, context: &'static str) -> SupplierError {
    // Unique (owner_id, code) — tetap 409 walau pengecekan awal terlewati
    // karena request bersamaan.
    if error.contains("uq_suppliers_owner_code") {
        return SupplierError::Conflict("Supplier code is already used".to_string());
    }

    tracing::error!("Supplier {} failed: {}", context, error);
    SupplierError::Internal(format!("Failed to {}", context))
}

use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_employee;
use crate::repositories::employee_repository::{EmployeeRepository, CODE_TAKEN, EMAIL_TAKEN};
use crate::services::scope::{ensure_store_allowed, resolve_store_scope, ScopeDenied, ScopeError};

const NOT_FOUND_MSG: &str = "Employee not found";

/// Peran yang boleh dimiliki karyawan di sebuah toko.
/// OWNER dan SUPER_ADMIN tidak bisa diberikan lewat fitur karyawan.
const STORE_ROLES: [Role; 3] = [Role::Manager, Role::Cashier, Role::Employee];

crate::feature_error! {
    pub enum EmployeeError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

/// Normalisasi + validasi peran karyawan pada sebuah toko.
fn normalize_store_role(raw: &str) -> Result<String, EmployeeError> {
    let role = Role::parse(raw).ok_or_else(|| {
        EmployeeError::Validation(
            "Validasi gagal: peran karyawan harus MANAGER, CASHIER, atau EMPLOYEE".to_string(),
        )
    })?;

    if !STORE_ROLES.contains(&role) {
        return Err(EmployeeError::Validation(
            "Validasi gagal: peran karyawan harus MANAGER, CASHIER, atau EMPLOYEE".to_string(),
        ));
    }

    Ok(role.as_str().to_string())
}

impl From<ScopeError> for EmployeeError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => EmployeeError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Employee scope resolution failed: {}", e);
                EmployeeError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct EmployeeService;

impl EmployeeService {
    // ==================== CREATE ====================

    /// Membuat karyawan sekaligus akun login-nya (`users`), lalu menautkan
    /// keduanya ke toko lewat `store_employees`. Identitas pembuat tidak lagi
    /// dipakai sebagai `user_id` karyawan.
    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_employee::CreateEmployeeDto,
    ) -> Result<(), EmployeeError> {
        payload.validate()?;

        let store_id = i32::try_from(payload.store_id)
            .map_err(|_| EmployeeError::Validation("Invalid store_id".to_string()))?;
        ensure_store_allowed(db, auth, store_id).await?;

        let mut payload = payload.clone();
        // Hanya peran staf toko yang boleh diberikan.
        payload.role = normalize_store_role(&payload.role)?;

        EmployeeRepository::create_employee(db, &payload)
            .await
            .map_err(|e| {
                if e == EMAIL_TAKEN {
                    return EmployeeError::Conflict(
                        "Email sudah dipakai akun lain. Gunakan email berbeda.".to_string(),
                    );
                }
                if e == CODE_TAKEN {
                    return EmployeeError::Conflict(
                        "Kode karyawan sudah dipakai. Gunakan kode lain.".to_string(),
                    );
                }

                tracing::error!("Create employee failed: {:?}", e);
                EmployeeError::Internal("Failed to create employee".to_string())
            })
    }

    // ==================== LIST (PAGINATION) ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_employee::QueryParams,
    ) -> Result<(Vec<dto_employee::Employee>, usize, usize), EmployeeError> {
        let requested = params.store_id.and_then(|v| i32::try_from(v).ok());
        let scope = resolve_store_scope(db, auth, requested).await?;
        let store_ids = scope.ids();

        // `resolve_store_scope` sudah memastikan store_id valid bila dikirim;
        // repository memakai parameter `store_id` langsung dari query params.
        EmployeeRepository::get_all_employees(db, params, store_ids.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get all employees failed: {:?}", e);
                EmployeeError::Internal("Failed to get employees".to_string())
            })
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i64,
        store_id: Option<i64>,
    ) -> Result<dto_employee::Employee, EmployeeError> {
        let store_i32 = store_id.and_then(|v| i32::try_from(v).ok());
        let scope = resolve_store_scope(db, auth, store_i32).await?;
        let allowed = scope.ids();

        let found = EmployeeRepository::get_by_id_scoped(db, id, store_id, allowed.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get employee by ID failed: {:?}", e);
                EmployeeError::Internal("Failed to get employee".to_string())
            })?
            .ok_or_else(|| EmployeeError::NotFound(NOT_FOUND_MSG.to_string()))?;

        Ok(found)
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i64,
        payload: &dto_employee::UpdateEmployeeDto,
    ) -> Result<dto_employee::Employee, EmployeeError> {
        payload.validate()?;
        Self::ensure_employee_access(db, auth, id, None).await?;

        let mut payload = payload.clone();
        payload.role = match payload.role.as_deref() {
            Some(raw) if !raw.trim().is_empty() => Some(normalize_store_role(raw)?),
            _ => None,
        };

        EmployeeRepository::update_employee(db, id, &payload)
            .await
            .map_err(|e| {
                if e == EMAIL_TAKEN {
                    return EmployeeError::Conflict(
                        "Email sudah dipakai akun lain. Gunakan email berbeda.".to_string(),
                    );
                }

                tracing::error!("Update employee failed: {:?}", e);

                if e == NOT_FOUND_MSG || e == "Employee store assignment not found" {
                    EmployeeError::NotFound(e)
                } else {
                    EmployeeError::Internal("Failed to update employee".to_string())
                }
            })
    }

    // ==================== UPDATE STORE EMPLOYEE ====================

    pub async fn update_store_employee(
        db: &DatabaseConnection,
        auth: &AuthUser,
        employee_id: i64,
        store_id: i64,
        payload: &dto_employee::UpdateStoreEmployeeDto,
    ) -> Result<(), EmployeeError> {
        payload.validate()?;

        let store_i32 = i32::try_from(store_id)
            .map_err(|_| EmployeeError::Validation("Invalid store_id".to_string()))?;
        ensure_store_allowed(db, auth, store_i32).await?;

        let mut payload = payload.clone();
        payload.role = normalize_store_role(&payload.role)?;

        EmployeeRepository::update_store_employee(db, employee_id, store_id, &payload)
            .await
            .map_err(|e| {
                tracing::error!("Update store employee failed: {:?}", e);

                if e == "Employee store assignment not found" {
                    EmployeeError::NotFound(e)
                } else {
                    EmployeeError::Internal(
                        "Failed to update employee store assignment".to_string(),
                    )
                }
            })
    }

    // ==================== DELETE ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        id: i64,
    ) -> Result<(), EmployeeError> {
        Self::ensure_employee_access(db, auth, id, None).await?;

        match EmployeeRepository::delete_employee(db, id).await {
            Ok(0) => Err(EmployeeError::NotFound(NOT_FOUND_MSG.to_string())),
            Ok(_) => Ok(()),
            Err(e) => {
                tracing::error!("Delete employee failed: {:?}", e);
                Err(EmployeeError::Internal(
                    "Failed to delete employee".to_string(),
                ))
            }
        }
    }

    // ==================== HELPERS ====================

    /// Pastikan karyawan memang berada di store yang boleh diakses user.
    async fn ensure_employee_access(
        db: &DatabaseConnection,
        auth: &AuthUser,
        employee_id: i64,
        store_hint: Option<i64>,
    ) -> Result<(), EmployeeError> {
        let scope =
            resolve_store_scope(db, auth, store_hint.and_then(|v| i32::try_from(v).ok())).await?;

        // Global/owner tanpa batas: cukup pastikan karyawan ada.
        let allowed = scope.ids();
        let found =
            EmployeeRepository::get_by_id_scoped(db, employee_id, store_hint, allowed.as_deref())
                .await
                .map_err(|e| {
                    tracing::error!("Get employee by ID failed: {:?}", e);
                    EmployeeError::Internal("Failed to get employee".to_string())
                })?;

        if found.is_none() {
            // Bila scope spesifik tapi karyawan tidak ada di toko tsb -> Forbidden.
            return Err(match scope.allowed_store_ids {
                Some(_) => {
                    EmployeeError::Forbidden(ScopeDenied::StoreForbidden.message().to_string())
                }
                None => EmployeeError::NotFound(NOT_FOUND_MSG.to_string()),
            });
        }

        Ok(())
    }
}

use sea_orm::DatabaseConnection;
use serde_json::to_string;
use validator::Validate;

use crate::{
    auth::{AuthUser, Role},
    dtos::dto_user,
    redis::redis::RedisManager,
    repositories::user_repository::{UserRepository, EMAIL_TAKEN},
    services::scope::{resolve_store_scope, ScopeError},
};

const USER_LIST_CACHE_KEY: &str = "userList";

crate::feature_error! {
    pub enum ServiceError {
        Validation,
        NotFound,
        Forbidden,
        Conflict,
        Internal,
    }
}

impl From<sea_orm::DbErr> for ServiceError {
    fn from(err: sea_orm::DbErr) -> Self {
        tracing::error!("User service database error: {}", err);
        ServiceError::Internal("Failed to process user request".to_string())
    }
}

impl From<ScopeError> for ServiceError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => ServiceError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("User scope resolution failed: {}", e);
                ServiceError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

/// Batas role yang boleh di-assign lewat endpoint user.
///
/// Endpoint ini mengelola akun staf; akun OWNER dibuat lewat alur
/// registrasi/pemilik toko dan tidak muncul di daftar user.
const ASSIGNABLE_ROLES: [Role; 3] = [Role::Manager, Role::Cashier, Role::Employee];

/// Normalisasi + validasi role dari payload. `SUPER_ADMIN` dan `OWNER`
/// tidak boleh diberikan lewat API user.
fn normalize_assignable_role(raw: &str) -> Result<String, ServiceError> {
    let role = Role::parse(raw).ok_or_else(|| {
        ServiceError::Validation(format!(
            "Validasi gagal: role harus salah satu dari {:?}",
            Role::ALL
        ))
    })?;

    if !ASSIGNABLE_ROLES.contains(&role) {
        return Err(ServiceError::Validation(
            "Validasi gagal: role yang diizinkan hanya MANAGER, CASHIER, EMPLOYEE".to_string(),
        ));
    }

    Ok(role.as_str().to_string())
}

pub struct UserService;

impl UserService {
    /// ID toko yang boleh diakses pemanggil (`None` = tanpa batas).
    ///
    /// SUPER_ADMIN tanpa batas, OWNER memakai `stores.owner_id`,
    /// MANAGER/CASHIER/EMPLOYEE memakai penempatan di `employees`.
    async fn allowed_store_ids(
        db: &DatabaseConnection,
        auth: &AuthUser,
        requested: Option<i32>,
    ) -> Result<Option<Vec<i32>>, ServiceError> {
        let scope = resolve_store_scope(db, auth, requested).await?;
        Ok(scope.ids())
    }

    pub async fn create_user(
        db: &DatabaseConnection,
        redis: &RedisManager,
        payload: &dto_user::CreateUserDto,
    ) -> Result<(), ServiceError> {
        let original = payload.clone();
        let mut record = original.clone();
        original
            .validate()
            .map_err(|e| ServiceError::Validation(format!("Validasi gagal: {:?}", e)))?;

        // Simpan role dalam bentuk kanonik (mis. "cashier" -> "CASHIER").
        record.role = normalize_assignable_role(&record.role)?;

        UserRepository::create_user(db, &record)
            .await
            .map_err(|e| {
                if e == EMAIL_TAKEN {
                    return ServiceError::Conflict(
                        "Email sudah dipakai akun lain. Gunakan email berbeda.".to_string(),
                    );
                }

                tracing::error!("Create user failed: {}", e);
                ServiceError::Internal("Failed to create user".to_string())
            })?;

        Self::refresh_user_cache(db, redis).await;
        Ok(())
    }

    pub async fn update_user(
        db: &DatabaseConnection,
        redis: &RedisManager,
        auth: &AuthUser,
        id: i32,
        payload: &dto_user::UpdateUserDto,
    ) -> Result<dto_user::User, ServiceError> {
        let original = payload.clone();
        let mut record = original.clone();
        original
            .validate()
            .map_err(|e| ServiceError::Validation(format!("Validasi gagal: {:?}", e)))?;

        record.role = normalize_assignable_role(&record.role)?;

        let allowed = Self::allowed_store_ids(db, auth, None).await?;

        let user = UserRepository::update_user(db, id, &record, allowed.as_deref())
            .await
            .map_err(|e| {
                if e == "User not found" {
                    ServiceError::NotFound(e)
                } else if e == EMAIL_TAKEN {
                    ServiceError::Conflict(
                        "Email sudah dipakai akun lain. Gunakan email berbeda.".to_string(),
                    )
                } else {
                    tracing::error!("Update user failed: {}", e);
                    ServiceError::Internal("Failed to update user".to_string())
                }
            })?;

        Self::refresh_user_cache(db, redis).await;
        Ok(user)
    }

    pub async fn delete_user(
        db: &DatabaseConnection,
        redis: &RedisManager,
        auth: &AuthUser,
        id: i32,
    ) -> Result<(), ServiceError> {
        let allowed = Self::allowed_store_ids(db, auth, None).await?;

        let rows = UserRepository::delete_user(db, id, allowed.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Delete user failed: {}", e);
                ServiceError::Internal("Failed to delete user".to_string())
            })?;

        if rows == 0 {
            return Err(ServiceError::NotFound("No user found to delete".into()));
        }

        Self::refresh_user_cache(db, redis).await;
        Ok(())
    }

    pub async fn get_all_users(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_user::QueryParams,
    ) -> Result<(Vec<dto_user::User>, usize, usize), ServiceError> {
        let requested = params.store_id.and_then(|v| i32::try_from(v).ok());
        let allowed = Self::allowed_store_ids(db, auth, requested).await?;

        UserRepository::get_all_users(db, params, allowed.as_deref())
            .await
            .map_err(|e| {
                tracing::error!("Get all users failed: {}", e);
                ServiceError::Internal("Failed to get users".to_string())
            })
    }

    /// Sinkronkan cache Redis dengan isi DB.
    /// Kegagalan cache tidak menggagalkan operasi utama, cukup di-log.
    async fn refresh_user_cache(db: &DatabaseConnection, redis: &RedisManager) {
        let users = match UserRepository::get_all(db).await {
            Ok(u) => u,
            Err(e) => {
                tracing::warn!("Gagal mengambil user untuk cache: {}", e);
                return;
            }
        };

        let dto_users: Vec<dto_user::UserRedisDto> = users
            .into_iter()
            .map(|u| dto_user::UserRedisDto {
                id: u.id,
                name: u.name,
                email: u.email,
                role: u.role,
            })
            .collect();

        match to_string(&dto_users) {
            Ok(serialized) => {
                if let Err(e) = redis.set(USER_LIST_CACHE_KEY, &serialized, 3600).await {
                    tracing::warn!("Gagal menyimpan ke Redis: {}", e);
                }
            }
            Err(e) => tracing::warn!("Gagal serialisasi cache user: {}", e),
        }
    }
}

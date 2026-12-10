//! Penentuan lingkup data (tenant) dari identitas terautentikasi.
//!
//! Semua filter kepemilikan data **wajib** diturunkan dari `AuthUser`
//! (token), bukan dari payload/query string. Modul ini menjadi satu-satunya
//! tempat aturan tersebut diterjemahkan menjadi daftar `store_id`.

use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect};
use std::collections::BTreeSet;

use crate::auth::{AuthUser, Role};

/// Daftar toko yang boleh diakses oleh user.
#[derive(Debug, Clone)]
pub struct StoreScope {
    /// `None` = tanpa batas (SUPER_ADMIN).
    pub allowed_store_ids: Option<Vec<i32>>,
}

impl StoreScope {
    pub fn unrestricted() -> Self {
        Self {
            allowed_store_ids: None,
        }
    }

    pub fn is_unrestricted(&self) -> bool {
        self.allowed_store_ids.is_none()
    }

    pub fn allows(&self, store_id: i32) -> bool {
        match &self.allowed_store_ids {
            None => true,
            Some(ids) => ids.contains(&store_id),
        }
    }

    /// `Some(ids)` dipakai repository untuk `Column::StoreId.is_in(ids)`.
    pub fn ids(&self) -> Option<Vec<i32>> {
        self.allowed_store_ids.clone()
    }
}

/// Hasil resolusi bila `store_id` yang diminta tidak boleh diakses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeDenied {
    /// Toko tidak ditemukan / bukan milik user.
    StoreForbidden,
    /// User tidak punya akses ke toko manapun sehingga `store_id` wajib.
    StoreRequired,
}

impl ScopeDenied {
    pub fn message(self) -> &'static str {
        match self {
            ScopeDenied::StoreForbidden => "Forbidden: store is not within your access scope",
            ScopeDenied::StoreRequired => "store_id is required for this account",
        }
    }
}

/// Query tingkat akun: `OWNER` dibatasi ke toko miliknya; `SUPER_ADMIN`
/// tanpa batas.
///
/// `MANAGER` / `CASHIER` / `EMPLOYEE` tidak boleh memakai fungsi ini; gunakan
/// [`resolve_store_scope`] agar toko tempat ia terdaftar ikut dihitung.
pub async fn account_scope(db: &DatabaseConnection, auth: &AuthUser) -> Result<StoreScope, String> {
    match auth.owner_scope() {
        None => Ok(StoreScope::unrestricted()),
        Some(owner_id) => {
            let ids = owned_store_ids(db, owner_id).await?;
            Ok(StoreScope {
                allowed_store_ids: Some(ids),
            })
        }
    }
}

/// Lingkup toko yang boleh diakses user, **tanpa** mewajibkan `store_id`.
///
/// Dipakai endpoint daftar (mis. daftar toko untuk header) yang harus tetap
/// mengembalikan daftar kosong, bukan error, saat user tidak punya toko.
///
/// - `SUPER_ADMIN` -> tanpa batas.
/// - `OWNER` -> hanya toko miliknya.
/// - `MANAGER` / `CASHIER` / `EMPLOYEE` -> hanya toko tempat ia ditempatkan.
/// - Role tak dikenal -> tidak mendapat data.
pub async fn accessible_store_scope(
    db: &DatabaseConnection,
    auth: &AuthUser,
) -> Result<StoreScope, String> {
    match auth.parsed_role() {
        Some(role) if role.is_global() => Ok(StoreScope::unrestricted()),
        Some(Role::Owner) => Ok(StoreScope {
            allowed_store_ids: Some(owned_store_ids(db, auth.id).await?),
        }),
        // Role tak dikenal tidak pernah mendapat data.
        None => Ok(StoreScope {
            allowed_store_ids: Some(Vec::new()),
        }),
        // MANAGER / CASHIER / EMPLOYEE: toko dari penempatan karyawan.
        Some(_) => Ok(StoreScope {
            allowed_store_ids: Some(employee_store_ids(db, auth.id).await?),
        }),
    }
}

/// Lingkup toko untuk operasi operasional yang didelegasikan ke `MANAGER`
/// (transfer stok, dan pembacaan produk toko asal transfer).
///
/// - `SUPER_ADMIN` -> tanpa batas.
/// - `OWNER` -> hanya toko miliknya.
/// - `MANAGER` -> seluruh toko milik owner yang sama dengan toko tempat ia
///   ditempatkan, sehingga ia bisa memindahkan stok antar toko owner.
/// - Role lain -> hanya toko penempatannya (sama seperti
///   [`accessible_store_scope`]).
pub async fn operational_store_scope(
    db: &DatabaseConnection,
    auth: &AuthUser,
) -> Result<StoreScope, String> {
    if auth.parsed_role() != Some(Role::Manager) {
        return accessible_store_scope(db, auth).await;
    }

    let assigned = employee_store_ids(db, auth.id).await?;
    if assigned.is_empty() {
        return Ok(StoreScope {
            allowed_store_ids: Some(Vec::new()),
        });
    }

    // Owner dari toko tempat manager ditempatkan. `owner_id` nullable pada
    // data lama, jadi dibaca sebagai Option.
    let owner_ids: Vec<i32> = entity::stores::Entity::find()
        .select_only()
        .column(entity::stores::Column::OwnerId)
        .filter(entity::stores::Column::Id.is_in(assigned))
        .into_tuple::<Option<i32>>()
        .all(db)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .flatten()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    if owner_ids.is_empty() {
        return Ok(StoreScope {
            allowed_store_ids: Some(Vec::new()),
        });
    }

    let store_ids: Vec<i32> = entity::stores::Entity::find()
        .select_only()
        .column(entity::stores::Column::Id)
        .filter(entity::stores::Column::OwnerId.is_in(owner_ids))
        .into_tuple::<i32>()
        .all(db)
        .await
        .map_err(|e| e.to_string())?;

    Ok(StoreScope {
        allowed_store_ids: Some(
            store_ids
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        ),
    })
}

/// Query tingkat toko: tenant-scoped request (POS).
///
/// - `SUPER_ADMIN` -> tanpa batas (tetap bisa difilter `store_id`).
/// - `OWNER` -> hanya toko miliknya.
/// - `MANAGER` / `CASHIER` / `EMPLOYEE` -> hanya toko tempat user terdaftar
///   sebagai karyawan.
///
/// Bila `requested_store_id` diisi tetapi tidak termasuk lingkup user,
/// hasilnya [`ScopeDenied::StoreForbidden`] (bukan data toko lain).
pub async fn resolve_store_scope(
    db: &DatabaseConnection,
    auth: &AuthUser,
    requested_store_id: Option<i32>,
) -> Result<StoreScope, ScopeError> {
    let scope = accessible_store_scope(db, auth).await?;

    // Tanpa batas: hormati store_id bila dikirim.
    if scope.is_unrestricted() {
        if let Some(store_id) = requested_store_id {
            let exists = entity::stores::Entity::find_by_id(store_id)
                .one(db)
                .await
                .map_err(|e| e.to_string())?;
            if exists.is_none() {
                return Err(ScopeError::Denied(ScopeDenied::StoreForbidden));
            }
            return Ok(StoreScope {
                allowed_store_ids: Some(vec![store_id]),
            });
        }
        return Ok(scope);
    }

    let allowed = scope.allowed_store_ids.clone().unwrap_or_default();

    match requested_store_id {
        Some(store_id) => {
            if !allowed.contains(&store_id) {
                return Err(ScopeError::Denied(ScopeDenied::StoreForbidden));
            }
            Ok(StoreScope {
                allowed_store_ids: Some(vec![store_id]),
            })
        }
        None => {
            if allowed.is_empty() {
                return Err(ScopeError::Denied(ScopeDenied::StoreRequired));
            }
            Ok(StoreScope {
                allowed_store_ids: Some(allowed),
            })
        }
    }
}

/// Pastikan satu toko boleh diakses; error `StoreForbidden` bila tidak.
pub async fn ensure_store_allowed(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: i32,
) -> Result<(), ScopeError> {
    resolve_store_scope(db, auth, Some(store_id))
        .await
        .map(|_| ())
}

/// Pastikan toko berada dalam lingkup operasional (termasuk seluruh toko
/// owner untuk `MANAGER`).
pub async fn ensure_operational_store_allowed(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: i32,
) -> Result<(), ScopeError> {
    let scope = operational_store_scope(db, auth).await?;

    if scope.is_unrestricted() {
        let exists = entity::stores::Entity::find_by_id(store_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;
        if exists.is_none() {
            return Err(ScopeError::Denied(ScopeDenied::StoreForbidden));
        }
        return Ok(());
    }

    if scope.allows(store_id) {
        Ok(())
    } else {
        Err(ScopeError::Denied(ScopeDenied::StoreForbidden))
    }
}

/// Pembungkus error agar service bisa memetakan ke `NotFound`/`Forbidden`.
#[derive(Debug)]
pub enum ScopeError {
    Denied(ScopeDenied),
    Internal(String),
}

impl From<String> for ScopeError {
    fn from(value: String) -> Self {
        ScopeError::Internal(value)
    }
}

/// Lingkup **owner** untuk master data (product/category).
///
/// - `SUPER_ADMIN` -> `None` (tanpa batas).
/// - `OWNER` -> `Some(vec![user_id])`.
/// - `MANAGER` / `CASHIER` / `EMPLOYEE` -> owner dari toko tempat ia
///   ditempatkan (master data tetap milik owner, bukan toko).
/// - Role tak dikenal -> `Some(vec![])` (tidak mendapat data).
pub async fn accessible_owner_ids(
    db: &DatabaseConnection,
    auth: &AuthUser,
) -> Result<Option<Vec<i32>>, String> {
    if auth.is_global_scope() {
        return Ok(None);
    }

    if auth.is_owner() {
        return Ok(Some(vec![auth.id]));
    }

    let scope = accessible_store_scope(db, auth).await?;

    match scope.ids() {
        None => Ok(None),
        Some(ids) if ids.is_empty() => Ok(Some(Vec::new())),
        Some(ids) => {
            // `stores.owner_id` masih nullable pada data lama, jadi baca sebagai
            // Option agar toko tanpa owner tidak membuat endpoint gagal 500.
            let owners: Vec<i32> = entity::stores::Entity::find()
                .select_only()
                .column(entity::stores::Column::OwnerId)
                .filter(entity::stores::Column::Id.is_in(ids))
                .into_tuple::<Option<i32>>()
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .flatten()
                .collect();

            Ok(Some(
                owners
                    .into_iter()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            ))
        }
    }
}

/// Pemilik (`stores.owner_id`) dari sebuah toko.
pub async fn store_owner_id(db: &DatabaseConnection, store_id: i32) -> Result<Option<i32>, String> {
    entity::stores::Entity::find_by_id(store_id)
        .one(db)
        .await
        .map_err(|e| e.to_string())
        .map(|store| store.map(|s| s.owner_id))
}

async fn owned_store_ids(db: &DatabaseConnection, owner_id: i32) -> Result<Vec<i32>, String> {
    entity::stores::Entity::find()
        .select_only()
        .column(entity::stores::Column::Id)
        .filter(entity::stores::Column::OwnerId.eq(owner_id))
        .into_tuple::<i32>()
        .all(db)
        .await
        .map_err(|e| e.to_string())
        .map(|ids| {
            ids.into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        })
}

async fn employee_store_ids(db: &DatabaseConnection, user_id: i32) -> Result<Vec<i32>, String> {
    let employee_ids: Vec<i64> = entity::employees::Entity::find()
        .select_only()
        .column(entity::employees::Column::Id)
        .filter(entity::employees::Column::UserId.eq(i64::from(user_id)))
        .into_tuple::<i64>()
        .all(db)
        .await
        .map_err(|e| e.to_string())?;

    if employee_ids.is_empty() {
        return Ok(Vec::new());
    }

    // Sumber utama: penempatan aktif pada tabel `store_employees`.
    let mut ids: Vec<i64> = entity::store_employees::Entity::find()
        .select_only()
        .column(entity::store_employees::Column::StoreId)
        .filter(entity::store_employees::Column::EmployeeId.is_in(employee_ids.clone()))
        .filter(entity::store_employees::Column::IsActive.eq(true))
        .into_tuple::<i64>()
        .all(db)
        .await
        .map_err(|e| e.to_string())?;

    // Data lama yang belum punya baris `store_employees`: pakai toko utama
    // karyawan (`employees.store_id`). Penempatan yang dinonaktifkan tidak
    // ikut memberi akses.
    if ids.is_empty() {
        ids = entity::employees::Entity::find()
            .select_only()
            .column(entity::employees::Column::StoreId)
            .filter(entity::employees::Column::Id.is_in(employee_ids))
            .into_tuple::<Option<i64>>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .flatten()
            .collect();
    }

    Ok(ids
        .into_iter()
        .filter_map(|id| i32::try_from(id).ok())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

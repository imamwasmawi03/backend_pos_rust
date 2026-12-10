// src/repositories/user_repository.rs
use std::collections::HashMap;

use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection,
    DeleteResult, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
};

use chrono::Utc;
use entity::{employees, store_employees, stores, users};

use crate::dtos::dto_user;
use crate::helpers::password;

/// Penanda error: email sudah dipakai akun lain (dipetakan service ke 409).
pub const EMAIL_TAKEN: &str = "ERR_EMAIL_TAKEN";

/// Hash password dengan Argon2id di luar async runtime (CPU-heavy).
async fn argon2_hash(password: &str) -> Result<String, String> {
    password::hash_password_async(password).await
}

/// Penempatan karyawan pada satu toko (`store_employees` + `employees`).
#[derive(Debug, Clone)]
struct StoreAssignment {
    employee_id: i64,
    store_id: i64,
    role: String,
}

pub struct UserRepository;

impl UserRepository {
    // ==================== STORE VISIBILITY ====================
    // User terlihat oleh pemanggil bila:
    //   - `allowed_store_ids = None` (SUPER_ADMIN, tanpa batas), ATAU
    //   - user adalah owner salah satu toko dalam lingkupnya, ATAU
    //   - user terdaftar sebagai karyawan aktif di `store_employees`
    //     untuk salah satu toko dalam lingkupnya.
    // `store_filter` mempersempit hasil ke satu toko yang dipilih.

    /// Ambil ID user yang boleh dilihat pemanggil.
    /// `allowed = None` berarti tanpa batas (SUPER_ADMIN).
    pub async fn visible_user_ids(
        db: &DatabaseConnection,
        allowed: Option<&[i32]>,
        store_filter: Option<i32>,
    ) -> Result<Option<Vec<i32>>, String> {
        // Tanpa batas toko dan tanpa filter -> semua user.
        if allowed.is_none() && store_filter.is_none() {
            return Ok(None);
        }

        // Toko acuan: lingkup pemanggil, dipersempit oleh `store_filter`.
        let mut store_ids: Vec<i64> = match allowed {
            Some(ids) => ids.iter().map(|&id| i64::from(id)).collect(),
            None => Vec::new(),
        };

        if let Some(filter) = store_filter {
            let filter = i64::from(filter);
            if allowed.is_some() {
                store_ids.retain(|&id| id == filter);
            } else {
                store_ids.push(filter);
            }
        }

        if store_ids.is_empty() {
            return Ok(Some(Vec::new()));
        }

        // ID toko (i32) untuk query `stores`.
        let store_ids_i32: Vec<i32> = store_ids
            .iter()
            .filter_map(|&id| i32::try_from(id).ok())
            .collect();

        // 1. Owner dari toko-toko tersebut (users.id = stores.owner_id).
        let owner_user_ids: Vec<i32> = stores::Entity::find()
            .select_only()
            .column(stores::Column::OwnerId)
            .filter(stores::Column::Id.is_in(store_ids_i32))
            .into_tuple::<i32>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        // 2. Karyawan aktif via store_employees -> employees.user_id.
        let employee_ids: Vec<i64> = store_employees::Entity::find()
            .select_only()
            .column(store_employees::Column::EmployeeId)
            .filter(store_employees::Column::StoreId.is_in(store_ids))
            .filter(store_employees::Column::IsActive.eq(true))
            .into_tuple::<i64>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let employee_user_ids: Vec<i64> = if employee_ids.is_empty() {
            Vec::new()
        } else {
            employees::Entity::find()
                .select_only()
                .column(employees::Column::UserId)
                .filter(employees::Column::Id.is_in(employee_ids))
                .into_tuple::<Option<i64>>()
                .all(db)
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .flatten()
                .collect()
        };

        let mut ids: Vec<i32> = owner_user_ids;
        ids.extend(
            employee_user_ids
                .into_iter()
                .filter_map(|id| i32::try_from(id).ok()),
        );
        ids.sort_unstable();
        ids.dedup();

        Ok(Some(ids))
    }

    /// Penempatan toko per user (dari `store_employees`).
    ///
    /// `restrict_store_ids = Some(..)` membatasi ke toko tersebut, sehingga
    /// baris user menampilkan role toko yang sedang aktif dipilih.
    async fn assignments_by_user(
        db: &DatabaseConnection,
        user_ids: &[i32],
        restrict_store_ids: Option<&[i32]>,
    ) -> Result<HashMap<i32, StoreAssignment>, String> {
        if user_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let user_ids_i64: Vec<i64> = user_ids.iter().map(|&id| i64::from(id)).collect();

        let employee_rows: Vec<(i64, Option<i64>, Option<i64>)> = employees::Entity::find()
            .select_only()
            .column(employees::Column::Id)
            .column(employees::Column::UserId)
            .column(employees::Column::StoreId)
            .filter(employees::Column::UserId.is_in(user_ids_i64))
            .into_tuple::<(i64, Option<i64>, Option<i64>)>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        if employee_rows.is_empty() {
            return Ok(HashMap::new());
        }

        // employee_id -> user_id
        let mut employee_to_user: HashMap<i64, i32> = HashMap::new();
        for (employee_id, user_id, _) in &employee_rows {
            if let Some(uid) = user_id.and_then(|v| i32::try_from(v).ok()) {
                employee_to_user.insert(*employee_id, uid);
            }
        }

        let employee_ids: Vec<i64> = employee_to_user.keys().copied().collect();

        let mut query = store_employees::Entity::find()
            .filter(store_employees::Column::EmployeeId.is_in(employee_ids))
            // Hanya penempatan aktif yang ditampilkan.
            .filter(store_employees::Column::IsActive.eq(true))
            .order_by_asc(store_employees::Column::Id);

        if let Some(store_ids) = restrict_store_ids {
            let ids: Vec<i64> = store_ids.iter().map(|&id| i64::from(id)).collect();
            query = query.filter(store_employees::Column::StoreId.is_in(ids));
        }

        let assignments = query.all(db).await.map_err(|e| e.to_string())?;

        let mut result: HashMap<i32, StoreAssignment> = HashMap::new();
        for assignment in assignments {
            let Some(user_id) = employee_to_user.get(&assignment.employee_id).copied() else {
                continue;
            };

            result.entry(user_id).or_insert(StoreAssignment {
                employee_id: assignment.employee_id,
                store_id: assignment.store_id,
                role: assignment.role,
            });
        }

        Ok(result)
    }

    /// Nama toko untuk daftar `store_id`.
    async fn store_names(
        db: &DatabaseConnection,
        store_ids: &[i64],
    ) -> Result<HashMap<i64, String>, String> {
        if store_ids.is_empty() {
            return Ok(HashMap::new());
        }

        // `stores.id` bertipe INT4, sedangkan ID di `store_employees` BIGINT;
        // decode sebagai i32 lalu ubah kuncinya ke i64 agar cocok.
        let store_ids_i32: Vec<i32> = store_ids
            .iter()
            .filter_map(|&id| i32::try_from(id).ok())
            .collect();

        if store_ids_i32.is_empty() {
            return Ok(HashMap::new());
        }

        let rows: Vec<(i32, String)> = stores::Entity::find()
            .select_only()
            .column(stores::Column::Id)
            .column(stores::Column::NameStore)
            .filter(stores::Column::Id.is_in(store_ids_i32))
            .into_tuple::<(i32, String)>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(rows
            .into_iter()
            .map(|(id, name)| (i64::from(id), name))
            .collect())
    }

    pub async fn create_user(
        db: &DatabaseConnection,
        payload: &dto_user::CreateUserDto,
    ) -> Result<(), String> {
        let email = payload.email.trim().to_lowercase();

        // `users.email` tidak punya unique index di database, jadi dicek manual.
        let email_taken = users::Entity::find()
            .filter(users::Column::Email.eq(&email))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        if email_taken.is_some() {
            return Err(EMAIL_TAKEN.to_string());
        }

        let hashed_password = argon2_hash(&payload.password).await?;

        let user_model = users::ActiveModel {
            full_name: ActiveValue::Set(payload.name.clone()),
            email: ActiveValue::Set(email),
            password: ActiveValue::Set(hashed_password),
            role: ActiveValue::Set(payload.role.clone()),
            status: ActiveValue::Set("active".to_string()),
            created_at: ActiveValue::Set(Utc::now().into()),
            updated_at: ActiveValue::Set(Utc::now().into()),
            ..Default::default()
        };

        user_model.insert(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn delete_user(
        db: &DatabaseConnection,
        id: i32,
        allowed: Option<&[i32]>,
    ) -> Result<u64, String> {
        // Pastikan user berada dalam lingkup pemanggil sebelum menghapus.
        if let Some(ids) = Self::visible_user_ids(db, allowed, None).await? {
            if !ids.contains(&id) {
                return Ok(0);
            }
        }

        let result: DeleteResult = users::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(result.rows_affected)
    }

    pub async fn update_user(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_user::UpdateUserDto,
        allowed: Option<&[i32]>,
    ) -> Result<dto_user::User, String> {
        // Pastikan user berada dalam lingkup pemanggil sebelum memperbarui.
        if let Some(ids) = Self::visible_user_ids(db, allowed, None).await? {
            if !ids.contains(&id) {
                return Err("User not found".to_string());
            }
        }

        let existing_user = users::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("User not found")?;

        let email = payload.email.trim().to_lowercase();

        // Cegah dua akun memakai email yang sama (kolom tidak unique di DB).
        let email_taken = users::Entity::find()
            .filter(users::Column::Email.eq(&email))
            .filter(users::Column::Id.ne(id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        if email_taken.is_some() {
            return Err(EMAIL_TAKEN.to_string());
        }

        let password_to_use = if !payload.password.is_empty() {
            argon2_hash(&payload.password).await?
        } else {
            existing_user.password.clone()
        };

        let mut user_model: users::ActiveModel = existing_user.into();
        user_model.full_name = ActiveValue::Set(payload.name.clone());
        user_model.email = ActiveValue::Set(email);
        user_model.password = ActiveValue::Set(password_to_use);
        user_model.role = ActiveValue::Set(payload.role.clone());
        user_model.updated_at = ActiveValue::Set(Utc::now().into());

        let updated = user_model.update(db).await.map_err(|e| e.to_string())?;

        // Lengkapi info toko dari `store_employees` bila ada.
        let assignments = Self::assignments_by_user(db, &[updated.id], None).await?;
        let assignment = assignments.get(&updated.id).cloned();

        let store_name = match &assignment {
            Some(a) => Self::store_names(db, &[a.store_id])
                .await?
                .remove(&a.store_id),
            None => None,
        };

        Ok(dto_user::User {
            id: updated.id,
            name: updated.full_name,
            email: updated.email,
            role: updated.role,
            is_active: updated.status.eq_ignore_ascii_case("active"),
            store_id: assignment
                .as_ref()
                .and_then(|a| i32::try_from(a.store_id).ok()),
            store_name,
            store_role: assignment.as_ref().map(|a| a.role.clone()),
            employee_id: assignment.as_ref().map(|a| a.employee_id),
            created_at: updated.created_at.to_string(),
            updated_at: updated.updated_at.to_string(),
        })
    }

    pub async fn update_password(
        db: &DatabaseConnection,
        user_id: i32,
        new_password_hash: &str,
    ) -> Result<(), String> {
        let existing_user = users::Entity::find_by_id(user_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("User not found")?;

        let mut user_model: users::ActiveModel = existing_user.into();
        user_model.password = ActiveValue::Set(new_password_hash.to_string());
        user_model.updated_at = ActiveValue::Set(Utc::now().into());

        user_model.update(db).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    pub async fn get_all_users(
        db: &DatabaseConnection,
        params: &dto_user::QueryParams,
        allowed: Option<&[i32]>,
    ) -> Result<(Vec<dto_user::User>, usize, usize), String> {
        let restrict_store: Option<i32> = params.store_id.and_then(|s| i32::try_from(s).ok());

        let mut query = users::Entity::find();

        // Endpoint ini khusus akun staf: hanya MANAGER / CASHIER / EMPLOYEE
        // yang ditampilkan. Akun pemilik toko (OWNER, termasuk nilai lama
        // ADMIN) dan SUPER_ADMIN tidak pernah ikut terdaftar.
        query = query.filter(Expr::cust(
            r#"UPPER("users"."role") NOT IN ('OWNER', 'SUPER_ADMIN', 'ADMIN')"#,
        ));

        // Batasi ke user yang terdaftar di toko dalam lingkup pemanggil
        // (store_employees). None = SUPER_ADMIN, tanpa batas.
        // Akun pemilik toko tetap dikecualikan oleh filter role di atas.
        let visible_ids = Self::visible_user_ids(db, allowed, restrict_store).await?;
        if let Some(ids) = visible_ids {
            if ids.is_empty() {
                return Ok((Vec::new(), 0, 0));
            }
            query = query.filter(users::Column::Id.is_in(ids));
        }

        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(users::Column::FullName.contains(&params.search))
                    .add(users::Column::Email.contains(&params.search)),
            );
        }

        let order_direction = if params.order_direction.to_lowercase() == "desc" {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };
        query = match params.order_by.to_lowercase().as_str() {
            "name" | "full_name" => query.order_by(users::Column::FullName, order_direction),
            "email" => query.order_by(users::Column::Email, order_direction),
            "created_at" => query.order_by(users::Column::CreatedAt, order_direction),
            _ => query.order_by_asc(users::Column::Id),
        };
        let paginator = query.paginate(db, params.page_size as u64);
        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;
        let user_models = paginator
            .fetch_page((params.page.saturating_sub(1)) as u64)
            .await
            .map_err(|e| e.to_string())?;

        // Info toko diambil dari `store_employees` (bukan dari payload/query).
        let page_user_ids: Vec<i32> = user_models.iter().map(|u| u.id).collect();
        let restrict_ids = restrict_store.map(|id| vec![id]);
        let assignments =
            Self::assignments_by_user(db, &page_user_ids, restrict_ids.as_deref()).await?;

        let mut store_ids: Vec<i64> = assignments.values().map(|a| a.store_id).collect();
        store_ids.sort_unstable();
        store_ids.dedup();
        let store_names = Self::store_names(db, &store_ids).await?;

        let users = user_models
            .into_iter()
            .map(|user| {
                let assignment = assignments.get(&user.id);

                dto_user::User {
                    id: user.id,
                    name: user.full_name,
                    email: user.email,
                    role: user.role,
                    is_active: user.status.eq_ignore_ascii_case("active"),
                    store_id: assignment.and_then(|a| i32::try_from(a.store_id).ok()),
                    store_name: assignment.and_then(|a| store_names.get(&a.store_id).cloned()),
                    store_role: assignment.map(|a| a.role.clone()),
                    employee_id: assignment.map(|a| a.employee_id),
                    created_at: user.created_at.to_string(),
                    updated_at: user.updated_at.to_string(),
                }
            })
            .collect();

        Ok((users, total_items, total_pages))
    }

    pub async fn get_all(db: &DatabaseConnection) -> Result<Vec<dto_user::User>, String> {
        let users = users::Entity::find()
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|u| dto_user::User {
                is_active: u.status.eq_ignore_ascii_case("active"),
                id: u.id,
                name: u.full_name,
                email: u.email,
                role: u.role,
                store_id: None,
                store_name: None,
                store_role: None,
                employee_id: None,
                created_at: u.created_at.to_string(),
                updated_at: u.updated_at.to_string(),
            })
            .collect::<Vec<_>>();
        Ok(users)
    }
}

use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, DatabaseTransaction,
    DeleteResult, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, TransactionTrait,
};

use entity::{employees, store_employees, users};

use crate::auth::Role;
use crate::dtos::dto_employee;
use crate::helpers::password;

/// Penanda error: email sudah dipakai akun lain (dipetakan service ke 409).
pub const EMAIL_TAKEN: &str = "ERR_EMAIL_TAKEN";

/// Penanda error: kode karyawan sudah dipakai (dipetakan service ke 409).
pub const CODE_TAKEN: &str = "ERR_CODE_TAKEN";

/// Status akun login untuk karyawan yang dinonaktifkan.
const STATUS_ACTIVE: &str = "active";
const STATUS_INACTIVE: &str = "inactive";

pub struct EmployeeRepository;

impl EmployeeRepository {
    // ==================== CREATE EMPLOYEE ====================
    // Insert users + employees + store_employees in one transaction.
    // Akun login dibuat otomatis agar karyawan bisa masuk sesuai tokonya.

    pub async fn create_employee(
        db: &DatabaseConnection,
        payload: &dto_employee::CreateEmployeeDto,
    ) -> Result<(), String> {
        // Hashing Argon2 di luar transaksi (CPU-heavy, jangan tahan koneksi).
        let password_hash = password::hash_password_async(&payload.password).await?;

        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = Self::create_employee_transaction(&txn, payload, &password_hash).await;

        match result {
            Ok(()) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(())
            }
            Err(err) => {
                let _ = txn.rollback().await;
                Err(err)
            }
        }
    }

    async fn create_employee_transaction(
        txn: &DatabaseTransaction,
        payload: &dto_employee::CreateEmployeeDto,
        password_hash: &str,
    ) -> Result<(), String> {
        let now = Utc::now().naive_utc();
        let email = payload.email.trim().to_lowercase();
        let status = if payload.is_active {
            STATUS_ACTIVE
        } else {
            STATUS_INACTIVE
        };

        // 0. Kode karyawan harus unik (kolom unique di database).
        let code_taken = employees::Entity::find()
            .filter(employees::Column::EmployeeCode.eq(payload.employee_code.trim()))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?;

        if code_taken.is_some() {
            return Err(CODE_TAKEN.to_string());
        }

        // 1. Akun login: buat baru, atau pakai ulang akun staf yang nonaktif.
        let existing = users::Entity::find()
            .filter(users::Column::Email.eq(&email))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?;

        let user_id = match existing {
            Some(user) => {
                // Email tidak boleh dipakai ulang bila sudah tertaut karyawan
                // lain atau milik akun pemilik/admin.
                let linked = employees::Entity::find()
                    .filter(employees::Column::UserId.eq(i64::from(user.id)))
                    .one(txn)
                    .await
                    .map_err(|e| e.to_string())?;

                let privileged = matches!(
                    Role::parse(&user.role),
                    Some(Role::Owner) | Some(Role::SuperAdmin)
                );

                if linked.is_some() || privileged {
                    return Err(EMAIL_TAKEN.to_string());
                }

                let mut model: users::ActiveModel = user.into();
                model.full_name = ActiveValue::Set(payload.full_name.clone());
                model.password = ActiveValue::Set(password_hash.to_string());
                model.role = ActiveValue::Set(payload.role.clone());
                model.status = ActiveValue::Set(status.to_string());
                model.updated_at = ActiveValue::Set(Utc::now().into());

                model.update(txn).await.map_err(|e| e.to_string())?.id
            }
            None => {
                let user_model = users::ActiveModel {
                    full_name: ActiveValue::Set(payload.full_name.clone()),
                    email: ActiveValue::Set(email),
                    password: ActiveValue::Set(password_hash.to_string()),
                    role: ActiveValue::Set(payload.role.clone()),
                    status: ActiveValue::Set(status.to_string()),
                    created_at: ActiveValue::Set(Utc::now().into()),
                    updated_at: ActiveValue::Set(Utc::now().into()),
                    ..Default::default()
                };

                user_model.insert(txn).await.map_err(|e| e.to_string())?.id
            }
        };

        // 2. Insert employee, tertaut ke akun login.
        let employee_model = employees::ActiveModel {
            user_id: ActiveValue::Set(Some(i64::from(user_id))),
            store_id: ActiveValue::Set(Some(payload.store_id)),
            employee_code: ActiveValue::Set(payload.employee_code.trim().to_string()),
            full_name: ActiveValue::Set(payload.full_name.clone()),
            phone: ActiveValue::Set(payload.phone.clone()),
            email: ActiveValue::Set(payload.email.trim().to_string()),
            address: ActiveValue::Set(payload.address.clone()),
            position: ActiveValue::Set(payload.position.clone()),
            hire_date: ActiveValue::Set(payload.hire_date),
            salary: ActiveValue::Set(payload.salary),
            is_active: ActiveValue::Set(payload.is_active),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
            ..Default::default()
        };

        let employee = employee_model
            .insert(txn)
            .await
            .map_err(|e| e.to_string())?;

        // 3. Insert employee's store assignment.
        let store_employee_model = store_employees::ActiveModel {
            store_id: ActiveValue::Set(payload.store_id),
            employee_id: ActiveValue::Set(employee.id),
            role: ActiveValue::Set(payload.role.clone()),
            is_active: ActiveValue::Set(payload.is_active),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
            ..Default::default()
        };

        store_employee_model
            .insert(txn)
            .await
            .map_err(|e| e.to_string())?;

        Ok(())
    }

    // ==================== DELETE EMPLOYEE ====================
    // Delete the employee and its store assignments atomically, lalu
    // nonaktifkan akun login-nya (riwayat transaksi tetap utuh).

    pub async fn delete_employee(db: &DatabaseConnection, id: i64) -> Result<u64, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = Self::delete_employee_transaction(&txn, id).await;

        match result {
            Ok(rows_affected) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(rows_affected)
            }
            Err(err) => {
                let _ = txn.rollback().await;
                Err(err)
            }
        }
    }

    async fn delete_employee_transaction(
        txn: &DatabaseTransaction,
        id: i64,
    ) -> Result<u64, String> {
        let employee = employees::Entity::find_by_id(id)
            .one(txn)
            .await
            .map_err(|e| e.to_string())?;

        // Delete store assignments first.
        store_employees::Entity::delete_many()
            .filter(store_employees::Column::EmployeeId.eq(id))
            .exec(txn)
            .await
            .map_err(|e| e.to_string())?;

        let result: DeleteResult = employees::Entity::delete_by_id(id)
            .exec(txn)
            .await
            .map_err(|e| e.to_string())?;

        // Akun login tidak dihapus agar relasi transaksi lama tidak rusak,
        // tetapi dinonaktifkan supaya tidak bisa dipakai lagi.
        if let Some(employee) = employee {
            if let Some(user_id) = employee.user_id.and_then(|v| i32::try_from(v).ok()) {
                if let Some(user) = users::Entity::find_by_id(user_id)
                    .one(txn)
                    .await
                    .map_err(|e| e.to_string())?
                {
                    let mut model: users::ActiveModel = user.into();
                    model.status = ActiveValue::Set(STATUS_INACTIVE.to_string());
                    model.updated_at = ActiveValue::Set(Utc::now().into());
                    model.update(txn).await.map_err(|e| e.to_string())?;
                }
            }
        }

        Ok(result.rows_affected)
    }

    // ==================== UPDATE EMPLOYEE ====================

    pub async fn update_employee(
        db: &DatabaseConnection,
        id: i64,
        payload: &dto_employee::UpdateEmployeeDto,
    ) -> Result<dto_employee::Employee, String> {
        // Password opsional: hash hanya bila diisi.
        let requested_password = payload
            .password
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());

        let password_hash = match requested_password {
            Some(plain) => Some(password::hash_password_async(plain).await?),
            None => None,
        };

        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result =
            Self::update_employee_transaction(&txn, id, payload, password_hash.as_deref()).await;

        match result {
            Ok(employee) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(employee)
            }
            Err(err) => {
                let _ = txn.rollback().await;
                Err(err)
            }
        }
    }

    async fn update_employee_transaction(
        txn: &DatabaseTransaction,
        id: i64,
        payload: &dto_employee::UpdateEmployeeDto,
        password_hash: Option<&str>,
    ) -> Result<dto_employee::Employee, String> {
        let existing_employee = employees::Entity::find_by_id(id)
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Employee not found".to_string())?;

        let email = payload.email.trim().to_lowercase();
        let status = if payload.is_active {
            STATUS_ACTIVE
        } else {
            STATUS_INACTIVE
        };

        // 1. Sinkronkan akun login (nama, email, status, password, role).
        //    Hanya bila akun tersebut benar-benar milik karyawan ini (email
        //    sama). Data lama bisa menautkan `employees.user_id` ke akun
        //    pembuat/pemilik; akun seperti itu tidak boleh diubah.
        let mut linked_user_id: Option<i64> = None;

        let linked_account = match existing_employee.user_id {
            Some(uid) => {
                let uid = i32::try_from(uid)
                    .map_err(|_| "Employee login account is invalid".to_string())?;

                users::Entity::find_by_id(uid)
                    .one(txn)
                    .await
                    .map_err(|e| e.to_string())?
            }
            None => None,
        };

        let owns_linked_account = linked_account.as_ref().is_some_and(|user| {
            user.email
                .eq_ignore_ascii_case(existing_employee.email.trim())
                && !matches!(
                    Role::parse(&user.role),
                    Some(Role::Owner) | Some(Role::SuperAdmin)
                )
        });

        match linked_account {
            Some(user) if owns_linked_account => {
                let conflict = users::Entity::find()
                    .filter(users::Column::Email.eq(&email))
                    .filter(users::Column::Id.ne(user.id))
                    .one(txn)
                    .await
                    .map_err(|e| e.to_string())?;

                if conflict.is_some() {
                    return Err(EMAIL_TAKEN.to_string());
                }

                let mut model: users::ActiveModel = user.into();
                model.full_name = ActiveValue::Set(payload.full_name.clone());
                model.email = ActiveValue::Set(email.clone());
                model.status = ActiveValue::Set(status.to_string());
                model.updated_at = ActiveValue::Set(Utc::now().into());

                if let Some(hash) = password_hash {
                    model.password = ActiveValue::Set(hash.to_string());
                }
                if let Some(role) = &payload.role {
                    model.role = ActiveValue::Set(role.clone());
                }

                let updated_user = model.update(txn).await.map_err(|e| e.to_string())?;
                linked_user_id = Some(i64::from(updated_user.id));
            }
            _ => {
                // Belum punya akun login sendiri: buat bila password dikirim.
                if let Some(hash) = password_hash {
                    let conflict = users::Entity::find()
                        .filter(users::Column::Email.eq(&email))
                        .one(txn)
                        .await
                        .map_err(|e| e.to_string())?;

                    if conflict.is_some() {
                        return Err(EMAIL_TAKEN.to_string());
                    }

                    let role = payload
                        .role
                        .clone()
                        .unwrap_or_else(|| Role::Employee.as_str().to_string());

                    let user_model = users::ActiveModel {
                        full_name: ActiveValue::Set(payload.full_name.clone()),
                        email: ActiveValue::Set(email.clone()),
                        password: ActiveValue::Set(hash.to_string()),
                        role: ActiveValue::Set(role),
                        status: ActiveValue::Set(status.to_string()),
                        created_at: ActiveValue::Set(Utc::now().into()),
                        updated_at: ActiveValue::Set(Utc::now().into()),
                        ..Default::default()
                    };

                    let created = user_model.insert(txn).await.map_err(|e| e.to_string())?;
                    linked_user_id = Some(i64::from(created.id));
                }
            }
        }

        // 2. Update data karyawan (termasuk tautan akun login yang valid).
        let mut employee_model: employees::ActiveModel = existing_employee.into();

        employee_model.user_id = ActiveValue::Set(linked_user_id);
        employee_model.full_name = ActiveValue::Set(payload.full_name.clone());
        employee_model.phone = ActiveValue::Set(payload.phone.clone());
        employee_model.email = ActiveValue::Set(payload.email.trim().to_string());
        employee_model.address = ActiveValue::Set(payload.address.clone());
        employee_model.position = ActiveValue::Set(payload.position.clone());
        employee_model.hire_date = ActiveValue::Set(payload.hire_date);
        employee_model.salary = ActiveValue::Set(payload.salary);
        employee_model.is_active = ActiveValue::Set(payload.is_active);
        employee_model.updated_at = ActiveValue::Set(Utc::now().naive_utc());

        let updated = employee_model
            .update(txn)
            .await
            .map_err(|e| e.to_string())?;

        // 3. Sinkronkan penempatan toko (peran + status aktif).
        {
            let mut query = store_employees::Entity::find()
                .filter(store_employees::Column::EmployeeId.eq(updated.id));

            // Prioritaskan penempatan pada toko utama karyawan.
            if let Some(store_id) = updated.store_id {
                query = query.filter(store_employees::Column::StoreId.eq(store_id));
            }

            if let Some(assignment) = query
                .order_by_asc(store_employees::Column::Id)
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
            {
                let mut model: store_employees::ActiveModel = assignment.into();
                if let Some(role) = &payload.role {
                    model.role = ActiveValue::Set(role.clone());
                }
                model.is_active = ActiveValue::Set(payload.is_active);
                model.updated_at = ActiveValue::Set(Utc::now().naive_utc());
                model.update(txn).await.map_err(|e| e.to_string())?;
            }
        }

        // Employee can have multiple store assignments.
        // Return the first assignment for this employee.
        let store_assignment = store_employees::Entity::find()
            .filter(store_employees::Column::EmployeeId.eq(updated.id))
            .order_by_asc(store_employees::Column::Id)
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Employee store assignment not found".to_string())?;

        Ok(Self::to_dto(updated, store_assignment))
    }

    // ==================== UPDATE EMPLOYEE STORE ROLE ====================

    pub async fn update_store_employee(
        db: &DatabaseConnection,
        employee_id: i64,
        store_id: i64,
        payload: &dto_employee::UpdateStoreEmployeeDto,
    ) -> Result<(), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = async {
            let existing = store_employees::Entity::find()
                .filter(
                    Condition::all()
                        .add(store_employees::Column::EmployeeId.eq(employee_id))
                        .add(store_employees::Column::StoreId.eq(store_id)),
                )
                .one(&txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "Employee store assignment not found".to_string())?;

            let mut model: store_employees::ActiveModel = existing.into();

            model.role = ActiveValue::Set(payload.role.clone());
            model.is_active = ActiveValue::Set(payload.is_active);
            model.updated_at = ActiveValue::Set(Utc::now().naive_utc());

            model.update(&txn).await.map_err(|e| e.to_string())?;

            // Sinkronkan role/status akun login agar sesuai penempatan toko.
            let employee = employees::Entity::find_by_id(employee_id)
                .one(&txn)
                .await
                .map_err(|e| e.to_string())?;

            if let Some(employee) = employee {
                if let Some(user_id) = employee.user_id.and_then(|v| i32::try_from(v).ok()) {
                    if let Some(user) = users::Entity::find_by_id(user_id)
                        .one(&txn)
                        .await
                        .map_err(|e| e.to_string())?
                    {
                        let mut user_model: users::ActiveModel = user.into();
                        user_model.role = ActiveValue::Set(payload.role.clone());
                        user_model.status = ActiveValue::Set(
                            if payload.is_active {
                                STATUS_ACTIVE
                            } else {
                                STATUS_INACTIVE
                            }
                            .to_string(),
                        );
                        user_model.updated_at = ActiveValue::Set(Utc::now().into());
                        user_model.update(&txn).await.map_err(|e| e.to_string())?;
                    }
                }
            }

            Ok::<(), String>(())
        }
        .await;

        match result {
            Ok(()) => {
                txn.commit().await.map_err(|e| e.to_string())?;
                Ok(())
            }
            Err(err) => {
                let _ = txn.rollback().await;
                Err(err)
            }
        }
    }

    // ==================== GET ALL EMPLOYEES ====================
    // Pagination is applied to employee records.
    // If store_id is provided, return employees assigned to that store.

    pub async fn get_all_employees(
        db: &DatabaseConnection,
        params: &dto_employee::QueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_employee::Employee>, usize, usize), String> {
        let mut query = employees::Entity::find();

        // Batas kepemilikan: `None` = tanpa batas.
        if let Some(ids) = allowed_store_ids {
            let ids: Vec<i64> = ids.iter().map(|v| i64::from(*v)).collect();
            query = query.filter(employees::Column::StoreId.is_in(ids));
        }

        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(employees::Column::EmployeeCode.contains(&params.search))
                    .add(employees::Column::FullName.contains(&params.search))
                    .add(employees::Column::Phone.contains(&params.search))
                    .add(employees::Column::Email.contains(&params.search))
                    .add(employees::Column::Position.contains(&params.search)),
            );
        }
        // Filter by store (jika tidak ada store_id, tampilkan semua).
        if let Some(store_id) = params.store_id {
            query = query.filter(employees::Column::StoreId.eq(store_id));
        }

        if let Some(user_id) = params.user_id {
            query = query.filter(employees::Column::UserId.eq(user_id));
        }

        if let Some(is_active) = params.is_active {
            query = query.filter(employees::Column::IsActive.eq(is_active));
        }

        let order_direction = if params.order_direction.to_lowercase() == "desc" {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "employee_code" => query.order_by(employees::Column::EmployeeCode, order_direction),
            "full_name" => query.order_by(employees::Column::FullName, order_direction),
            "email" => query.order_by(employees::Column::Email, order_direction),
            "position" => query.order_by(employees::Column::Position, order_direction),
            "hire_date" => query.order_by(employees::Column::HireDate, order_direction),
            "created_at" => query.order_by(employees::Column::CreatedAt, order_direction),
            "updated_at" => query.order_by(employees::Column::UpdatedAt, order_direction),
            _ => query.order_by_asc(employees::Column::Id),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);

        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;

        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let employee_models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let mut result = Vec::with_capacity(employee_models.len());

        for employee in employee_models {
            let assignment = store_employees::Entity::find()
                .filter(store_employees::Column::EmployeeId.eq(employee.id))
                .order_by_asc(store_employees::Column::Id)
                .one(db)
                .await
                .map_err(|e| e.to_string())?;

            if let Some(assignment) = assignment {
                result.push(Self::to_dto(employee, assignment));
            }
        }

        Ok((result, total_items, total_pages))
    }

    // ==================== GET EMPLOYEE BY ID (SCOPED) ====================
    // Seperti `get_by_id`, tetapi pembatasan toko diterapkan via
    // `allowed_store_ids` (None = tanpa batas). Dipakai service untuk
    // memastikan karyawan berada di toko yang boleh diakses user.

    pub async fn get_by_id_scoped(
        db: &DatabaseConnection,
        id: i64,
        store_hint: Option<i64>,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<Option<dto_employee::Employee>, String> {
        let employee = employees::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        let Some(employee) = employee else {
            return Ok(None);
        };

        let mut query = store_employees::Entity::find()
            .filter(store_employees::Column::EmployeeId.eq(employee.id));

        if let Some(store_id) = store_hint {
            query = query.filter(store_employees::Column::StoreId.eq(store_id));
        }

        if let Some(ids) = allowed_store_ids {
            let ids: Vec<i64> = ids.iter().map(|v| i64::from(*v)).collect();
            query = query.filter(store_employees::Column::StoreId.is_in(ids));
        }

        let assignment = query
            .order_by_asc(store_employees::Column::Id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        match assignment {
            Some(assignment) => Ok(Some(Self::to_dto(employee, assignment))),
            None => Ok(None),
        }
    }

    // ==================== GET EMPLOYEE BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i64,
        store_id: Option<i64>,
    ) -> Result<Option<dto_employee::Employee>, String> {
        let employee = employees::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        let Some(employee) = employee else {
            return Ok(None);
        };

        let mut query = store_employees::Entity::find()
            .filter(store_employees::Column::EmployeeId.eq(employee.id));

        if let Some(store_id) = store_id {
            query = query.filter(store_employees::Column::StoreId.eq(store_id));
        }

        let assignment = query
            .order_by_asc(store_employees::Column::Id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        match assignment {
            Some(assignment) => Ok(Some(Self::to_dto(employee, assignment))),
            None => Ok(None),
        }
    }

    // ==================== HELPER: MODEL -> DTO ====================

    fn to_dto(
        employee: employees::Model,
        assignment: store_employees::Model,
    ) -> dto_employee::Employee {
        dto_employee::Employee {
            id: employee.id,
            user_id: employee.user_id,
            employee_code: employee.employee_code,
            full_name: employee.full_name,
            phone: employee.phone,
            email: employee.email,
            address: employee.address,
            position: employee.position,
            hire_date: employee.hire_date.map(|v| v.to_string()),
            salary: employee.salary,
            is_active: employee.is_active,
            created_at: employee.created_at.to_string(),
            updated_at: employee.updated_at.to_string(),
            store_id: assignment.store_id,
            role: assignment.role,
            store_is_active: assignment.is_active,
        }
    }
}

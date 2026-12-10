use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, DeleteResult,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
};

use chrono::Utc;
use entity::customers;

use crate::dtos::dto_customer;
use crate::repositories::loyalty_repository::LoyaltyRepository;

pub struct CustomerRepository;

impl CustomerRepository {
    // ==================== CREATE CUSTOMER ====================

    pub async fn create_customer(
        db: &DatabaseConnection,
        payload: &dto_customer::CreateCustomerDto,
    ) -> Result<(), String> {
        Self::create_customer_with_owner(db, payload, None)
            .await
            .map(|_| ())
    }

    /// Membuat pelanggan. `member_owner_id` diisi service bila pelanggan
    /// langsung didaftarkan sebagai member (halaman Pelanggan), agar nomor
    /// keanggotaan unik per owner bisa dibuat.
    pub async fn create_customer_with_owner(
        db: &DatabaseConnection,
        payload: &dto_customer::CreateCustomerDto,
        member_owner_id: Option<i32>,
    ) -> Result<customers::Model, String> {
        let now = Utc::now().into();
        let is_member = payload.is_member.unwrap_or(false);

        let (owner_id, membership_number, member_since) = match member_owner_id {
            Some(owner) if is_member => {
                let number = LoyaltyRepository::next_membership_number(db, owner).await?;
                (
                    ActiveValue::Set(Some(owner)),
                    ActiveValue::Set(Some(number)),
                    ActiveValue::Set(Some(now)),
                )
            }
            _ => (
                ActiveValue::NotSet,
                ActiveValue::NotSet,
                ActiveValue::NotSet,
            ),
        };

        let customer_model = customers::ActiveModel {
            id: ActiveValue::NotSet,
            store_id: ActiveValue::Set(payload.store_id),
            customer_code: ActiveValue::Set(payload.customer_code.clone()),
            name: ActiveValue::Set(payload.name.clone()),
            phone: ActiveValue::Set(payload.phone.clone()),
            email: ActiveValue::Set(payload.email.clone()),
            address: ActiveValue::Set(payload.address.clone()),
            gender: ActiveValue::Set(payload.gender.clone()),
            date_of_birth: ActiveValue::Set(payload.date_of_birth),
            points: ActiveValue::Set(payload.points),
            credit_limit: ActiveValue::Set(payload.credit_limit),
            balance: ActiveValue::Set(payload.balance),
            is_active: ActiveValue::Set(payload.is_active.clone()),
            is_member: ActiveValue::Set(is_member),
            membership_tier_id: ActiveValue::Set(payload.membership_tier_id),
            owner_id,
            membership_number,
            member_since,
            member_notes: ActiveValue::NotSet,
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
        };

        customer_model.insert(db).await.map_err(|e| e.to_string())
    }

    // ==================== DELETE CUSTOMER ====================

    pub async fn delete_customer(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        let result: DeleteResult = customers::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(result.rows_affected)
    }

    // ==================== UPDATE CUSTOMER ====================

    pub async fn update_customer(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_customer::UpdateCustomerDto,
    ) -> Result<dto_customer::Customer, String> {
        Self::update_customer_with_owner(db, id, payload, None).await
    }

    /// Update pelanggan. `member_owner_id` diisi service bila pelanggan
    /// diaktifkan sebagai member, sehingga nomor keanggotaan & `owner_id`
    /// ikut diisi (point tetap hanya berubah lewat ledger).
    pub async fn update_customer_with_owner(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_customer::UpdateCustomerDto,
        member_owner_id: Option<i32>,
    ) -> Result<dto_customer::Customer, String> {
        let existing_customer = customers::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Customer not found".to_string())?;

        let was_member = existing_customer.is_member;
        let has_owner = existing_customer.owner_id.is_some();
        let mut customer_model: customers::ActiveModel = existing_customer.into();

        customer_model.customer_code = ActiveValue::Set(payload.customer_code.clone());
        customer_model.name = ActiveValue::Set(payload.name.clone());
        customer_model.phone = ActiveValue::Set(payload.phone.clone());
        customer_model.email = ActiveValue::Set(payload.email.clone());
        customer_model.address = ActiveValue::Set(payload.address.clone());
        customer_model.gender = ActiveValue::Set(payload.gender.clone());
        customer_model.date_of_birth = ActiveValue::Set(payload.date_of_birth);
        // Saldo point hanya berubah lewat ledger; nilainya dipertahankan.
        customer_model.credit_limit = ActiveValue::Set(payload.credit_limit);
        customer_model.balance = ActiveValue::Set(payload.balance);
        customer_model.is_active = ActiveValue::Set(payload.is_active.clone());
        customer_model.is_member = ActiveValue::Set(payload.is_member.unwrap_or(false));
        customer_model.membership_tier_id = ActiveValue::Set(payload.membership_tier_id);
        customer_model.updated_at = ActiveValue::Set(Some(Utc::now().into()));

        // Baru diaktifkan sebagai member: isi owner & nomor keanggotaan.
        if payload.is_member.unwrap_or(false) && (!was_member || !has_owner) {
            if let Some(owner) = member_owner_id {
                let number = LoyaltyRepository::next_membership_number(db, owner).await?;
                customer_model.owner_id = ActiveValue::Set(Some(owner));
                customer_model.membership_number = ActiveValue::Set(Some(number));
                customer_model.member_since = ActiveValue::Set(Some(Utc::now().into()));
            }
        }

        let updated = customer_model.update(db).await.map_err(|e| e.to_string())?;

        Ok(Self::to_dto(updated))
    }

    // ==================== GET ALL CUSTOMERS (PAGINATION) ====================

    pub async fn get_all_customers(
        db: &DatabaseConnection,
        params: &dto_customer::QueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_customer::Customer>, usize, usize), String> {
        let mut query = customers::Entity::find();

        // Batas kepemilikan: `None` = tanpa batas, `Some(list)` = hanya toko tsb.
        if let Some(ids) = allowed_store_ids {
            query = query.filter(customers::Column::StoreId.is_in(ids.to_vec()));
        }

        // Search by code, name, phone, email, address, or status.
        if !params.search.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(customers::Column::CustomerCode.contains(&params.search))
                    .add(customers::Column::Name.contains(&params.search))
                    .add(customers::Column::Phone.contains(&params.search))
                    .add(customers::Column::Email.contains(&params.search))
                    .add(customers::Column::Address.contains(&params.search))
                    .add(customers::Column::IsActive.contains(&params.search)),
            );
        }

        // Filter by store (jika tidak ada store_id, tampilkan semua).
        if let Some(store_id) = params.store_id {
            query = query.filter(customers::Column::StoreId.eq(store_id));
        }

        // Sorting direction.
        let order_direction = if params.order_direction.to_lowercase() == "desc" {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        // Sorting column.
        query = match params.order_by.to_lowercase().as_str() {
            "customer_code" => query.order_by(customers::Column::CustomerCode, order_direction),
            "name" => query.order_by(customers::Column::Name, order_direction),
            "phone" => query.order_by(customers::Column::Phone, order_direction),
            "email" => query.order_by(customers::Column::Email, order_direction),
            "gender" => query.order_by(customers::Column::Gender, order_direction),
            "date_of_birth" => query.order_by(customers::Column::DateOfBirth, order_direction),
            "points" => query.order_by(customers::Column::Points, order_direction),
            "credit_limit" => query.order_by(customers::Column::CreditLimit, order_direction),
            "balance" => query.order_by(customers::Column::Balance, order_direction),
            "is_active" => query.order_by(customers::Column::IsActive, order_direction),
            "store_id" => query.order_by(customers::Column::StoreId, order_direction),
            "created_at" => query.order_by(customers::Column::CreatedAt, order_direction),
            "updated_at" => query.order_by(customers::Column::UpdatedAt, order_direction),
            _ => query.order_by_asc(customers::Column::Id),
        };

        // Pagination.
        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);

        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;

        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let customers = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(Self::to_dto)
            .collect::<Vec<_>>();

        Ok((customers, total_items, total_pages))
    }

    // ==================== GET CUSTOMER BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_customer::Customer>, String> {
        let customer = customers::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .map(Self::to_dto);

        Ok(customer)
    }

    // ==================== HELPER: MODEL -> DTO ====================

    fn to_dto(customer: customers::Model) -> dto_customer::Customer {
        dto_customer::Customer {
            id: customer.id,
            store_id: customer.store_id,
            customer_code: customer.customer_code,
            name: customer.name,
            phone: customer.phone,
            email: customer.email,
            address: customer.address,
            gender: customer.gender,
            date_of_birth: customer.date_of_birth.map(|v| v.to_string()),
            points: customer.points,
            credit_limit: customer.credit_limit,
            balance: customer.balance,
            is_active: customer.is_active,
            is_member: customer.is_member,
            membership_tier_id: customer.membership_tier_id,
            membership_number: customer.membership_number,
            created_at: customer.created_at.map(|v| v.to_rfc3339()),
            updated_at: customer.updated_at.map(|v| v.to_rfc3339()),
        }
    }
}

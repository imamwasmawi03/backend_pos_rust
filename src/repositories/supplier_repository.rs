use chrono::Utc;
use entity::{audit_logs, suppliers};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder,
};

use crate::dtos::dto_supplier;

/// Modul audit untuk supplier.
pub const AUDIT_MODULE: &str = "SUPPLIER";
/// Jenis entity pada audit log.
pub const ENTITY_TYPE: &str = "SUPPLIER";

pub struct SupplierRepository;

impl SupplierRepository {
    // ==================== CREATE ====================

    pub async fn create_supplier(
        db: &DatabaseConnection,
        owner_id: i32,
        created_by: i32,
        payload: &dto_supplier::CreateSupplierDto,
    ) -> Result<dto_supplier::Supplier, String> {
        let now = Utc::now().into();

        let model = suppliers::ActiveModel {
            id: ActiveValue::NotSet,
            owner_id: ActiveValue::Set(owner_id),
            store_id: ActiveValue::Set(payload.store_id),
            code: ActiveValue::Set(normalize_code(&payload.code)),
            name: ActiveValue::Set(payload.name.trim().to_string()),
            contact_person: ActiveValue::Set(clean(payload.contact_person.as_deref())),
            phone: ActiveValue::Set(clean(payload.phone.as_deref())),
            email: ActiveValue::Set(clean(payload.email.as_deref()).map(|v| v.to_lowercase())),
            address: ActiveValue::Set(clean(payload.address.as_deref())),
            city: ActiveValue::Set(clean(payload.city.as_deref())),
            tax_number: ActiveValue::Set(clean(payload.tax_number.as_deref())),
            payment_term_days: ActiveValue::Set(payload.payment_term_days),
            bank_account: ActiveValue::Set(clean(payload.bank_account.as_deref())),
            is_active: ActiveValue::Set(payload.is_active.unwrap_or(true)),
            notes: ActiveValue::Set(clean(payload.notes.as_deref())),
            created_by: ActiveValue::Set(Some(created_by)),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())?;

        Ok(Self::to_dto(model))
    }

    // ==================== UPDATE ====================

    /// Update parsial. Hanya field yang dikirim (`Some`) yang diubah.
    pub async fn update_supplier(
        db: &DatabaseConnection,
        existing: suppliers::Model,
        payload: &dto_supplier::UpdateSupplierDto,
    ) -> Result<dto_supplier::Supplier, String> {
        let mut model: suppliers::ActiveModel = existing.into();

        if let Some(code) = payload.code.as_deref() {
            model.code = ActiveValue::Set(normalize_code(code));
        }

        if let Some(name) = payload.name.as_deref() {
            model.name = ActiveValue::Set(name.trim().to_string());
        }

        if let Some(contact_person) = payload.contact_person.as_ref() {
            model.contact_person = ActiveValue::Set(clean(contact_person.as_deref()));
        }

        if let Some(phone) = payload.phone.as_ref() {
            model.phone = ActiveValue::Set(clean(phone.as_deref()));
        }

        if let Some(email) = payload.email.as_ref() {
            model.email = ActiveValue::Set(clean(email.as_deref()).map(|v| v.to_lowercase()));
        }

        if let Some(address) = payload.address.as_ref() {
            model.address = ActiveValue::Set(clean(address.as_deref()));
        }

        if let Some(city) = payload.city.as_ref() {
            model.city = ActiveValue::Set(clean(city.as_deref()));
        }

        if let Some(tax_number) = payload.tax_number.as_ref() {
            model.tax_number = ActiveValue::Set(clean(tax_number.as_deref()));
        }

        if let Some(payment_term_days) = payload.payment_term_days.as_ref() {
            model.payment_term_days = ActiveValue::Set(*payment_term_days);
        }

        if let Some(bank_account) = payload.bank_account.as_ref() {
            model.bank_account = ActiveValue::Set(clean(bank_account.as_deref()));
        }

        if let Some(is_active) = payload.is_active {
            model.is_active = ActiveValue::Set(is_active);
        }

        if let Some(notes) = payload.notes.as_ref() {
            model.notes = ActiveValue::Set(clean(notes.as_deref()));
        }

        model.updated_at = ActiveValue::Set(Utc::now().into());

        let updated = model.update(db).await.map_err(|e| e.to_string())?;

        Ok(Self::to_dto(updated))
    }

    // ==================== DELETE ====================

    pub async fn delete_supplier(db: &DatabaseConnection, id: i32) -> Result<bool, String> {
        let deleted = suppliers::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(deleted.rows_affected > 0)
    }

    // ==================== GET BY ID ====================
    pub async fn get_model(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<suppliers::Model>, String> {
        suppliers::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_supplier::Supplier>, String> {
        Ok(Self::get_model(db, id).await?.map(Self::to_dto))
    }

    /// Cari supplier berdasarkan kode untuk satu owner (duplikasi kode).
    pub async fn find_by_code(
        db: &DatabaseConnection,
        owner_id: i32,
        code: &str,
        exclude_id: Option<i32>,
    ) -> Result<Option<dto_supplier::Supplier>, String> {
        let mut query = suppliers::Entity::find()
            .filter(suppliers::Column::OwnerId.eq(owner_id))
            .filter(suppliers::Column::Code.eq(normalize_code(code)));

        if let Some(id) = exclude_id {
            query = query.filter(suppliers::Column::Id.ne(id));
        }

        Ok(query
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .map(Self::to_dto))
    }

    // ==================== LIST ====================

    pub async fn get_all_suppliers(
        db: &DatabaseConnection,
        params: &dto_supplier::QueryParams,
        allowed_owner_ids: Option<&[i32]>,
        filter_owner_id: Option<i32>,
    ) -> Result<(Vec<dto_supplier::Supplier>, usize, usize), String> {
        let mut query = suppliers::Entity::find();

        // Batas kepemilikan: `None` = tanpa batas (SUPER_ADMIN).
        if let Some(ids) = allowed_owner_ids {
            query = query.filter(suppliers::Column::OwnerId.is_in(ids.to_vec()));
        }

        if let Some(owner_id) = filter_owner_id {
            query = query.filter(suppliers::Column::OwnerId.eq(owner_id));
        }

        if let Some(is_active) = params.is_active {
            query = query.filter(suppliers::Column::IsActive.eq(is_active));
        }

        let search = params.search.trim();
        if !search.is_empty() {
            let like = format!("%{}%", escape_like(search));
            query = query.filter(
                Condition::any()
                    .add(suppliers::Column::Code.ilike(like.clone()))
                    .add(suppliers::Column::Name.ilike(like.clone()))
                    .add(suppliers::Column::ContactPerson.ilike(like.clone()))
                    .add(suppliers::Column::Phone.ilike(like.clone()))
                    .add(suppliers::Column::Email.ilike(like)),
            );
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "code" => query.order_by(suppliers::Column::Code, direction),
            "name" => query.order_by(suppliers::Column::Name, direction),
            "city" => query.order_by(suppliers::Column::City, direction),
            "is_active" => query.order_by(suppliers::Column::IsActive, direction),
            "updated_at" => query.order_by(suppliers::Column::UpdatedAt, direction),
            "created_at" => query.order_by(suppliers::Column::CreatedAt, direction),
            _ => query.order_by_asc(suppliers::Column::Id),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let data = models.into_iter().map(Self::to_dto).collect();

        Ok((data, total_items, total_pages))
    }

    // ==================== AUDIT ====================

    /// Catat audit log perubahan supplier.
    ///
    /// `store_id` diambil dari konteks toko yang sedang aktif (bila ada) agar
    /// filter audit per toko tetap bermakna; kepemilikan tetap `owner_id`.
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_audit(
        db: &DatabaseConnection,
        action: &str,
        entity_id: i32,
        owner_id: i32,
        store_id: Option<i32>,
        user_id: i32,
        description: Option<String>,
        metadata: Option<serde_json::Value>,
    ) -> Result<(), String> {
        audit_logs::ActiveModel {
            module: ActiveValue::Set(AUDIT_MODULE.to_string()),
            action: ActiveValue::Set(action.to_string()),
            entity_type: ActiveValue::Set(ENTITY_TYPE.to_string()),
            entity_id: ActiveValue::Set(Some(entity_id)),
            store_id: ActiveValue::Set(store_id),
            user_id: ActiveValue::Set(user_id),
            description: ActiveValue::Set(description),
            metadata: ActiveValue::Set(Some(serde_json::json!({
                "owner_id": owner_id,
                "changes": metadata,
            }))),
            created_at: ActiveValue::Set(Utc::now().into()),
            ..Default::default()
        }
        .insert(db)
        .await
        .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// Ringkasan jumlah supplier pada lingkup owner user.
    pub async fn count_scope(
        db: &DatabaseConnection,
        allowed_owner_ids: Option<&[i32]>,
    ) -> Result<dto_supplier::SupplierSummary, String> {
        // Lingkup kosong (user tanpa owner) => nol, bukan seluruh data.
        if matches!(allowed_owner_ids, Some(ids) if ids.is_empty()) {
            return Ok(dto_supplier::SupplierSummary {
                total: 0,
                active: 0,
                inactive: 0,
            });
        }

        let mut base = suppliers::Entity::find();
        if let Some(ids) = allowed_owner_ids {
            base = base.filter(suppliers::Column::OwnerId.is_in(ids.to_vec()));
        }

        let total = base.clone().count(db).await.map_err(|e| e.to_string())? as i64;

        let active = base
            .clone()
            .filter(suppliers::Column::IsActive.eq(true))
            .count(db)
            .await
            .map_err(|e| e.to_string())? as i64;

        Ok(dto_supplier::SupplierSummary {
            total,
            active,
            inactive: total - active,
        })
    }

    // ==================== HELPER ====================

    fn to_dto(model: suppliers::Model) -> dto_supplier::Supplier {
        dto_supplier::Supplier {
            id: model.id,
            owner_id: model.owner_id,
            store_id: model.store_id,
            code: model.code,
            name: model.name,
            contact_person: model.contact_person,
            phone: model.phone,
            email: model.email,
            address: model.address,
            city: model.city,
            tax_number: model.tax_number,
            payment_term_days: model.payment_term_days,
            bank_account: model.bank_account,
            is_active: model.is_active,
            notes: model.notes,
            created_by: model.created_by,
            created_at: model.created_at.to_rfc3339(),
            updated_at: model.updated_at.to_rfc3339(),
        }
    }
}

/// Kode supplier disimpan seragam (huruf besar, tanpa spasi tepi).
fn normalize_code(code: &str) -> String {
    code.trim().to_uppercase()
}

/// Teks kosong/whitespace dianggap `NULL`.
fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// Escape wildcard `LIKE` agar input pengguna dicari secara literal.
fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

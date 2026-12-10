use std::collections::{HashMap, HashSet};

use chrono::Utc;
use rust_decimal::Decimal;
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, TransactionTrait,
};

use entity::{discount_group_items, discount_product_groups, discounts};

use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_discount;

pub struct DiscountRepository;

impl DiscountRepository {
    /// `true` bila `end_date` sudah lewat dibanding waktu sekarang.
    fn expired_end(end_date: Option<chrono::DateTime<chrono::FixedOffset>>) -> bool {
        end_date.is_some_and(|end| end < Utc::now().fixed_offset())
    }

    // ==================== AUTO DEACTIVATE ====================

    /// Nonaktifkan otomatis diskon yang tanggal berakhirnya sudah lewat.
    ///
    /// Dipanggil sebelum daftar diskon dibaca agar status `is_active` di
    /// database selalu konsisten dengan periode berlaku. `allowed_store_ids =
    /// None` berarti semua toko (SUPER_ADMIN).
    pub async fn deactivate_expired(
        db: &DatabaseConnection,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<u64, String> {
        let now = Utc::now().fixed_offset();

        let mut query = discounts::Entity::update_many()
            .col_expr(discounts::Column::IsActive, Expr::value(false))
            .col_expr(discounts::Column::UpdatedAt, Expr::value(now))
            .filter(discounts::Column::IsActive.eq(true))
            .filter(discounts::Column::EndDate.is_not_null())
            .filter(discounts::Column::EndDate.lt(now));

        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                return Ok(0);
            }
            query = query.filter(discounts::Column::StoreId.is_in(ids.to_vec()));
        }

        let result = query.exec(db).await.map_err(|e| e.to_string())?;
        Ok(result.rows_affected)
    }

    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        payload: &dto_discount::CreateDiscountDto,
        discount_type: &str,
        scope: &str,
    ) -> Result<dto_discount::Discount, String> {
        let now = Utc::now().fixed_offset();
        // Diskon yang tanggal berakhirnya sudah lewat langsung disimpan nonaktif.
        let is_active = payload.is_active.unwrap_or(true) && !Self::expired_end(payload.end_date);

        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let model = discounts::ActiveModel {
            id: ActiveValue::NotSet,
            store_id: ActiveValue::Set(payload.store_id),
            name: ActiveValue::Set(payload.name.trim().to_string()),
            discount_type: ActiveValue::Set(discount_type.to_string()),
            scope: ActiveValue::Set(scope.to_string()),
            product_id: ActiveValue::Set(if scope == SCOPE_PRODUCT {
                payload.product_id
            } else {
                None
            }),
            value: ActiveValue::Set(payload.value),
            min_purchase: ActiveValue::Set(payload.min_purchase.unwrap_or(Decimal::ZERO)),
            max_discount: ActiveValue::Set(payload.max_discount),
            start_date: ActiveValue::Set(payload.start_date),
            end_date: ActiveValue::Set(payload.end_date),
            is_active: ActiveValue::Set(is_active),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        }
        .insert(&txn)
        .await
        .map_err(|e| e.to_string())?;

        if scope == SCOPE_GROUP {
            Self::replace_groups(&txn, model.id, &payload.groups).await?;
        }

        txn.commit().await.map_err(|e| e.to_string())?;

        let dto = Self::get_by_id(db, model.id)
            .await?
            .ok_or_else(|| "Discount not found".to_string())?;
        Ok(dto)
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_discount::UpdateDiscountDto,
        discount_type: &str,
        scope: &str,
    ) -> Result<dto_discount::Discount, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let existing = discounts::Entity::find_by_id(id)
            .one(&txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Discount not found".to_string())?;

        let mut model: discounts::ActiveModel = existing.into();
        model.name = ActiveValue::Set(payload.name.trim().to_string());
        model.discount_type = ActiveValue::Set(discount_type.to_string());
        model.scope = ActiveValue::Set(scope.to_string());
        model.product_id = ActiveValue::Set(if scope == SCOPE_PRODUCT {
            payload.product_id
        } else {
            None
        });
        model.value = ActiveValue::Set(payload.value);
        model.min_purchase = ActiveValue::Set(payload.min_purchase.unwrap_or(Decimal::ZERO));
        model.max_discount = ActiveValue::Set(payload.max_discount);
        model.start_date = ActiveValue::Set(payload.start_date);
        model.end_date = ActiveValue::Set(payload.end_date);
        // Diskon dengan tanggal berakhir yang sudah lewat tidak bisa aktif.
        model.is_active =
            ActiveValue::Set(payload.is_active && !Self::expired_end(payload.end_date));
        model.updated_at = ActiveValue::Set(Utc::now().fixed_offset());

        model.update(&txn).await.map_err(|e| e.to_string())?;

        // Ganti grup hanya bila klien mengirimkannya, atau cakupan bukan GROUP
        // lagi (hapus grup basi agar tidak ikut terbawa).
        if let Some(groups) = &payload.groups {
            Self::replace_groups(&txn, id, groups).await?;
        } else if scope != SCOPE_GROUP {
            Self::replace_groups(&txn, id, &[]).await?;
        }

        txn.commit().await.map_err(|e| e.to_string())?;

        Self::get_by_id(db, id)
            .await?
            .ok_or_else(|| "Discount not found".to_string())
    }

    // ==================== SET ACTIVE ====================

    pub async fn set_active(
        db: &DatabaseConnection,
        id: i32,
        is_active: bool,
    ) -> Result<dto_discount::Discount, String> {
        let existing = discounts::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Discount not found".to_string())?;

        let end_date = existing.end_date;
        let mut model: discounts::ActiveModel = existing.into();
        // Jangan pernah mengaktifkan diskon yang periodenya sudah berakhir.
        model.is_active = ActiveValue::Set(is_active && !Self::expired_end(end_date));
        model.updated_at = ActiveValue::Set(Utc::now().fixed_offset());

        model.update(db).await.map_err(|e| e.to_string())?;

        Self::get_by_id(db, id)
            .await?
            .ok_or_else(|| "Discount not found".to_string())
    }

    // ==================== DELETE ====================

    pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        // FK ON DELETE CASCADE menghapus grup dan item grup otomatis.
        let deleted = discounts::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(deleted.rows_affected)
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_discount::Discount>, String> {
        let model = discounts::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        let Some(model) = model else {
            return Ok(None);
        };

        let groups = Self::load_groups(db, &[model.id]).await?;
        let group_dtos = groups.get(&model.id).cloned().unwrap_or_default();

        Ok(Some(Self::to_dto(model, group_dtos)))
    }

    // ==================== GET ALL ====================

    pub async fn get_all(
        db: &DatabaseConnection,
        params: &dto_discount::QueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_discount::Discount>, PaginationMeta), String> {
        let mut query = discounts::Entity::find();

        // Batasi ke toko milik owner (SUPER_ADMIN: None = tanpa batas).
        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                return Ok((Vec::new(), Self::empty_pagination(params)));
            }
            query = query.filter(discounts::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(discounts::Column::StoreId.eq(store_id));
        }

        if let Some(scope) = &params.scope {
            let scope = scope.trim().to_uppercase();
            if !scope.is_empty() {
                query = query.filter(discounts::Column::Scope.eq(scope));
            }
        }

        if params.only_active.unwrap_or(false) {
            let now = Utc::now().fixed_offset();
            query = query
                .filter(discounts::Column::IsActive.eq(true))
                // Belum mulai dianggap belum aktif untuk kasir.
                .filter(
                    Condition::any()
                        .add(discounts::Column::StartDate.is_null())
                        .add(discounts::Column::StartDate.lte(now)),
                )
                // Sudah berakhir tidak pernah dikembalikan sebagai aktif.
                .filter(
                    Condition::any()
                        .add(discounts::Column::EndDate.is_null())
                        .add(discounts::Column::EndDate.gte(now)),
                );
        }

        if let Some(max_min_purchase) = params.max_min_purchase {
            query = query.filter(discounts::Column::MinPurchase.lte(max_min_purchase));
        }

        if !params.search.trim().is_empty() {
            let search = params.search.trim();
            query = query.filter(
                Condition::any()
                    .add(discounts::Column::Name.contains(search))
                    .add(discounts::Column::DiscountType.contains(search)),
            );
        }

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "name" => query.order_by(discounts::Column::Name, direction),
            "value" => query.order_by(discounts::Column::Value, direction),
            "created_at" => query.order_by(discounts::Column::CreatedAt, direction),
            "updated_at" => query.order_by(discounts::Column::UpdatedAt, direction),
            _ => query.order_by_asc(discounts::Column::Id),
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

        let ids: Vec<i32> = models.iter().map(|m| m.id).collect();
        let groups = Self::load_groups(db, &ids).await?;

        let data = models
            .into_iter()
            .map(|m| {
                let group_dtos = groups.get(&m.id).cloned().unwrap_or_default();
                Self::to_dto(m, group_dtos)
            })
            .collect();

        Ok((
            data,
            PaginationMeta {
                current_page,
                page_size: page_size as usize,
                total_items,
                total_pages,
            },
        ))
    }

    // ==================== RESOLVE UNTUK CHECKOUT ====================

    /// Himpunan produk yang terkena diskon `PRODUCT`/`GROUP`.
    ///
    /// Untuk `GROUP`, anggota produk langsung dan semua produk di kategori
    /// anggota (termasuk subkategori) ikut disertakan.
    pub async fn resolve_target_products<C>(
        db: &C,
        rule: &discounts::Model,
    ) -> Result<HashSet<i32>, String>
    where
        C: sea_orm::ConnectionTrait,
    {
        let mut products: HashSet<i32> = HashSet::new();

        match rule.scope.as_str() {
            SCOPE_PRODUCT => {
                if let Some(pid) = rule.product_id {
                    products.insert(pid);
                }
            }
            SCOPE_GROUP => {
                let groups = discount_product_groups::Entity::find()
                    .filter(discount_product_groups::Column::DiscountId.eq(rule.id))
                    .all(db)
                    .await
                    .map_err(|e| e.to_string())?;
                let group_ids: Vec<i32> = groups.iter().map(|g| g.id).collect();

                if !group_ids.is_empty() {
                    let items = discount_group_items::Entity::find()
                        .filter(discount_group_items::Column::GroupId.is_in(group_ids))
                        .all(db)
                        .await
                        .map_err(|e| e.to_string())?;

                    let mut category_ids: Vec<i32> = Vec::new();
                    for item in items {
                        if let Some(pid) = item.product_id {
                            products.insert(pid);
                        }
                        if let Some(cid) = item.category_id {
                            category_ids.push(cid);
                        }
                    }

                    if !category_ids.is_empty() {
                        let in_category = Self::products_in_categories(db, &category_ids).await?;
                        products.extend(in_category);
                    }
                }
            }
            _ => {}
        }

        Ok(products)
    }

    /// Semua produk milik kategori tertentu beserta seluruh subkategorinya.
    async fn products_in_categories<C>(db: &C, category_ids: &[i32]) -> Result<Vec<i32>, String>
    where
        C: sea_orm::ConnectionTrait,
    {
        let all_categories = entity::categories::Entity::find()
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let mut wanted: HashSet<i32> = category_ids.iter().copied().collect();
        // Tutup ke bawah: masukkan semua turunan dari kategori terpilih.
        loop {
            let mut added = false;
            for cat in &all_categories {
                if let Some(parent) = cat.parent_id {
                    if wanted.contains(&parent) && wanted.insert(cat.id) {
                        added = true;
                    }
                }
            }
            if !added {
                break;
            }
        }

        if wanted.is_empty() {
            return Ok(Vec::new());
        }

        let products = entity::products::Entity::find()
            .filter(
                entity::products::Column::CategoryId.is_in(wanted.into_iter().collect::<Vec<_>>()),
            )
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(products.into_iter().map(|p| p.id).collect())
    }

    /// Hitung nominal potongan untuk diskon `PRODUCT`/`GROUP` pada satu baris.
    pub fn per_product_amount(rule: &discounts::Model, line_amount: Decimal) -> Decimal {
        let amount = match rule.discount_type.to_uppercase().as_str() {
            "PERCENTAGE" | "PERCENT" => {
                let mut a = line_amount * rule.value / Decimal::from(100);
                if let Some(cap) = rule.max_discount {
                    if cap > Decimal::ZERO && a > cap {
                        a = cap;
                    }
                }
                a
            }
            "FIXED" | "NOMINAL" => rule.value.min(line_amount),
            _ => Decimal::ZERO,
        };

        amount.max(Decimal::ZERO).round_dp(0).min(line_amount)
    }

    // ==================== GRUP: PERSIST & LOAD ====================

    /// Ganti seluruh grup milik sebuah diskon dengan daftar baru (dalam txn).
    async fn replace_groups(
        txn: &sea_orm::DatabaseTransaction,
        discount_id: i32,
        groups: &[dto_discount::DiscountGroupDto],
    ) -> Result<(), String> {
        // Hapus grup lama; item ikut terhapus lewat CASCADE.
        let old_groups = discount_product_groups::Entity::find()
            .filter(discount_product_groups::Column::DiscountId.eq(discount_id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;

        if !old_groups.is_empty() {
            let ids: Vec<i32> = old_groups.iter().map(|g| g.id).collect();
            discount_product_groups::Entity::delete_many()
                .filter(discount_product_groups::Column::Id.is_in(ids))
                .exec(txn)
                .await
                .map_err(|e| e.to_string())?;
        }

        let now = Utc::now().fixed_offset();

        for group in groups {
            let created = discount_product_groups::ActiveModel {
                id: ActiveValue::NotSet,
                discount_id: ActiveValue::Set(discount_id),
                name: ActiveValue::Set(group.name.trim().to_string()),
                created_at: ActiveValue::Set(now),
                updated_at: ActiveValue::Set(now),
            }
            .insert(txn)
            .await
            .map_err(|e| e.to_string())?;

            for item in &group.items {
                let itype = item.item_type.trim().to_uppercase();
                discount_group_items::ActiveModel {
                    id: ActiveValue::NotSet,
                    group_id: ActiveValue::Set(created.id),
                    item_type: ActiveValue::Set(itype.clone()),
                    product_id: ActiveValue::Set(if itype == "PRODUCT" {
                        item.product_id
                    } else {
                        None
                    }),
                    category_id: ActiveValue::Set(if itype == "CATEGORY" {
                        item.category_id
                    } else {
                        None
                    }),
                    created_at: ActiveValue::Set(now),
                }
                .insert(txn)
                .await
                .map_err(|e| e.to_string())?;
            }
        }

        Ok(())
    }

    /// Muat grup (beserta item) untuk sekumpulan diskon, dikelompokkan per id.
    async fn load_groups(
        db: &DatabaseConnection,
        discount_ids: &[i32],
    ) -> Result<HashMap<i32, Vec<dto_discount::DiscountGroupDto>>, String> {
        let mut result: HashMap<i32, Vec<dto_discount::DiscountGroupDto>> = HashMap::new();
        if discount_ids.is_empty() {
            return Ok(result);
        }

        let groups = discount_product_groups::Entity::find()
            .filter(discount_product_groups::Column::DiscountId.is_in(discount_ids.to_vec()))
            .order_by_asc(discount_product_groups::Column::Id)
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let group_ids: Vec<i32> = groups.iter().map(|g| g.id).collect();

        let mut items_by_group: HashMap<i32, Vec<dto_discount::DiscountGroupItemDto>> =
            HashMap::new();
        if !group_ids.is_empty() {
            let items = discount_group_items::Entity::find()
                .filter(discount_group_items::Column::GroupId.is_in(group_ids))
                .order_by_asc(discount_group_items::Column::Id)
                .all(db)
                .await
                .map_err(|e| e.to_string())?;

            for item in items {
                items_by_group.entry(item.group_id).or_default().push(
                    dto_discount::DiscountGroupItemDto {
                        item_type: item.item_type,
                        product_id: item.product_id,
                        category_id: item.category_id,
                    },
                );
            }
        }

        for group in groups {
            result
                .entry(group.discount_id)
                .or_default()
                .push(dto_discount::DiscountGroupDto {
                    name: group.name,
                    items: items_by_group.remove(&group.id).unwrap_or_default(),
                });
        }

        Ok(result)
    }

    // ==================== HELPERS ====================

    fn empty_pagination(params: &dto_discount::QueryParams) -> PaginationMeta {
        PaginationMeta {
            current_page: params.page.max(1),
            page_size: params.page_size.clamp(1, 100),
            total_items: 0,
            total_pages: 0,
        }
    }

    fn to_dto(
        model: discounts::Model,
        groups: Vec<dto_discount::DiscountGroupDto>,
    ) -> dto_discount::Discount {
        // Status efektif: flag di database DAN periode belum berakhir.
        let effective_active = model.is_active && !Self::expired_end(model.end_date);
        dto_discount::Discount {
            id: model.id,
            store_id: model.store_id,
            name: model.name,
            scope: model.scope,
            product_id: model.product_id,
            discount_type: model.discount_type,
            value: model.value,
            min_purchase: model.min_purchase,
            max_discount: model.max_discount,
            start_date: model.start_date.map(|v| v.to_rfc3339()),
            end_date: model.end_date.map(|v| v.to_rfc3339()),
            is_active: effective_active,
            created_at: Some(model.created_at.to_rfc3339()),
            updated_at: Some(model.updated_at.to_rfc3339()),
            groups,
        }
    }
}

pub const SCOPE_ORDER: &str = "ORDER";
pub const SCOPE_PRODUCT: &str = "PRODUCT";
pub const SCOPE_GROUP: &str = "GROUP";

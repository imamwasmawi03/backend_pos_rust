use chrono::{Duration, Utc};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder, TransactionTrait,
};

use crate::dtos::dto_feature as dto;
use entity::{features, plan_features, subscription_plans, subscriptions};

// Status pembayaran yang dianggap aktif/lunas.
const PAYMENT_PAID: &str = "PAID";

fn db_err(e: sea_orm::DbErr) -> String {
    e.to_string()
}

/// Teks opsional: trim dan ubah string kosong menjadi `NULL`.
fn normalize_text(value: Option<&String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn feature_to_item(m: features::Model) -> dto::FeatureItem {
    dto::FeatureItem {
        id: m.id,
        code: m.code,
        name: m.name,
        description: m.description.unwrap_or_default(),
        category: m.category,
        icon: m.icon,
        sort_order: m.sort_order,
        is_active: m.is_active,
    }
}

/// Panjang siklus dalam hari (sama dengan aturan langganan).
fn cycle_days(billing_cycle: &str) -> i64 {
    if billing_cycle.eq_ignore_ascii_case("tahunan") || billing_cycle.eq_ignore_ascii_case("yearly")
    {
        365
    } else {
        30
    }
}

pub struct FeatureRepository;

impl FeatureRepository {
    // ==================== KATALOG FITUR ====================

    /// Daftar fitur dengan pencarian dan filter status.
    pub async fn list_features(
        db: &DatabaseConnection,
        params: &dto::FeatureQueryParams,
    ) -> Result<Vec<dto::FeatureItem>, String> {
        let mut query = features::Entity::find();

        if let Some(search) = params
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let pattern = format!("%{}%", search);
            query = query.filter(
                Condition::any()
                    .add(features::Column::Code.like(&pattern))
                    .add(features::Column::Name.like(&pattern))
                    .add(features::Column::Description.like(&pattern)),
            );
        }

        if let Some(is_active) = params.is_active {
            query = query.filter(features::Column::IsActive.eq(is_active));
        }

        let models = query
            .order_by_asc(features::Column::SortOrder)
            .order_by_asc(features::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;

        Ok(models.into_iter().map(feature_to_item).collect())
    }

    pub async fn find_feature_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<features::Model>, String> {
        features::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(db_err)
    }

    /// Apakah kode fitur sudah dipakai (termasuk fitur non-aktif)?
    pub async fn code_exists(db: &DatabaseConnection, code: &str) -> Result<bool, String> {
        let count = features::Entity::find()
            .filter(features::Column::Code.eq(code))
            .count(db)
            .await
            .map_err(db_err)?;

        Ok(count > 0)
    }

    pub async fn create_feature(
        db: &DatabaseConnection,
        payload: &dto::CreateFeatureDto,
        normalized_code: &str,
    ) -> Result<dto::FeatureItem, String> {
        let now = Utc::now().fixed_offset();

        features::ActiveModel {
            code: ActiveValue::Set(normalized_code.to_string()),
            name: ActiveValue::Set(payload.name.trim().to_string()),
            description: ActiveValue::Set(normalize_text(payload.description.as_ref())),
            category: ActiveValue::Set(normalize_text(payload.category.as_ref())),
            icon: ActiveValue::Set(normalize_text(payload.icon.as_ref())),
            sort_order: ActiveValue::Set(payload.sort_order),
            is_active: ActiveValue::Set(payload.is_active),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        }
        .insert(db)
        .await
        .map(feature_to_item)
        .map_err(db_err)
    }

    pub async fn update_feature(
        db: &DatabaseConnection,
        feature: features::Model,
        payload: &dto::UpdateFeatureDto,
    ) -> Result<dto::FeatureItem, String> {
        let now = Utc::now().fixed_offset();
        let mut active: features::ActiveModel = feature.into();

        active.name = ActiveValue::Set(payload.name.trim().to_string());
        active.description = ActiveValue::Set(normalize_text(payload.description.as_ref()));
        active.category = ActiveValue::Set(normalize_text(payload.category.as_ref()));
        active.icon = ActiveValue::Set(normalize_text(payload.icon.as_ref()));
        active.sort_order = ActiveValue::Set(payload.sort_order);
        active.is_active = ActiveValue::Set(payload.is_active);
        active.updated_at = ActiveValue::Set(Some(now));

        active.update(db).await.map(feature_to_item).map_err(db_err)
    }

    /// Soft delete: fitur non-aktif tidak lagi dianggap aktif pada paket,
    /// tetapi riwayat pemetaan lama tetap aman.
    pub async fn deactivate_feature(
        db: &DatabaseConnection,
        feature: features::Model,
    ) -> Result<dto::FeatureItem, String> {
        let now = Utc::now().fixed_offset();
        let mut active: features::ActiveModel = feature.into();
        active.is_active = ActiveValue::Set(false);
        active.updated_at = ActiveValue::Set(Some(now));

        active.update(db).await.map(feature_to_item).map_err(db_err)
    }

    // ==================== PEMETAAN FITUR KE PAKET ====================

    /// Daftar fitur yang terpasang pada sebuah paket (termasuk non-aktif).
    pub async fn get_plan_features(
        db: &DatabaseConnection,
        plan_id: i32,
    ) -> Result<Option<dto::PlanFeatures>, String> {
        let plan = subscription_plans::Entity::find_by_id(plan_id)
            .one(db)
            .await
            .map_err(db_err)?;
        let Some(plan) = plan else {
            return Ok(None);
        };

        let entries = plan_features::Entity::find()
            .filter(plan_features::Column::PlanId.eq(plan_id))
            .order_by_asc(plan_features::Column::SortOrder)
            .order_by_asc(plan_features::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;

        let feature_ids: Vec<i32> = entries.iter().map(|e| e.feature_id).collect();
        let feature_map = Self::feature_map(db, &feature_ids).await?;

        let items = entries
            .into_iter()
            .filter_map(|entry| {
                let feature = feature_map.get(&entry.feature_id)?;
                Some(dto::PlanFeatureItem {
                    feature_id: entry.feature_id,
                    code: feature.code.clone(),
                    name: feature.name.clone(),
                    description: feature.description.clone().unwrap_or_default(),
                    category: feature.category.clone(),
                    icon: feature.icon.clone(),
                    is_enabled: entry.is_enabled,
                    limit_value: entry.limit_value,
                    sort_order: entry.sort_order,
                })
            })
            .collect();

        Ok(Some(dto::PlanFeatures {
            plan_id: plan.id,
            plan_code: plan.code,
            plan_name: plan.name,
            features: items,
        }))
    }

    /// Ganti seluruh pemetaan fitur sebuah paket secara atomik.
    pub async fn replace_plan_features(
        db: &DatabaseConnection,
        plan_id: i32,
        entries: &[dto::PlanFeatureInput],
    ) -> Result<dto::PlanFeatures, String> {
        let txn = db.begin().await.map_err(db_err)?;

        plan_features::Entity::delete_many()
            .filter(plan_features::Column::PlanId.eq(plan_id))
            .exec(&txn)
            .await
            .map_err(db_err)?;

        let now = Utc::now().fixed_offset();
        for entry in entries {
            plan_features::ActiveModel {
                plan_id: ActiveValue::Set(plan_id),
                feature_id: ActiveValue::Set(entry.feature_id),
                is_enabled: ActiveValue::Set(entry.is_enabled),
                limit_value: ActiveValue::Set(entry.limit_value),
                sort_order: ActiveValue::Set(entry.sort_order),
                created_at: ActiveValue::Set(Some(now)),
                updated_at: ActiveValue::Set(Some(now)),
                ..Default::default()
            }
            .insert(&txn)
            .await
            .map_err(db_err)?;
        }

        txn.commit().await.map_err(db_err)?;

        Self::get_plan_features(db, plan_id)
            .await?
            .ok_or_else(|| "Paket tidak ditemukan setelah diperbarui".to_string())
    }

    /// Ambil id fitur yang benar-benar ada dari daftar id.
    pub async fn existing_feature_ids(
        db: &DatabaseConnection,
        ids: &[i32],
    ) -> Result<Vec<i32>, String> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        let rows = features::Entity::find()
            .filter(features::Column::Id.is_in(ids.to_vec()))
            .all(db)
            .await
            .map_err(db_err)?;

        Ok(rows.into_iter().map(|f| f.id).collect())
    }

    // ==================== FITUR AKTIF OWNER ====================

    /// Apakah owner memiliki langganan `PAID` yang masih berlaku.
    ///
    /// Dipakai guard untuk menolak akses fitur bisnis bila langganan belum
    /// aktif atau sudah kedaluwarsa.
    pub async fn has_active_subscription(
        db: &DatabaseConnection,
        owner_id: i32,
    ) -> Result<bool, String> {
        let subscription = subscriptions::Entity::find()
            .filter(subscriptions::Column::OwnerId.eq(owner_id))
            .filter(subscriptions::Column::PaymentStatus.eq(PAYMENT_PAID))
            .order_by_desc(subscriptions::Column::CreatedAt)
            .order_by_desc(subscriptions::Column::Id)
            .one(db)
            .await
            .map_err(db_err)?;

        let Some(subscription) = subscription else {
            return Ok(false);
        };

        let now = Utc::now().fixed_offset();
        let period_end = subscription.period_end.unwrap_or_else(|| {
            subscription.created_at + Duration::days(cycle_days(&subscription.billing_cycle))
        });

        Ok(period_end > now)
    }

    /// Fitur yang aktif untuk owner berdasarkan langganan terakhir yang lunas
    /// dan belum kedaluwarsa. Bila tidak ada, kembalikan ringkasan kosong.
    pub async fn get_active_features(
        db: &DatabaseConnection,
        owner_id: i32,
    ) -> Result<dto::ActiveFeatureOverview, String> {
        let empty = || dto::ActiveFeatureOverview {
            plan_id: None,
            plan_name: None,
            billing_cycle: None,
            period_end: None,
            features: Vec::new(),
        };

        let subscription = subscriptions::Entity::find()
            .filter(subscriptions::Column::OwnerId.eq(owner_id))
            .filter(subscriptions::Column::PaymentStatus.eq(PAYMENT_PAID))
            .order_by_desc(subscriptions::Column::CreatedAt)
            .order_by_desc(subscriptions::Column::Id)
            .one(db)
            .await
            .map_err(db_err)?;

        let Some(subscription) = subscription else {
            return Ok(empty());
        };

        let now = Utc::now().fixed_offset();
        let period_end = subscription.period_end.unwrap_or_else(|| {
            subscription.created_at + Duration::days(cycle_days(&subscription.billing_cycle))
        });

        if period_end <= now {
            return Ok(empty());
        }

        let plan = subscription_plans::Entity::find_by_id(subscription.plan_id)
            .one(db)
            .await
            .map_err(db_err)?;
        let Some(plan) = plan else {
            return Ok(empty());
        };

        let entries = plan_features::Entity::find()
            .filter(plan_features::Column::PlanId.eq(plan.id))
            .filter(plan_features::Column::IsEnabled.eq(true))
            .order_by_asc(plan_features::Column::SortOrder)
            .order_by_asc(plan_features::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;

        let feature_ids: Vec<i32> = entries.iter().map(|e| e.feature_id).collect();
        let feature_map = Self::active_feature_map(db, &feature_ids).await?;

        let items = entries
            .into_iter()
            .filter_map(|entry| {
                let feature = feature_map.get(&entry.feature_id)?;
                Some(dto::ActiveFeatureItem {
                    code: feature.code.clone(),
                    name: feature.name.clone(),
                    description: feature.description.clone().unwrap_or_default(),
                    category: feature.category.clone(),
                    icon: feature.icon.clone(),
                    limit_value: entry.limit_value,
                })
            })
            .collect();

        Ok(dto::ActiveFeatureOverview {
            plan_id: Some(plan.code),
            plan_name: Some(plan.name),
            billing_cycle: Some(subscription.billing_cycle),
            period_end: Some(period_end.to_rfc3339()),
            features: items,
        })
    }

    /// Peta fitur berdasarkan id (tanpa filter status), untuk halaman admin.
    async fn feature_map(
        db: &DatabaseConnection,
        ids: &[i32],
    ) -> Result<std::collections::HashMap<i32, features::Model>, String> {
        if ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }

        let rows = features::Entity::find()
            .filter(features::Column::Id.is_in(ids.to_vec()))
            .all(db)
            .await
            .map_err(db_err)?;

        Ok(rows.into_iter().map(|f| (f.id, f)).collect())
    }

    /// Peta fitur aktif saja (dipakai untuk fitur efektif owner).
    async fn active_feature_map(
        db: &DatabaseConnection,
        ids: &[i32],
    ) -> Result<std::collections::HashMap<i32, features::Model>, String> {
        if ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }

        let rows = features::Entity::find()
            .filter(features::Column::Id.is_in(ids.to_vec()))
            .filter(features::Column::IsActive.eq(true))
            .all(db)
            .await
            .map_err(db_err)?;

        Ok(rows.into_iter().map(|f| (f.id, f)).collect())
    }
}

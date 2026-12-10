use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, TransactionTrait,
};

use crate::dtos::dto_subscription as dto;
use entity::{subscription_plans, subscriptions};

// Status pembayaran yang dianggap aktif/lunas.
const PAYMENT_PAID: &str = "PAID";
// PPN 11%.
const TAX_RATE: f64 = 0.11;
// Bulan dalam setahun untuk tagihan tahunan.
const MONTHS_PER_YEAR: i64 = 12;

fn db_err(e: sea_orm::DbErr) -> String {
    e.to_string()
}

fn rupiah_round(value: f64) -> i64 {
    value.round() as i64
}

/// Fitur disimpan sebagai JSON array; toleran terhadap bentuk lain.
fn parse_features(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

fn plan_to_item(m: subscription_plans::Model) -> dto::PlanItem {
    dto::PlanItem {
        id: m.code,
        name: m.name,
        description: m.description.unwrap_or_default(),
        monthly: m.monthly_price,
        yearly_discount_percent: m.yearly_discount_percent,
        popular: m.is_popular,
        max_stores: m.max_stores,
        max_employees: m.max_employees,
        features: parse_features(&m.features),
    }
}

fn plan_to_admin_item(m: subscription_plans::Model) -> dto::AdminPlanItem {
    dto::AdminPlanItem {
        id: m.id,
        code: m.code,
        name: m.name,
        description: m.description.unwrap_or_default(),
        monthly: m.monthly_price,
        yearly_discount_percent: m.yearly_discount_percent,
        popular: m.is_popular,
        max_stores: m.max_stores,
        max_employees: m.max_employees,
        features: parse_features(&m.features),
        sort_order: m.sort_order,
        is_active: m.is_active,
    }
}

/// Daftar fitur -> JSON array agar tidak ada fitur kosong yang tersimpan.
fn features_to_json(features: &[String]) -> serde_json::Value {
    serde_json::Value::Array(
        features
            .iter()
            .map(|f| f.trim())
            .filter(|f| !f.is_empty())
            .map(|f| serde_json::Value::String(f.to_string()))
            .collect(),
    )
}

/// Deskripsi kosong disimpan sebagai NULL agar konsisten.
fn normalize_description(description: Option<&String>) -> Option<String> {
    description
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Harga dasar per siklus (sebelum pajak). Tahunan mendapat diskon.
fn base_price(monthly: i64, discount_percent: i32, billing_cycle: &str) -> i64 {
    if billing_cycle == "tahunan" {
        let gross = monthly * MONTHS_PER_YEAR;
        rupiah_round(gross as f64 * (1.0 - discount_percent as f64 / 100.0))
    } else {
        monthly
    }
}

/// Pajak (PPN) dari harga dasar.
fn tax_amount(base: i64) -> i64 {
    rupiah_round(base as f64 * TAX_RATE)
}

/// Panjang siklus dalam hari.
fn cycle_days(billing_cycle: &str) -> i64 {
    if billing_cycle == "tahunan" {
        365
    } else {
        30
    }
}

pub struct SubscriptionRepository;

impl SubscriptionRepository {
    // ==================== PLANS ====================

    /// Daftar paket aktif, diurutkan sesuai `sort_order`.
    pub async fn list_plans(db: &DatabaseConnection) -> Result<Vec<dto::PlanItem>, String> {
        let models = subscription_plans::Entity::find()
            .filter(subscription_plans::Column::IsActive.eq(true))
            .order_by_asc(subscription_plans::Column::SortOrder)
            .order_by_asc(subscription_plans::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;

        Ok(models.into_iter().map(plan_to_item).collect())
    }

    /// Cari paket aktif berdasarkan kode (kode dipakai frontend sebagai `id`).
    pub async fn find_plan_by_code(
        db: &DatabaseConnection,
        code: &str,
    ) -> Result<Option<subscription_plans::Model>, String> {
        subscription_plans::Entity::find()
            .filter(subscription_plans::Column::Code.eq(code))
            .filter(subscription_plans::Column::IsActive.eq(true))
            .one(db)
            .await
            .map_err(db_err)
    }

    // ==================== ADMIN (SUPER_ADMIN) ====================

    /// Semua paket (termasuk non-aktif) untuk halaman pengelolaan.
    pub async fn admin_list_plans(
        db: &DatabaseConnection,
    ) -> Result<Vec<dto::AdminPlanItem>, String> {
        let models = subscription_plans::Entity::find()
            .order_by_asc(subscription_plans::Column::SortOrder)
            .order_by_asc(subscription_plans::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;

        Ok(models.into_iter().map(plan_to_admin_item).collect())
    }

    /// Cari paket berdasarkan primary key, termasuk paket non-aktif.
    pub async fn find_plan_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<subscription_plans::Model>, String> {
        subscription_plans::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(db_err)
    }

    /// Apakah kode paket sudah dipakai (termasuk paket non-aktif)?
    pub async fn code_exists(db: &DatabaseConnection, code: &str) -> Result<bool, String> {
        let count = subscription_plans::Entity::find()
            .filter(subscription_plans::Column::Code.eq(code))
            .count(db)
            .await
            .map_err(db_err)?;

        Ok(count > 0)
    }

    /// Buat paket baru.
    pub async fn create_plan(
        db: &DatabaseConnection,
        payload: &dto::CreatePlanDto,
        normalized_code: &str,
    ) -> Result<dto::AdminPlanItem, String> {
        let now = Utc::now().fixed_offset();

        subscription_plans::ActiveModel {
            code: ActiveValue::Set(normalized_code.to_string()),
            name: ActiveValue::Set(payload.name.trim().to_string()),
            description: ActiveValue::Set(normalize_description(payload.description.as_ref())),
            monthly_price: ActiveValue::Set(payload.monthly),
            yearly_discount_percent: ActiveValue::Set(payload.yearly_discount_percent),
            features: ActiveValue::Set(features_to_json(&payload.features)),
            max_stores: ActiveValue::Set(payload.max_stores),
            max_employees: ActiveValue::Set(payload.max_employees),
            is_popular: ActiveValue::Set(payload.popular),
            sort_order: ActiveValue::Set(payload.sort_order),
            is_active: ActiveValue::Set(payload.is_active),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        }
        .insert(db)
        .await
        .map(plan_to_admin_item)
        .map_err(db_err)
    }

    /// Perbarui paket (harga, fitur, dan atribut lain; kode tetap).
    pub async fn update_plan(
        db: &DatabaseConnection,
        plan: subscription_plans::Model,
        payload: &dto::UpdatePlanDto,
    ) -> Result<dto::AdminPlanItem, String> {
        let now = Utc::now().fixed_offset();
        let mut active: subscription_plans::ActiveModel = plan.into();

        active.name = ActiveValue::Set(payload.name.trim().to_string());
        active.description = ActiveValue::Set(normalize_description(payload.description.as_ref()));
        active.monthly_price = ActiveValue::Set(payload.monthly);
        active.yearly_discount_percent = ActiveValue::Set(payload.yearly_discount_percent);
        active.features = ActiveValue::Set(features_to_json(&payload.features));
        active.max_stores = ActiveValue::Set(payload.max_stores);
        active.max_employees = ActiveValue::Set(payload.max_employees);
        active.is_popular = ActiveValue::Set(payload.popular);
        active.sort_order = ActiveValue::Set(payload.sort_order);
        active.is_active = ActiveValue::Set(payload.is_active);
        active.updated_at = ActiveValue::Set(Some(now));

        active
            .update(db)
            .await
            .map(plan_to_admin_item)
            .map_err(db_err)
    }

    /// Nonaktifkan paket (soft delete) agar riwayat langganan tetap aman.
    pub async fn deactivate_plan(
        db: &DatabaseConnection,
        plan: subscription_plans::Model,
    ) -> Result<dto::AdminPlanItem, String> {
        let now = Utc::now().fixed_offset();
        let mut active: subscription_plans::ActiveModel = plan.into();
        active.is_active = ActiveValue::Set(false);
        active.updated_at = ActiveValue::Set(Some(now));

        active
            .update(db)
            .await
            .map(plan_to_admin_item)
            .map_err(db_err)
    }

    // ==================== OVERVIEW ====================

    /// Ringkasan langganan owner: paket aktif + riwayat tagihan.
    pub async fn get_overview(
        db: &DatabaseConnection,
        owner_id: i32,
    ) -> Result<dto::SubscriptionOverview, String> {
        // Semua tagihan owner, terbaru lebih dulu.
        let invoices = subscriptions::Entity::find()
            .filter(subscriptions::Column::OwnerId.eq(owner_id))
            .order_by_desc(subscriptions::Column::CreatedAt)
            .order_by_desc(subscriptions::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;

        // Peta id paket -> (code, name) untuk menghindari query N+1.
        let plan_ids: Vec<i32> = {
            let mut ids: Vec<i32> = invoices.iter().map(|s| s.plan_id).collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        };

        let plans: Vec<subscription_plans::Model> = if plan_ids.is_empty() {
            Vec::new()
        } else {
            subscription_plans::Entity::find()
                .filter(subscription_plans::Column::Id.is_in(plan_ids))
                .all(db)
                .await
                .map_err(db_err)?
        };
        let plan_map: std::collections::HashMap<i32, subscription_plans::Model> =
            plans.into_iter().map(|p| (p.id, p)).collect();

        // Paket aktif = tagihan lunas terbaru (invoices sudah urut desc).
        let active = invoices.iter().find(|s| s.payment_status == PAYMENT_PAID);

        let current = active.and_then(|sub| {
            let plan = plan_map.get(&sub.plan_id)?;
            let period_end = sub.period_end.unwrap_or(sub.created_at);
            let days_left = (period_end.date_naive() - Utc::now().date_naive())
                .num_days()
                .max(0);

            Some(dto::ActiveSubscription {
                plan_id: plan.code.clone(),
                plan_name: plan.name.clone(),
                billing_cycle: sub.billing_cycle.clone(),
                period_end: period_end.to_rfc3339(),
                days_left,
                period_days: cycle_days(&sub.billing_cycle),
            })
        });

        let invoice_items = invoices
            .iter()
            .map(|sub| dto::InvoiceItem {
                invoice_number: sub.invoice_number.clone(),
                date: sub.created_at.date_naive().to_string(),
                plan_name: plan_map
                    .get(&sub.plan_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default(),
                billing_cycle: sub.billing_cycle.clone(),
                base_amount: sub.base_amount,
                tax_amount: sub.tax_amount,
                total_amount: sub.total_amount,
                payment_status: sub.payment_status.clone(),
            })
            .collect();

        Ok(dto::SubscriptionOverview {
            current,
            invoices: invoice_items,
        })
    }

    // ==================== SUBSCRIBE ====================

    /// Buat tagihan baru (dianggap langsung lunas) & aktifkan paketnya.
    /// Masa aktif dihitung ulang dari sekarang sesuai siklus yang dipilih.
    pub async fn subscribe(
        db: &DatabaseConnection,
        owner_id: i32,
        plan: &subscription_plans::Model,
        billing_cycle: &str,
        payment_method: &str,
    ) -> Result<subscriptions::Model, String> {
        let base = base_price(
            plan.monthly_price,
            plan.yearly_discount_percent,
            billing_cycle,
        );
        let tax = tax_amount(base);
        let total = base + tax;

        let txn = db.begin().await.map_err(db_err)?;

        let now = Utc::now().fixed_offset();
        let period_end = now + chrono::Duration::days(cycle_days(billing_cycle));

        // Nomor invoice harus unik global (unique constraint), bukan per owner.
        // Baris dimasukkan dengan nomor sementara, lalu nomor final diturunkan
        // dari ID auto-increment sehingga bebas bentrok antar owner.
        let model = subscriptions::ActiveModel {
            owner_id: ActiveValue::Set(owner_id),
            plan_id: ActiveValue::Set(plan.id),
            billing_cycle: ActiveValue::Set(billing_cycle.to_string()),
            invoice_number: ActiveValue::Set(format!("PENDING-{}", uuid::Uuid::new_v4().simple())),
            base_amount: ActiveValue::Set(base),
            tax_amount: ActiveValue::Set(tax),
            total_amount: ActiveValue::Set(total),
            payment_method: ActiveValue::Set(payment_method.to_string()),
            payment_status: ActiveValue::Set(PAYMENT_PAID.to_string()),
            period_start: ActiveValue::Set(Some(now)),
            period_end: ActiveValue::Set(Some(period_end)),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        }
        .insert(&txn)
        .await
        .map_err(db_err)?;

        // Format normal: INV-000001 mengikuti ID baris. Bila nomor tersebut
        // sudah dipakai data lama (mis. hasil penomoran per owner), tambahkan
        // sufiks unik agar tetap lolos unique constraint.
        let mut invoice_number = format!("INV-{:06}", model.id);
        let taken = subscriptions::Entity::find()
            .filter(subscriptions::Column::InvoiceNumber.eq(invoice_number.clone()))
            .count(&txn)
            .await
            .map_err(db_err)?;
        if taken > 0 {
            let suffix = uuid::Uuid::new_v4().simple().to_string();
            invoice_number = format!("INV-{:06}-{}", model.id, &suffix[..6]);
        }

        let mut active: subscriptions::ActiveModel = model.into();
        active.invoice_number = ActiveValue::Set(invoice_number);
        let model = active.update(&txn).await.map_err(db_err)?;

        txn.commit().await.map_err(db_err)?;
        Ok(model)
    }
}

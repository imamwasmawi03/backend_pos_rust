//! Query lintas tenant khusus SUPER_ADMIN.
//!
//! Semua query di sini sengaja tidak memakai batas owner/toko karena hanya
//! dipanggil dari endpoint yang dijaga `role_guard(SUPER_ADMIN)`.

use std::collections::HashMap;

use chrono::{Duration, FixedOffset, NaiveDate, Utc};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use sea_orm::{
    sea_query::{Alias, Expr, Func},
    ColumnTrait, Condition, DatabaseConnection, EntityTrait, JoinType, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect,
};

use entity::{order_items, orders, stores, subscription_plans, subscriptions, users};

use crate::dtos::dto_super_admin as dto;

const PAYMENT_PAID: &str = "PAID";
const STATUS_CANCELLED: &str = "CANCELLED";
const WIB_OFFSET_SECONDS: i32 = 7 * 3600;
/// Tanggal transaksi menurut zona waktu WIB.
const LOCAL_DATE_SQL: &str = "DATE((orders.created_at AT TIME ZONE 'UTC') + INTERVAL '7 hours')";

fn db_err(e: sea_orm::DbErr) -> String {
    e.to_string()
}

fn wib() -> FixedOffset {
    FixedOffset::east_opt(WIB_OFFSET_SECONDS).expect("offset WIB valid")
}

/// Filter transaksi yang dihitung sebagai pendapatan.
fn paid_filter() -> Condition {
    Condition::all()
        .add(orders::Column::PaymentStatus.eq(PAYMENT_PAID))
        .add(orders::Column::Status.ne(STATUS_CANCELLED))
}

fn money(value: Option<Decimal>) -> i64 {
    value.unwrap_or_default().round_dp(0).to_i64().unwrap_or(0)
}

pub struct SuperAdminRepository;

impl SuperAdminRepository {
    // ==================== COUNTS ====================

    /// Jumlah akun OWNER, opsional difilter status (`PENDING`, `ACTIVE`, ...).
    pub async fn count_owners(
        db: &DatabaseConnection,
        status: Option<&str>,
    ) -> Result<i64, String> {
        let mut query = users::Entity::find().filter(users::Column::Role.eq("OWNER"));
        if let Some(status) = status {
            query = query.filter(users::Column::Status.eq(status));
        }

        query
            .count(db)
            .await
            .map(|count| count as i64)
            .map_err(db_err)
    }

    pub async fn count_stores(db: &DatabaseConnection) -> Result<i64, String> {
        stores::Entity::find()
            .count(db)
            .await
            .map(|count| count as i64)
            .map_err(db_err)
    }

    /// Tagihan lunas yang masa aktifnya belum berakhir.
    pub async fn count_active_subscriptions(db: &DatabaseConnection) -> Result<i64, String> {
        let now = Utc::now().fixed_offset();
        subscriptions::Entity::find()
            .filter(subscriptions::Column::PaymentStatus.eq("PAID"))
            .filter(subscriptions::Column::PeriodEnd.gt(now))
            .count(db)
            .await
            .map(|count| count as i64)
            .map_err(db_err)
    }

    /// Total nilai tagihan lunas.
    pub async fn total_revenue(db: &DatabaseConnection) -> Result<i64, String> {
        let rows = subscriptions::Entity::find()
            .filter(subscriptions::Column::PaymentStatus.eq("PAID"))
            .all(db)
            .await
            .map_err(db_err)?;

        Ok(rows.iter().map(|row| row.total_amount).sum())
    }

    // ==================== REGISTRANTS ====================

    pub async fn list_registrants(
        db: &DatabaseConnection,
        page: u64,
        page_size: u64,
        search: &str,
        status: Option<&str>,
    ) -> Result<(Vec<dto::RegistrantItem>, i64), String> {
        let mut query = users::Entity::find().filter(users::Column::Role.eq("OWNER"));

        if let Some(status) = status {
            query = query.filter(users::Column::Status.eq(status));
        }

        let term = search.trim();
        if !term.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(users::Column::FullName.contains(term))
                    .add(users::Column::Email.contains(term)),
            );
        }

        let paginator = query
            .order_by_desc(users::Column::CreatedAt)
            .order_by_desc(users::Column::Id)
            .paginate(db, page_size);

        let total = paginator.num_items().await.map_err(db_err)? as i64;
        let models = paginator
            .fetch_page(page.saturating_sub(1))
            .await
            .map_err(db_err)?;

        let items = registrants_with_counts(db, models).await?;
        Ok((items, total))
    }

    pub async fn recent_registrants(
        db: &DatabaseConnection,
        limit: u64,
    ) -> Result<Vec<dto::RegistrantItem>, String> {
        let models = users::Entity::find()
            .filter(users::Column::Role.eq("OWNER"))
            .order_by_desc(users::Column::CreatedAt)
            .order_by_desc(users::Column::Id)
            .limit(limit)
            .all(db)
            .await
            .map_err(db_err)?;

        registrants_with_counts(db, models).await
    }

    // ==================== STORES ====================

    pub async fn list_stores(
        db: &DatabaseConnection,
        page: u64,
        page_size: u64,
        search: &str,
    ) -> Result<(Vec<dto::RegisteredStoreItem>, i64), String> {
        let mut query = stores::Entity::find();

        let term = search.trim();
        if !term.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(stores::Column::NameStore.contains(term))
                    .add(stores::Column::AddresStore.contains(term))
                    .add(stores::Column::NumberStore.contains(term)),
            );
        }

        let paginator = query
            .order_by_desc(stores::Column::CreatedAt)
            .order_by_desc(stores::Column::Id)
            .paginate(db, page_size);

        let total = paginator.num_items().await.map_err(db_err)? as i64;
        let models = paginator
            .fetch_page(page.saturating_sub(1))
            .await
            .map_err(db_err)?;

        let items = stores_with_owners(db, models).await?;
        Ok((items, total))
    }

    pub async fn recent_stores(
        db: &DatabaseConnection,
        limit: u64,
    ) -> Result<Vec<dto::RegisteredStoreItem>, String> {
        let models = stores::Entity::find()
            .order_by_desc(stores::Column::CreatedAt)
            .order_by_desc(stores::Column::Id)
            .limit(limit)
            .all(db)
            .await
            .map_err(db_err)?;

        stores_with_owners(db, models).await
    }

    // ==================== SUBSCRIBERS ====================

    /// Daftar owner yang pernah/masih berlangganan.
    ///
    /// Satu baris per owner, memakai tagihan terbarunya. Filter status:
    /// `ACTIVE` (lunas & masa aktif belum berakhir) atau `EXPIRED`.
    ///
    /// Filter & pagination dilakukan setelah data terbaru per owner dirakit
    /// karena status ditentukan dari tanggal berakhir, bukan kolom tabel.
    pub async fn list_subscribers(
        db: &DatabaseConnection,
        page: u64,
        page_size: u64,
        search: &str,
        status: Option<&str>,
    ) -> Result<(Vec<dto::SubscriberItem>, i64), String> {
        // 1. Ambil ID tagihan terbaru untuk setiap owner.
        let latest = subscriptions::Entity::find()
            .select_only()
            .column(subscriptions::Column::OwnerId)
            .column_as(subscriptions::Column::Id.max(), "latest_id")
            .group_by(subscriptions::Column::OwnerId)
            .into_tuple::<(i32, i32)>()
            .all(db)
            .await
            .map_err(db_err)?;

        if latest.is_empty() {
            return Ok((Vec::new(), 0));
        }

        let latest_ids: Vec<i32> = latest.iter().map(|(_, id)| *id).collect();

        let mut models = subscriptions::Entity::find()
            .filter(subscriptions::Column::Id.is_in(latest_ids))
            .all(db)
            .await
            .map_err(db_err)?;

        // Urutkan dari langganan terbaru.
        models.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.id.cmp(&a.id))
        });

        let owner_ids: Vec<i32> = {
            let mut ids: Vec<i32> = models.iter().map(|m| m.owner_id).collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        };
        let plan_ids: Vec<i32> = {
            let mut ids: Vec<i32> = models.iter().map(|m| m.plan_id).collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        };

        let owners = owners_map(db, &owner_ids).await?;
        let counts = store_counts(db, &owner_ids).await?;
        let plans = if plan_ids.is_empty() {
            HashMap::new()
        } else {
            subscription_plans::Entity::find()
                .filter(subscription_plans::Column::Id.is_in(plan_ids))
                .all(db)
                .await
                .map_err(db_err)?
                .into_iter()
                .map(|plan| (plan.id, plan))
                .collect::<HashMap<i32, subscription_plans::Model>>()
        };

        let now = Utc::now().fixed_offset();
        let term = search.trim().to_lowercase();
        let status_filter = status
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_uppercase());

        let mut items: Vec<dto::SubscriberItem> = models
            .into_iter()
            .map(|sub| {
                let owner = owners.get(&sub.owner_id);
                let plan = plans.get(&sub.plan_id);
                let period_end = sub.period_end.unwrap_or(sub.created_at);
                let days_left = (period_end.date_naive() - now.date_naive())
                    .num_days()
                    .max(0);
                let is_active = sub.payment_status.eq_ignore_ascii_case("PAID") && period_end > now;

                dto::SubscriberItem {
                    subscription_id: sub.id,
                    owner_id: sub.owner_id,
                    owner_name: owner.map(|o| o.full_name.clone()).unwrap_or_default(),
                    owner_email: owner.map(|o| o.email.clone()).unwrap_or_default(),
                    owner_status: owner.map(|o| o.status.clone()).unwrap_or_default(),
                    store_count: *counts.get(&sub.owner_id).unwrap_or(&0),
                    invoice_number: sub.invoice_number,
                    plan_name: plan.map(|p| p.name.clone()).unwrap_or_default(),
                    billing_cycle: sub.billing_cycle,
                    payment_status: sub.payment_status,
                    total_amount: sub.total_amount,
                    period_start: sub.period_start.map(|date| date.to_rfc3339()),
                    period_end: sub.period_end.map(|date| date.to_rfc3339()),
                    days_left,
                    is_active,
                    subscribed_at: sub.created_at.to_rfc3339(),
                }
            })
            .collect();

        if !term.is_empty() {
            items.retain(|item| {
                item.owner_name.to_lowercase().contains(&term)
                    || item.owner_email.to_lowercase().contains(&term)
                    || item.invoice_number.to_lowercase().contains(&term)
                    || item.plan_name.to_lowercase().contains(&term)
            });
        }

        if let Some(status) = status_filter {
            match status.as_str() {
                "ACTIVE" => items.retain(|item| item.is_active),
                "PENDING" => {
                    items.retain(|item| item.payment_status.eq_ignore_ascii_case("PENDING"))
                }
                "EXPIRED" => items.retain(|item| {
                    !item.is_active && !item.payment_status.eq_ignore_ascii_case("PENDING")
                }),
                _ => {}
            }
        }

        let total = items.len() as i64;
        let skip = ((page.saturating_sub(1)) * page_size) as usize;
        let items = items
            .into_iter()
            .skip(skip)
            .take(page_size as usize)
            .collect();

        Ok((items, total))
    }

    // ==================== TRANSACTION OVERVIEW ====================

    /// Ringkasan transaksi global seluruh toko.
    pub async fn transaction_overview(
        db: &DatabaseConnection,
    ) -> Result<dto::TransactionOverview, String> {
        let total_transactions = orders::Entity::find().count(db).await.map_err(db_err)? as i64;

        let paid_transactions = orders::Entity::find()
            .filter(paid_filter())
            .count(db)
            .await
            .map_err(db_err)? as i64;

        let cancelled_transactions = orders::Entity::find()
            .filter(orders::Column::Status.eq(STATUS_CANCELLED))
            .count(db)
            .await
            .map_err(db_err)? as i64;

        let pending_transactions = orders::Entity::find()
            .filter(orders::Column::Status.ne(STATUS_CANCELLED))
            .filter(orders::Column::PaymentStatus.ne(PAYMENT_PAID))
            .count(db)
            .await
            .map_err(db_err)? as i64;

        let total_revenue = money(
            orders::Entity::find()
                .select_only()
                .column_as(orders::Column::Total.sum(), "total")
                .filter(paid_filter())
                .into_tuple::<Option<Decimal>>()
                .one(db)
                .await
                .map_err(db_err)?
                .flatten(),
        );

        // Produk terjual hanya dari transaksi lunas.
        let item_to_order = order_items::Entity::belongs_to(orders::Entity)
            .from(order_items::Column::OrderId)
            .to(orders::Column::Id)
            .into();
        let products_sold = order_items::Entity::find()
            .select_only()
            .column_as(
                Expr::expr(Func::cast_as(
                    order_items::Column::Qty.sum(),
                    Alias::new("BIGINT"),
                )),
                "products_sold",
            )
            .join(JoinType::InnerJoin, item_to_order)
            .filter(paid_filter())
            .into_tuple::<Option<i64>>()
            .one(db)
            .await
            .map_err(db_err)?
            .flatten()
            .unwrap_or(0);

        let average_order_value = if paid_transactions > 0 {
            total_revenue / paid_transactions
        } else {
            0
        };

        // Hari ini menurut WIB.
        let now = Utc::now().fixed_offset();
        let today = now.with_timezone(&wib()).date_naive();
        let today_start = today
            .and_hms_opt(0, 0, 0)
            .expect("jam valid")
            .and_local_timezone(wib())
            .single()
            .ok_or_else(|| "Gagal menghitung awal hari".to_string())?;

        let today_transactions = orders::Entity::find()
            .filter(orders::Column::CreatedAt.gte(today_start))
            .count(db)
            .await
            .map_err(db_err)? as i64;

        let today_revenue = money(
            orders::Entity::find()
                .select_only()
                .column_as(orders::Column::Total.sum(), "total")
                .filter(paid_filter())
                .filter(orders::Column::CreatedAt.gte(today_start))
                .into_tuple::<Option<Decimal>>()
                .one(db)
                .await
                .map_err(db_err)?
                .flatten(),
        );

        // Toko aktif = punya minimal satu transaksi lunas.
        let active_stores = orders::Entity::find()
            .select_only()
            .column(orders::Column::StoreId)
            .filter(paid_filter())
            .group_by(orders::Column::StoreId)
            .into_tuple::<i32>()
            .all(db)
            .await
            .map_err(db_err)?
            .len() as i64;

        // Transaksi terbaru lintas toko.
        let recent_models = orders::Entity::find()
            .order_by_desc(orders::Column::CreatedAt)
            .order_by_desc(orders::Column::Id)
            .limit(10)
            .all(db)
            .await
            .map_err(db_err)?;

        let recent_store_ids: Vec<i32> = {
            let mut ids: Vec<i32> = recent_models.iter().map(|order| order.store_id).collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        };
        let recent_names = store_names_map(db, &recent_store_ids).await?;

        let recent_transactions = recent_models
            .into_iter()
            .map(|order| dto::GlobalTransactionItem {
                id: order.id,
                order_number: order.order_number,
                store_id: order.store_id,
                store_name: recent_names
                    .get(&order.store_id)
                    .cloned()
                    .unwrap_or_default(),
                total: money(order.total),
                status: order.status,
                payment_status: order.payment_status,
                created_at: order.created_at.map(|date| date.to_rfc3339()),
            })
            .collect();

        // Pendapatan per toko.
        let store_rows = orders::Entity::find()
            .select_only()
            .column(orders::Column::StoreId)
            .column_as(orders::Column::Id.count(), "transactions")
            .column_as(orders::Column::Total.sum(), "revenue")
            .filter(paid_filter())
            .group_by(orders::Column::StoreId)
            .into_tuple::<(i32, i64, Option<Decimal>)>()
            .all(db)
            .await
            .map_err(db_err)?;

        let store_ids: Vec<i32> = store_rows.iter().map(|(id, _, _)| *id).collect();
        let store_names = store_names_map(db, &store_ids).await?;
        let mut store_totals: Vec<dto::StoreTransactionTotal> = store_rows
            .into_iter()
            .map(
                |(store_id, transactions, revenue)| dto::StoreTransactionTotal {
                    store_id,
                    store_name: store_names.get(&store_id).cloned().unwrap_or_default(),
                    transactions,
                    revenue: money(revenue),
                },
            )
            .collect();
        store_totals.sort_by(|a, b| {
            b.revenue
                .cmp(&a.revenue)
                .then_with(|| a.store_id.cmp(&b.store_id))
        });

        // Tren 7 hari terakhir (termasuk hari ini).
        let first_day = today - Duration::days(6);
        let trend_start = first_day
            .and_hms_opt(0, 0, 0)
            .expect("jam valid")
            .and_local_timezone(wib())
            .single()
            .ok_or_else(|| "Gagal menghitung awal tren".to_string())?;

        let daily_rows = orders::Entity::find()
            .select_only()
            .column_as(Expr::cust(LOCAL_DATE_SQL), "sale_date")
            .column_as(Expr::cust("COUNT(orders.id)"), "transactions")
            .column_as(Expr::cust("COALESCE(SUM(orders.total), 0)"), "revenue")
            .filter(paid_filter())
            .filter(orders::Column::CreatedAt.gte(trend_start))
            .group_by(Expr::cust(LOCAL_DATE_SQL))
            .into_tuple::<(NaiveDate, i64, Option<Decimal>)>()
            .all(db)
            .await
            .map_err(db_err)?;

        let by_date: HashMap<NaiveDate, (i64, i64)> = daily_rows
            .into_iter()
            .map(|(date, transactions, revenue)| (date, (transactions, money(revenue))))
            .collect();

        let daily_trend = (0..7)
            .map(|offset| {
                let date = first_day + Duration::days(offset);
                let (transactions, revenue) = by_date.get(&date).copied().unwrap_or((0, 0));
                dto::DailyTransactionPoint {
                    date: date.to_string(),
                    transactions,
                    revenue,
                }
            })
            .collect();

        Ok(dto::TransactionOverview {
            total_transactions,
            paid_transactions,
            pending_transactions,
            cancelled_transactions,
            total_revenue,
            products_sold,
            average_order_value,
            today_transactions,
            today_revenue,
            active_stores,
            recent_transactions,
            store_totals,
            daily_trend,
        })
    }
}

// ==================== HELPERS ====================

/// Hitung jumlah toko per owner untuk satu halaman pendaftar.
async fn store_counts(
    db: &DatabaseConnection,
    owner_ids: &[i32],
) -> Result<HashMap<i32, i64>, String> {
    if owner_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = stores::Entity::find()
        .filter(stores::Column::OwnerId.is_in(owner_ids.to_vec()))
        .all(db)
        .await
        .map_err(db_err)?;

    let mut counts: HashMap<i32, i64> = HashMap::new();
    for row in rows {
        *counts.entry(row.owner_id).or_insert(0) += 1;
    }

    Ok(counts)
}

async fn owners_map(
    db: &DatabaseConnection,
    owner_ids: &[i32],
) -> Result<HashMap<i32, users::Model>, String> {
    if owner_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = users::Entity::find()
        .filter(users::Column::Id.is_in(owner_ids.to_vec()))
        .all(db)
        .await
        .map_err(db_err)?;

    Ok(rows.into_iter().map(|row| (row.id, row)).collect())
}

async fn registrants_with_counts(
    db: &DatabaseConnection,
    models: Vec<users::Model>,
) -> Result<Vec<dto::RegistrantItem>, String> {
    let owner_ids: Vec<i32> = models.iter().map(|user| user.id).collect();
    let counts = store_counts(db, &owner_ids).await?;

    Ok(models
        .into_iter()
        .map(|user| dto::RegistrantItem {
            id: user.id,
            full_name: user.full_name,
            email: user.email,
            status: user.status,
            store_count: *counts.get(&user.id).unwrap_or(&0),
            created_at: user.created_at.to_rfc3339(),
        })
        .collect())
}

async fn stores_with_owners(
    db: &DatabaseConnection,
    models: Vec<stores::Model>,
) -> Result<Vec<dto::RegisteredStoreItem>, String> {
    let mut owner_ids: Vec<i32> = models.iter().map(|store| store.owner_id).collect();
    owner_ids.sort_unstable();
    owner_ids.dedup();

    let owners = owners_map(db, &owner_ids).await?;

    Ok(models
        .into_iter()
        .map(|store| {
            let owner = owners.get(&store.owner_id);
            dto::RegisteredStoreItem {
                id: store.id,
                name_store: store.name_store,
                addres_store: store.addres_store,
                number_store: store.number_store,
                owner_id: store.owner_id,
                owner_name: owner.map(|o| o.full_name.clone()).unwrap_or_default(),
                owner_email: owner.map(|o| o.email.clone()).unwrap_or_default(),
                owner_status: owner.map(|o| o.status.clone()).unwrap_or_default(),
                created_at: store.created_at.map(|date| date.to_rfc3339()),
            }
        })
        .collect())
}

/// Map store_id -> nama toko untuk melengkapi daftar transaksi.
async fn store_names_map(
    db: &DatabaseConnection,
    store_ids: &[i32],
) -> Result<HashMap<i32, String>, String> {
    if store_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = stores::Entity::find()
        .select_only()
        .column(stores::Column::Id)
        .column(stores::Column::NameStore)
        .filter(stores::Column::Id.is_in(store_ids.to_vec()))
        .into_tuple::<(i32, Option<String>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    Ok(rows
        .into_iter()
        .map(|(id, name)| (id, name.unwrap_or_default()))
        .collect())
}

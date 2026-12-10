use std::collections::HashMap;

use chrono::{Datelike, FixedOffset, Weekday};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use sea_orm::{
    prelude::DateTimeWithTimeZone,
    sea_query::{Alias, Expr, Func},
    ColumnTrait, Condition, DatabaseConnection, DbErr, EntityTrait, JoinType, QueryFilter,
    QueryOrder, QuerySelect,
};

use crate::dtos::dto_dashboard::{
    DailySalesPoint, DashboardSummary, SalesTrend, StoreContribution, StorePerformance,
};
use entity::{order_items, orders, stores};

// Nilai status order/pembayaran yang tersimpan di database.
const STATUS_CANCELLED: &str = "CANCELLED";
const PAYMENT_PAID: &str = "PAID";

// Zona waktu toko: WIB (UTC+7). Tanggal "hari" dihitung berdasarkan zona ini.
const UTC_OFFSET_SECONDS: i32 = 7 * 3600;

fn db_err(e: DbErr) -> String {
    e.to_string()
}

fn store_offset() -> Option<FixedOffset> {
    FixedOffset::east_opt(UTC_OFFSET_SECONDS)
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Persentase pertumbuhan current dibanding previous.
/// `None` bila data pembanding tidak ada / nol (tidak bisa dihitung).
fn growth_percentage(current: f64, previous: f64) -> Option<f64> {
    if previous <= 0.0 {
        return None;
    }
    Some(round2((current - previous) / previous * 100.0))
}

/// Filter dasar angka penjualan: order lunas dan tidak dibatalkan.
/// Rentang waktu: start <= created_at < end.
fn sales_filter(
    store_id: Option<i32>,
    allowed_store_ids: Option<&[i32]>,
    start: Option<DateTimeWithTimeZone>,
    end: Option<DateTimeWithTimeZone>,
) -> Condition {
    Condition::all()
        .add(orders::Column::PaymentStatus.eq(PAYMENT_PAID))
        .add(orders::Column::Status.ne(STATUS_CANCELLED))
        .add_option(store_id.map(|id| orders::Column::StoreId.eq(id)))
        // Batas kepemilikan: daftar kosong berarti tidak punya toko -> tidak ada data.
        .add_option(allowed_store_ids.map(|ids| orders::Column::StoreId.is_in(ids.to_vec())))
        .add_option(start.map(|t| orders::Column::CreatedAt.gte(t)))
        .add_option(end.map(|t| orders::Column::CreatedAt.lt(t)))
}

/// Filter toko milik owner. `None` = tidak dibatasi (mis. SUPER_ADMIN).
fn store_owner_filter(owner_id: Option<i32>) -> Condition {
    Condition::all().add_option(owner_id.map(|id| stores::Column::OwnerId.eq(id)))
}

/// Hitung (total_orders, total_sales) untuk filter tertentu.
async fn aggregate_sales(
    db: &DatabaseConnection,
    store_id: Option<i32>,
    start: Option<DateTimeWithTimeZone>,
    end: Option<DateTimeWithTimeZone>,
) -> Result<(i64, Decimal), String> {
    let (total_orders, total_sales) = orders::Entity::find()
        .select_only()
        .column_as(orders::Column::Id.count(), "total_orders")
        .column_as(orders::Column::Total.sum(), "total_sales")
        .filter(sales_filter(store_id, None, start, end))
        .into_tuple::<(i64, Option<Decimal>)>()
        .one(db)
        .await
        .map_err(db_err)?
        .unwrap_or((0, None));

    Ok((total_orders, total_sales.unwrap_or_default()))
}

/// Hitung total qty produk terjual untuk filter tertentu.
/// SUM di-cast ke BIGINT (PostgreSQL) agar cocok dengan i64.
async fn aggregate_products_sold(
    db: &DatabaseConnection,
    store_id: Option<i32>,
    start: Option<DateTimeWithTimeZone>,
    end: Option<DateTimeWithTimeZone>,
) -> Result<i64, String> {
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
        .filter(sales_filter(store_id, None, start, end))
        .into_tuple::<Option<i64>>()
        .one(db)
        .await
        .map_err(db_err)?
        .flatten()
        .unwrap_or(0);

    Ok(products_sold)
}

/// Metadata toko yang dipakai untuk kontribusi & tabel performa.
struct StoreMeta {
    id: i32,
    owner_id: i32,
    name: String,
    address: String,
    manager: Option<String>,
}

/// Muat metadata toko milik owner, terurut berdasarkan id.
/// Mengembalikan juga jumlah toko yang boleh dilihat.
async fn load_store_meta_ordered(
    db: &DatabaseConnection,
    owner_id: Option<i32>,
) -> Result<(Vec<StoreMeta>, i64), String> {
    let rows = stores::Entity::find()
        .select_only()
        .column(stores::Column::Id)
        .column(stores::Column::OwnerId)
        .column(stores::Column::NameStore)
        .column(stores::Column::AddresStore)
        .filter(store_owner_filter(owner_id))
        .order_by_asc(stores::Column::Id)
        .into_tuple::<(i32, i32, Option<String>, Option<String>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    let count = rows.len() as i64;
    let meta = rows
        .into_iter()
        .map(|(id, owner_id, name, address)| StoreMeta {
            id,
            owner_id,
            name: name.unwrap_or_default(),
            address: address.unwrap_or_default(),
            manager: None,
        })
        .collect();

    Ok((meta, count))
}

/// Penjualan per toko (semua toko yang lolos filter owner) -> map store_id -> sales.
async fn sales_per_store(
    db: &DatabaseConnection,
    store_ids: &[i32],
    start: Option<DateTimeWithTimeZone>,
    end: Option<DateTimeWithTimeZone>,
) -> Result<HashMap<i32, Decimal>, String> {
    // Tidak ada toko yang boleh dilihat -> tidak ada penjualan.
    if store_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = orders::Entity::find()
        .select_only()
        .column(orders::Column::StoreId)
        .column_as(orders::Column::Total.sum(), "total_sales")
        .filter(sales_filter(None, None, start, end))
        .filter(orders::Column::StoreId.is_in(store_ids.to_vec()))
        .group_by(orders::Column::StoreId)
        .into_tuple::<(i32, Option<Decimal>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    Ok(rows
        .into_iter()
        .map(|(id, total)| (id, total.unwrap_or_default()))
        .collect())
}

pub struct DashboardRepository;

impl DashboardRepository {
    // ==================== SUMMARY ====================

    /// Ringkasan dashboard. `store_id = None` berarti semua toko milik owner.
    /// `previous` berisi rentang periode pembanding (untuk persentase pertumbuhan).
    pub async fn get_summary(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        store_id: Option<i32>,
        start: Option<DateTimeWithTimeZone>,
        end: Option<DateTimeWithTimeZone>,
        previous: Option<(Option<DateTimeWithTimeZone>, Option<DateTimeWithTimeZone>)>,
    ) -> Result<DashboardSummary, String> {
        // Angka utama sesuai filter.
        let (total_orders, total_sales) = aggregate_sales(db, store_id, start, end).await?;
        let products_sold = aggregate_products_sold(db, store_id, start, end).await?;

        // Toko yang boleh dilihat user (dibatasi owner).
        let (store_metas, total_stores) = load_store_meta_ordered(db, owner_id).await?;
        let store_ids: Vec<i32> = store_metas.iter().map(|m| m.id).collect();

        // Penjualan per cabang: semua toko yang boleh dilihat, tetap mengikuti filter tanggal.
        let per_store = sales_per_store(db, &store_ids, start, end).await?;

        let total_sales_all_stores: Decimal = per_store.values().copied().sum();
        let all_sales = total_sales_all_stores.to_f64().unwrap_or(0.0);

        // Semua cabang ikut tampil, termasuk yang belum ada penjualan.
        // Bila user memfilter satu toko, hanya toko itu yang ditampilkan.
        let mut store_contributions: Vec<StoreContribution> = store_metas
            .iter()
            .filter(|m| store_id.is_none_or(|id| id == m.id))
            .map(|m| {
                let sales = per_store.get(&m.id).copied().unwrap_or_default();
                let percentage = if all_sales > 0.0 {
                    round2(sales.to_f64().unwrap_or(0.0) / all_sales * 100.0)
                } else {
                    0.0
                };

                StoreContribution {
                    store_id: m.id,
                    store_name: m.name.clone(),
                    total_sales: sales,
                    percentage,
                }
            })
            .collect();

        // Urutkan dari penjualan terbesar.
        store_contributions.sort_by(|a, b| {
            b.total_sales
                .cmp(&a.total_sales)
                .then(a.store_id.cmp(&b.store_id))
        });

        // Persentase pertumbuhan vs periode sebelumnya.
        let (sales_change_percentage, orders_change_percentage, products_change_percentage) =
            match previous {
                Some((p_start, p_end)) => {
                    let (prev_orders, prev_sales) =
                        aggregate_sales(db, store_id, p_start, p_end).await?;
                    let prev_products =
                        aggregate_products_sold(db, store_id, p_start, p_end).await?;

                    (
                        growth_percentage(
                            total_sales.to_f64().unwrap_or(0.0),
                            prev_sales.to_f64().unwrap_or(0.0),
                        ),
                        growth_percentage(total_orders as f64, prev_orders as f64),
                        growth_percentage(products_sold as f64, prev_products as f64),
                    )
                }
                None => (None, None, None),
            };

        Ok(DashboardSummary {
            total_sales,
            total_orders,
            products_sold,
            total_stores,
            total_sales_all_stores_million: round2(all_sales / 1_000_000.0),
            sales_change_percentage,
            orders_change_percentage,
            products_change_percentage,
            store_contributions,
        })
    }

    // ==================== STORE PERFORMANCE (TABLE) ====================

    /// Performa tiap toko yang boleh dilihat user, urut penjualan terbesar.
    pub async fn get_store_performance(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        start: Option<DateTimeWithTimeZone>,
        end: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<StorePerformance>, String> {
        let (store_metas, _) = load_store_meta_ordered(db, owner_id).await?;
        let store_ids: Vec<i32> = store_metas.iter().map(|m| m.id).collect();

        // Angka per toko.
        let mut order_counts: HashMap<i32, i64> = HashMap::new();
        let mut product_sums: HashMap<i32, i64> = HashMap::new();

        if !store_ids.is_empty() {
            let order_rows = orders::Entity::find()
                .select_only()
                .column(orders::Column::StoreId)
                .column_as(orders::Column::Id.count(), "total_orders")
                .filter(sales_filter(None, None, start, end))
                .filter(orders::Column::StoreId.is_in(store_ids.clone()))
                .group_by(orders::Column::StoreId)
                .into_tuple::<(i32, i64)>()
                .all(db)
                .await
                .map_err(db_err)?;
            order_counts.extend(order_rows);

            let item_to_order = order_items::Entity::belongs_to(orders::Entity)
                .from(order_items::Column::OrderId)
                .to(orders::Column::Id)
                .into();

            let product_rows = order_items::Entity::find()
                .select_only()
                .column(orders::Column::StoreId)
                .column_as(
                    Expr::expr(Func::cast_as(
                        order_items::Column::Qty.sum(),
                        Alias::new("BIGINT"),
                    )),
                    "products_sold",
                )
                .join(JoinType::InnerJoin, item_to_order)
                .filter(sales_filter(None, None, start, end))
                .filter(orders::Column::StoreId.is_in(store_ids.clone()))
                .group_by(orders::Column::StoreId)
                .into_tuple::<(i32, Option<i64>)>()
                .all(db)
                .await
                .map_err(db_err)?;
            product_sums.extend(
                product_rows
                    .into_iter()
                    .map(|(id, qty)| (id, qty.unwrap_or(0))),
            );
        }

        let per_store = sales_per_store(db, &store_ids, start, end).await?;
        let total_all: Decimal = per_store.values().copied().sum();
        let total_all_f = total_all.to_f64().unwrap_or(0.0);

        let mut result: Vec<StorePerformance> = store_metas
            .into_iter()
            .map(|m| {
                let sales = per_store.get(&m.id).copied().unwrap_or_default();
                let order_count = order_counts.get(&m.id).copied().unwrap_or(0);
                let percentage = if total_all_f > 0.0 {
                    round2(sales.to_f64().unwrap_or(0.0) / total_all_f * 100.0)
                } else {
                    0.0
                };
                let average_order_value = if order_count > 0 {
                    (sales / Decimal::from(order_count)).round_dp(0)
                } else {
                    Decimal::ZERO
                };

                StorePerformance {
                    store_id: m.id,
                    store_name: m.name,
                    address: m.address,
                    owner_id: m.owner_id,
                    manager: m.manager,
                    total_orders: order_count,
                    products_sold: product_sums.get(&m.id).copied().unwrap_or(0),
                    total_sales: sales,
                    percentage,
                    average_order_value,
                }
            })
            .collect();

        // Urutkan dari penjualan terbesar.
        result.sort_by(|a, b| {
            b.total_sales
                .cmp(&a.total_sales)
                .then(a.store_id.cmp(&b.store_id))
        });

        Ok(result)
    }

    // ==================== SALES TREND (CHART) ====================

    /// Penjualan harian untuk chart. `start`/`end` adalah batas waktu (start <= t < end).
    /// Semua hari dalam rentang diisi, termasuk hari tanpa penjualan.
    pub async fn get_sales_trend(
        db: &DatabaseConnection,
        store_id: Option<i32>,
        allowed_store_ids: Option<&[i32]>,
        start: DateTimeWithTimeZone,
        end: DateTimeWithTimeZone,
    ) -> Result<SalesTrend, String> {
        let tz = store_offset().ok_or_else(|| "Invalid timezone offset".to_string())?;

        // Tanggal lokal (WIB) dari masing-masing batas.
        let start_date = start.with_timezone(&tz).date_naive();
        let end_date_exclusive = end.with_timezone(&tz).date_naive();

        // Penjualan harian dikelompokkan berdasarkan tanggal lokal (WIB).
        // Tabel utama adalah `orders` (tanpa alias), jadi referensinya memakai nama tabel.
        let local_date_sql = "DATE((orders.created_at AT TIME ZONE 'UTC') + INTERVAL '7 hours')";

        let day_rows = orders::Entity::find()
            .select_only()
            .column_as(Expr::cust(local_date_sql), "sale_date")
            .column_as(Expr::cust("SUM(orders.total)"), "total_sales")
            .column_as(Expr::cust("COUNT(orders.id)"), "total_orders")
            .filter(sales_filter(
                store_id,
                allowed_store_ids,
                Some(start),
                Some(end),
            ))
            .group_by(Expr::cust(local_date_sql))
            .into_tuple::<(chrono::NaiveDate, Option<Decimal>, i64)>()
            .all(db)
            .await
            .map_err(db_err)?;

        let by_date: HashMap<chrono::NaiveDate, (Decimal, i64)> = day_rows
            .into_iter()
            .map(|(date, total, count)| (date, (total.unwrap_or_default(), count)))
            .collect();

        // Label hari (Senin, Selasa, ...) dalam bahasa Indonesia.
        let day_name = |d: &chrono::NaiveDate| -> &'static str {
            match d.weekday() {
                Weekday::Mon => "Sen",
                Weekday::Tue => "Sel",
                Weekday::Wed => "Rab",
                Weekday::Thu => "Kam",
                Weekday::Fri => "Jum",
                Weekday::Sat => "Sab",
                Weekday::Sun => "Min",
            }
        };

        let mut points: Vec<DailySalesPoint> = Vec::new();
        let mut cursor = start_date;
        while cursor < end_date_exclusive {
            let (sales, count) = by_date.get(&cursor).copied().unwrap_or((Decimal::ZERO, 0));
            points.push(DailySalesPoint {
                date: cursor.format("%Y-%m-%d").to_string(),
                day: day_name(&cursor).to_string(),
                total_sales: sales,
                total_orders: count,
                sales_million: round2(sales.to_f64().unwrap_or(0.0) / 1_000_000.0),
            });
            match cursor.succ_opt() {
                Some(next) => cursor = next,
                None => break,
            }
        }

        // Tanggal akhir yang ditampilkan (inklusif) = sehari sebelum batas eksklusif.
        let display_end = end_date_exclusive.pred_opt().unwrap_or(end_date_exclusive);

        Ok(SalesTrend {
            start_date: start_date.format("%Y-%m-%d").to_string(),
            end_date: display_end.format("%Y-%m-%d").to_string(),
            points,
        })
    }
}

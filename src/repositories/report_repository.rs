use std::collections::HashMap;

use chrono::FixedOffset;
use rust_decimal::{prelude::ToPrimitive, Decimal};
use sea_orm::{
    prelude::DateTimeWithTimeZone,
    sea_query::{Alias, Expr, Func},
    ColumnTrait, Condition, DatabaseConnection, DbErr, EntityTrait, JoinType, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect,
};

use crate::dtos::dto_report::{
    CategoryBreakdown, DailyReportPoint, PaginationMeta, PaymentMethodBreakdown, ReportResult,
    ReportSummary, ReportTransaction, TopProduct, TransactionLine,
};
use entity::{categories, order_items, orders, payment_methods, products, stores};

// Nilai status order/pembayaran yang tersimpan di database.
const STATUS_CANCELLED: &str = "CANCELLED";
const PAYMENT_PAID: &str = "PAID";

// Zona waktu toko: WIB (UTC+7).
const UTC_OFFSET_SECONDS: i32 = 7 * 3600;
// SQL ekspresi tanggal lokal (WIB) dari orders.created_at.
const LOCAL_DATE_SQL: &str = "DATE((orders.created_at AT TIME ZONE 'UTC') + INTERVAL '7 hours')";

fn db_err(e: DbErr) -> String {
    e.to_string()
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn growth(current: f64, previous: f64) -> Option<f64> {
    if previous <= 0.0 {
        None
    } else {
        Some(round2((current - previous) / previous * 100.0))
    }
}

/// Filter transaksi yang dihitung sebagai penjualan: lunas & tidak dibatalkan.
fn sold_filter(
    store_ids: &[i32],
    start: DateTimeWithTimeZone,
    end: DateTimeWithTimeZone,
) -> Condition {
    Condition::all()
        .add(orders::Column::PaymentStatus.eq(PAYMENT_PAID))
        .add(orders::Column::Status.ne(STATUS_CANCELLED))
        .add(orders::Column::StoreId.is_in(store_ids.to_vec()))
        .add(orders::Column::CreatedAt.gte(start))
        .add(orders::Column::CreatedAt.lt(end))
}

/// ID toko yang boleh dilihat user (dibatasi owner).
async fn store_ids(db: &DatabaseConnection, owner_id: Option<i32>) -> Result<Vec<i32>, String> {
    let rows = stores::Entity::find()
        .select_only()
        .column(stores::Column::Id)
        .filter(Condition::all().add_option(owner_id.map(|id| stores::Column::OwnerId.eq(id))))
        .into_tuple::<i32>()
        .all(db)
        .await
        .map_err(db_err)?;
    Ok(rows)
}

/// Map kode metode pembayaran -> nama tampilan.
async fn payment_method_names(db: &DatabaseConnection) -> Result<HashMap<String, String>, String> {
    let rows = payment_methods::Entity::find()
        .select_only()
        .column(payment_methods::Column::Code)
        .column(payment_methods::Column::Name)
        .into_tuple::<(Option<String>, Option<String>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    Ok(rows
        .into_iter()
        .filter_map(|(code, name)| code.map(|c| (c, name.unwrap_or_default())))
        .collect())
}

fn method_display(code: &str, names: &HashMap<String, String>) -> String {
    names
        .get(code)
        .filter(|n| !n.is_empty())
        .cloned()
        .unwrap_or_else(|| code.to_string())
}

/// (total penjualan, total order, total qty) untuk satu rentang.
async fn period_totals(
    db: &DatabaseConnection,
    store_ids: &[i32],
    start: DateTimeWithTimeZone,
    end: DateTimeWithTimeZone,
) -> Result<(Decimal, i64, i64), String> {
    if store_ids.is_empty() {
        return Ok((Decimal::ZERO, 0, 0));
    }

    let (sold, count) = orders::Entity::find()
        .select_only()
        .column_as(orders::Column::Total.sum(), "total_sales")
        .column_as(orders::Column::Id.count(), "total_orders")
        .filter(sold_filter(store_ids, start, end))
        .into_tuple::<(Option<Decimal>, i64)>()
        .one(db)
        .await
        .map_err(db_err)?
        .unwrap_or((None, 0));

    let item_to_order = order_items::Entity::belongs_to(orders::Entity)
        .from(order_items::Column::OrderId)
        .to(orders::Column::Id)
        .into();

    let qty = order_items::Entity::find()
        .select_only()
        .column_as(
            Expr::expr(Func::cast_as(
                order_items::Column::Qty.sum(),
                Alias::new("BIGINT"),
            )),
            "products_sold",
        )
        .join(JoinType::InnerJoin, item_to_order)
        .filter(sold_filter(store_ids, start, end))
        .into_tuple::<Option<i64>>()
        .one(db)
        .await
        .map_err(db_err)?
        .flatten()
        .unwrap_or(0);

    Ok((sold.unwrap_or_default(), count, qty))
}

pub struct ReportRepository;

impl ReportRepository {
    /// Laporan ringkas untuk periode `[start, end)`.
    pub async fn get_report(
        db: &DatabaseConnection,
        store_ids: &[i32],
        start: DateTimeWithTimeZone,
        end: DateTimeWithTimeZone,
        previous: (DateTimeWithTimeZone, DateTimeWithTimeZone),
    ) -> Result<ReportResult, String> {
        // 1. Ringkasan periode ini & pembanding.
        let (sales, count, qty) = period_totals(db, store_ids, start, end).await?;
        let (prev_sales, prev_count, prev_qty) =
            period_totals(db, store_ids, previous.0, previous.1).await?;

        let avg = if count > 0 {
            sales / Decimal::from(count)
        } else {
            Decimal::ZERO
        };
        let prev_avg = if prev_count > 0 {
            prev_sales / Decimal::from(prev_count)
        } else {
            Decimal::ZERO
        };

        let summary = ReportSummary {
            total_sales: sales,
            total_transactions: count,
            average_transaction: avg.round_dp(0),
            products_sold: qty,
            sales_change_percentage: growth(
                sales.to_f64().unwrap_or(0.0),
                prev_sales.to_f64().unwrap_or(0.0),
            ),
            transactions_change_percentage: growth(count as f64, prev_count as f64),
            average_change_percentage: growth(
                avg.to_f64().unwrap_or(0.0),
                prev_avg.to_f64().unwrap_or(0.0),
            ),
            products_change_percentage: growth(qty as f64, prev_qty as f64),
        };

        if store_ids.is_empty() {
            let tz = store_offset();
            return Ok(ReportResult {
                start_date: start.with_timezone(&tz).date_naive().to_string(),
                end_date: (end.with_timezone(&tz).date_naive() - chrono::Duration::days(1))
                    .to_string(),
                summary,
                daily: Vec::new(),
                top_products: Vec::new(),
                categories: Vec::new(),
                payment_methods: Vec::new(),
            });
        }

        // 2. Penjualan harian.
        let daily_rows = orders::Entity::find()
            .select_only()
            .column_as(Expr::cust(LOCAL_DATE_SQL), "sale_date")
            .column_as(Expr::cust("SUM(orders.total)"), "total_sales")
            .column_as(Expr::cust("COUNT(orders.id)"), "total_orders")
            .filter(sold_filter(store_ids, start, end))
            .group_by(Expr::cust(LOCAL_DATE_SQL))
            .into_tuple::<(chrono::NaiveDate, Option<Decimal>, i64)>()
            .all(db)
            .await
            .map_err(db_err)?;
        let by_date: HashMap<chrono::NaiveDate, (Decimal, i64)> = daily_rows
            .into_iter()
            .map(|(d, s, c)| (d, (s.unwrap_or_default(), c)))
            .collect();

        let tz = store_offset();
        let first = start.with_timezone(&tz).date_naive();
        let last_excl = end.with_timezone(&tz).date_naive();
        let mut daily = Vec::new();
        let mut cursor = first;
        while cursor < last_excl {
            let (s, c) = by_date.get(&cursor).copied().unwrap_or((Decimal::ZERO, 0));
            daily.push(DailyReportPoint {
                date: cursor.format("%Y-%m-%d").to_string(),
                total_sales: s,
                total_orders: c,
            });
            match cursor.succ_opt() {
                Some(next) => cursor = next,
                None => break,
            }
        }

        // 3. Produk terlaris (join order_items -> orders, filter di orders).
        let item_to_order = order_items::Entity::belongs_to(orders::Entity)
            .from(order_items::Column::OrderId)
            .to(orders::Column::Id)
            .into();
        let top_rows = order_items::Entity::find()
            .select_only()
            .column(order_items::Column::ProductId)
            .column_as(order_items::Column::ProductName.max(), "product_name")
            .column_as(
                Expr::expr(Func::cast_as(
                    order_items::Column::Qty.sum(),
                    Alias::new("BIGINT"),
                )),
                "qty",
            )
            .column_as(order_items::Column::Subtotal.sum(), "revenue")
            .join(JoinType::InnerJoin, item_to_order)
            .filter(sold_filter(store_ids, start, end))
            .group_by(order_items::Column::ProductId)
            .order_by_desc(Expr::cust("revenue"))
            .limit(5)
            .into_tuple::<(i32, Option<String>, Option<i64>, Option<Decimal>)>()
            .all(db)
            .await
            .map_err(db_err)?;

        let top_products = top_rows
            .into_iter()
            .map(|(id, name, qty, revenue)| TopProduct {
                product_id: id,
                product_name: name.unwrap_or_default(),
                qty: qty.unwrap_or(0),
                revenue: revenue.unwrap_or_default(),
            })
            .collect::<Vec<_>>();

        // 4. Penjualan per kategori (order_items -> products -> categories).
        let item_to_order = order_items::Entity::belongs_to(orders::Entity)
            .from(order_items::Column::OrderId)
            .to(orders::Column::Id)
            .into();
        let item_to_product = order_items::Entity::belongs_to(products::Entity)
            .from(order_items::Column::ProductId)
            .to(products::Column::Id)
            .into();
        let product_to_category = products::Entity::belongs_to(categories::Entity)
            .from(products::Column::CategoryId)
            .to(categories::Column::Id)
            .into();

        let category_rows = order_items::Entity::find()
            .select_only()
            .column_as(categories::Column::Id, "category_id")
            .column_as(categories::Column::Category, "category_name")
            .column_as(order_items::Column::Subtotal.sum(), "revenue")
            .column_as(
                Expr::expr(Func::cast_as(
                    order_items::Column::Qty.sum(),
                    Alias::new("BIGINT"),
                )),
                "quantity",
            )
            .join(JoinType::InnerJoin, item_to_order)
            .join(JoinType::InnerJoin, item_to_product)
            .join(JoinType::InnerJoin, product_to_category)
            .filter(sold_filter(store_ids, start, end))
            .group_by(categories::Column::Id)
            .group_by(categories::Column::Category)
            .order_by_desc(Expr::cust("revenue"))
            .into_tuple::<(Option<i32>, Option<String>, Option<Decimal>, Option<i64>)>()
            .all(db)
            .await
            .map_err(db_err)?;

        let categories = category_rows
            .into_iter()
            .map(|(id, name, revenue, qty)| {
                let revenue = revenue.unwrap_or_default();
                CategoryBreakdown {
                    category_id: id,
                    category_name: name.unwrap_or_else(|| "Tanpa kategori".to_string()),
                    revenue,
                    quantity: qty.unwrap_or(0),
                    percentage: if sales > Decimal::ZERO {
                        round2(
                            revenue.to_f64().unwrap_or(0.0) / sales.to_f64().unwrap_or(0.0) * 100.0,
                        )
                    } else {
                        0.0
                    },
                }
            })
            .collect::<Vec<_>>();

        // 5. Penjualan per metode pembayaran.
        let method_names = payment_method_names(db).await?;
        let method_rows = orders::Entity::find()
            .select_only()
            .column(orders::Column::PaymentMethodId)
            .column_as(orders::Column::Total.sum(), "revenue")
            .column_as(orders::Column::Id.count(), "transactions")
            .filter(sold_filter(store_ids, start, end))
            .group_by(orders::Column::PaymentMethodId)
            .order_by_desc(Expr::cust("revenue"))
            .into_tuple::<(String, Option<Decimal>, i64)>()
            .all(db)
            .await
            .map_err(db_err)?;

        let payment_methods = method_rows
            .into_iter()
            .map(|(code, revenue, transactions)| {
                let revenue = revenue.unwrap_or_default();
                PaymentMethodBreakdown {
                    payment_method_name: method_display(&code, &method_names),
                    percentage: if sales > Decimal::ZERO {
                        round2(
                            revenue.to_f64().unwrap_or(0.0) / sales.to_f64().unwrap_or(0.0) * 100.0,
                        )
                    } else {
                        0.0
                    },
                    payment_method_id: code,
                    revenue,
                    transactions,
                }
            })
            .collect::<Vec<_>>();

        Ok(ReportResult {
            start_date: first.format("%Y-%m-%d").to_string(),
            end_date: (last_excl - chrono::Duration::days(1))
                .format("%Y-%m-%d")
                .to_string(),
            summary,
            daily,
            top_products,
            categories,
            payment_methods,
        })
    }

    /// Tabel transaksi dengan pencarian metode & pagination.
    #[allow(clippy::too_many_arguments)]
    pub async fn get_transactions(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        store_id: Option<i32>,
        start: DateTimeWithTimeZone,
        end: DateTimeWithTimeZone,
        search: &str,
        payment_method_id: Option<&str>,
        page: usize,
        page_size: usize,
    ) -> Result<(Vec<ReportTransaction>, PaginationMeta), String> {
        let mut query = orders::Entity::find()
            .filter(orders::Column::CreatedAt.gte(start))
            .filter(orders::Column::CreatedAt.lt(end));

        // Batasi ke toko milik owner; bila store_id dipilih, pastikan milik owner.
        if let Some(id) = store_id {
            let allowed = store_ids(db, owner_id).await?;
            if !allowed.contains(&id) {
                // Toko tidak boleh dilihat -> hasil kosong.
                return Ok((
                    Vec::new(),
                    PaginationMeta {
                        current_page: page.max(1),
                        page_size,
                        total_items: 0,
                        total_pages: 0,
                    },
                ));
            }
            query = query.filter(orders::Column::StoreId.eq(id));
        } else {
            let allowed = store_ids(db, owner_id).await?;
            query = query.filter(orders::Column::StoreId.is_in(allowed));
        }

        let term = search.trim();
        if !term.is_empty() {
            query = query.filter(
                Condition::any()
                    .add(orders::Column::OrderNumber.contains(term))
                    .add(orders::Column::ShippingName.contains(term)),
            );
        }

        if let Some(code) = payment_method_id.map(str::trim).filter(|s| !s.is_empty()) {
            query = query.filter(orders::Column::PaymentMethodId.eq(code));
        }

        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let paginator = query
            .order_by_desc(orders::Column::CreatedAt)
            .order_by_desc(orders::Column::Id)
            .paginate(db, page_size as u64);

        let totals = paginator.num_items_and_pages().await.map_err(db_err)?;

        let models = paginator
            .fetch_page((page - 1) as u64)
            .await
            .map_err(db_err)?;

        // Ambil item semua order di halaman ini dalam satu query.
        let order_ids: Vec<i32> = models.iter().map(|o| o.id).collect();
        let mut items_by_order: HashMap<i32, Vec<TransactionLine>> = HashMap::new();
        if !order_ids.is_empty() {
            let item_models = order_items::Entity::find()
                .filter(order_items::Column::OrderId.is_in(order_ids))
                .order_by_asc(order_items::Column::Id)
                .all(db)
                .await
                .map_err(db_err)?;
            for item in item_models {
                items_by_order
                    .entry(item.order_id)
                    .or_default()
                    .push(TransactionLine {
                        product_id: item.product_id,
                        product_name: item.product_name,
                        qty: item.qty,
                        price: item.price.unwrap_or_default(),
                        subtotal: item.subtotal.unwrap_or_default(),
                    });
            }
        }

        let method_names = payment_method_names(db).await?;
        let data = models
            .into_iter()
            .map(|o| ReportTransaction {
                id: o.id,
                order_number: o.order_number,
                created_at: o.created_at.map(|v| v.to_string()),
                store_id: o.store_id,
                customer: o.shipping_name,
                payment_method_name: method_display(&o.payment_method_id, &method_names),
                payment_method_id: o.payment_method_id,
                status: o.status,
                payment_status: o.payment_status,
                total: o.total.unwrap_or_default(),
                items: items_by_order.remove(&o.id).unwrap_or_default(),
            })
            .collect::<Vec<_>>();

        Ok((
            data,
            PaginationMeta {
                current_page: page,
                page_size,
                total_items: totals.number_of_items as usize,
                total_pages: totals.number_of_pages as usize,
            },
        ))
    }
}

fn store_offset() -> FixedOffset {
    FixedOffset::east_opt(UTC_OFFSET_SECONDS).expect("valid WIB offset")
}

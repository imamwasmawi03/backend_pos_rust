use std::collections::HashMap;

use chrono::{FixedOffset, NaiveDate};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use sea_orm::{
    prelude::DateTimeWithTimeZone,
    sea_query::{Alias, Expr, Func},
    ColumnTrait, Condition, DatabaseConnection, DbErr, EntityTrait, JoinType, QueryFilter,
    QueryOrder, QuerySelect,
};

use crate::dtos::dto_owner_report::{
    CashFlow, CashierSalesRow, ConsolidatedTotals, InventoryValuation, OwnerBestProductRow,
    OwnerDailyPoint, OwnerPaymentMethodRow, OwnerReportResult, ProfitLoss, StoreInventoryRow,
    StoreSalesRow,
};
use entity::{
    cash_sessions, cash_transactions, order_items, orders, payment_methods, products, return_items,
    returns, store_expenses, store_products, stores, users,
};

// Nilai status yang tersimpan di database.
const STATUS_CANCELLED: &str = "CANCELLED";
const PAYMENT_PAID: &str = "PAID";
const RETURN_APPROVED: &str = "APPROVED";

// Zona waktu toko: WIB (UTC+7).
const UTC_OFFSET_SECONDS: i32 = 7 * 3600;
// Ekspresi tanggal lokal (WIB) untuk pengelompokan harian.
const ORDER_DATE_SQL: &str = "DATE((orders.created_at AT TIME ZONE 'UTC') + INTERVAL '7 hours')";
const RETURN_DATE_SQL: &str = "DATE((returns.created_at AT TIME ZONE 'UTC') + INTERVAL '7 hours')";

fn db_err(e: DbErr) -> String {
    e.to_string()
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn percent(part: Decimal, total: Decimal) -> f64 {
    if total > Decimal::ZERO {
        round2(part.to_f64().unwrap_or(0.0) / total.to_f64().unwrap_or(0.0) * 100.0)
    } else {
        0.0
    }
}

/// Filter transaksi penjualan: lunas & tidak dibatalkan.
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

fn return_filter(
    store_ids: &[i32],
    start: DateTimeWithTimeZone,
    end: DateTimeWithTimeZone,
) -> Condition {
    Condition::all()
        .add(returns::Column::Status.eq(RETURN_APPROVED))
        .add(returns::Column::StoreId.is_in(store_ids.to_vec()))
        .add(returns::Column::CreatedAt.gte(start))
        .add(returns::Column::CreatedAt.lt(end))
}

fn store_offset() -> FixedOffset {
    FixedOffset::east_opt(UTC_OFFSET_SECONDS).expect("valid WIB offset")
}

async fn store_names(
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
        .into_tuple::<(i32, String)>()
        .all(db)
        .await
        .map_err(db_err)?;
    Ok(rows.into_iter().collect())
}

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

/// Penjualan bruto, jumlah transaksi, dan qty terjual per toko.
async fn sales_by_store(
    db: &DatabaseConnection,
    store_ids: &[i32],
    start: DateTimeWithTimeZone,
    end: DateTimeWithTimeZone,
) -> Result<HashMap<i32, (Decimal, i64, i64)>, String> {
    let mut map: HashMap<i32, (Decimal, i64, i64)> = HashMap::new();
    if store_ids.is_empty() {
        return Ok(map);
    }

    let rows = orders::Entity::find()
        .select_only()
        .column(orders::Column::StoreId)
        .column_as(orders::Column::Total.sum(), "gross_sales")
        .column_as(orders::Column::Id.count(), "transactions")
        .filter(sold_filter(store_ids, start, end))
        .group_by(orders::Column::StoreId)
        .into_tuple::<(i32, Option<Decimal>, i64)>()
        .all(db)
        .await
        .map_err(db_err)?;

    for (id, gross, transactions) in rows {
        map.insert(id, (gross.unwrap_or_default(), transactions, 0));
    }

    // Qty item terjual per toko (butuh join ke order_items).
    let item_to_order = order_items::Entity::belongs_to(orders::Entity)
        .from(order_items::Column::OrderId)
        .to(orders::Column::Id)
        .into();
    let qty_rows = order_items::Entity::find()
        .select_only()
        .column_as(orders::Column::StoreId, "store_id")
        .column_as(
            Expr::expr(Func::cast_as(
                order_items::Column::Qty.sum(),
                Alias::new("BIGINT"),
            )),
            "items_sold",
        )
        .join(JoinType::InnerJoin, item_to_order)
        .filter(sold_filter(store_ids, start, end))
        .group_by(orders::Column::StoreId)
        .into_tuple::<(i32, Option<i64>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    for (id, qty) in qty_rows {
        map.entry(id).or_default().2 = qty.unwrap_or(0);
    }

    Ok(map)
}

/// Nilai retur disetujui per toko.
async fn returns_by_store(
    db: &DatabaseConnection,
    store_ids: &[i32],
    start: DateTimeWithTimeZone,
    end: DateTimeWithTimeZone,
) -> Result<HashMap<i32, Decimal>, String> {
    if store_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = returns::Entity::find()
        .select_only()
        .column(returns::Column::StoreId)
        .column_as(returns::Column::RefundAmount.sum(), "refund")
        .filter(return_filter(store_ids, start, end))
        .group_by(returns::Column::StoreId)
        .into_tuple::<(i32, Option<Decimal>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    Ok(rows
        .into_iter()
        .map(|(id, amount)| (id, amount.unwrap_or_default()))
        .collect())
}

/// HPP per toko: qty terjual x harga beli produk.
async fn cogs_by_store(
    db: &DatabaseConnection,
    store_ids: &[i32],
    start: DateTimeWithTimeZone,
    end: DateTimeWithTimeZone,
) -> Result<HashMap<i32, Decimal>, String> {
    if store_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let item_to_order = order_items::Entity::belongs_to(orders::Entity)
        .from(order_items::Column::OrderId)
        .to(orders::Column::Id)
        .into();
    let item_to_product = order_items::Entity::belongs_to(products::Entity)
        .from(order_items::Column::ProductId)
        .to(products::Column::Id)
        .into();

    let rows = order_items::Entity::find()
        .select_only()
        .column_as(orders::Column::StoreId, "store_id")
        .column_as(
            Expr::cust("COALESCE(SUM(order_items.qty * COALESCE(products.purchase_price, 0)), 0)"),
            "cogs",
        )
        .join(JoinType::InnerJoin, item_to_order)
        .join(JoinType::InnerJoin, item_to_product)
        .filter(sold_filter(store_ids, start, end))
        .group_by(orders::Column::StoreId)
        .into_tuple::<(i32, Option<Decimal>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    Ok(rows
        .into_iter()
        .map(|(id, cogs)| (id, cogs.unwrap_or_default()))
        .collect())
}

/// HPP barang yang dikembalikan lewat retur disetujui (dikurangkan dari HPP).
async fn returned_cogs_by_store(
    db: &DatabaseConnection,
    store_ids: &[i32],
    start: DateTimeWithTimeZone,
    end: DateTimeWithTimeZone,
) -> Result<HashMap<i32, Decimal>, String> {
    if store_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let item_to_return = return_items::Entity::belongs_to(returns::Entity)
        .from(return_items::Column::ReturnId)
        .to(returns::Column::Id)
        .into();
    let item_to_product = return_items::Entity::belongs_to(products::Entity)
        .from(return_items::Column::ProductId)
        .to(products::Column::Id)
        .into();

    let rows = return_items::Entity::find()
        .select_only()
        .column_as(returns::Column::StoreId, "store_id")
        .column_as(
            Expr::cust("COALESCE(SUM(return_items.qty * COALESCE(products.purchase_price, 0)), 0)"),
            "cogs",
        )
        .join(JoinType::InnerJoin, item_to_return)
        .join(JoinType::InnerJoin, item_to_product)
        .filter(return_filter(store_ids, start, end))
        .group_by(returns::Column::StoreId)
        .into_tuple::<(i32, Option<Decimal>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    Ok(rows
        .into_iter()
        .map(|(id, cogs)| (id, cogs.unwrap_or_default()))
        .collect())
}

/// Beban operasional per toko (tabel `store_expenses`).
async fn expenses_by_store(
    db: &DatabaseConnection,
    store_ids: &[i32],
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<HashMap<i32, Decimal>, String> {
    if store_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = store_expenses::Entity::find()
        .select_only()
        .column(store_expenses::Column::StoreId)
        .column_as(store_expenses::Column::Amount.sum(), "expenses")
        .filter(store_expenses::Column::StoreId.is_in(store_ids.to_vec()))
        .filter(store_expenses::Column::ExpenseDate.gte(start_date))
        .filter(store_expenses::Column::ExpenseDate.lte(end_date))
        .group_by(store_expenses::Column::StoreId)
        .into_tuple::<(i32, Option<Decimal>)>()
        .all(db)
        .await
        .map_err(db_err)?;

    Ok(rows
        .into_iter()
        .map(|(id, amount)| (id, amount.unwrap_or_default()))
        .collect())
}

pub struct OwnerReportRepository;

impl OwnerReportRepository {
    /// Laporan konsolidasi lengkap untuk periode `[start, end)`.
    #[allow(clippy::too_many_arguments)]
    pub async fn get_owner_report(
        db: &DatabaseConnection,
        store_ids: &[i32],
        start: DateTimeWithTimeZone,
        end: DateTimeWithTimeZone,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<OwnerReportResult, String> {
        let names = store_names(db, store_ids).await?;

        let sales = sales_by_store(db, store_ids, start, end).await?;
        let returns_map = returns_by_store(db, store_ids, start, end).await?;
        let cogs_map = cogs_by_store(db, store_ids, start, end).await?;
        let returned_cogs_map = returned_cogs_by_store(db, store_ids, start, end).await?;
        let expense_map = expenses_by_store(db, store_ids, start_date, end_date).await?;

        // ===== Baris per toko + total konsolidasi =====
        let mut stores_rows: Vec<StoreSalesRow> = Vec::new();
        let mut total_gross = Decimal::ZERO;
        let mut total_returns = Decimal::ZERO;
        let mut total_cogs = Decimal::ZERO;
        let mut total_expenses = Decimal::ZERO;
        let mut total_tx = 0i64;
        let mut total_items = 0i64;

        for store_id in store_ids {
            let (gross, tx, items) = sales.get(store_id).copied().unwrap_or_default();
            let returns_amount = returns_map.get(store_id).copied().unwrap_or_default();
            let cogs_sold = cogs_map.get(store_id).copied().unwrap_or_default();
            let cogs_returned = returned_cogs_map.get(store_id).copied().unwrap_or_default();
            let cogs = cogs_sold - cogs_returned;
            let expenses = expense_map.get(store_id).copied().unwrap_or_default();
            let net_sales = gross - returns_amount;
            let gross_profit = net_sales - cogs;
            let net_profit = gross_profit - expenses;

            total_gross += gross;
            total_returns += returns_amount;
            total_cogs += cogs;
            total_expenses += expenses;
            total_tx += tx;
            total_items += items;

            stores_rows.push(StoreSalesRow {
                store_id: *store_id,
                store_name: names
                    .get(store_id)
                    .cloned()
                    .unwrap_or_else(|| format!("Toko #{}", store_id)),
                gross_sales: gross,
                returns_amount,
                net_sales,
                transactions: tx,
                items_sold: items,
                cogs,
                gross_profit,
                expenses,
                net_profit,
                sales_percentage: 0.0,
            });
        }

        for row in &mut stores_rows {
            row.sales_percentage = percent(row.gross_sales, total_gross);
        }
        stores_rows.sort_by(|a, b| b.gross_sales.cmp(&a.gross_sales));

        let total_net = total_gross - total_returns;
        let total_gross_profit = total_net - total_cogs;

        let totals = ConsolidatedTotals {
            gross_sales: total_gross,
            returns_amount: total_returns,
            net_sales: total_net,
            transactions: total_tx,
            items_sold: total_items,
            store_count: store_ids.len() as i64,
        };

        let profit_loss = ProfitLoss {
            gross_sales: total_gross,
            returns_amount: total_returns,
            net_sales: total_net,
            cogs: total_cogs,
            gross_profit: total_gross_profit,
            gross_margin_percent: percent(total_gross_profit, total_net),
            expenses: total_expenses,
            net_profit: total_gross_profit - total_expenses,
            net_margin_percent: percent(total_gross_profit - total_expenses, total_net),
        };

        // ===== Metode pembayaran =====
        let method_names = payment_method_names(db).await?;
        let method_rows = if store_ids.is_empty() {
            Vec::new()
        } else {
            orders::Entity::find()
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
                .map_err(db_err)?
        };

        let payment_methods = method_rows
            .into_iter()
            .map(|(code, revenue, transactions)| {
                let revenue = revenue.unwrap_or_default();
                OwnerPaymentMethodRow {
                    payment_method_name: method_display(&code, &method_names),
                    payment_method_id: code,
                    revenue,
                    transactions,
                    percentage: percent(revenue, total_gross),
                }
            })
            .collect::<Vec<_>>();

        // ===== Produk terlaris (top 10) =====
        let best_products = if store_ids.is_empty() {
            Vec::new()
        } else {
            let item_to_order = order_items::Entity::belongs_to(orders::Entity)
                .from(order_items::Column::OrderId)
                .to(orders::Column::Id)
                .into();
            let item_to_product = order_items::Entity::belongs_to(products::Entity)
                .from(order_items::Column::ProductId)
                .to(products::Column::Id)
                .into();

            let rows = order_items::Entity::find()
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
                .column_as(
                    Expr::cust(
                        "COALESCE(SUM(order_items.qty * COALESCE(products.purchase_price, 0)), 0)",
                    ),
                    "cogs",
                )
                .join(JoinType::InnerJoin, item_to_order)
                .join(JoinType::InnerJoin, item_to_product)
                .filter(sold_filter(store_ids, start, end))
                .group_by(order_items::Column::ProductId)
                .order_by_desc(Expr::cust("qty"))
                .limit(10)
                .into_tuple::<(
                    i32,
                    Option<String>,
                    Option<i64>,
                    Option<Decimal>,
                    Option<Decimal>,
                )>()
                .all(db)
                .await
                .map_err(db_err)?;

            rows.into_iter()
                .map(|(id, name, qty, revenue, cogs)| {
                    let revenue = revenue.unwrap_or_default();
                    let cogs = cogs.unwrap_or_default();
                    OwnerBestProductRow {
                        product_id: id,
                        product_name: name.unwrap_or_default(),
                        qty: qty.unwrap_or(0),
                        revenue,
                        cogs,
                        gross_profit: revenue - cogs,
                    }
                })
                .collect::<Vec<_>>()
        };

        // ===== Penjualan per kasir =====
        let cashier_rows = if store_ids.is_empty() {
            Vec::new()
        } else {
            orders::Entity::find()
                .select_only()
                .column(orders::Column::UserId)
                .column_as(orders::Column::Total.sum(), "revenue")
                .column_as(orders::Column::Id.count(), "transactions")
                .filter(sold_filter(store_ids, start, end))
                .group_by(orders::Column::UserId)
                .order_by_desc(Expr::cust("revenue"))
                .into_tuple::<(i32, Option<Decimal>, i64)>()
                .all(db)
                .await
                .map_err(db_err)?
        };

        let cashier_ids: Vec<i32> = cashier_rows.iter().map(|(id, _, _)| *id).collect();
        let mut cashier_names: HashMap<i32, String> = HashMap::new();
        if !cashier_ids.is_empty() {
            let names = users::Entity::find()
                .select_only()
                .column(users::Column::Id)
                .column(users::Column::FullName)
                .filter(users::Column::Id.is_in(cashier_ids))
                .into_tuple::<(i32, String)>()
                .all(db)
                .await
                .map_err(db_err)?;
            cashier_names = names.into_iter().collect();
        }

        let cashiers = cashier_rows
            .into_iter()
            .map(|(user_id, revenue, transactions)| {
                let revenue = revenue.unwrap_or_default();
                CashierSalesRow {
                    user_id,
                    full_name: cashier_names
                        .get(&user_id)
                        .cloned()
                        .unwrap_or_else(|| format!("Kasir #{}", user_id)),
                    transactions,
                    revenue,
                    average_transaction: if transactions > 0 {
                        (revenue / Decimal::from(transactions)).round_dp(0)
                    } else {
                        Decimal::ZERO
                    },
                }
            })
            .collect::<Vec<_>>();

        // ===== Arus kas =====
        let mut cash_sales = Decimal::ZERO;
        let mut cash_in = Decimal::ZERO;
        let mut cash_out = Decimal::ZERO;
        let mut cash_expense = Decimal::ZERO;
        let mut cash_refund = Decimal::ZERO;
        let mut opening = Decimal::ZERO;

        if !store_ids.is_empty() {
            let flow_rows = cash_transactions::Entity::find()
                .select_only()
                .column(cash_transactions::Column::TransactionType)
                .column_as(cash_transactions::Column::Amount.sum(), "amount")
                .filter(cash_transactions::Column::StoreId.is_in(store_ids.to_vec()))
                .filter(cash_transactions::Column::CreatedAt.gte(start))
                .filter(cash_transactions::Column::CreatedAt.lt(end))
                .group_by(cash_transactions::Column::TransactionType)
                .into_tuple::<(String, Option<Decimal>)>()
                .all(db)
                .await
                .map_err(db_err)?;

            for (kind, amount) in flow_rows {
                let amount = amount.unwrap_or_default();
                match kind.to_uppercase().as_str() {
                    "CASH_SALE" => cash_sales += amount,
                    "CASH_IN" => cash_in += amount,
                    "CASH_OUT" => cash_out += amount,
                    "EXPENSE" => cash_expense += amount,
                    "REFUND" => cash_refund += amount,
                    _ => {}
                }
            }

            let opening_row = cash_sessions::Entity::find()
                .select_only()
                .column_as(cash_sessions::Column::OpeningCash.sum(), "opening")
                .filter(cash_sessions::Column::StoreId.is_in(store_ids.to_vec()))
                .filter(cash_sessions::Column::OpenedAt.gte(start))
                .filter(cash_sessions::Column::OpenedAt.lt(end))
                .into_tuple::<Option<Decimal>>()
                .one(db)
                .await
                .map_err(db_err)?
                .flatten()
                .unwrap_or_default();
            opening = opening_row;
        }

        let net_cash_flow = opening + cash_sales + cash_in - cash_out - cash_expense - cash_refund;

        let cash_flow = CashFlow {
            opening,
            cash_sales,
            cash_in,
            cash_out,
            expense: cash_expense,
            refund: cash_refund,
            net_cash_flow,
        };

        // ===== Seri harian =====
        let daily = Self::daily_series(db, store_ids, start, end).await?;

        Ok(OwnerReportResult {
            start_date: start_date.to_string(),
            end_date: end_date.to_string(),
            consolidated: store_ids.len() > 1,
            totals,
            profit_loss,
            stores: stores_rows,
            payment_methods,
            best_products,
            cashiers,
            cash_flow,
            daily,
        })
    }

    /// Penjualan harian: bruto, bersih (setelah retur), dan jumlah transaksi.
    async fn daily_series(
        db: &DatabaseConnection,
        store_ids: &[i32],
        start: DateTimeWithTimeZone,
        end: DateTimeWithTimeZone,
    ) -> Result<Vec<OwnerDailyPoint>, String> {
        let tz = store_offset();
        let first = start.with_timezone(&tz).date_naive();
        let last_excl = end.with_timezone(&tz).date_naive();

        if store_ids.is_empty() {
            return Ok(Vec::new());
        }

        let sold_rows = orders::Entity::find()
            .select_only()
            .column_as(Expr::cust(ORDER_DATE_SQL), "sale_date")
            .column_as(Expr::cust("SUM(orders.total)"), "gross_sales")
            .column_as(Expr::cust("COUNT(orders.id)"), "transactions")
            .filter(sold_filter(store_ids, start, end))
            .group_by(Expr::cust(ORDER_DATE_SQL))
            .into_tuple::<(NaiveDate, Option<Decimal>, i64)>()
            .all(db)
            .await
            .map_err(db_err)?;

        let mut by_date: HashMap<NaiveDate, (Decimal, i64)> = sold_rows
            .into_iter()
            .map(|(d, gross, tx)| (d, (gross.unwrap_or_default(), tx)))
            .collect();

        let return_rows = returns::Entity::find()
            .select_only()
            .column_as(Expr::cust(RETURN_DATE_SQL), "return_date")
            .column_as(Expr::cust("SUM(returns.refund_amount)"), "refund")
            .filter(return_filter(store_ids, start, end))
            .group_by(Expr::cust(RETURN_DATE_SQL))
            .into_tuple::<(NaiveDate, Option<Decimal>)>()
            .all(db)
            .await
            .map_err(db_err)?;

        let returns_by_date: HashMap<NaiveDate, Decimal> = return_rows
            .into_iter()
            .map(|(d, amount)| (d, amount.unwrap_or_default()))
            .collect();

        let mut daily = Vec::new();
        let mut cursor = first;
        while cursor < last_excl {
            let (gross, tx) = by_date.remove(&cursor).unwrap_or_default();
            let refund = returns_by_date.get(&cursor).copied().unwrap_or_default();
            daily.push(OwnerDailyPoint {
                date: cursor.format("%Y-%m-%d").to_string(),
                gross_sales: gross,
                net_sales: gross - refund,
                transactions: tx,
            });
            match cursor.succ_opt() {
                Some(next) => cursor = next,
                None => break,
            }
        }

        Ok(daily)
    }

    /// Valuasi stok saat ini per toko (snapshot).
    pub async fn get_inventory_valuation(
        db: &DatabaseConnection,
        store_ids: &[i32],
    ) -> Result<InventoryValuation, String> {
        let names = store_names(db, store_ids).await?;
        let mut rows: Vec<StoreInventoryRow> = Vec::new();

        if !store_ids.is_empty() {
            let sp_to_product = store_products::Entity::belongs_to(products::Entity)
                .from(store_products::Column::ProductId)
                .to(products::Column::Id)
                .into();

            let query_rows = store_products::Entity::find()
                .select_only()
                .column_as(store_products::Column::StoreId, "store_id")
                .column_as(
                    Expr::cust("COUNT(DISTINCT store_products.product_id)"),
                    "sku_count",
                )
                .column_as(
                    Expr::cust("COALESCE(SUM(GREATEST(store_products.stock, 0)), 0)"),
                    "available_stock",
                )
                .column_as(
                    Expr::cust("COALESCE(SUM(GREATEST(store_products.quarantine_stock, 0)), 0)"),
                    "quarantine_stock",
                )
                .column_as(
                    Expr::cust("COALESCE(SUM(GREATEST(store_products.damaged_stock, 0)), 0)"),
                    "damaged_stock",
                )
                .column_as(
                    Expr::cust(
                        "COALESCE(SUM(GREATEST(store_products.stock, 0) * COALESCE(products.purchase_price, 0)), 0)",
                    ),
                    "cost_value",
                )
                .column_as(
                    Expr::cust(
                        "COALESCE(SUM(GREATEST(store_products.stock, 0) * COALESCE(store_products.selling_price, products.selling_price, 0)), 0)",
                    ),
                    "retail_value",
                )
                .join(JoinType::InnerJoin, sp_to_product)
                .filter(store_products::Column::StoreId.is_in(store_ids.to_vec()))
                .filter(store_products::Column::IsActive.eq(true))
                .group_by(store_products::Column::StoreId)
                .into_tuple::<(
                    i32,
                    i64,
                    Option<i64>,
                    Option<i64>,
                    Option<i64>,
                    Option<Decimal>,
                    Option<Decimal>,
                )>()
                .all(db)
                .await
                .map_err(db_err)?;

            for (store_id, sku_count, available, quarantine, damaged, cost, retail) in query_rows {
                rows.push(StoreInventoryRow {
                    store_id,
                    store_name: names
                        .get(&store_id)
                        .cloned()
                        .unwrap_or_else(|| format!("Toko #{}", store_id)),
                    sku_count,
                    available_stock: available.unwrap_or(0),
                    quarantine_stock: quarantine.unwrap_or(0),
                    damaged_stock: damaged.unwrap_or(0),
                    cost_value: cost.unwrap_or_default(),
                    retail_value: retail.unwrap_or_default(),
                });
            }
        }

        rows.sort_by(|a, b| b.cost_value.cmp(&a.cost_value));

        let cost_value = rows.iter().map(|r| r.cost_value).sum::<Decimal>();
        let retail_value = rows.iter().map(|r| r.retail_value).sum::<Decimal>();

        Ok(InventoryValuation {
            as_of: chrono::Utc::now()
                .with_timezone(&store_offset())
                .date_naive()
                .to_string(),
            sku_count: rows.iter().map(|r| r.sku_count).sum(),
            available_stock: rows.iter().map(|r| r.available_stock).sum(),
            quarantine_stock: rows.iter().map(|r| r.quarantine_stock).sum(),
            damaged_stock: rows.iter().map(|r| r.damaged_stock).sum(),
            cost_value,
            retail_value,
            potential_profit: retail_value - cost_value,
            stores: rows,
        })
    }
}

use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, DatabaseTransaction,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, TransactionTrait,
};

use entity::{customers, debt_payments, debts, orders, payments};

use crate::dtos::dto_debt;

pub struct DebtRepository;

/// Hasil agregasi ringkasan hutang.
struct SummaryRow {
    principal: Decimal,
    paid: Decimal,
    remaining: Decimal,
    status: String,
    due_date: Option<NaiveDate>,
}

impl DebtRepository {
    // ==================== CREATE ====================

    /// Membuat hutang baru. Bila `initial_payment` > 0, pembayaran pertama
    /// langsung dicatat dalam transaksi yang sama.
    pub async fn create_debt(
        db: &DatabaseConnection,
        payload: &dto_debt::CreateDebtDto,
        customer: &customers::Model,
        owner_id: Option<i32>,
        created_by: i32,
    ) -> Result<dto_debt::Debt, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let debt = Self::create_debt_in_txn(&txn, payload, customer, owner_id, created_by).await?;
        txn.commit().await.map_err(|e| e.to_string())?;

        Ok(debt)
    }

    /// Versi `create_debt` yang memakai transaksi milik pemanggil, dipakai
    /// checkout POS agar order, pembayaran, dan hutang tersimpan atomik.
    pub async fn create_debt_in_txn(
        txn: &DatabaseTransaction,
        payload: &dto_debt::CreateDebtDto,
        customer: &customers::Model,
        owner_id: Option<i32>,
        created_by: i32,
    ) -> Result<dto_debt::Debt, String> {
        let now = Utc::now();

        let principal = payload.principal_amount.round_dp(2);
        let initial = payload.initial_payment.unwrap_or(Decimal::ZERO).round_dp(2);

        if initial < Decimal::ZERO {
            return Err("Initial payment cannot be negative".to_string());
        }
        if initial > principal {
            return Err("Initial payment cannot exceed the debt amount".to_string());
        }

        let paid = initial;
        let remaining = principal - paid;
        let status = status_for(remaining, paid);

        let debt_number = format!("DEBT-{}", now.timestamp_micros());

        let model = debts::ActiveModel {
            id: ActiveValue::NotSet,
            store_id: ActiveValue::Set(payload.store_id),
            owner_id: ActiveValue::Set(owner_id),
            customer_id: ActiveValue::Set(customer.id),
            customer_name: ActiveValue::Set(customer.name.clone()),
            customer_phone: ActiveValue::Set(Some(customer.phone.clone())),
            order_id: ActiveValue::Set(payload.order_id),
            debt_number: ActiveValue::Set(debt_number),
            principal_amount: ActiveValue::Set(principal),
            paid_amount: ActiveValue::Set(paid),
            remaining_amount: ActiveValue::Set(remaining),
            status: ActiveValue::Set(status.to_string()),
            due_date: ActiveValue::Set(payload.due_date),
            installment_count: ActiveValue::Set(payload.installment_count),
            installment_amount: ActiveValue::Set(payload.installment_amount),
            note: ActiveValue::Set(payload.note.clone()),
            created_by: ActiveValue::Set(created_by),
            created_at: ActiveValue::Set(now.fixed_offset()),
            updated_at: ActiveValue::Set(now.fixed_offset()),
        };

        let debt = model.insert(txn).await.map_err(|e| e.to_string())?;

        if paid > Decimal::ZERO {
            let payment = debt_payments::ActiveModel {
                id: ActiveValue::NotSet,
                debt_id: ActiveValue::Set(debt.id),
                store_id: ActiveValue::Set(debt.store_id),
                amount: ActiveValue::Set(paid),
                payment_method_id: ActiveValue::Set(
                    payload
                        .payment_method_id
                        .clone()
                        .unwrap_or_else(|| "CASH".to_string()),
                ),
                reference_number: ActiveValue::Set(None),
                note: ActiveValue::Set(Some("Pembayaran awal".to_string())),
                paid_at: ActiveValue::Set(now.fixed_offset()),
                created_by: ActiveValue::Set(created_by),
                created_at: ActiveValue::Set(now.fixed_offset()),
            };
            payment.insert(txn).await.map_err(|e| e.to_string())?;
        }

        Ok(Self::to_dto(debt))
    }

    // ==================== READ ====================

    pub async fn find_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<debts::Model>, String> {
        debts::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn get_detail(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_debt::DebtDetail>, String> {
        let Some(debt) = Self::find_by_id(db, id).await? else {
            return Ok(None);
        };

        let payments = debt_payments::Entity::find()
            .filter(debt_payments::Column::DebtId.eq(id))
            .order_by_asc(debt_payments::Column::PaidAt)
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(Self::payment_to_dto)
            .collect::<Vec<_>>();

        let paid_installments = payments.len();
        let remaining_installments = debt
            .installment_count
            .map(|count| (count - paid_installments as i32).max(0));

        let dto = Self::to_dto(debt);
        let is_overdue = is_overdue(&dto);

        Ok(Some(dto_debt::DebtDetail {
            debt: dto,
            payments,
            paid_installments,
            remaining_installments,
            is_overdue,
        }))
    }

    // ==================== LIST ====================

    pub async fn get_all_debts(
        db: &DatabaseConnection,
        params: &dto_debt::QueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_debt::Debt>, usize, usize), String> {
        let mut query = debts::Entity::find();

        if let Some(ids) = allowed_store_ids {
            query = query.filter(debts::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(debts::Column::StoreId.eq(store_id));
        }

        if let Some(customer_id) = params.customer_id {
            query = query.filter(debts::Column::CustomerId.eq(customer_id));
        }

        if let Some(status) = params.status.as_ref() {
            if !status.trim().is_empty() {
                query = query.filter(debts::Column::Status.eq(status.trim().to_uppercase()));
            }
        }

        if params.overdue_only.unwrap_or(false) {
            let today = Utc::now().date_naive();
            query = query
                .filter(debts::Column::DueDate.lt(today))
                .filter(debts::Column::Status.is_in(["UNPAID".to_string(), "PARTIAL".to_string()]));
        }

        if !params.search.trim().is_empty() {
            let term = params.search.trim().to_string();
            query = query.filter(
                Condition::any()
                    .add(debts::Column::DebtNumber.contains(&term))
                    .add(debts::Column::CustomerName.contains(&term))
                    .add(debts::Column::CustomerPhone.contains(&term)),
            );
        }

        let order_direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "debt_number" => query.order_by(debts::Column::DebtNumber, order_direction),
            "customer_name" => query.order_by(debts::Column::CustomerName, order_direction),
            "principal_amount" => query.order_by(debts::Column::PrincipalAmount, order_direction),
            "remaining_amount" => query.order_by(debts::Column::RemainingAmount, order_direction),
            "due_date" => query.order_by(debts::Column::DueDate, order_direction),
            "status" => query.order_by(debts::Column::Status, order_direction),
            "updated_at" => query.order_by(debts::Column::UpdatedAt, order_direction),
            _ => query.order_by(debts::Column::CreatedAt, order_direction),
        };

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let items = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(Self::to_dto)
            .collect::<Vec<_>>();

        Ok((items, total_items, total_pages))
    }

    pub async fn list_payments(
        db: &DatabaseConnection,
        debt_id: i32,
        page: usize,
        page_size: usize,
    ) -> Result<(Vec<dto_debt::DebtPayment>, usize, usize), String> {
        let page_size = page_size.clamp(1, 100) as u64;
        let current_page = page.max(1);

        let paginator = debt_payments::Entity::find()
            .filter(debt_payments::Column::DebtId.eq(debt_id))
            .order_by_asc(debt_payments::Column::PaidAt)
            .paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;

        let items = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(Self::payment_to_dto)
            .collect::<Vec<_>>();

        Ok((items, total_items, total_pages))
    }

    // ==================== UPDATE ====================

    pub async fn update_debt(
        db: &DatabaseConnection,
        existing: debts::Model,
        payload: &dto_debt::UpdateDebtDto,
    ) -> Result<dto_debt::Debt, String> {
        let mut active: debts::ActiveModel = existing.into();

        if let Some(due_date) = payload.due_date {
            active.due_date = ActiveValue::Set(Some(due_date));
        }
        if let Some(count) = payload.installment_count {
            active.installment_count = ActiveValue::Set(Some(count));
        }
        if let Some(amount) = payload.installment_amount {
            active.installment_amount = ActiveValue::Set(Some(amount.round_dp(2)));
        }
        if let Some(note) = payload.note.as_ref() {
            active.note = ActiveValue::Set(Some(note.clone()));
        }
        if let Some(status) = payload.status.as_ref() {
            active.status = ActiveValue::Set(status.trim().to_uppercase());
        }

        active.updated_at = ActiveValue::Set(Utc::now().fixed_offset());

        let updated = active.update(db).await.map_err(|e| e.to_string())?;
        Ok(Self::to_dto(updated))
    }

    // ==================== DELETE ====================

    pub async fn delete_debt(db: &DatabaseConnection, id: i32) -> Result<u64, String> {
        let result = debts::Entity::delete_by_id(id)
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(result.rows_affected)
    }

    pub async fn count_payments(db: &DatabaseConnection, debt_id: i32) -> Result<u64, String> {
        debt_payments::Entity::find()
            .filter(debt_payments::Column::DebtId.eq(debt_id))
            .count(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== RECORD PAYMENT ====================

    /// Mencatat pembayaran/cicilan. Hutang dikunci (`SELECT ... FOR UPDATE`)
    /// supaya dua pembayaran bersamaan tidak membuat sisa hutang negatif.
    pub async fn record_payment(
        db: &DatabaseConnection,
        debt_id: i32,
        payload: &dto_debt::CreateDebtPaymentDto,
        created_by: i32,
    ) -> Result<(dto_debt::DebtPayment, dto_debt::Debt), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let now = Utc::now();

        let debt = debts::Entity::find_by_id(debt_id)
            .lock_exclusive()
            .one(&txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Debt not found".to_string())?;

        if debt.status.eq_ignore_ascii_case("CANCELLED") {
            return Err("Debt is cancelled".to_string());
        }
        if debt.status.eq_ignore_ascii_case("PAID") || debt.remaining_amount <= Decimal::ZERO {
            return Err("Debt is already paid".to_string());
        }

        let amount = payload.amount.round_dp(2);
        if amount <= Decimal::ZERO {
            return Err("Payment amount must be greater than 0".to_string());
        }
        if amount > debt.remaining_amount {
            return Err(format!(
                "Payment amount exceeds the remaining debt ({})",
                debt.remaining_amount
            ));
        }

        let paid_at = payload
            .paid_at
            .map(|v| v.fixed_offset())
            .unwrap_or_else(|| now.fixed_offset());

        let payment = debt_payments::ActiveModel {
            id: ActiveValue::NotSet,
            debt_id: ActiveValue::Set(debt.id),
            store_id: ActiveValue::Set(debt.store_id),
            amount: ActiveValue::Set(amount),
            payment_method_id: ActiveValue::Set(
                payload
                    .payment_method_id
                    .clone()
                    .unwrap_or_else(|| "CASH".to_string()),
            ),
            reference_number: ActiveValue::Set(payload.reference_number.clone()),
            note: ActiveValue::Set(payload.note.clone()),
            paid_at: ActiveValue::Set(paid_at),
            created_by: ActiveValue::Set(created_by),
            created_at: ActiveValue::Set(now.fixed_offset()),
        };
        let saved_payment = payment.insert(&txn).await.map_err(|e| e.to_string())?;

        let new_paid = (debt.paid_amount + amount).round_dp(2);
        let new_remaining = (debt.principal_amount - new_paid).round_dp(2);
        let new_status = status_for(new_remaining, new_paid);

        let mut active: debts::ActiveModel = debt.into();
        active.paid_amount = ActiveValue::Set(new_paid);
        active.remaining_amount = ActiveValue::Set(new_remaining);
        active.status = ActiveValue::Set(new_status.to_string());
        active.updated_at = ActiveValue::Set(now.fixed_offset());
        let updated = active.update(&txn).await.map_err(|e| e.to_string())?;

        // Sinkronkan order & baris pembayaran yang tertaut ke hutang ini.
        // Tanpa ini halaman Pesanan tetap menampilkan "Belum dibayar"
        // walaupun hutangnya sudah lunas lewat cicilan.
        Self::sync_order_payment(&txn, &updated, new_paid, new_status, paid_at, now).await?;

        txn.commit().await.map_err(|e| e.to_string())?;

        Ok((Self::payment_to_dto(saved_payment), Self::to_dto(updated)))
    }

    // ==================== SYNC ORDER ====================

    /// Menyalin status pelunasan hutang ke order & baris `payments` yang
    /// tertaut, supaya halaman Pesanan ikut berubah saat kasbon dicicil
    /// maupun sudah lunas.
    async fn sync_order_payment(
        txn: &DatabaseTransaction,
        debt: &debts::Model,
        paid_total: Decimal,
        debt_status: &str,
        paid_at: chrono::DateTime<chrono::FixedOffset>,
        now: chrono::DateTime<Utc>,
    ) -> Result<(), String> {
        let Some(order_id) = debt.order_id else {
            return Ok(());
        };

        let Some(order) = orders::Entity::find_by_id(order_id)
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };

        let is_paid = debt_status == "PAID";
        let cancelled = order.status.eq_ignore_ascii_case("CANCELLED");
        if cancelled {
            return Ok(());
        }

        let mut order_active: orders::ActiveModel = order.into();
        order_active.updated_at = ActiveValue::Set(Some(now.fixed_offset()));
        order_active.payment_status = ActiveValue::Set(if is_paid {
            "PAID".to_string()
        } else {
            "PENDING".to_string()
        });
        if is_paid {
            order_active.status = ActiveValue::Set("COMPLETED".to_string());
        }
        order_active.update(txn).await.map_err(|e| e.to_string())?;

        let payment_rows = payments::Entity::find()
            .filter(payments::Column::OrderId.eq(order_id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;

        for row in payment_rows {
            let mut payment_active: payments::ActiveModel = row.into();
            payment_active.paid_amount = ActiveValue::Set(Some(paid_total));
            payment_active.status = ActiveValue::Set(if is_paid {
                "PAID".to_string()
            } else {
                "PENDING".to_string()
            });
            payment_active.updated_at = ActiveValue::Set(Some(now.fixed_offset()));
            if is_paid {
                payment_active.paid_at = ActiveValue::Set(Some(paid_at));
                payment_active.change_amount = ActiveValue::Set(Some(Decimal::ZERO));
            }
            payment_active
                .update(txn)
                .await
                .map_err(|e| e.to_string())?;
        }

        Ok(())
    }

    // ==================== SUMMARY ====================

    pub async fn summary(
        db: &DatabaseConnection,
        allowed_store_ids: Option<&[i32]>,
        store_id: Option<i32>,
    ) -> Result<dto_debt::DebtSummary, String> {
        let mut query = debts::Entity::find().select_only().columns([
            debts::Column::PrincipalAmount,
            debts::Column::PaidAmount,
            debts::Column::RemainingAmount,
            debts::Column::Status,
            debts::Column::DueDate,
        ]);

        if let Some(ids) = allowed_store_ids {
            query = query.filter(debts::Column::StoreId.is_in(ids.to_vec()));
        }
        if let Some(store_id) = store_id {
            query = query.filter(debts::Column::StoreId.eq(store_id));
        }

        let rows = query
            .into_tuple::<(Decimal, Decimal, Decimal, String, Option<NaiveDate>)>()
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(
                |(principal, paid, remaining, status, due_date)| SummaryRow {
                    principal,
                    paid,
                    remaining,
                    status,
                    due_date,
                },
            )
            .collect::<Vec<_>>();

        let today = Utc::now().date_naive();
        let mut summary = dto_debt::DebtSummary {
            total_debts: rows.len() as i64,
            total_principal: Decimal::ZERO,
            total_paid: Decimal::ZERO,
            total_remaining: Decimal::ZERO,
            unpaid_count: 0,
            partial_count: 0,
            paid_count: 0,
            cancelled_count: 0,
            overdue_count: 0,
        };

        for row in rows {
            // Hutang batal tidak dihitung sebagai piutang aktif.
            if !row.status.eq_ignore_ascii_case("CANCELLED") {
                summary.total_principal += row.principal;
                summary.total_paid += row.paid;
                summary.total_remaining += row.remaining;
            }

            if row.status.eq_ignore_ascii_case("UNPAID") {
                summary.unpaid_count += 1;
            } else if row.status.eq_ignore_ascii_case("PARTIAL") {
                summary.partial_count += 1;
            } else if row.status.eq_ignore_ascii_case("PAID") {
                summary.paid_count += 1;
            } else if row.status.eq_ignore_ascii_case("CANCELLED") {
                summary.cancelled_count += 1;
            }

            let active = row.status.eq_ignore_ascii_case("UNPAID")
                || row.status.eq_ignore_ascii_case("PARTIAL");
            if active && row.due_date.is_some_and(|due| due < today) {
                summary.overdue_count += 1;
            }
        }

        Ok(summary)
    }

    // ==================== HELPERS ====================

    /// Pelanggan milik toko tertentu.
    pub async fn find_customer(
        db: &DatabaseConnection,
        customer_id: i32,
        store_id: i32,
    ) -> Result<Option<customers::Model>, String> {
        customers::Entity::find_by_id(customer_id)
            .filter(customers::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    /// Order yang berada di toko tertentu.
    pub async fn find_order(
        db: &DatabaseConnection,
        order_id: i32,
        store_id: i32,
    ) -> Result<Option<orders::Model>, String> {
        orders::Entity::find_by_id(order_id)
            .filter(orders::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    fn to_dto(debt: debts::Model) -> dto_debt::Debt {
        dto_debt::Debt {
            id: debt.id,
            store_id: debt.store_id,
            owner_id: debt.owner_id,
            customer_id: debt.customer_id,
            customer_name: debt.customer_name,
            customer_phone: debt.customer_phone,
            order_id: debt.order_id,
            debt_number: debt.debt_number,
            principal_amount: debt.principal_amount,
            paid_amount: debt.paid_amount,
            remaining_amount: debt.remaining_amount,
            status: debt.status,
            due_date: debt.due_date.map(|d| d.to_string()),
            installment_count: debt.installment_count,
            installment_amount: debt.installment_amount,
            note: debt.note,
            created_by: debt.created_by,
            created_at: Some(debt.created_at.to_rfc3339()),
            updated_at: Some(debt.updated_at.to_rfc3339()),
        }
    }

    fn payment_to_dto(payment: debt_payments::Model) -> dto_debt::DebtPayment {
        dto_debt::DebtPayment {
            id: payment.id,
            debt_id: payment.debt_id,
            store_id: payment.store_id,
            amount: payment.amount,
            payment_method_id: payment.payment_method_id,
            reference_number: payment.reference_number,
            note: payment.note,
            paid_at: Some(payment.paid_at.to_rfc3339()),
            created_by: payment.created_by,
            created_at: Some(payment.created_at.to_rfc3339()),
        }
    }
}

/// Status hutang berdasarkan sisa dan total yang sudah dibayar.
fn status_for(remaining: Decimal, paid: Decimal) -> &'static str {
    if remaining <= Decimal::ZERO {
        "PAID"
    } else if paid > Decimal::ZERO {
        "PARTIAL"
    } else {
        "UNPAID"
    }
}

fn is_overdue(debt: &dto_debt::Debt) -> bool {
    let active =
        debt.status.eq_ignore_ascii_case("UNPAID") || debt.status.eq_ignore_ascii_case("PARTIAL");
    match &debt.due_date {
        Some(due) => {
            let today = Utc::now().date_naive().to_string();
            active && due.as_str() < today.as_str()
        }
        None => false,
    }
}

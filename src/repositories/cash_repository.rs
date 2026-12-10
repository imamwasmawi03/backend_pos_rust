use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{NaiveDate, TimeZone, Utc};
use rust_decimal::Decimal;
use sea_orm::{
    sea_query::OnConflict, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection,
    DatabaseTransaction, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Select,
    TransactionTrait,
};

use entity::{cash_registers, cash_sessions, cash_transactions, stores, users};

use crate::dtos::dto_cash;
use crate::dtos::dto_category::PaginationMeta;

const OPEN_SESSION_EXISTS: &str = "OPEN_SESSION_EXISTS";
const SESSION_CLOSED: &str = "SESSION_CLOSED";
const SESSION_NOT_FOUND: &str = "SESSION_NOT_FOUND";

/// Total kas yang dihitung dari transaksi pada satu sesi.
#[derive(Debug, Clone, Copy, Default)]
struct SessionTotals {
    cash_sales: Decimal,
    cash_in: Decimal,
    cash_out: Decimal,
    expense: Decimal,
    refund: Decimal,
    transaction_count: i64,
}

impl SessionTotals {
    fn expected(&self, opening_cash: Decimal) -> Decimal {
        opening_cash + self.cash_sales + self.cash_in - self.cash_out - self.expense - self.refund
    }
}

pub struct CashRepository;

impl CashRepository {
    // ==================== CASH REGISTER ====================

    /// Ambil register milik toko, buat otomatis bila belum ada.
    pub async fn ensure_register(
        txn: &DatabaseTransaction,
        store_id: i32,
    ) -> Result<cash_registers::Model, String> {
        if let Some(register) = cash_registers::Entity::find()
            .filter(cash_registers::Column::StoreId.eq(store_id))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(register);
        }

        let now = Utc::now().fixed_offset();
        // Dua kasir bisa membuka sesi bersamaan saat register belum ada.
        // `ON CONFLICT DO NOTHING` mencegah error unique di tengah transaksi;
        // setelah itu register dibaca ulang.
        cash_registers::Entity::insert(cash_registers::ActiveModel {
            store_id: ActiveValue::Set(store_id),
            name: ActiveValue::Set("Cash Register".to_string()),
            is_active: ActiveValue::Set(true),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::column(cash_registers::Column::StoreId)
                .do_nothing()
                .to_owned(),
        )
        .exec(txn)
        .await
        .map_err(|e| e.to_string())?;

        cash_registers::Entity::find()
            .filter(cash_registers::Column::StoreId.eq(store_id))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Failed to ensure cash register".to_string())
    }

    pub async fn list_registers(
        db: &DatabaseConnection,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<Vec<dto_cash::CashRegister>, String> {
        let mut query = cash_registers::Entity::find();

        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            query = query.filter(cash_registers::Column::StoreId.is_in(ids.to_vec()));
        }

        let models = query
            .order_by_asc(cash_registers::Column::StoreId)
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(models.into_iter().map(Self::register_to_dto).collect())
    }

    // ==================== OPEN / CLOSE ====================

    pub async fn find_open_session(
        db: &DatabaseConnection,
        store_id: i32,
        cashier_id: i32,
    ) -> Result<Option<cash_sessions::Model>, String> {
        cash_sessions::Entity::find()
            .filter(cash_sessions::Column::StoreId.eq(store_id))
            .filter(cash_sessions::Column::CashierId.eq(cashier_id))
            .filter(cash_sessions::Column::Status.eq("OPEN"))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn open_session(
        db: &DatabaseConnection,
        store_id: i32,
        cashier_id: i32,
        opening_cash: Decimal,
        notes: Option<&str>,
    ) -> Result<dto_cash::CashSession, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let model = Self::open_session_txn(&txn, store_id, cashier_id, opening_cash, notes).await?;

        txn.commit().await.map_err(|e| e.to_string())?;
        let cashier_name = Self::user_name(db, model.cashier_id).await?;
        Ok(Self::session_to_dto(model, cashier_name, 0))
    }

    /// Versi transaksi dari [`Self::open_session`]. Dipakai modul lain
    /// (mis. approval retur) yang perlu membuka sesi kas dalam transaksi yang
    /// sudah berjalan. Pemanggil bertanggung jawab commit/rollback.
    pub async fn open_session_txn(
        txn: &DatabaseTransaction,
        store_id: i32,
        cashier_id: i32,
        opening_cash: Decimal,
        notes: Option<&str>,
    ) -> Result<cash_sessions::Model, String> {
        let existing = cash_sessions::Entity::find()
            .filter(cash_sessions::Column::StoreId.eq(store_id))
            .filter(cash_sessions::Column::CashierId.eq(cashier_id))
            .filter(cash_sessions::Column::Status.eq("OPEN"))
            .one(txn)
            .await
            .map_err(|e| e.to_string())?;

        if existing.is_some() {
            return Err(OPEN_SESSION_EXISTS.to_string());
        }

        let register = Self::ensure_register(txn, store_id).await?;

        let now = Utc::now().fixed_offset();
        let model = cash_sessions::ActiveModel {
            store_id: ActiveValue::Set(store_id),
            cash_register_id: ActiveValue::Set(register.id),
            cashier_id: ActiveValue::Set(cashier_id),
            status: ActiveValue::Set("OPEN".to_string()),
            opening_cash: ActiveValue::Set(opening_cash),
            total_cash_sales: ActiveValue::Set(Decimal::ZERO),
            total_cash_in: ActiveValue::Set(Decimal::ZERO),
            total_cash_out: ActiveValue::Set(Decimal::ZERO),
            total_expense: ActiveValue::Set(Decimal::ZERO),
            total_refund: ActiveValue::Set(Decimal::ZERO),
            expected_cash: ActiveValue::Set(None),
            actual_cash: ActiveValue::Set(None),
            cash_difference: ActiveValue::Set(None),
            opened_at: ActiveValue::Set(now),
            closed_at: ActiveValue::Set(None),
            closed_by: ActiveValue::Set(None),
            notes: ActiveValue::Set(Self::clean_notes(notes)),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
            ..Default::default()
        }
        .insert(txn)
        .await;

        match model {
            Ok(model) => Ok(model),
            Err(error) => {
                let message = error.to_string();
                if message.contains("uq_cash_sessions_open_cashier") {
                    Err(OPEN_SESSION_EXISTS.to_string())
                } else {
                    Err(message)
                }
            }
        }
    }

    pub async fn close_session(
        db: &DatabaseConnection,
        session_id: i32,
        actual_cash: Decimal,
        closed_by: i32,
        notes: Option<&str>,
    ) -> Result<dto_cash::CashSession, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let session = cash_sessions::Entity::find_by_id(session_id)
            .lock_exclusive()
            .one(&txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| SESSION_NOT_FOUND.to_string())?;

        if session.status != "OPEN" {
            let _ = txn.rollback().await;
            return Err(SESSION_CLOSED.to_string());
        }

        let totals = Self::compute_totals(&txn, session_id).await?;
        let expected = totals.expected(session.opening_cash);
        let difference = actual_cash - expected;
        let now = Utc::now().fixed_offset();

        let mut active: cash_sessions::ActiveModel = session.into();
        active.status = ActiveValue::Set("CLOSED".to_string());
        active.total_cash_sales = ActiveValue::Set(totals.cash_sales);
        active.total_cash_in = ActiveValue::Set(totals.cash_in);
        active.total_cash_out = ActiveValue::Set(totals.cash_out);
        active.total_expense = ActiveValue::Set(totals.expense);
        active.total_refund = ActiveValue::Set(totals.refund);
        active.expected_cash = ActiveValue::Set(Some(expected));
        active.actual_cash = ActiveValue::Set(Some(actual_cash));
        active.cash_difference = ActiveValue::Set(Some(difference));
        active.closed_at = ActiveValue::Set(Some(now));
        active.closed_by = ActiveValue::Set(Some(closed_by));
        active.updated_at = ActiveValue::Set(now);

        if let Some(note) = Self::clean_notes(notes) {
            active.notes = ActiveValue::Set(Some(note));
        }

        let updated = active.update(&txn).await.map_err(|e| e.to_string())?;
        txn.commit().await.map_err(|e| e.to_string())?;

        let cashier_name = Self::user_name(db, updated.cashier_id).await?;
        Ok(Self::session_to_dto(
            updated,
            cashier_name,
            totals.transaction_count,
        ))
    }

    // ==================== CASH SALE (DARI CHECKOUT) ====================

    /// Catat penjualan tunai ke sesi kas yang sedang terbuka pada transaksi
    /// checkout yang sama. Bila kasir belum membuka sesi, checkout ditolak
    /// agar penjualan tunai tidak pernah lepas dari laporan kas.
    pub async fn record_cash_sale(
        txn: &DatabaseTransaction,
        store_id: i32,
        cashier_id: i32,
        order_id: i32,
        amount: Decimal,
    ) -> Result<(), String> {
        if amount <= Decimal::ZERO {
            return Ok(());
        }

        let session = cash_sessions::Entity::find()
            .filter(cash_sessions::Column::StoreId.eq(store_id))
            .filter(cash_sessions::Column::CashierId.eq(cashier_id))
            .filter(cash_sessions::Column::Status.eq("OPEN"))
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| {
                "Open cash session required before processing a cash payment".to_string()
            })?;

        let now = Utc::now().fixed_offset();

        cash_transactions::ActiveModel {
            session_id: ActiveValue::Set(session.id),
            store_id: ActiveValue::Set(store_id),
            transaction_type: ActiveValue::Set("CASH_SALE".to_string()),
            amount: ActiveValue::Set(amount),
            description: ActiveValue::Set(Some(format!("Cash sale for order #{}", order_id))),
            reference_type: ActiveValue::Set(Some("ORDER".to_string())),
            reference_id: ActiveValue::Set(Some(order_id)),
            created_by: ActiveValue::Set(cashier_id),
            created_at: ActiveValue::Set(now),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|e| e.to_string())?;

        let mut active: cash_sessions::ActiveModel = session.into();
        active.total_cash_sales = ActiveValue::Set(active.total_cash_sales.unwrap() + amount);
        active.updated_at = ActiveValue::Set(now);
        active.update(txn).await.map_err(|e| e.to_string())?;

        Ok(())
    }

    // ==================== REFUND (DARI RETUR) ====================

    /// Catat refund tunai (`REFUND`, uang keluar dari laci) pada transaksi
    /// yang sama dengan approval retur.
    ///
    /// Bila kasir masih punya sesi terbuka di toko ini, refund dicatat di
    /// sesi tersebut. Bila sesi sudah ditutup, dibuat sesi baru milik kasir
    /// agar pengeluaran kas tidak lepas dari laporan.
    pub async fn record_refund(
        txn: &DatabaseTransaction,
        store_id: i32,
        cashier_id: i32,
        amount: Decimal,
        return_id: i32,
        return_number: &str,
        requested_session_id: Option<i32>,
    ) -> Result<(i32, i32), String> {
        if amount <= Decimal::ZERO {
            return Err("Refund amount must be greater than 0".to_string());
        }

        let now = Utc::now().fixed_offset();

        // Sesi yang disebutkan hanya dipakai bila memang milik kasir, dari
        // toko ini, dan masih terbuka.
        let requested = match requested_session_id {
            Some(session_id) => cash_sessions::Entity::find_by_id(session_id)
                .lock_exclusive()
                .one(txn)
                .await
                .map_err(|e| e.to_string())?,
            None => None,
        };

        let requested = requested.filter(|session| {
            session.store_id == store_id
                && session.cashier_id == cashier_id
                && session.status == "OPEN"
        });

        let session = match requested {
            Some(session) => session,
            None => {
                let open = cash_sessions::Entity::find()
                    .filter(cash_sessions::Column::StoreId.eq(store_id))
                    .filter(cash_sessions::Column::CashierId.eq(cashier_id))
                    .filter(cash_sessions::Column::Status.eq("OPEN"))
                    .lock_exclusive()
                    .one(txn)
                    .await
                    .map_err(|e| e.to_string())?;

                match open {
                    Some(session) => session,
                    None => {
                        // Sesi kasir sudah ditutup: buka sesi penyesuaian baru
                        // tanpa saldo awal agar refund tercatat di laporan.
                        Self::open_session_txn(
                            txn,
                            store_id,
                            cashier_id,
                            Decimal::ZERO,
                            Some(&format!("Adjustment session for refund {}", return_number)),
                        )
                        .await?
                    }
                }
            }
        };

        let transaction = cash_transactions::ActiveModel {
            session_id: ActiveValue::Set(session.id),
            store_id: ActiveValue::Set(store_id),
            transaction_type: ActiveValue::Set("REFUND".to_string()),
            amount: ActiveValue::Set(amount),
            description: ActiveValue::Set(Some(format!(
                "Cash refund for return {}",
                return_number
            ))),
            reference_type: ActiveValue::Set(Some("RETURN".to_string())),
            reference_id: ActiveValue::Set(Some(return_id)),
            created_by: ActiveValue::Set(cashier_id),
            created_at: ActiveValue::Set(now),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|e| e.to_string())?;

        let mut active: cash_sessions::ActiveModel = session.into();
        active.total_refund = ActiveValue::Set(active.total_refund.unwrap() + amount);
        active.updated_at = ActiveValue::Set(now);
        active.update(txn).await.map_err(|e| e.to_string())?;

        Ok((transaction.id, transaction.session_id))
    }

    // ==================== CASH TRANSACTION ====================

    pub async fn create_transaction(
        db: &DatabaseConnection,
        payload: &dto_cash::CreateCashTransactionDto,
        created_by: i32,
    ) -> Result<dto_cash::CashTransaction, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let session = cash_sessions::Entity::find_by_id(payload.session_id)
            .lock_exclusive()
            .one(&txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| SESSION_NOT_FOUND.to_string())?;

        if session.status != "OPEN" {
            let _ = txn.rollback().await;
            return Err(SESSION_CLOSED.to_string());
        }

        let transaction_type = payload.transaction_type.trim().to_uppercase();
        let now = Utc::now().fixed_offset();

        let model = cash_transactions::ActiveModel {
            session_id: ActiveValue::Set(session.id),
            store_id: ActiveValue::Set(session.store_id),
            transaction_type: ActiveValue::Set(transaction_type.clone()),
            amount: ActiveValue::Set(payload.amount),
            description: ActiveValue::Set(Self::clean_notes(payload.description.as_deref())),
            reference_type: ActiveValue::Set(
                payload
                    .reference_type
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(|v| v.to_uppercase()),
            ),
            reference_id: ActiveValue::Set(payload.reference_id),
            created_by: ActiveValue::Set(created_by),
            created_at: ActiveValue::Set(now),
            ..Default::default()
        }
        .insert(&txn)
        .await
        .map_err(|e| e.to_string())?;

        let mut active: cash_sessions::ActiveModel = session.into();
        match transaction_type.as_str() {
            "CASH_IN" => {
                active.total_cash_in =
                    ActiveValue::Set(active.total_cash_in.unwrap() + payload.amount)
            }
            "CASH_OUT" => {
                active.total_cash_out =
                    ActiveValue::Set(active.total_cash_out.unwrap() + payload.amount)
            }
            "EXPENSE" => {
                active.total_expense =
                    ActiveValue::Set(active.total_expense.unwrap() + payload.amount)
            }
            "REFUND" => {
                active.total_refund =
                    ActiveValue::Set(active.total_refund.unwrap() + payload.amount)
            }
            _ => {}
        }
        active.updated_at = ActiveValue::Set(now);
        active.update(&txn).await.map_err(|e| e.to_string())?;

        txn.commit().await.map_err(|e| e.to_string())?;

        let creator_name = Self::user_name(db, created_by).await?;
        Ok(Self::transaction_to_dto(model, creator_name))
    }

    // ==================== GET SESSION ====================

    pub async fn get_session(
        db: &DatabaseConnection,
        session_id: i32,
    ) -> Result<Option<dto_cash::CashSession>, String> {
        let model = cash_sessions::Entity::find_by_id(session_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        match model {
            None => Ok(None),
            Some(model) => {
                let cashier_name = Self::user_name(db, model.cashier_id).await?;
                let count = Self::count_transactions(db, model.id).await?;
                Ok(Some(Self::session_to_dto(model, cashier_name, count)))
            }
        }
    }

    pub async fn get_active_session(
        db: &DatabaseConnection,
        store_id: i32,
        cashier_id: i32,
    ) -> Result<Option<dto_cash::CashSession>, String> {
        let model = Self::find_open_session(db, store_id, cashier_id).await?;

        match model {
            None => Ok(None),
            Some(model) => {
                let cashier_name = Self::user_name(db, model.cashier_id).await?;
                let count = Self::count_transactions(db, model.id).await?;
                Ok(Some(Self::session_to_dto(model, cashier_name, count)))
            }
        }
    }

    // ==================== LIST SESSIONS ====================

    pub async fn list_sessions(
        db: &DatabaseConnection,
        params: &dto_cash::SessionQueryParams,
        allowed_store_ids: Option<&[i32]>,
        only_cashier_id: Option<i32>,
    ) -> Result<(Vec<dto_cash::CashSession>, PaginationMeta), String> {
        let mut query = Self::apply_session_filters(
            cash_sessions::Entity::find(),
            params,
            allowed_store_ids,
            only_cashier_id,
        );

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "status" => query.order_by(cash_sessions::Column::Status, direction),
            "opening_cash" => query.order_by(cash_sessions::Column::OpeningCash, direction),
            "expected_cash" => query.order_by(cash_sessions::Column::ExpectedCash, direction),
            "actual_cash" => query.order_by(cash_sessions::Column::ActualCash, direction),
            "cash_difference" => query.order_by(cash_sessions::Column::CashDifference, direction),
            "closed_at" => query.order_by(cash_sessions::Column::ClosedAt, direction),
            "created_at" => query.order_by(cash_sessions::Column::CreatedAt, direction),
            "opened_at" => query.order_by(cash_sessions::Column::OpenedAt, direction),
            _ => query
                .order_by(cash_sessions::Column::OpenedAt, sea_orm::Order::Desc)
                .order_by(cash_sessions::Column::Id, sea_orm::Order::Desc),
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

        let cashier_ids: Vec<i32> = models.iter().map(|m| m.cashier_id).collect();
        let names = Self::user_names(db, &cashier_ids).await?;

        let mut data = Vec::with_capacity(models.len());
        for model in models {
            let count = Self::count_transactions(db, model.id).await?;
            let name = names.get(&model.cashier_id).cloned();
            data.push(Self::session_to_dto(model, name, count));
        }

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

    // ==================== LIST TRANSACTIONS ====================

    pub async fn list_transactions(
        db: &DatabaseConnection,
        params: &dto_cash::TransactionQueryParams,
        allowed_store_ids: Option<&[i32]>,
        only_cashier_id: Option<i32>,
    ) -> Result<(Vec<dto_cash::CashTransaction>, PaginationMeta), String> {
        let mut query = cash_transactions::Entity::find();

        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                return Ok((
                    Vec::new(),
                    PaginationMeta {
                        current_page: params.page.max(1),
                        page_size: params.page_size.clamp(1, 100),
                        total_items: 0,
                        total_pages: 0,
                    },
                ));
            }
            query = query.filter(cash_transactions::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(session_id) = params.session_id {
            query = query.filter(cash_transactions::Column::SessionId.eq(session_id));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(cash_transactions::Column::StoreId.eq(store_id));
        }

        if let Some(transaction_type) = &params.transaction_type {
            let transaction_type = transaction_type.trim().to_uppercase();
            if !transaction_type.is_empty() {
                query =
                    query.filter(cash_transactions::Column::TransactionType.eq(transaction_type));
            }
        }

        if let Some(start) = params.start_date {
            query =
                query.filter(cash_transactions::Column::CreatedAt.gte(Self::start_of_day(start)));
        }

        if let Some(end) = params.end_date {
            query = query.filter(
                cash_transactions::Column::CreatedAt
                    .lt(Self::start_of_day(end.succ_opt().unwrap_or(end))),
            );
        }

        // Kasir hanya melihat transaksi pada sesinya sendiri.
        if let Some(cashier_id) = only_cashier_id {
            let session_ids: Vec<i32> = cash_sessions::Entity::find()
                .select_only()
                .column(cash_sessions::Column::Id)
                .filter(cash_sessions::Column::CashierId.eq(cashier_id))
                .into_tuple()
                .all(db)
                .await
                .map_err(|e| e.to_string())?;

            if session_ids.is_empty() {
                return Ok((
                    Vec::new(),
                    PaginationMeta {
                        current_page: params.page.max(1),
                        page_size: params.page_size.clamp(1, 100),
                        total_items: 0,
                        total_pages: 0,
                    },
                ));
            }

            query = query.filter(cash_transactions::Column::SessionId.is_in(session_ids));
        }

        query = query
            .order_by(cash_transactions::Column::CreatedAt, sea_orm::Order::Desc)
            .order_by(cash_transactions::Column::Id, sea_orm::Order::Desc);

        let page_size = params.page_size.clamp(1, 100) as u64;
        let current_page = params.page.max(1);
        let paginator = query.paginate(db, page_size);

        let total_items = paginator.num_items().await.map_err(|e| e.to_string())? as usize;
        let total_pages = paginator.num_pages().await.map_err(|e| e.to_string())? as usize;
        let models = paginator
            .fetch_page((current_page - 1) as u64)
            .await
            .map_err(|e| e.to_string())?;

        let creator_ids: Vec<i32> = models.iter().map(|m| m.created_by).collect();
        let names = Self::user_names(db, &creator_ids).await?;

        let data = models
            .into_iter()
            .map(|model| {
                let name = names.get(&model.created_by).cloned();
                Self::transaction_to_dto(model, name)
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

    // ==================== SESSION REPORT ====================

    pub async fn session_report(
        db: &DatabaseConnection,
        session_id: i32,
    ) -> Result<Option<dto_cash::CashSessionReport>, String> {
        let session = cash_sessions::Entity::find_by_id(session_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        let Some(session) = session else {
            return Ok(None);
        };

        let models = cash_transactions::Entity::find()
            .filter(cash_transactions::Column::SessionId.eq(session_id))
            .order_by_asc(cash_transactions::Column::CreatedAt)
            .order_by_asc(cash_transactions::Column::Id)
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let totals = Self::totals_from_models(&models);
        let expected = session
            .expected_cash
            .unwrap_or_else(|| totals.expected(session.opening_cash));

        let creator_ids: Vec<i32> = models.iter().map(|m| m.created_by).collect();
        let names = Self::user_names(db, &creator_ids).await?;
        let transactions = models
            .into_iter()
            .map(|model| {
                let name = names.get(&model.created_by).cloned();
                Self::transaction_to_dto(model, name)
            })
            .collect();

        let cashier_name = Self::user_name(db, session.cashier_id).await?;

        Ok(Some(dto_cash::CashSessionReport {
            session_id: session.id,
            store_id: session.store_id,
            cashier_id: session.cashier_id,
            cashier_name,
            status: session.status,
            opened_at: session.opened_at.to_rfc3339(),
            closed_at: session.closed_at.map(|v| v.to_rfc3339()),
            opening_cash: session.opening_cash,
            cash_sales: totals.cash_sales,
            cash_in: totals.cash_in,
            cash_out: totals.cash_out,
            expense: totals.expense,
            refund: totals.refund,
            expected_cash: expected,
            actual_cash: session.actual_cash,
            cash_difference: session.cash_difference,
            transaction_count: totals.transaction_count,
            transactions,
        }))
    }

    // ==================== STORE / OWNER REPORT ====================

    pub async fn store_report(
        db: &DatabaseConnection,
        params: &dto_cash::ReportQueryParams,
        allowed_store_ids: Option<&[i32]>,
        only_cashier_id: Option<i32>,
    ) -> Result<dto_cash::StoreCashReport, String> {
        let mut query = cash_sessions::Entity::find();

        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                return Ok(dto_cash::StoreCashReport {
                    totals: Self::empty_totals(),
                    by_store: Vec::new(),
                });
            }
            query = query.filter(cash_sessions::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(cash_sessions::Column::StoreId.eq(store_id));
        }

        if let Some(cashier_id) = only_cashier_id {
            query = query.filter(cash_sessions::Column::CashierId.eq(cashier_id));
        }

        if let Some(start) = params.start_date {
            query = query.filter(cash_sessions::Column::OpenedAt.gte(Self::start_of_day(start)));
        }

        if let Some(end) = params.end_date {
            query = query.filter(
                cash_sessions::Column::OpenedAt
                    .lt(Self::start_of_day(end.succ_opt().unwrap_or(end))),
            );
        }

        let sessions = query
            .order_by_asc(cash_sessions::Column::StoreId)
            .order_by_asc(cash_sessions::Column::OpenedAt)
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        let store_ids: Vec<i32> = sessions
            .iter()
            .map(|s| s.store_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let store_names: HashMap<i32, String> = stores::Entity::find()
            .filter(stores::Column::Id.is_in(store_ids))
            .all(db)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|s| (s.id, s.name_store))
            .collect();

        let mut totals = Self::empty_totals();
        let mut by_store: BTreeMap<i32, dto_cash::StoreCashReportRow> = BTreeMap::new();

        for session in sessions {
            let expected = session.expected_cash.unwrap_or_else(|| {
                session.opening_cash + session.total_cash_sales + session.total_cash_in
                    - session.total_cash_out
                    - session.total_expense
                    - session.total_refund
            });
            let actual = session.actual_cash.unwrap_or(Decimal::ZERO);
            let difference = session.cash_difference.unwrap_or(Decimal::ZERO);

            Self::accumulate_totals(
                &mut totals,
                session.opening_cash,
                session.total_cash_sales,
                session.total_cash_in,
                session.total_cash_out,
                session.total_expense,
                session.total_refund,
                expected,
                actual,
                difference,
            );

            let row =
                by_store
                    .entry(session.store_id)
                    .or_insert_with(|| dto_cash::StoreCashReportRow {
                        store_id: session.store_id,
                        store_name: store_names
                            .get(&session.store_id)
                            .cloned()
                            .unwrap_or_else(|| format!("Store #{}", session.store_id)),
                        session_count: 0,
                        opening_cash: Decimal::ZERO,
                        cash_sales: Decimal::ZERO,
                        cash_in: Decimal::ZERO,
                        cash_out: Decimal::ZERO,
                        expense: Decimal::ZERO,
                        refund: Decimal::ZERO,
                        expected_cash: Decimal::ZERO,
                        actual_cash: Decimal::ZERO,
                        cash_difference: Decimal::ZERO,
                    });

            row.session_count += 1;
            row.opening_cash += session.opening_cash;
            row.cash_sales += session.total_cash_sales;
            row.cash_in += session.total_cash_in;
            row.cash_out += session.total_cash_out;
            row.expense += session.total_expense;
            row.refund += session.total_refund;
            row.expected_cash += expected;
            row.actual_cash += actual;
            row.cash_difference += difference;
        }

        Ok(dto_cash::StoreCashReport {
            totals,
            by_store: by_store.into_values().collect(),
        })
    }

    // ==================== HELPERS ====================

    fn apply_session_filters(
        mut query: Select<cash_sessions::Entity>,
        params: &dto_cash::SessionQueryParams,
        allowed_store_ids: Option<&[i32]>,
        only_cashier_id: Option<i32>,
    ) -> Select<cash_sessions::Entity> {
        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                return query.filter(cash_sessions::Column::Id.eq(-1));
            }
            query = query.filter(cash_sessions::Column::StoreId.is_in(ids.to_vec()));
        }

        if let Some(store_id) = params.store_id {
            query = query.filter(cash_sessions::Column::StoreId.eq(store_id));
        }

        // Kasir hanya melihat sesinya sendiri, apa pun filter yang dikirim.
        if let Some(cashier_id) = only_cashier_id {
            query = query.filter(cash_sessions::Column::CashierId.eq(cashier_id));
        } else if let Some(cashier_id) = params.cashier_id {
            query = query.filter(cash_sessions::Column::CashierId.eq(cashier_id));
        }

        if let Some(status) = &params.status {
            let status = status.trim().to_uppercase();
            if !status.is_empty() {
                query = query.filter(cash_sessions::Column::Status.eq(status));
            }
        }

        if let Some(start) = params.start_date {
            query = query.filter(cash_sessions::Column::OpenedAt.gte(Self::start_of_day(start)));
        }

        if let Some(end) = params.end_date {
            query = query.filter(
                cash_sessions::Column::OpenedAt
                    .lt(Self::start_of_day(end.succ_opt().unwrap_or(end))),
            );
        }

        query
    }

    async fn compute_totals(
        txn: &DatabaseTransaction,
        session_id: i32,
    ) -> Result<SessionTotals, String> {
        let models = cash_transactions::Entity::find()
            .filter(cash_transactions::Column::SessionId.eq(session_id))
            .all(txn)
            .await
            .map_err(|e| e.to_string())?;

        Ok(Self::totals_from_models(&models))
    }

    fn totals_from_models(models: &[cash_transactions::Model]) -> SessionTotals {
        let mut totals = SessionTotals::default();

        for model in models {
            totals.transaction_count += 1;
            match model.transaction_type.as_str() {
                "CASH_SALE" => totals.cash_sales += model.amount,
                "CASH_IN" => totals.cash_in += model.amount,
                "CASH_OUT" => totals.cash_out += model.amount,
                "EXPENSE" => totals.expense += model.amount,
                "REFUND" => totals.refund += model.amount,
                _ => {}
            }
        }

        totals
    }

    async fn count_transactions(db: &DatabaseConnection, session_id: i32) -> Result<i64, String> {
        cash_transactions::Entity::find()
            .filter(cash_transactions::Column::SessionId.eq(session_id))
            .count(db)
            .await
            .map(|count| count as i64)
            .map_err(|e| e.to_string())
    }

    async fn user_name(db: &DatabaseConnection, user_id: i32) -> Result<Option<String>, String> {
        let user = users::Entity::find_by_id(user_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(user.map(|u| u.full_name))
    }

    async fn user_names(
        db: &DatabaseConnection,
        user_ids: &[i32],
    ) -> Result<HashMap<i32, String>, String> {
        if user_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let ids: Vec<i32> = user_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let users = users::Entity::find()
            .filter(users::Column::Id.is_in(ids))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(users.into_iter().map(|u| (u.id, u.full_name)).collect())
    }

    fn start_of_day(date: NaiveDate) -> chrono::DateTime<chrono::FixedOffset> {
        let naive = date.and_hms_opt(0, 0, 0).unwrap_or_default();
        Utc.from_utc_datetime(&naive).fixed_offset()
    }

    fn clean_notes(notes: Option<&str>) -> Option<String> {
        notes
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
    }

    fn empty_totals() -> dto_cash::CashReportTotals {
        dto_cash::CashReportTotals {
            session_count: 0,
            opening_cash: Decimal::ZERO,
            cash_sales: Decimal::ZERO,
            cash_in: Decimal::ZERO,
            cash_out: Decimal::ZERO,
            expense: Decimal::ZERO,
            refund: Decimal::ZERO,
            expected_cash: Decimal::ZERO,
            actual_cash: Decimal::ZERO,
            cash_difference: Decimal::ZERO,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn accumulate_totals(
        totals: &mut dto_cash::CashReportTotals,
        opening_cash: Decimal,
        cash_sales: Decimal,
        cash_in: Decimal,
        cash_out: Decimal,
        expense: Decimal,
        refund: Decimal,
        expected_cash: Decimal,
        actual_cash: Decimal,
        cash_difference: Decimal,
    ) {
        totals.session_count += 1;
        totals.opening_cash += opening_cash;
        totals.cash_sales += cash_sales;
        totals.cash_in += cash_in;
        totals.cash_out += cash_out;
        totals.expense += expense;
        totals.refund += refund;
        totals.expected_cash += expected_cash;
        totals.actual_cash += actual_cash;
        totals.cash_difference += cash_difference;
    }

    fn register_to_dto(model: cash_registers::Model) -> dto_cash::CashRegister {
        dto_cash::CashRegister {
            id: model.id,
            store_id: model.store_id,
            name: model.name,
            is_active: model.is_active,
            created_at: Some(model.created_at.to_rfc3339()),
            updated_at: Some(model.updated_at.to_rfc3339()),
        }
    }

    fn session_to_dto(
        model: cash_sessions::Model,
        cashier_name: Option<String>,
        transaction_count: i64,
    ) -> dto_cash::CashSession {
        let expected = model.expected_cash.unwrap_or_else(|| {
            model.opening_cash + model.total_cash_sales + model.total_cash_in
                - model.total_cash_out
                - model.total_expense
                - model.total_refund
        });

        dto_cash::CashSession {
            id: model.id,
            store_id: model.store_id,
            cash_register_id: model.cash_register_id,
            cashier_id: model.cashier_id,
            cashier_name,
            status: model.status,
            opening_cash: model.opening_cash,
            total_cash_sales: model.total_cash_sales,
            total_cash_in: model.total_cash_in,
            total_cash_out: model.total_cash_out,
            total_expense: model.total_expense,
            total_refund: model.total_refund,
            expected_cash: Some(expected),
            actual_cash: model.actual_cash,
            cash_difference: model.cash_difference,
            opened_at: model.opened_at.to_rfc3339(),
            closed_at: model.closed_at.map(|v| v.to_rfc3339()),
            closed_by: model.closed_by,
            notes: model.notes,
            created_at: Some(model.created_at.to_rfc3339()),
            updated_at: Some(model.updated_at.to_rfc3339()),
            transaction_count,
        }
    }

    fn transaction_to_dto(
        model: cash_transactions::Model,
        created_by_name: Option<String>,
    ) -> dto_cash::CashTransaction {
        dto_cash::CashTransaction {
            id: model.id,
            session_id: model.session_id,
            store_id: model.store_id,
            transaction_type: model.transaction_type,
            amount: model.amount,
            description: model.description,
            reference_type: model.reference_type,
            reference_id: model.reference_id,
            created_by: model.created_by,
            created_by_name,
            created_at: Some(model.created_at.to_rfc3339()),
        }
    }
}

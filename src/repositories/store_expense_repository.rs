use std::collections::BTreeMap;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use rust_decimal::Decimal;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, Condition, DatabaseConnection, DatabaseTransaction,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Select, TransactionTrait,
};

use entity::{cash_sessions, cash_transactions, store_expenses};

use crate::dtos::dto_category::PaginationMeta;
use crate::dtos::dto_store_expense;

const CASH_REFERENCE_TYPE: &str = "STORE_EXPENSE";
const CASH_EXPENSE_TYPE: &str = "EXPENSE";

/// Error pada operasi tulis pengeluaran (create/update/delete).
///
/// Dibedakan dari error baca agar service bisa memetakan sesi kas yang tidak
/// valid / sudah ditutup menjadi `400 Bad Request`, bukan `500`.
#[derive(Debug)]
pub enum StoreExpenseWriteError {
    Validation(String),
    NotFound,
    Internal(String),
}

fn internal<E: std::fmt::Display>(err: E) -> StoreExpenseWriteError {
    StoreExpenseWriteError::Internal(err.to_string())
}

pub struct StoreExpenseRepository;

impl StoreExpenseRepository {
    // ==================== CREATE ====================

    pub async fn create(
        db: &DatabaseConnection,
        payload: &dto_store_expense::CreateStoreExpenseDto,
        created_by: i32,
    ) -> Result<dto_store_expense::StoreExpense, StoreExpenseWriteError> {
        let txn = db.begin().await.map_err(internal)?;
        let now = Utc::now().fixed_offset();

        // Kunci & validasi sesi kas lebih dulu supaya sesi yang sudah ditutup
        // tidak sempat membuat baris pengeluaran.
        let session = match payload.cash_session_id {
            Some(session_id) => {
                Some(Self::lock_open_session(&txn, session_id, payload.store_id).await?)
            }
            None => None,
        };

        let model = store_expenses::ActiveModel {
            id: ActiveValue::NotSet,
            store_id: ActiveValue::Set(payload.store_id),
            cash_session_id: ActiveValue::Set(payload.cash_session_id),
            expense_date: ActiveValue::Set(payload.expense_date),
            category: ActiveValue::Set(payload.category.trim().to_string()),
            description: ActiveValue::Set(payload.description.trim().to_string()),
            amount: ActiveValue::Set(payload.amount),
            notes: ActiveValue::Set(Self::clean_notes(payload.notes.as_deref())),
            created_by: ActiveValue::Set(Some(created_by)),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        }
        .insert(&txn)
        .await
        .map_err(internal)?;

        if let Some(session) = session {
            Self::insert_cash_expense(&txn, &model, session.id, created_by, now).await?;
            Self::apply_session_expense(&txn, session.id, model.amount, now).await?;
        }

        txn.commit().await.map_err(internal)?;

        Ok(Self::to_dto(model))
    }

    // ==================== UPDATE ====================

    pub async fn update(
        db: &DatabaseConnection,
        id: i32,
        payload: &dto_store_expense::UpdateStoreExpenseDto,
        created_by: i32,
    ) -> Result<dto_store_expense::StoreExpense, StoreExpenseWriteError> {
        let txn = db.begin().await.map_err(internal)?;
        let now = Utc::now().fixed_offset();

        let existing = store_expenses::Entity::find_by_id(id)
            .lock_exclusive()
            .one(&txn)
            .await
            .map_err(internal)?
            .ok_or(StoreExpenseWriteError::NotFound)?;

        let linked = cash_transactions::Entity::find()
            .filter(cash_transactions::Column::ReferenceType.eq(CASH_REFERENCE_TYPE))
            .filter(cash_transactions::Column::ReferenceId.eq(id))
            .one(&txn)
            .await
            .map_err(internal)?;

        let linked_session_id = linked.as_ref().map(|transaction| transaction.session_id);

        // Sesi lama harus dikunci (dan masih OPEN) sebelum transaksi kasnya
        // dihapus/diubah. Ini mencegah perubahan pada sesi yang sudah ditutup.
        let old_session = match linked_session_id {
            Some(session_id) => {
                Some(Self::lock_open_session(&txn, session_id, existing.store_id).await?)
            }
            None => None,
        };

        let target_session = match payload.cash_session_id {
            Some(session_id) if Some(session_id) == linked_session_id => old_session.clone(),
            Some(session_id) => {
                Some(Self::lock_open_session(&txn, session_id, existing.store_id).await?)
            }
            None => None,
        };

        // Lepas transaksi kas lama (jika ada) sebelum menulis ulang.
        if let (Some(transaction), Some(_session)) = (linked, old_session) {
            cash_transactions::Entity::delete_by_id(transaction.id)
                .exec(&txn)
                .await
                .map_err(internal)?;
            Self::apply_session_expense(&txn, transaction.session_id, -transaction.amount, now)
                .await?;
        }

        let mut model: store_expenses::ActiveModel = existing.into();
        model.cash_session_id = ActiveValue::Set(payload.cash_session_id);
        model.expense_date = ActiveValue::Set(payload.expense_date);
        model.category = ActiveValue::Set(payload.category.trim().to_string());
        model.description = ActiveValue::Set(payload.description.trim().to_string());
        model.amount = ActiveValue::Set(payload.amount);
        model.notes = ActiveValue::Set(Self::clean_notes(payload.notes.as_deref()));
        model.updated_at = ActiveValue::Set(now);

        let updated = model.update(&txn).await.map_err(internal)?;

        if let Some(session) = target_session {
            Self::insert_cash_expense(&txn, &updated, session.id, created_by, now).await?;
            Self::apply_session_expense(&txn, session.id, updated.amount, now).await?;
        }

        txn.commit().await.map_err(internal)?;

        Ok(Self::to_dto(updated))
    }

    // ==================== DELETE ====================

    pub async fn delete(db: &DatabaseConnection, id: i32) -> Result<u64, StoreExpenseWriteError> {
        let txn = db.begin().await.map_err(internal)?;
        let now = Utc::now().fixed_offset();

        let existing = store_expenses::Entity::find_by_id(id)
            .lock_exclusive()
            .one(&txn)
            .await
            .map_err(internal)?
            .ok_or(StoreExpenseWriteError::NotFound)?;

        let linked = cash_transactions::Entity::find()
            .filter(cash_transactions::Column::ReferenceType.eq(CASH_REFERENCE_TYPE))
            .filter(cash_transactions::Column::ReferenceId.eq(id))
            .one(&txn)
            .await
            .map_err(internal)?;

        if let Some(transaction) = linked {
            let _session =
                Self::lock_open_session(&txn, transaction.session_id, existing.store_id).await?;
            cash_transactions::Entity::delete_by_id(transaction.id)
                .exec(&txn)
                .await
                .map_err(internal)?;
            Self::apply_session_expense(&txn, transaction.session_id, -transaction.amount, now)
                .await?;
        }

        let deleted = store_expenses::Entity::delete_by_id(id)
            .exec(&txn)
            .await
            .map_err(internal)?;

        txn.commit().await.map_err(internal)?;

        Ok(deleted.rows_affected)
    }

    // ==================== GET BY ID ====================

    pub async fn get_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<dto_store_expense::StoreExpense>, String> {
        let model = store_expenses::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;

        Ok(model.map(Self::to_dto))
    }

    // ==================== GET ALL ====================

    pub async fn get_all(
        db: &DatabaseConnection,
        params: &dto_store_expense::QueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<(Vec<dto_store_expense::StoreExpense>, PaginationMeta), String> {
        let mut query = Self::apply_filters(
            store_expenses::Entity::find(),
            allowed_store_ids,
            params.store_id,
            params.category.as_deref(),
            params.start_date,
            params.end_date,
            Some(params.search.as_str()),
        );

        let direction = if params.order_direction.eq_ignore_ascii_case("desc") {
            sea_orm::Order::Desc
        } else {
            sea_orm::Order::Asc
        };

        query = match params.order_by.to_lowercase().as_str() {
            "amount" => query.order_by(store_expenses::Column::Amount, direction),
            "category" => query.order_by(store_expenses::Column::Category, direction),
            "description" => query.order_by(store_expenses::Column::Description, direction),
            "created_at" => query.order_by(store_expenses::Column::CreatedAt, direction),
            "updated_at" => query.order_by(store_expenses::Column::UpdatedAt, direction),
            "expense_date" => query.order_by(store_expenses::Column::ExpenseDate, direction),
            _ => query
                .order_by(store_expenses::Column::ExpenseDate, sea_orm::Order::Desc)
                .order_by(store_expenses::Column::Id, sea_orm::Order::Desc),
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

    // ==================== SUMMARY ====================

    pub async fn summary(
        db: &DatabaseConnection,
        params: &dto_store_expense::SummaryQueryParams,
        allowed_store_ids: Option<&[i32]>,
    ) -> Result<dto_store_expense::ExpenseSummary, String> {
        let query = Self::apply_filters(
            store_expenses::Entity::find(),
            allowed_store_ids,
            params.store_id,
            params.category.as_deref(),
            params.start_date,
            params.end_date,
            None,
        );

        let models = query.all(db).await.map_err(|e| e.to_string())?;

        let mut total_amount = Decimal::ZERO;
        let mut total_count: i64 = 0;
        let mut by_category: BTreeMap<String, (Decimal, i64)> = BTreeMap::new();

        for model in models {
            total_amount += model.amount;
            total_count += 1;

            let entry = by_category
                .entry(model.category)
                .or_insert((Decimal::ZERO, 0));
            entry.0 += model.amount;
            entry.1 += 1;
        }

        let average_amount = if total_count > 0 {
            (total_amount / Decimal::from(total_count)).round_dp(2)
        } else {
            Decimal::ZERO
        };

        let mut categories: Vec<dto_store_expense::ExpenseCategorySummary> = by_category
            .into_iter()
            .map(
                |(category, (amount, count))| dto_store_expense::ExpenseCategorySummary {
                    category,
                    total_amount: amount,
                    count,
                },
            )
            .collect();

        categories.sort_by(|a, b| b.total_amount.cmp(&a.total_amount));

        Ok(dto_store_expense::ExpenseSummary {
            total_amount,
            total_count,
            average_amount,
            by_category: categories,
        })
    }

    // ==================== HELPERS ====================

    fn apply_filters(
        mut query: Select<store_expenses::Entity>,
        allowed_store_ids: Option<&[i32]>,
        store_id: Option<i32>,
        category: Option<&str>,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
        search: Option<&str>,
    ) -> Select<store_expenses::Entity> {
        // Batasi ke toko milik owner (SUPER_ADMIN: None = tanpa batas).
        if let Some(ids) = allowed_store_ids {
            if ids.is_empty() {
                // Tidak ada toko yang boleh diakses -> hasil kosong.
                query = query.filter(store_expenses::Column::Id.eq(-1));
            } else {
                query = query.filter(store_expenses::Column::StoreId.is_in(ids.to_vec()));
            }
        }

        if let Some(store_id) = store_id {
            query = query.filter(store_expenses::Column::StoreId.eq(store_id));
        }

        if let Some(category) = category {
            let category = category.trim();
            if !category.is_empty() {
                query = query.filter(store_expenses::Column::Category.eq(category));
            }
        }

        if let Some(start_date) = start_date {
            query = query.filter(store_expenses::Column::ExpenseDate.gte(start_date));
        }

        if let Some(end_date) = end_date {
            query = query.filter(store_expenses::Column::ExpenseDate.lte(end_date));
        }

        if let Some(search) = search {
            let search = search.trim();
            if !search.is_empty() {
                query = query.filter(
                    Condition::any()
                        .add(store_expenses::Column::Description.contains(search))
                        .add(store_expenses::Column::Category.contains(search))
                        .add(store_expenses::Column::Notes.contains(search)),
                );
            }
        }

        query
    }

    fn clean_notes(notes: Option<&str>) -> Option<String> {
        notes
            .map(|n| n.trim())
            .filter(|n| !n.is_empty())
            .map(|n| n.to_string())
    }

    /// Kunci sesi kas dan pastikan sesi masih terbuka serta milik toko yang
    /// sama dengan pengeluaran.
    async fn lock_open_session(
        txn: &DatabaseTransaction,
        session_id: i32,
        store_id: i32,
    ) -> Result<cash_sessions::Model, StoreExpenseWriteError> {
        let session = cash_sessions::Entity::find_by_id(session_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(internal)?
            .ok_or_else(|| {
                StoreExpenseWriteError::Validation("Sesi kas tidak ditemukan".to_string())
            })?;

        if session.store_id != store_id {
            return Err(StoreExpenseWriteError::Validation(
                "Sesi kas yang dipilih bukan milik toko pengeluaran ini".to_string(),
            ));
        }

        if session.status != "OPEN" {
            return Err(StoreExpenseWriteError::Validation(
                "Sesi kas sudah ditutup; pengeluaran tidak bisa diubah atau dihapus".to_string(),
            ));
        }

        Ok(session)
    }

    /// Buat transaksi kas `EXPENSE` yang terhubung ke satu baris pengeluaran.
    async fn insert_cash_expense(
        txn: &DatabaseTransaction,
        expense: &store_expenses::Model,
        session_id: i32,
        created_by: i32,
        now: DateTime<FixedOffset>,
    ) -> Result<(), StoreExpenseWriteError> {
        cash_transactions::ActiveModel {
            session_id: ActiveValue::Set(session_id),
            store_id: ActiveValue::Set(expense.store_id),
            transaction_type: ActiveValue::Set(CASH_EXPENSE_TYPE.to_string()),
            amount: ActiveValue::Set(expense.amount),
            description: ActiveValue::Set(Some(format!("Pengeluaran: {}", expense.description))),
            reference_type: ActiveValue::Set(Some(CASH_REFERENCE_TYPE.to_string())),
            reference_id: ActiveValue::Set(Some(expense.id)),
            created_by: ActiveValue::Set(created_by),
            created_at: ActiveValue::Set(now),
            ..Default::default()
        }
        .insert(txn)
        .await
        .map_err(|err| {
            if err.to_string().to_lowercase().contains("duplicate") {
                StoreExpenseWriteError::Validation(
                    "Pengeluaran ini sudah terhubung ke transaksi kas".to_string(),
                )
            } else {
                StoreExpenseWriteError::Internal(err.to_string())
            }
        })?;

        Ok(())
    }

    /// Tambahkan/kurangi total pengeluaran pada sesi kas.
    ///
    /// Sesi dibaca ulang dari transaksi yang sama agar dua penyesuaian berurutan
    /// (mis. lepas lalu pasang di sesi yang sama) tidak memakai nilai lama.
    async fn apply_session_expense(
        txn: &DatabaseTransaction,
        session_id: i32,
        delta: Decimal,
        now: DateTime<FixedOffset>,
    ) -> Result<(), StoreExpenseWriteError> {
        let session = cash_sessions::Entity::find_by_id(session_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(internal)?
            .ok_or_else(|| {
                StoreExpenseWriteError::Validation("Sesi kas tidak ditemukan".to_string())
            })?;

        let mut active: cash_sessions::ActiveModel = session.into();
        active.total_expense = ActiveValue::Set(active.total_expense.unwrap() + delta);
        active.updated_at = ActiveValue::Set(now);
        active.update(txn).await.map_err(internal)?;
        Ok(())
    }

    fn to_dto(model: store_expenses::Model) -> dto_store_expense::StoreExpense {
        dto_store_expense::StoreExpense {
            id: model.id,
            store_id: model.store_id,
            cash_session_id: model.cash_session_id,
            expense_date: model.expense_date.format("%Y-%m-%d").to_string(),
            category: model.category,
            description: model.description,
            amount: model.amount,
            notes: model.notes,
            created_by: model.created_by,
            created_at: Some(model.created_at.to_rfc3339()),
            updated_at: Some(model.updated_at.to_rfc3339()),
        }
    }
}

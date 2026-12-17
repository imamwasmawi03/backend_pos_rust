use chrono::{Duration, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
use sea_orm::{prelude::DateTimeWithTimeZone, DatabaseConnection};

use crate::dtos::dto_report::{PaginationMeta, ReportResult, ReportTransaction};
use crate::repositories::report_repository::ReportRepository;
use crate::repositories::store_repository::StoreRepository;

/// Zona waktu toko: WIB (UTC+7).
const UTC_OFFSET_SECONDS: i32 = 7 * 3600;
const DEFAULT_DAYS: i64 = 7;
const MAX_DAYS: i64 = 366;

#[derive(Debug)]
pub enum ReportError {
    Validation(String),
    Internal(String),
}

impl ReportError {
    pub fn message(&self) -> String {
        match self {
            ReportError::Validation(m) | ReportError::Internal(m) => m.clone(),
        }
    }
}

fn store_offset() -> Option<FixedOffset> {
    FixedOffset::east_opt(UTC_OFFSET_SECONDS)
}

fn start_of_day(date: NaiveDate) -> Option<DateTimeWithTimeZone> {
    store_offset()?
        .from_local_datetime(&date.and_time(NaiveTime::MIN))
        .single()
}

fn today_in_store_tz() -> Option<NaiveDate> {
    Some(Utc::now().with_timezone(&store_offset()?).date_naive())
}

/// Hasil resolusi filter: `(store_id, start, end, previous_start, previous_end)`.
/// `start <= created_at < end`.
struct DateWindow {
    start: DateTimeWithTimeZone,
    end: DateTimeWithTimeZone,
    previous_start: DateTimeWithTimeZone,
    previous_end: DateTimeWithTimeZone,
}

/// Validasi & normalisasi rentang tanggal. Bila `start_date`/`end_date` kosong,
/// pakai `days` hari terakhir (default 7, maks 366).
fn resolve_window(
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
    days: Option<i64>,
) -> Result<DateWindow, ReportError> {
    let today = today_in_store_tz()
        .ok_or_else(|| ReportError::Internal("Gagal menentukan tanggal hari ini".to_string()))?;

    let (first, last) = match (start_date, end_date) {
        (Some(s), Some(e)) => (s, e),
        (None, None) => {
            let days = days.unwrap_or(DEFAULT_DAYS).clamp(1, MAX_DAYS);
            let first = today
                .checked_sub_days(chrono::Days::new((days - 1) as u64))
                .unwrap_or(today);
            (first, today)
        }
        _ => {
            return Err(ReportError::Validation(
                "Validasi gagal: start_date dan end_date harus dikirim bersamaan".to_string(),
            ));
        }
    };

    if first > last {
        return Err(ReportError::Validation(
            "Validasi gagal: tanggal awal tidak boleh setelah tanggal akhir".to_string(),
        ));
    }

    let span = (last - first).num_days() + 1;
    if span > MAX_DAYS {
        return Err(ReportError::Validation(format!(
            "Validasi gagal: rentang tanggal maksimal {} hari",
            MAX_DAYS
        )));
    }

    let start = start_of_day(first).ok_or_else(|| {
        ReportError::Validation("Validasi gagal: tanggal awal tidak valid".to_string())
    })?;
    let end = last
        .checked_add_days(chrono::Days::new(1))
        .and_then(start_of_day)
        .ok_or_else(|| {
            ReportError::Validation("Validasi gagal: tanggal akhir tidak valid".to_string())
        })?;

    // Periode pembanding: durasi sama, tepat sebelum periode ini.
    let previous_start = start - Duration::days(span);
    let previous_end = start;

    Ok(DateWindow {
        start,
        end,
        previous_start,
        previous_end,
    })
}

/// Pastikan `store_id` (bila diisi) milik owner. Mengembalikan daftar Idis toko
/// yang boleh dilihat: satu toko bila `store_id` diisi, atau semua toko milik owner.
async fn allowed_store_ids(
    db: &DatabaseConnection,
    owner_id: Option<i32>,
    store_id: Option<i32>,
) -> Result<Vec<i32>, ReportError> {
    if store_id.is_some_and(|id| id <= 0) {
        return Err(ReportError::Validation(
            "Validasi gagal: store_id harus lebih dari 0".to_string(),
        ));
    }

    let all = StoreRepository::get_id_by_owner(db, owner_id)
        .await
        .map_err(|e| {
            tracing::error!("Report: load stores failed: {:?}", e);
            ReportError::Internal(e)
        })?;

    match store_id {
        Some(id) if !all.contains(&id) => Err(ReportError::Validation(format!(
            "Validasi gagal: toko #{} tidak ditemukan atau bukan milik Anda",
            id
        ))),
        Some(id) => Ok(vec![id]),
        None => Ok(all),
    }
}

pub struct ReportService;

impl ReportService {
    // ==================== GET REPORT ====================

    pub async fn get_report(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        store_id: Option<i32>,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
        days: Option<i64>,
    ) -> Result<ReportResult, ReportError> {
        let window = resolve_window(start_date, end_date, days)?;
        let stores = allowed_store_ids(db, owner_id, store_id).await?;

        ReportRepository::get_report(
            db,
            &stores,
            window.start,
            window.end,
            (window.previous_start, window.previous_end),
        )
        .await
        .map_err(|e| {
            tracing::error!("Get report failed: {:?}", e);
            ReportError::Internal(e)
        })
    }

    // ==================== GET TRANSACTIONS ====================

    #[allow(clippy::too_many_arguments)]
    pub async fn get_transactions(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        store_id: Option<i32>,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
        days: Option<i64>,
        search: &str,
        payment_method_id: Option<&str>,
        page: usize,
        page_size: usize,
    ) -> Result<(Vec<ReportTransaction>, PaginationMeta), ReportError> {
        let window = resolve_window(start_date, end_date, days)?;

        ReportRepository::get_transactions(
            db,
            owner_id,
            store_id,
            window.start,
            window.end,
            search,
            payment_method_id,
            page,
            page_size,
        )
        .await
        .map_err(|e| {
            tracing::error!("Get report transactions failed: {:?}", e);
            ReportError::Internal(e)
        })
    }
}

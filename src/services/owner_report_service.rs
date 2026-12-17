use chrono::{FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
use sea_orm::{prelude::DateTimeWithTimeZone, DatabaseConnection};

use crate::auth::AuthUser;
use crate::dtos::dto_owner_report::{InventoryValuation, OwnerReportResult};
use crate::repositories::owner_report_repository::OwnerReportRepository;
use crate::repositories::store_repository::StoreRepository;

/// Zona waktu toko: WIB (UTC+7).
const UTC_OFFSET_SECONDS: i32 = 7 * 3600;
const DEFAULT_DAYS: i64 = 7;
const MAX_DAYS: i64 = 366;

#[derive(Debug)]
pub enum OwnerReportError {
    Validation(String),
    Forbidden(String),
    Internal(String),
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

struct DateWindow {
    /// Awal periode inklusif (00:00 WIB)
    start: DateTimeWithTimeZone,
    /// Akhir periode eksklusif (00:00 WIB hari berikutnya)
    end: DateTimeWithTimeZone,
    start_date: NaiveDate,
    end_date: NaiveDate,
}

/// Validasi & normalisasi rentang tanggal.
fn resolve_window(
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
    days: Option<i64>,
) -> Result<DateWindow, OwnerReportError> {
    let today = today_in_store_tz().ok_or_else(|| {
        OwnerReportError::Internal("Gagal menentukan tanggal hari ini".to_string())
    })?;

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
            return Err(OwnerReportError::Validation(
                "Validasi gagal: start_date dan end_date harus dikirim bersamaan".to_string(),
            ));
        }
    };

    if first > last {
        return Err(OwnerReportError::Validation(
            "Validasi gagal: tanggal awal tidak boleh setelah tanggal akhir".to_string(),
        ));
    }

    let span = (last - first).num_days() + 1;
    if span > MAX_DAYS {
        return Err(OwnerReportError::Validation(format!(
            "Validasi gagal: rentang tanggal maksimal {} hari",
            MAX_DAYS
        )));
    }

    let start = start_of_day(first).ok_or_else(|| {
        OwnerReportError::Validation("Validasi gagal: tanggal awal tidak valid".to_string())
    })?;
    let end = last
        .checked_add_days(chrono::Days::new(1))
        .and_then(start_of_day)
        .ok_or_else(|| {
            OwnerReportError::Validation("Validasi gagal: tanggal akhir tidak valid".to_string())
        })?;

    // `start`/`end` dipakai untuk query berbasis timestamp.
    Ok(DateWindow {
        start,
        end,
        start_date: first,
        end_date: last,
    })
}

/// Hanya OWNER (dan SUPER_ADMIN) yang boleh membuka laporan konsolidasi.
fn ensure_owner(auth: &AuthUser) -> Result<(), OwnerReportError> {
    if auth.is_owner() || auth.is_global_scope() {
        Ok(())
    } else {
        Err(OwnerReportError::Forbidden(
            "Laporan konsolidasi hanya untuk pemilik toko".to_string(),
        ))
    }
}

/// Daftar toko yang boleh dilaporkan. SUPER_ADMIN melihat semua toko.
async fn allowed_store_ids(
    db: &DatabaseConnection,
    auth: &AuthUser,
    store_id: Option<i32>,
) -> Result<Vec<i32>, OwnerReportError> {
    if store_id.is_some_and(|id| id <= 0) {
        return Err(OwnerReportError::Validation(
            "Validasi gagal: store_id harus lebih dari 0".to_string(),
        ));
    }

    let owner_id = if auth.is_global_scope() {
        None
    } else {
        Some(auth.id)
    };

    let all = StoreRepository::get_id_by_owner(db, owner_id)
        .await
        .map_err(|e| {
            tracing::error!("Owner report: load stores failed: {:?}", e);
            OwnerReportError::Internal(e)
        })?;

    match store_id {
        Some(id) if !all.contains(&id) => Err(OwnerReportError::Validation(format!(
            "Validasi gagal: toko #{} tidak ditemukan atau bukan milik Anda",
            id
        ))),
        Some(id) => Ok(vec![id]),
        None => Ok(all),
    }
}

pub struct OwnerReportService;

impl OwnerReportService {
    #[allow(clippy::too_many_arguments)]
    pub async fn get_owner_report(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: Option<i32>,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
        days: Option<i64>,
    ) -> Result<OwnerReportResult, OwnerReportError> {
        ensure_owner(auth)?;
        let window = resolve_window(start_date, end_date, days)?;
        let stores = allowed_store_ids(db, auth, store_id).await?;

        OwnerReportRepository::get_owner_report(
            db,
            &stores,
            window.start,
            window.end,
            window.start_date,
            window.end_date,
        )
        .await
        .map_err(|e| {
            tracing::error!("Get owner report failed: {:?}", e);
            OwnerReportError::Internal(e)
        })
    }

    pub async fn get_inventory_valuation(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: Option<i32>,
    ) -> Result<InventoryValuation, OwnerReportError> {
        ensure_owner(auth)?;
        let stores = allowed_store_ids(db, auth, store_id).await?;

        OwnerReportRepository::get_inventory_valuation(db, &stores)
            .await
            .map_err(|e| {
                tracing::error!("Get inventory valuation failed: {:?}", e);
                OwnerReportError::Internal(e)
            })
    }
}

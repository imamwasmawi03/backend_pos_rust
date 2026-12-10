use chrono::{Duration, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
use sea_orm::{prelude::DateTimeWithTimeZone, DatabaseConnection};

use crate::dtos::dto_dashboard::{DashboardSummary, SalesTrend, StorePerformance};
use crate::repositories::dashboard_repository::DashboardRepository;

/// Zona waktu toko: WIB (UTC+7).
const UTC_OFFSET_SECONDS: i32 = 7 * 3600;
/// Rentang default chart bila tanggal tidak dikirim (7 hari terakhir, termasuk hari ini).
const DEFAULT_TREND_DAYS: i64 = 7;
/// Rentang maksimum chart harian untuk mencegah query terlalu besar.
const MAX_TREND_DAYS: i64 = 366;

#[derive(Debug)]
pub enum DashboardError {
    Validation(String),
    Internal(String),
}

impl DashboardError {
    pub fn message(&self) -> String {
        match self {
            DashboardError::Validation(m) | DashboardError::Internal(m) => m.clone(),
        }
    }
}

fn store_offset() -> Option<FixedOffset> {
    FixedOffset::east_opt(UTC_OFFSET_SECONDS)
}

/// Jam 00:00 waktu toko pada tanggal tersebut.
fn start_of_day(date: NaiveDate) -> Option<DateTimeWithTimeZone> {
    store_offset()?
        .from_local_datetime(&date.and_time(NaiveTime::MIN))
        .single()
}

/// Tanggal hari ini menurut waktu toko (WIB).
fn today_in_store_tz() -> Option<NaiveDate> {
    Some(Utc::now().with_timezone(&store_offset()?).date_naive())
}

/// Rentang filter yang sudah divalidasi: `(store_id, start, end)`.
/// `start <= created_at < end`, dengan `start`/`end` `None` berarti tanpa batas.
type StoreRange = (
    Option<i32>,
    Option<DateTimeWithTimeZone>,
    Option<DateTimeWithTimeZone>,
);

/// Validasi `store_id` dan pasangan tanggal.
fn resolve_range(
    store_id: Option<i32>,
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
) -> Result<StoreRange, DashboardError> {
    if store_id.is_some_and(|id| id <= 0) {
        return Err(DashboardError::Validation(
            "Validasi gagal: store_id harus lebih dari 0".to_string(),
        ));
    }

    match (start_date, end_date) {
        (Some(s), Some(e)) => {
            // start == end berarti satu hari dan tetap valid.
            if s > e {
                return Err(DashboardError::Validation(
                    "Validasi gagal: tanggal awal tidak boleh setelah tanggal akhir".to_string(),
                ));
            }

            let start = start_of_day(s);
            // end_date inklusif -> batas eksklusif jam 00:00 hari berikutnya.
            let end = e
                .checked_add_days(chrono::Days::new(1))
                .and_then(start_of_day);

            Ok((store_id, start, end))
        }
        (None, None) => Ok((store_id, None, None)),
        _ => Err(DashboardError::Validation(
            "Validasi gagal: start_date dan end_date harus dikirim bersamaan".to_string(),
        )),
    }
}

pub struct DashboardService;

impl DashboardService {
    // ==================== SUMMARY ====================

    pub async fn get_summary(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        store_id: Option<i32>,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
    ) -> Result<DashboardSummary, DashboardError> {
        let (store_id, start, end) = resolve_range(store_id, start_date, end_date)?;

        // Periode pembanding untuk persentase pertumbuhan: durasi yang sama,
        // tepat sebelum periode yang dipilih. Jika rentang penuh dikirim,
        // tentukan panjangnya dari tanggal (inklusif).
        let previous = match (start_date, end_date, start, end) {
            (Some(s), Some(e), Some(_), Some(_)) => {
                // panjang hari inklusif
                let days = (e - s).num_days() + 1;
                let p_start_date = s - Duration::days(days);
                // end_date eksklusif periode sebelumnya = start periode ini
                let p_start = start_of_day(p_start_date);
                let p_end = start;
                Some((p_start, p_end))
            }
            // Tanpa filter tanggal, pembanding tidak bermakna -> tidak dihitung.
            _ => None,
        };

        DashboardRepository::get_summary(db, owner_id, store_id, start, end, previous)
            .await
            .map_err(|e| {
                tracing::error!("Get dashboard summary failed: {:?}", e);
                DashboardError::Internal(e)
            })
    }

    // ==================== STORE PERFORMANCE ====================

    pub async fn get_store_performance(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        store_id: Option<i32>,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
    ) -> Result<Vec<StorePerformance>, DashboardError> {
        let (store_id, start, end) = resolve_range(store_id, start_date, end_date)?;

        let mut rows = DashboardRepository::get_store_performance(db, owner_id, start, end)
            .await
            .map_err(|e| {
                tracing::error!("Get dashboard store performance failed: {:?}", e);
                DashboardError::Internal(e)
            })?;

        // Bila user memfilter satu toko, tampilkan hanya toko tersebut.
        if let Some(id) = store_id {
            rows.retain(|r| r.store_id == id);
        }

        Ok(rows)
    }

    // ==================== SALES TREND ====================

    pub async fn get_sales_trend(
        db: &DatabaseConnection,
        owner_id: Option<i32>,
        store_id: Option<i32>,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
    ) -> Result<SalesTrend, DashboardError> {
        if store_id.is_some_and(|id| id <= 0) {
            return Err(DashboardError::Validation(
                "Validasi gagal: store_id harus lebih dari 0".to_string(),
            ));
        }

        // Tentukan tanggal akhir: pakai yang dikirim, atau hari ini (WIB).
        let today = today_in_store_tz().ok_or_else(|| {
            DashboardError::Internal("Gagal menentukan tanggal hari ini".to_string())
        })?;
        let end_date = end_date.unwrap_or(today);

        // Tentukan tanggal awal: pakai yang dikirim, atau DEFAULT_TREND_DAYS hari ke belakang.
        let start_date = start_date.unwrap_or_else(|| {
            end_date
                .checked_sub_days(chrono::Days::new((DEFAULT_TREND_DAYS - 1).max(0) as u64))
                .unwrap_or(end_date)
        });

        if start_date > end_date {
            return Err(DashboardError::Validation(
                "Validasi gagal: tanggal awal tidak boleh setelah tanggal akhir".to_string(),
            ));
        }

        let span_days = (end_date - start_date).num_days() + 1;
        if span_days > MAX_TREND_DAYS {
            return Err(DashboardError::Validation(format!(
                "Validasi gagal: rentang tanggal maksimal {} hari",
                MAX_TREND_DAYS
            )));
        }

        let start = start_of_day(start_date).ok_or_else(|| {
            DashboardError::Validation("Validasi gagal: tanggal awal tidak valid".to_string())
        })?;
        let end = end_date
            .checked_add_days(chrono::Days::new(1))
            .and_then(start_of_day)
            .ok_or_else(|| {
                DashboardError::Validation("Validasi gagal: tanggal akhir tidak valid".to_string())
            })?;

        // Batas kepemilikan dari identitas terautentikasi (bukan dari query).
        let allowed = match owner_id {
            Some(owner) => Some(
                crate::repositories::store_repository::StoreRepository::get_id_by_owner(
                    db,
                    Some(owner),
                )
                .await
                .map_err(|e| {
                    tracing::error!("Resolve allowed stores failed: {:?}", e);
                    DashboardError::Internal(e)
                })?,
            ),
            None => None,
        };

        DashboardRepository::get_sales_trend(db, store_id, allowed.as_deref(), start, end)
            .await
            .map_err(|e| {
                tracing::error!("Get dashboard sales trend failed: {:?}", e);
                DashboardError::Internal(e)
            })
    }
}

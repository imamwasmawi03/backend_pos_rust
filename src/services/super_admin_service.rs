//! Aturan bisnis dashboard SUPER_ADMIN.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::Utc;
use sea_orm::{ConnectionTrait, DatabaseConnection, Statement};

use crate::dtos::dto_super_admin as dto;
use crate::redis::redis::RedisManager;
use crate::repositories::super_admin_repository::SuperAdminRepository;

crate::feature_error! {
    pub enum SuperAdminError {
        Validation,
        Internal,
    }
}

fn internal(context: &'static str) -> impl FnOnce(String) -> SuperAdminError {
    move |e| {
        tracing::error!("{} failed: {}", context, e);
        SuperAdminError::Internal("Gagal memuat data dashboard".to_string())
    }
}

fn pagination(page: usize, page_size: usize, total_items: usize) -> dto::SuperAdminPaginationMeta {
    let total_pages = total_items.div_ceil(page_size.max(1));
    dto::SuperAdminPaginationMeta {
        current_page: page,
        page_size,
        total_items,
        total_pages,
    }
}

pub struct SuperAdminService;

impl SuperAdminService {
    // ==================== SUMMARY ====================

    pub async fn summary(db: &DatabaseConnection) -> Result<dto::Summary, SuperAdminError> {
        let total_registrants = SuperAdminRepository::count_owners(db, None)
            .await
            .map_err(internal("count registrants"))?;
        let pending_registrants = SuperAdminRepository::count_owners(db, Some("PENDING"))
            .await
            .map_err(internal("count pending registrants"))?;
        let total_stores = SuperAdminRepository::count_stores(db)
            .await
            .map_err(internal("count stores"))?;
        let active_subscriptions = SuperAdminRepository::count_active_subscriptions(db)
            .await
            .map_err(internal("count active subscriptions"))?;
        let total_revenue = SuperAdminRepository::total_revenue(db)
            .await
            .map_err(internal("sum revenue"))?;
        let recent_registrants = SuperAdminRepository::recent_registrants(db, 5)
            .await
            .map_err(internal("recent registrants"))?;
        let recent_stores = SuperAdminRepository::recent_stores(db, 5)
            .await
            .map_err(internal("recent stores"))?;

        Ok(dto::Summary {
            total_registrants,
            pending_registrants,
            total_stores,
            active_subscriptions,
            total_revenue,
            recent_registrants,
            recent_stores,
        })
    }

    // ==================== REGISTRANTS ====================

    pub async fn list_registrants(
        db: &DatabaseConnection,
        params: &dto::RegistrantQueryParams,
    ) -> Result<(Vec<dto::RegistrantItem>, dto::SuperAdminPaginationMeta), SuperAdminError> {
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);
        let status = params
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let (items, total) = SuperAdminRepository::list_registrants(
            db,
            page as u64,
            page_size as u64,
            &params.search,
            status,
        )
        .await
        .map_err(internal("list registrants"))?;

        Ok((items, pagination(page, page_size, total as usize)))
    }

    // ==================== STORES ====================

    pub async fn list_stores(
        db: &DatabaseConnection,
        params: &dto::StoreQueryParams,
    ) -> Result<(Vec<dto::RegisteredStoreItem>, dto::SuperAdminPaginationMeta), SuperAdminError>
    {
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);

        let (items, total) =
            SuperAdminRepository::list_stores(db, page as u64, page_size as u64, &params.search)
                .await
                .map_err(internal("list registered stores"))?;

        Ok((items, pagination(page, page_size, total as usize)))
    }

    // ==================== SUBSCRIBERS ====================

    pub async fn list_subscribers(
        db: &DatabaseConnection,
        params: &dto::SubscriberQueryParams,
    ) -> Result<(Vec<dto::SubscriberItem>, dto::SuperAdminPaginationMeta), SuperAdminError> {
        let page = params.page.max(1);
        let page_size = params.page_size.clamp(1, 100);
        let status = params
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let (items, total) = SuperAdminRepository::list_subscribers(
            db,
            page as u64,
            page_size as u64,
            &params.search,
            status,
        )
        .await
        .map_err(internal("list subscribers"))?;

        Ok((items, pagination(page, page_size, total as usize)))
    }

    // ==================== TRANSACTION OVERVIEW ====================

    pub async fn transaction_overview(
        db: &DatabaseConnection,
    ) -> Result<dto::TransactionOverview, SuperAdminError> {
        SuperAdminRepository::transaction_overview(db)
            .await
            .map_err(internal("transaction overview"))
    }

    // ==================== SYSTEM MONITORING ====================

    pub async fn system_monitoring(
        db: &DatabaseConnection,
        redis: &RedisManager,
        started_at: chrono::DateTime<Utc>,
    ) -> dto::SystemMonitoring {
        let now = Utc::now();
        let uptime_seconds = (now - started_at).num_seconds().max(0);

        // ----- Database -----
        let db_start = Instant::now();
        let backend = db.get_database_backend();
        let statement = Statement::from_string(backend, "SELECT 1".to_string());
        let database = match db.query_one_raw(statement).await {
            Ok(_) => dto::ComponentStatus {
                status: "online".to_string(),
                latency_ms: Some(db_start.elapsed().as_millis() as i64),
                detail: None,
            },
            Err(e) => {
                tracing::error!("System monitoring: database check failed: {}", e);
                dto::ComponentStatus {
                    status: "offline".to_string(),
                    latency_ms: Some(db_start.elapsed().as_millis() as i64),
                    detail: Some("Koneksi database gagal".to_string()),
                }
            }
        };

        // ----- Redis -----
        let redis_start = Instant::now();
        let redis_status = match redis.test_connection().await {
            Ok(_) => dto::ComponentStatus {
                status: "online".to_string(),
                latency_ms: Some(redis_start.elapsed().as_millis() as i64),
                detail: None,
            },
            Err(e) => {
                tracing::error!("System monitoring: redis check failed: {}", e);
                dto::ComponentStatus {
                    status: "offline".to_string(),
                    latency_ms: Some(redis_start.elapsed().as_millis() as i64),
                    detail: Some("Koneksi Redis gagal".to_string()),
                }
            }
        };

        // ----- Error sistem dari log aplikasi -----
        let (error_count_today, recent_errors) = tokio::task::spawn_blocking(scan_log_errors)
            .await
            .unwrap_or_else(|e| {
                tracing::error!("System monitoring: log scan failed: {}", e);
                (0, Vec::new())
            });

        dto::SystemMonitoring {
            server: dto::ComponentStatus {
                status: "online".to_string(),
                latency_ms: None,
                detail: None,
            },
            api: dto::ComponentStatus {
                status: "online".to_string(),
                latency_ms: None,
                detail: None,
            },
            database,
            redis: redis_status,
            version: env!("CARGO_PKG_VERSION").to_string(),
            environment: std::env::var("APP_ENV")
                .or_else(|_| std::env::var("ENVIRONMENT"))
                .unwrap_or_else(|_| "development".to_string()),
            uptime_seconds,
            started_at: started_at.to_rfc3339(),
            current_time: now.to_rfc3339(),
            error_count_today,
            recent_errors,
        }
    }
}

// ==================== LOG SCANNING ====================

const LOG_DIR: &str = "src/storage/logs";
const ERROR_LIMIT: usize = 20;

/// Baca maksimal 5 file log terbaru dan ambil baris ERROR terakhir.
fn scan_log_errors() -> (i64, Vec<dto::SystemErrorItem>) {
    let dir = Path::new(LOG_DIR);
    let mut files: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_file())
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("app.log"))
            })
            .collect(),
        Err(_) => return (0, Vec::new()),
    };

    if files.is_empty() {
        return (0, Vec::new());
    }

    files.sort_by_key(|path| path.metadata().and_then(|meta| meta.modified()).ok());
    let start = files.len().saturating_sub(5);

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let today_file = format!("app.log.{today}");

    let mut error_count_today = 0i64;
    let mut errors: Vec<dto::SystemErrorItem> = Vec::new();

    for path in &files[start..] {
        let is_today = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy() == today_file);

        let Ok(file) = File::open(path) else {
            continue;
        };

        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let Some(error) = parse_error_line(&line) else {
                continue;
            };
            if is_today {
                error_count_today += 1;
            }
            errors.push(error);
        }
    }

    if errors.len() > ERROR_LIMIT {
        let excess = errors.len() - ERROR_LIMIT;
        errors.drain(0..excess);
    }

    (error_count_today, errors)
}

fn parse_error_line(line: &str) -> Option<dto::SystemErrorItem> {
    let (timestamp, rest) = match line.find(" ERROR ") {
        Some(index) => (line[..index].trim(), line[index + 7..].trim()),
        None => ("", line.strip_prefix("ERROR ")?.trim()),
    };

    Some(dto::SystemErrorItem {
        timestamp: if timestamp.is_empty() {
            None
        } else {
            Some(timestamp.to_string())
        },
        message: truncate_chars(rest, 280),
    })
}

fn truncate_chars(value: &str, max: usize) -> String {
    let mut result: String = value.chars().take(max).collect();
    if value.chars().count() > max {
        result.push('…');
    }
    result
}

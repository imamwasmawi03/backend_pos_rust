//! Fitur backup database PostgreSQL untuk SUPER_ADMIN.
//!
//! Backup dibuat dengan `pg_dump` (format custom) sehingga dapat dipulihkan
//! kembali menggunakan `pg_restore`. Berkas disimpan di
//! `DATABASE_BACKUP_DIR` (default `./storage/backups/database`).

use std::env;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use chrono::Utc;
use tokio::process::Command;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::config::constants::DATABASE_URL;
use crate::dtos::dto_database_backup as dto;
use crate::repositories::database_backup_repository::{
    backup_item, BackupFileError, DatabaseBackupRepository,
};

/// Batas waktu menjalankan `pg_dump` (15 menit).
const COMMAND_TIMEOUT_SECS: u64 = 15 * 60;

/// Cegah beberapa backup berjalan bersamaan dan membebani database.
static BACKUP_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

crate::feature_error! {
    pub enum DatabaseBackupError {
        Validation,
        NotFound,
        Conflict,
        Unavailable,
        Internal,
    }
}

fn internal(context: &'static str) -> impl FnOnce(String) -> DatabaseBackupError {
    move |error| {
        tracing::error!("{} gagal: {}", context, error);
        DatabaseBackupError::Internal("Gagal memproses backup database".to_string())
    }
}

pub struct DatabaseBackupService;

impl DatabaseBackupService {
    /// Buat backup baru. Hanya satu proses backup yang boleh berjalan.
    pub async fn create_backup(
        actor: &AuthUser,
    ) -> Result<dto::BackupFileItem, DatabaseBackupError> {
        let _guard = BACKUP_LOCK.try_lock().map_err(|_| {
            DatabaseBackupError::Conflict(
                "Proses backup lain sedang berjalan. Coba lagi setelah selesai.".to_string(),
            )
        })?;

        let dir = DatabaseBackupRepository::ensure_base_dir()
            .await
            .map_err(|error| internal("membuat folder backup")(error.to_string()))?;

        let connection = PgConnectionInfo::parse(&DATABASE_URL)?;
        let binary = resolve_pg_dump().ok_or_else(|| {
            DatabaseBackupError::Unavailable(
                "pg_dump tidak ditemukan di server. Install PostgreSQL client atau set PG_DUMP_BIN."
                    .to_string(),
            )
        })?;

        let file_name = format!(
            "{}_{}_{}.dump",
            sanitize_component(&connection.database),
            Utc::now().format("%Y%m%d_%H%M%S"),
            &Uuid::new_v4().simple().to_string()[..8]
        );
        let path = dir.join(&file_name);

        let mut command = Command::new(&binary);
        command
            .arg("--format=custom")
            .arg("--no-owner")
            .arg("--no-privileges")
            .arg("--file")
            .arg(&path)
            .arg("--host")
            .arg(&connection.host)
            .arg("--port")
            .arg(connection.port.to_string())
            .arg("--username")
            .arg(&connection.username)
            .arg("--dbname")
            .arg(&connection.database)
            .env("PGPASSWORD", &connection.password)
            .env("PGCONNECT_TIMEOUT", "30")
            .stdin(Stdio::null())
            .kill_on_drop(true);

        if let Some(sslmode) = &connection.sslmode {
            command.env("PGSSLMODE", sslmode);
        }

        let output = match tokio::time::timeout(
            Duration::from_secs(COMMAND_TIMEOUT_SECS),
            command.output(),
        )
        .await
        {
            Ok(Ok(output)) => output,
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                remove_partial_file(&path).await;
                return Err(DatabaseBackupError::Unavailable(
                    "pg_dump tidak ditemukan di server. Install PostgreSQL client atau set PG_DUMP_BIN."
                        .to_string(),
                ));
            }
            Ok(Err(error)) => {
                remove_partial_file(&path).await;
                return Err(internal("menjalankan pg_dump")(error.to_string()));
            }
            Err(_) => {
                remove_partial_file(&path).await;
                return Err(DatabaseBackupError::Internal(
                    "Proses backup melebihi batas waktu 15 menit".to_string(),
                ));
            }
        };

        if !output.status.success() {
            remove_partial_file(&path).await;
            let stderr = String::from_utf8_lossy(&output.stderr);
            tracing::error!(
                "pg_dump gagal untuk file {}: {}",
                file_name,
                truncate_chars(stderr.trim(), 2000)
            );
            return Err(DatabaseBackupError::Internal(
                "pg_dump gagal membuat backup database".to_string(),
            ));
        }

        let metadata = match tokio::fs::metadata(&path).await {
            Ok(metadata) => metadata,
            Err(error) => {
                remove_partial_file(&path).await;
                return Err(internal("membaca hasil backup")(error.to_string()));
            }
        };

        if metadata.len() == 0 {
            remove_partial_file(&path).await;
            return Err(DatabaseBackupError::Internal(
                "Berkas backup kosong; proses dibatalkan".to_string(),
            ));
        }

        let created_at = metadata
            .modified()
            .map(chrono::DateTime::<Utc>::from)
            .unwrap_or_else(|_| Utc::now());

        tracing::info!(
            actor_id = actor.id,
            actor_email = %actor.email,
            file_name = %file_name,
            size_bytes = metadata.len(),
            "Database backup created"
        );

        Ok(backup_item(file_name, metadata.len(), created_at))
    }

    /// Daftar berkas backup yang tersimpan.
    pub async fn list_backups() -> Result<Vec<dto::BackupFileItem>, DatabaseBackupError> {
        DatabaseBackupRepository::list()
            .await
            .map_err(map_file_error("membaca daftar backup"))
    }

    /// Buka berkas backup untuk diunduh.
    pub async fn open_backup(
        file_name: &str,
    ) -> Result<(tokio::fs::File, dto::BackupFileItem), DatabaseBackupError> {
        DatabaseBackupRepository::open(file_name)
            .await
            .map_err(map_file_error("membuka berkas backup"))
    }

    /// Hapus berkas backup.
    pub async fn delete_backup(
        actor: &AuthUser,
        file_name: &str,
    ) -> Result<(), DatabaseBackupError> {
        DatabaseBackupRepository::remove(file_name)
            .await
            .map_err(map_file_error("menghapus berkas backup"))?;

        tracing::info!(
            actor_id = actor.id,
            actor_email = %actor.email,
            file_name = %file_name,
            "Database backup deleted"
        );

        Ok(())
    }
}

fn map_file_error(context: &'static str) -> impl FnOnce(BackupFileError) -> DatabaseBackupError {
    move |error| match error {
        BackupFileError::InvalidName(message) => DatabaseBackupError::Validation(message),
        BackupFileError::NotFound => {
            DatabaseBackupError::NotFound("Berkas backup tidak ditemukan".to_string())
        }
        BackupFileError::Io(error) => internal(context)(error.to_string()),
    }
}

async fn remove_partial_file(path: &std::path::Path) {
    if let Err(error) = tokio::fs::remove_file(path).await {
        if error.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(
                "Gagal menghapus berkas backup parsial {}: {}",
                path.display(),
                error
            );
        }
    }
}

/// Informasi koneksi PostgreSQL hasil parsing `DATABASE_URL`.
struct PgConnectionInfo {
    host: String,
    port: u16,
    username: String,
    password: String,
    database: String,
    sslmode: Option<String>,
}

impl PgConnectionInfo {
    fn parse(raw: &str) -> Result<Self, DatabaseBackupError> {
        let raw = raw.trim();
        let rest = raw
            .strip_prefix("postgres://")
            .or_else(|| raw.strip_prefix("postgresql://"))
            .ok_or_else(|| {
                DatabaseBackupError::Internal(
                    "DATABASE_URL harus berupa URL postgres:// atau postgresql://".to_string(),
                )
            })?;

        let (credentials, rest) = rest.rsplit_once('@').ok_or_else(|| {
            DatabaseBackupError::Internal("DATABASE_URL tidak memiliki host".to_string())
        })?;

        let (username, password) = match credentials.split_once(':') {
            Some((username, password)) => (percent_decode(username), percent_decode(password)),
            None => (percent_decode(credentials), String::new()),
        };
        if username.is_empty() {
            return Err(DatabaseBackupError::Internal(
                "DATABASE_URL tidak memiliki username".to_string(),
            ));
        }

        let (host_port, database_query) = rest.split_once('/').ok_or_else(|| {
            DatabaseBackupError::Internal("DATABASE_URL tidak memiliki nama database".to_string())
        })?;

        let (database, query) = match database_query.split_once('?') {
            Some((database, query)) => (database, Some(query)),
            None => (database_query, None),
        };
        let database = percent_decode(database);
        if database.is_empty() {
            return Err(DatabaseBackupError::Internal(
                "DATABASE_URL tidak memiliki nama database".to_string(),
            ));
        }

        let (host, port) = parse_host_port(host_port)?;
        let sslmode = query.and_then(parse_sslmode);

        Ok(Self {
            host,
            port,
            username,
            password,
            database,
            sslmode,
        })
    }
}

fn parse_host_port(value: &str) -> Result<(String, u16), DatabaseBackupError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(DatabaseBackupError::Internal(
            "DATABASE_URL tidak memiliki host".to_string(),
        ));
    }

    let (host, port) = if let Some(stripped) = value.strip_prefix('[') {
        let end = stripped.find(']').ok_or_else(|| {
            DatabaseBackupError::Internal(
                "Format host IPv6 pada DATABASE_URL tidak valid".to_string(),
            )
        })?;
        let host = &stripped[..end];
        let port = stripped[end + 1..]
            .strip_prefix(':')
            .filter(|value| !value.is_empty())
            .unwrap_or("5432");
        (host.to_string(), port.to_string())
    } else if let Some((host, port)) = value.rsplit_once(':') {
        if port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty() {
            (host.to_string(), port.to_string())
        } else {
            (value.to_string(), "5432".to_string())
        }
    } else {
        (value.to_string(), "5432".to_string())
    };

    let port = port.parse::<u16>().map_err(|_| {
        DatabaseBackupError::Internal("Port pada DATABASE_URL tidak valid".to_string())
    })?;

    Ok((host, port))
}

fn parse_sslmode(query: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        if percent_decode(key).eq_ignore_ascii_case("sslmode") {
            Some(percent_decode(value))
        } else {
            None
        }
    })
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
            {
                output.push(high * 16 + low);
                index += 3;
                continue;
            }
        }

        output.push(bytes[index]);
        index += 1;
    }

    String::from_utf8_lossy(&output).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn sanitize_component(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();

    if cleaned.is_empty() {
        "database".to_string()
    } else {
        cleaned
    }
}

/// Cari executable `pg_dump`: `PG_DUMP_BIN`, PATH, lalu instalasi PostgreSQL
/// bawaan Windows.
fn resolve_pg_dump() -> Option<PathBuf> {
    if let Ok(value) = env::var("PG_DUMP_BIN") {
        let value = value.trim();
        if !value.is_empty() {
            let candidate = PathBuf::from(value);
            if candidate.components().count() > 1 {
                if candidate.is_file() {
                    return Some(candidate);
                }
            } else if let Some(found) = find_in_path(value) {
                return Some(found);
            }
        }
    }

    find_in_path("pg_dump")
        .or_else(|| find_in_path("pg_dump.exe"))
        .or_else(platform_pg_dump)
}

fn find_in_path(command: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(command))
        .find(|candidate| candidate.is_file())
}

#[cfg(target_os = "windows")]
fn platform_pg_dump() -> Option<PathBuf> {
    let mut candidates = Vec::new();

    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        let Some(root) = env::var_os(key) else {
            continue;
        };
        let directory = PathBuf::from(root).join("PostgreSQL");
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };

        for entry in entries.flatten() {
            let candidate = entry.path().join("bin").join("pg_dump.exe");
            if candidate.is_file() {
                candidates.push(candidate);
            }
        }
    }

    candidates.sort();
    candidates.pop()
}

#[cfg(not(target_os = "windows"))]
fn platform_pg_dump() -> Option<PathBuf> {
    None
}

fn truncate_chars(value: &str, max: usize) -> String {
    let mut result: String = value.chars().take(max).collect();
    if value.chars().count() > max {
        result.push('…');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_percent_encoded_database_url() {
        let info = PgConnectionInfo::parse(
            "postgres://user:Qwerty%40%23%2489@db.example.com:6543/trixora?sslmode=require",
        )
        .expect("URL should parse");

        assert_eq!(info.host, "db.example.com");
        assert_eq!(info.port, 6543);
        assert_eq!(info.username, "user");
        assert_eq!(info.password, "Qwerty@#$89");
        assert_eq!(info.database, "trixora");
        assert_eq!(info.sslmode.as_deref(), Some("require"));
    }

    #[test]
    fn parses_ipv6_host() {
        let info = PgConnectionInfo::parse("postgresql://user:secret@[::1]:5432/trixora")
            .expect("URL should parse");

        assert_eq!(info.host, "::1");
        assert_eq!(info.port, 5432);
    }

    #[test]
    fn uses_default_port_when_missing() {
        let info = PgConnectionInfo::parse("postgres://user:secret@localhost/trixora")
            .expect("URL should parse");

        assert_eq!(info.port, 5432);
    }

    #[test]
    fn rejects_non_postgres_url() {
        assert!(PgConnectionInfo::parse("mysql://user:secret@localhost/db").is_err());
    }

    #[test]
    fn sanitizes_database_name_for_file_name() {
        assert_eq!(sanitize_component("db pos/trixora"), "db_pos_trixora");
    }

    #[test]
    fn truncates_long_text() {
        assert_eq!(truncate_chars("abcdef", 4), "abcd…");
        assert_eq!(truncate_chars("abc", 4), "abc");
    }
}

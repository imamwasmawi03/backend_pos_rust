//! Akses penyimpanan berkas backup database.
//!
//! Berkas sengaja disimpan di luar folder `public` supaya tidak bisa diunduh
//! tanpa autentikasi. Semua nama berkas divalidasi agar tidak terjadi path
//! traversal.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use tokio::fs;

use crate::dtos::dto_database_backup::BackupFileItem;

const DEFAULT_BACKUP_DIR: &str = "./src/storage/backups/database";
const ALLOWED_EXTENSIONS: [&str; 4] = ["dump", "sql", "backup", "tar"];

/// Error akses berkas backup.
#[derive(Debug)]
pub enum BackupFileError {
    /// Nama berkas tidak aman / ekstensi tidak didukung.
    InvalidName(String),
    /// Berkas tidak ditemukan.
    NotFound,
    /// Kegagalan I/O lainnya.
    Io(std::io::Error),
}

impl From<std::io::Error> for BackupFileError {
    fn from(error: std::io::Error) -> Self {
        if error.kind() == std::io::ErrorKind::NotFound {
            BackupFileError::NotFound
        } else {
            BackupFileError::Io(error)
        }
    }
}

pub struct DatabaseBackupRepository;

impl DatabaseBackupRepository {
    /// Lokasi penyimpanan backup (`DATABASE_BACKUP_DIR` atau default).
    pub fn base_dir() -> PathBuf {
        std::env::var("DATABASE_BACKUP_DIR")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_BACKUP_DIR))
    }

    /// Pastikan folder backup tersedia.
    pub async fn ensure_base_dir() -> std::io::Result<PathBuf> {
        let dir = Self::base_dir();
        fs::create_dir_all(&dir).await?;
        Ok(dir)
    }

    /// Validasi nama berkas: hanya satu komponen, ekstensi didukung, dan
    /// karakter dibatasi agar aman dipakai di path maupun header HTTP.
    pub fn validate_file_name(file_name: &str) -> Result<(), String> {
        if file_name.is_empty() || file_name.len() > 255 {
            return Err("Nama file backup tidak valid".to_string());
        }

        if file_name.starts_with('.') {
            return Err("Nama file backup tidak valid".to_string());
        }

        let is_single_component = Path::new(file_name)
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == file_name);
        if !is_single_component {
            return Err("Nama file backup tidak valid".to_string());
        }

        if !file_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return Err("Nama file backup tidak valid".to_string());
        }

        let extension = Path::new(file_name)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if !ALLOWED_EXTENSIONS.contains(&extension.as_str()) {
            return Err("Ekstensi file backup tidak didukung".to_string());
        }

        Ok(())
    }

    pub fn path_for(file_name: &str) -> Result<PathBuf, BackupFileError> {
        Self::validate_file_name(file_name).map_err(BackupFileError::InvalidName)?;
        Ok(Self::base_dir().join(file_name))
    }

    /// Daftar berkas backup, terbaru lebih dulu.
    pub async fn list() -> Result<Vec<BackupFileItem>, BackupFileError> {
        let dir = Self::ensure_base_dir().await?;
        let mut entries = fs::read_dir(dir).await?;
        let mut items = Vec::new();

        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            let Some(file_name) = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_string)
            else {
                continue;
            };

            if Self::validate_file_name(&file_name).is_err() {
                continue;
            }

            let Ok(metadata) = entry.metadata().await else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }

            items.push(backup_item(
                file_name,
                metadata.len(),
                modified_at(&metadata),
            ));
        }

        items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(items)
    }

    /// Buka berkas backup untuk diunduh.
    pub async fn open(file_name: &str) -> Result<(fs::File, BackupFileItem), BackupFileError> {
        let path = Self::path_for(file_name)?;
        let file = fs::File::open(path).await?;
        let metadata = file.metadata().await?;
        if !metadata.is_file() {
            return Err(BackupFileError::NotFound);
        }

        Ok((
            file,
            backup_item(
                file_name.to_string(),
                metadata.len(),
                modified_at(&metadata),
            ),
        ))
    }

    /// Hapus satu berkas backup.
    pub async fn remove(file_name: &str) -> Result<(), BackupFileError> {
        let path = Self::path_for(file_name)?;
        fs::remove_file(path).await?;
        Ok(())
    }
}

pub fn backup_item(file_name: String, size_bytes: u64, modified: DateTime<Utc>) -> BackupFileItem {
    BackupFileItem {
        format: format_from_name(&file_name),
        file_name,
        size_bytes,
        created_at: modified.to_rfc3339(),
    }
}

fn format_from_name(file_name: &str) -> String {
    match Path::new(file_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("dump") | Some("backup") | Some("tar") => "custom".to_string(),
        Some("sql") => "plain".to_string(),
        _ => "unknown".to_string(),
    }
}

fn modified_at(metadata: &std::fs::Metadata) -> DateTime<Utc> {
    metadata
        .modified()
        .map(DateTime::<Utc>::from)
        .unwrap_or_else(|_| Utc::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_generated_backup_name() {
        assert!(DatabaseBackupRepository::validate_file_name(
            "trixora_20261204_101500_ab12cd34.dump"
        )
        .is_ok());
    }

    #[test]
    fn rejects_path_traversal() {
        assert!(DatabaseBackupRepository::validate_file_name("../secret.dump").is_err());
        assert!(DatabaseBackupRepository::validate_file_name("folder/secret.dump").is_err());
        assert!(DatabaseBackupRepository::validate_file_name("folder\\secret.dump").is_err());
        assert!(DatabaseBackupRepository::validate_file_name("..dump").is_err());
    }

    #[test]
    fn rejects_unsupported_extension() {
        assert!(DatabaseBackupRepository::validate_file_name("backup.exe").is_err());
    }

    #[test]
    fn maps_extension_to_format() {
        assert_eq!(format_from_name("a.dump"), "custom");
        assert_eq!(format_from_name("a.sql"), "plain");
        assert_eq!(format_from_name("a.backup"), "custom");
    }
}

//! Data fitur backup database PostgreSQL untuk SUPER_ADMIN.

use serde::Serialize;
use utoipa::ToSchema;

/// Satu berkas backup database yang tersimpan di server.
#[derive(Debug, Serialize, ToSchema)]
pub struct BackupFileItem {
    /// Nama berkas backup (tanpa path).
    pub file_name: String,
    /// Ukuran berkas dalam byte.
    pub size_bytes: u64,
    /// Waktu berkas dibuat/diperbarui (RFC 3339, UTC).
    pub created_at: String,
    /// Format backup: `custom` (pg_dump -Fc) atau `plain` (SQL).
    pub format: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseBackupList {
    pub status: String,
    pub message: String,
    pub data: Vec<BackupFileItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseBackup {
    pub status: String,
    pub message: String,
    pub data: BackupFileItem,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponseBackupDeleted {
    pub status: String,
    pub message: String,
    pub file_name: String,
}

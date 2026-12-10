//! Integrasi WhatsApp: runtime sesi, API, notifikasi, dan struk.
//!
//! Struktur:
//! - [`status`]: enum status sesi aplikasi.
//! - [`manager`]: registry runtime, worker Tokio per sesi, QR/pesan realtime.
//! - [`receipt`]: penyusun teks struk dari data order yang sudah tersimpan.
//! - [`ws`]: endpoint WebSocket untuk QR/status realtime.
//!
//! Aturan bisnis + HTTP ada di `services::whatsapp_service` dan
//! `handlers::whatsapp_handlers` sesuai struktur proyek.

pub mod dispatch;
pub mod header;
pub mod manager;
pub mod receipt;
pub mod status;
pub mod ws;

pub use manager::WhatsAppManager;

/// Muat sesi aktif saat server start dan sambungkan kembali.
///
/// Hanya sesi `enabled` yang belum `LOGGED_OUT` yang dipulihkan; status lain
/// dibiarkan agar admin bisa memutuskan pairing ulang.
pub async fn autostart(manager: std::sync::Arc<WhatsAppManager>) {
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

    let rows = match entity::whatsapp_sessions::Entity::find()
        .filter(entity::whatsapp_sessions::Column::Enabled.eq(true))
        .filter(entity::whatsapp_sessions::Column::Status.ne("LOGGED_OUT"))
        .all(manager.pg())
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!("Gagal memuat sesi whatsapp saat start: {e}");
            return;
        }
    };

    for session in rows {
        if let Err(e) = manager.start(session.id, session.device_slot).await {
            tracing::error!(
                "Gagal memulai ulang sesi whatsapp {} (slot {}): {}",
                session.id,
                session.device_slot,
                e
            );
        }
    }
}

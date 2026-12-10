//! Konfigurasi runtime integrasi WhatsApp.
//!
//! Semua nilai dibaca sekali dari environment lewat [`lazy_static`]. Tidak ada
//! secret yang diekspos ke REST: kredensial sesi hidup di database SQLite
//! milik crate `whatsapp-rust` pada `WHATSAPP_DB_PATH`.

use std::env;

use dotenv::dotenv;
use lazy_static::lazy_static;

lazy_static! {
    /// Lokasi database SQLite (shared) milik `whatsapp-rust`.
    ///
    /// Satu file menampung semua akun (satu device per slot). Relatif terhadap
    /// working directory server. Gunakan path absolut di production.
    pub static ref WHATSAPP_DB_PATH: String = read_or("WHATSAPP_DB_PATH", "./storage/whatsapp/whatsapp.db");

    /// Direktori penyimpanan lokal (dipakai juga untuk backup dsb).
    pub static ref WHATSAPP_STORE_PATH: String = read_or("WHATSAPP_STORE_PATH", "./storage/whatsapp");

    /// Aktif/nonaktifkan fitur secara global (default aktif).
    pub static ref WHATSAPP_ENABLED: bool = read_bool("WHATSAPP_ENABLED", true);

    /// Muat semua sesi aktif saat server start dan sambungkan kembali.
    pub static ref WHATSAPP_AUTOSTART: bool = read_bool("WHATSAPP_AUTOSTART", true);

    /// Lewati sinkronisasi history chat (lebih cepat & ringan untuk POS).
    pub static ref WHATSAPP_SKIP_HISTORY_SYNC: bool = read_bool("WHATSAPP_SKIP_HISTORY_SYNC", true);
}

fn read_or(key: &str, default: &str) -> String {
    dotenv().ok();
    match env::var(key) {
        Ok(value) if !value.trim().is_empty() => value,
        _ => default.to_string(),
    }
}

fn read_bool(key: &str, default: bool) -> bool {
    dotenv().ok();
    match env::var(key) {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        _ => default,
    }
}

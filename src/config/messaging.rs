//! Konfigurasi antrean pesan WhatsApp (RabbitMQ).
//!
//! Fitur broadcast/campaign/reminder memakai antrean agar pengiriman tidak
//! memblokir request HTTP dan bisa dipulihkan setelah restart. Bila RabbitMQ
//! tidak tersedia, aplikasi otomatis memakai antrean in-process (fallback)
//! sehingga POS tetap berjalan.

use std::env;

use dotenv::dotenv;
use lazy_static::lazy_static;

lazy_static! {
    /// Aktifkan RabbitMQ (default aktif). Bila koneksi gagal saat startup,
    /// backend jatuh ke antrean in-process dan mencatat warning.
    pub static ref RABBITMQ_ENABLED: bool = read_bool("RABBITMQ_ENABLED", true);

    /// URL AMQP. Virtual host `/` harus di-escape menjadi `%2f`.
    pub static ref RABBITMQ_URL: String =
        read_or("RABBITMQ_URL", "amqp://guest:guest@127.0.0.1:5672/%2f");

    /// Nama queue durable untuk job pengiriman WhatsApp.
    pub static ref RABBITMQ_QUEUE: String =
        read_or("RABBITMQ_QUEUE", "pos.whatsapp.messaging");

    /// Jumlah pesan yang boleh diproses bersamaan oleh satu consumer.
    pub static ref RABBITMQ_PREFETCH: u16 = read_u16("RABBITMQ_PREFETCH", 10);

    /// Jeda minimal antar pengiriman (dipakai worker bila perlu).
    pub static ref MESSAGING_MIN_GAP_MS: u64 = read_u64("MESSAGING_MIN_GAP_MS", 50);

    /// Interval scheduler (detik) untuk reminder & campaign terjadwal.
    pub static ref MESSAGING_SCHEDULER_INTERVAL_SECS: u64 =
        read_u64("MESSAGING_SCHEDULER_INTERVAL_SECS", 20);

    /// Jumlah maksimum job yang dimasukkan ke antrean per tick scheduler.
    pub static ref MESSAGING_BATCH_SIZE: u64 = read_u64("MESSAGING_BATCH_SIZE", 200);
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

fn read_u16(key: &str, default: u16) -> u16 {
    dotenv().ok();
    env::var(key)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

fn read_u64(key: &str, default: u64) -> u64 {
    dotenv().ok();
    env::var(key)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

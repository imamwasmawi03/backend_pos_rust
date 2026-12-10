use std::env;

use dotenv::dotenv;
use lazy_static::lazy_static;

lazy_static! {
    pub static ref DATABASE_URL: String = set_database();
    /// Secret tunggal untuk menandatangani & memverifikasi JWT.
    /// Hanya dibaca dari `JWT_SECRET`; `TOKEN` lama tidak dipakai lagi.
    pub static ref TOKEN: String = set_jwt_secret();
    pub static ref API_KEY: String = set_api_key();
    pub static ref REDIS_URL: String = set_redis_url();
    pub static ref DISCORD_LOGGING: String = set_discord_logging_key();
}

fn set_database() -> String {
    dotenv().ok();
    env::var("DATABASE_URL").unwrap()
}
fn set_redis_url() -> String {
    dotenv().ok();
    env::var("REDIS_URL").unwrap()
}

/// Satu-satunya sumber secret JWT.
/// `JWT_SECRET` wajib ada; nilai `TOKEN` (lama) hanya dijadikan fallback
/// agar deployment lama tidak langsung mati, tetapi memunculkan warning.
fn set_jwt_secret() -> String {
    dotenv().ok();
    match env::var("JWT_SECRET") {
        Ok(value) if !value.trim().is_empty() => value,
        _ => match env::var("TOKEN") {
            Ok(value) if !value.trim().is_empty() => {
                tracing::warn!(
                    "JWT_SECRET belum di-set; fallback ke TOKEN. Segera set JWT_SECRET."
                );
                value
            }
            _ => panic!("JWT_SECRET must be set in .env"),
        },
    }
}

fn set_api_key() -> String {
    dotenv().ok();
    env::var("API_KEY").unwrap()
}

fn set_discord_logging_key() -> String {
    dotenv().ok();
    env::var("DISCORD_LOGGING").unwrap()
}

//! Data publik untuk halaman landing (`/welcome`).
//!
//! Endpoint publik hanya mengembalikan data yang aman ditampilkan tanpa
//! login: paket langganan aktif dan informasi dasar toko. Data pemilik,
//! email, serta nomor kontak tidak ikut dikirim.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// Satu toko yang ditampilkan di halaman landing.
#[derive(Debug, Serialize, ToSchema)]
pub struct PublicStoreItem {
    pub id: i32,
    pub name_store: String,
    pub addres_store: String,
    /// Waktu toko terdaftar (RFC 3339).
    pub created_at: Option<String>,
}

/// Ringkasan daftar toko publik.
#[derive(Debug, Serialize, ToSchema)]
pub struct PublicStores {
    /// Total seluruh toko, bukan hanya yang dikembalikan pada `stores`.
    pub total: i64,
    /// Toko terbaru, dibatasi oleh query `limit`.
    pub stores: Vec<PublicStoreItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ResponsePublicStores {
    pub status: String,
    pub message: String,
    pub data: PublicStores,
}

/// Query daftar toko publik.
#[derive(Debug, Deserialize, ToSchema, IntoParams)]
pub struct PublicStoresQuery {
    /// Jumlah toko yang ditampilkan (1-12, default 4).
    #[param(minimum = 1, maximum = 12)]
    pub limit: Option<u64>,
}

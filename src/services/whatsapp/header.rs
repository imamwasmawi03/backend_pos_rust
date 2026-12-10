//! Header identitas toko untuk setiap pesan WhatsApp keluar.
//!
//! Semua pesan keluar (balasan bot, konfirmasi pembayaran, QRIS, struk, pesan
//! manual, reminder, dan kampanye) diawali identitas toko agar pelanggan tahu
//! dari toko mana pesan berasal. Header berisi nama toko, alamat, dan nomor
//! telepon yang diisi pada pengaturan toko.

use sea_orm::{DatabaseConnection, EntityTrait};

/// Muat data toko yang dibutuhkan header.
async fn load_store(db: &DatabaseConnection, store_id: i32) -> Option<entity::stores::Model> {
    match entity::stores::Entity::find_by_id(store_id).one(db).await {
        Ok(store) => store,
        Err(error) => {
            tracing::warn!("WhatsApp header: gagal memuat toko {store_id}: {error}");
            None
        }
    }
}

/// Awali `content` dengan identitas toko.
///
/// Header dilewati bila toko tidak ditemukan, semua field identitas kosong,
/// atau pesan sudah memuat nama toko dan nomor teleponnya (misalnya struk yang
/// memang sudah menyusun header sendiri). Ini membuat pemanggilan berulang
/// tetap aman.
pub async fn apply(db: &DatabaseConnection, store_id: i32, content: &str) -> String {
    let Some(store) = load_store(db, store_id).await else {
        return content.to_string();
    };

    let name = store.name_store.trim();
    let address = store.addres_store.trim();
    let phone = store.number_store.trim();

    if name.is_empty() && address.is_empty() && phone.is_empty() {
        return content.to_string();
    }

    // Pesan yang sudah menyebut nama toko dan nomor teleponnya tidak perlu
    // ditambah header lagi (contoh: teks struk).
    let has_name = name.is_empty() || content.contains(name);
    let has_phone = phone.is_empty() || content.contains(phone);
    if has_name && has_phone {
        return content.to_string();
    }

    let mut lines: Vec<String> = Vec::with_capacity(3);
    if !name.is_empty() {
        lines.push(format!("*{name}*"));
    }
    if !address.is_empty() {
        lines.push(address.to_string());
    }
    if !phone.is_empty() {
        lines.push(format!("Telp: {phone}"));
    }

    format!("{}\n\n{}", lines.join("\n"), content)
}

use argon2::password_hash::PasswordHasher;
use argon2::{Argon2, PasswordHash, PasswordVerifier};

/// Hash password dengan Argon2id (default params).
/// Mengembalikan string format PHC (mencakup salt & parameter).
pub fn hash_password(password: &str) -> Result<String, String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|e| e.to_string())
}

/// Versi async dari [`hash_password`] untuk dipakai di dalam async handler.
///
/// Argon2 bersifat CPU-heavy, jadi dijalankan di blocking thread pool agar
/// tidak menahan worker runtime Tokio.
pub async fn hash_password_async(password: &str) -> Result<String, String> {
    let owned = password.to_owned();
    tokio::task::spawn_blocking(move || hash_password(&owned))
        .await
        .map_err(|e| e.to_string())?
}

/// Verifikasi password terhadap hash Argon2 (format PHC: `$argon2id$...`).
/// Ok(true)  = password cocok
/// Ok(false) = password salah
/// Err(_)    = hash di database rusak / bukan format Argon2
pub fn verify_password(plain: &str, hashed: &str) -> Result<bool, String> {
    let parsed = PasswordHash::new(hashed).map_err(|e| e.to_string())?;
    Ok(Argon2::default()
        .verify_password(plain.as_bytes(), &parsed)
        .is_ok())
}

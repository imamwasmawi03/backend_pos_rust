use sha2::{Digest, Sha256};
use std::fmt::Write;

/// SHA-256 hex digest (64 karakter).
///
/// Token reset password berentropi tinggi (UUID v4), jadi SHA-256 cukup —
/// berbeda dengan password yang harus memakai hash lambat seperti Argon2.
pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let bytes: &[u8] = digest.as_ref();
    bytes.iter().fold(String::with_capacity(64), |mut out, b| {
        let _ = write!(out, "{:02x}", b);
        out
    })
}

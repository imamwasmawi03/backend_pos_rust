//! Resolusi path aset relatif ke root proyek.
//!
//! Saat dijalankan lewat `cargo run`, cwd biasanya adalah root proyek sehingga
//! path relatif seperti `public/models/...` aman. Namun bila binary dijalankan
//! langsung dari `target/release` (mis. lewat IDE, debugger, atau double-click),
//! cwd berbeda dan model/upload tidak ditemukan.
//!
//! Helper ini mencari lokasi yang benar berdasarkan urutan:
//! 1. Env `APP_BASE_DIR` (mis. `/app` saat Docker).
//! 2. Current working directory.
//! 3. Folder binary, lalu dua level parent-nya (`target/release` -> `target` -> root).
//! 4. `CARGO_MANIFEST_DIR` (root proyek saat build).

use std::path::{Path, PathBuf};

/// Env opsional untuk memaksa root proyek.
const BASE_DIR_ENV: &str = "APP_BASE_DIR";

fn candidate_bases() -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();

    if let Ok(dir) = std::env::var(BASE_DIR_ENV) {
        if !dir.trim().is_empty() {
            bases.push(PathBuf::from(dir));
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        bases.push(cwd);
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            bases.push(exe_dir.to_path_buf());

            // target/<profile>/app.exe -> target/<profile> -> target -> root
            let mut ancestor = exe_dir.parent();
            for _ in 0..2 {
                let Some(dir) = ancestor else { break };
                bases.push(dir.to_path_buf());
                ancestor = dir.parent();
            }
        }
    }

    bases.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));

    bases
}

/// Kembalikan path absolut pertama yang ada.
///
/// Bila tidak ada yang cocok, path relatif dikembalikan apa adanya supaya
/// pesan error tetap informatif.
pub fn resolve(relative: impl AsRef<Path>) -> PathBuf {
    let relative = relative.as_ref();

    if relative.is_absolute() {
        return relative.to_path_buf();
    }

    for base in candidate_bases() {
        let candidate = base.join(relative);
        if candidate.exists() {
            return candidate;
        }
    }

    relative.to_path_buf()
}

/// Direktori `public/` (model ONNX, upload, aset statis).
pub fn public_dir() -> PathBuf {
    resolve("public")
}

/// Direktori upload default (`public/uploads`), dapat ditimpa env `UPLOAD_DIR`.
pub fn upload_dir() -> PathBuf {
    std::env::var("UPLOAD_DIR")
        .ok()
        .filter(|dir| !dir.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| public_dir().join("uploads"))
}

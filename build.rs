//! Build script helpers.
//!
//! Feature `copy-dylibs` milik `ort-sys` mencoba membuat symlink/copy DLL native
//! (mis. `DirectML.dll`) ke `target/<profile>`, `target/<profile>/examples`, dan
//! `target/<profile>/deps`. Pada build bersih dua folder terakhir belum tentu
//! ada sehingga build script `ort-sys` panic dan `cargo build` gagal.
//!
//! Karena itu dependency `ort` di `Cargo.toml` memakai `default-features = false`
//! (tanpa `copy-dylibs`), dan penyalinan DLL dilakukan di sini setelah `ort-sys`
//! selesai mengunduh binary prebuilt-nya.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    // Hanya relevan di Windows; DirectML.dll adalah satu-satunya dylib runtime
    // untuk build statis ONNX Runtime.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let Some(lib_dir) = locate_ort_binaries() else {
        println!(
            "cargo:warning=Folder binary ort.pyke.io tidak ditemukan, DLL native tidak disalin."
        );
        return;
    };

    let Some(out_dir) = profile_dir() else {
        return;
    };

    for dir in [
        out_dir.clone(),
        out_dir.join("examples"),
        out_dir.join("deps"),
    ] {
        if fs::create_dir_all(&dir).is_err() {
            continue;
        }
        copy_dlls(&lib_dir, &dir);
    }
}

/// Direktori `target/<profile>` berdasarkan `OUT_DIR` build script ini.
fn profile_dir() -> Option<PathBuf> {
    let out_dir = PathBuf::from(env::var("OUT_DIR").ok()?);
    // OUT_DIR = target/<profile>/build/<crate>-<hash>/out
    out_dir.ancestors().nth(3).map(Path::to_path_buf)
}

/// Cari folder yang berisi DLL native hasil unduhan `ort-sys`.
///
/// Urutan pencarian:
/// 1. `ORT_LIB_LOCATION` / `ORT_LIB_PATH` bila diatur pengguna.
/// 2. Cache `%LOCALAPPDATA%\ort.pyke.io\dfbin\<target-triple>\<hash>`.
fn locate_ort_binaries() -> Option<PathBuf> {
    for var in ["ORT_LIB_LOCATION", "ORT_LIB_PATH"] {
        if let Ok(path) = env::var(var) {
            let path = PathBuf::from(path);
            if path.is_dir() {
                return Some(path);
            }
        }
    }

    let target = env::var("TARGET").ok()?;
    let local_app_data = env::var("LOCALAPPDATA").ok()?;
    let base = PathBuf::from(local_app_data)
        .join("ort.pyke.io")
        .join("dfbin")
        .join(target);

    if !base.is_dir() {
        return None;
    }

    // Setiap hash binary punya subfolder sendiri; ambil yang berisi DLL.
    for entry in fs::read_dir(&base).ok()?.flatten() {
        let dir = entry.path();
        if dir.is_dir() && contains_dll(&dir) {
            return Some(dir);
        }
    }

    None
}

fn contains_dll(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            })
        })
        .unwrap_or(false)
}

fn copy_dlls(source: &Path, destination: &Path) {
    let Ok(entries) = fs::read_dir(source) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let is_dll = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"));
        if !is_dll {
            continue;
        }

        let Some(file_name) = path.file_name() else {
            continue;
        };
        let dest = destination.join(file_name);
        if dest.exists() {
            continue;
        }

        match fs::copy(&path, &dest) {
            Ok(_) => println!("menyalin {} -> {}", path.display(), dest.display()),
            Err(err) => println!("cargo:warning=gagal menyalin {}: {err}", path.display()),
        }
    }
}

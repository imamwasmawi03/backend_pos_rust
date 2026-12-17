// use bytes::Bytes;
// use chrono::Local;
// use std::path::Path;
// use tokio::fs::File;
// use tokio::io::AsyncWriteExt;
// use tokio::process::Command;
// use uuid::Uuid;

// pub async fn process_image(
//     image_bytes: Bytes,
//     filename: String,
//     mime: String,
// ) -> Result<String, String> {
//     const ALLOWED_EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "xlsx"];
//     const MAX_FILE_SIZE: usize = 50 * 1024 * 1024;
//     const UPLOAD_DIR: &str = "./public/uploads";

//     if image_bytes.len() > MAX_FILE_SIZE {
//         return Err(format!(
//             "File size exceeds limit (max {} bytes)",
//             MAX_FILE_SIZE
//         ));
//     }

//     let extension = Path::new(&filename)
//         .extension()
//         .and_then(|ext| ext.to_str())
//         .map(|ext| ext.to_lowercase())
//         .ok_or_else(|| "File has no extension".to_string())?;

//     if !ALLOWED_EXTENSIONS.contains(&extension.as_str()) {
//         return Err(format!(
//             "File type not allowed: ext='{}', mime='{}'",
//             extension, mime
//         ));
//     }

//     let expected_mime = match extension.as_str() {
//         "jpg" | "jpeg" => "image/jpeg",
//         "png" => "image/png",
//         "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
//         _ => "",
//     };
//     if !mime.is_empty() && !mime.contains(expected_mime) {
//         return Err(format!(
//             "MIME type mismatch: expected '{}', got '{}'",
//             expected_mime, mime
//         ));
//     }

//     let valid_magic = match extension.as_str() {
//         "jpg" | "jpeg" => image_bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
//         "png" => image_bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]),
//         "xlsx" => image_bytes.starts_with(&[0x50, 0x4B, 0x03, 0x04]),
//         _ => false,
//     };
//     if !valid_magic {
//         return Err("File content does not match its extension (invalid magic bytes)".to_string());
//     }

//     tokio::fs::create_dir_all(UPLOAD_DIR)
//         .await
//         .map_err(|e| format!("Failed to create directory: {}", e))?;

//     let unique_name = format!("{}.{}", Uuid::new_v4(), extension);
//     let filepath = Path::new(UPLOAD_DIR).join(&unique_name);

//     // ── Kompresi gambar ───────────────────────────────────────────────────────
//     let final_bytes: Vec<u8> = if ["jpg", "jpeg", "png"].contains(&extension.as_str()) {
//         tokio::task::spawn_blocking({
//             let image_bytes = image_bytes.clone();
//             let extension = extension.clone();
//             move || -> Result<Vec<u8>, String> {
//                 let img = image::load_from_memory(&image_bytes)
//                     .map_err(|e| format!("Failed to decode image: {}", e))?;

//                 // Resize jika lebih dari 1920px
//                 let img = if img.width() > 1920 || img.height() > 1920 {
//                     img.resize(1920, 1920, image::imageops::FilterType::Lanczos3)
//                 } else {
//                     img
//                 };

//                 let mut buf = std::io::Cursor::new(Vec::new());
//                 match extension.as_str() {
//                     "jpg" | "jpeg" => {
//                         img.write_to(&mut buf, image::ImageFormat::Jpeg)
//                             .map_err(|e| format!("Failed to compress JPEG: {}", e))?;
//                     }
//                     "png" => {
//                         img.write_to(&mut buf, image::ImageFormat::Png)
//                             .map_err(|e| format!("Failed to compress PNG: {}", e))?;
//                     }
//                     _ => {}
//                 }
//                 Ok(buf.into_inner())
//             }
//         })
//         .await
//         .map_err(|e| format!("Compression task failed: {}", e))??
//     } else {
//         image_bytes.to_vec()
//     };

//     // ── Simpan file hasil kompresi ────────────────────────────────────────────
//     let mut file = File::create(&filepath)
//         .await
//         .map_err(|e| format!("Failed to create file: {}", e))?;

//     file.write_all(&final_bytes).await.map_err(|e| {
//         let _ = std::fs::remove_file(&filepath);
//         format!("Failed to write file: {}", e)
//     })?;

//     file.flush()
//         .await
//         .map_err(|e| format!("Failed to flush file: {}", e))?;

//     tracing::info!(
//         original_size = image_bytes.len(),
//         compressed_size = final_bytes.len(),
//         "Image compressed"
//     );

//     // ── ExifTool ──────────────────────────────────────────────────────────────
//     if ["jpg", "jpeg", "png"].contains(&extension.as_str()) {
//         let ver_check = Command::new("exiftool").arg("-ver").output().await;

//         if ver_check.is_ok() {
//             let now = Local::now().format("%Y:%m:%d %H:%M:%S").to_string();
//             let filepath_str = filepath
//                 .to_str()
//                 .ok_or_else(|| "Invalid filepath encoding".to_string())?;

//             let output = Command::new("exiftool")
//                 .args([
//                     &format!("-DateTimeOriginal={}", now),
//                     "-gps:all=",
//                     "-overwrite_original",
//                     filepath_str,
//                 ])
//                 .output()
//                 .await
//                 .map_err(|e| format!("Failed to execute exiftool: {}", e))?;

//             if !output.status.success() {
//                 tracing::warn!(
//                     "ExifTool processing failed: {}",
//                     String::from_utf8_lossy(&output.stderr)
//                 );
//             }
//         } else {
//             tracing::warn!("exiftool not installed - skipping metadata processing");
//         }
//     }

//     Ok(unique_name)
// }
//! Secure upload helper for JPEG / PNG / XLSX.
//!
//! Cargo.toml:
//!   bytes     = "1"
//!   image     = { version = "0.25.6", default-features = false, features = ["jpeg", "png"] }
//!   thiserror = "1"
//!   tokio     = { version = "1", features = ["fs", "io-util", "rt", "macros"] }
//!   tracing   = "0.1"
//!   uuid      = { version = "1", features = ["v4"] }
//!   zip       = { version = "2", default-features = false, features = ["deflate"] }

use bytes::Bytes;
use image::{
    codecs::{
        jpeg::JpegEncoder,
        png::{CompressionType, FilterType as PngFilter, PngEncoder},
    },
    metadata::Orientation,
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits,
};
use std::{
    io::{Cursor, Read},
    path::{Path, PathBuf},
};
use thiserror::Error;
use tokio::{fs::OpenOptions, io::AsyncWriteExt};
use uuid::Uuid;

// ── Limits ────────────────────────────────────────────────────────────────────
const MAX_FILE_SIZE: usize = 50 * 1024 * 1024; // compressed upload size
const MAX_IMAGE_SIDE: u32 = 10_000; // reject before decoding anything bigger
const MAX_DECODE_ALLOC: u64 = 512 * 1024 * 1024; // decoder memory cap
const RESIZE_TO: u32 = 1920;
const JPEG_QUALITY: u8 = 80;

const XLSX_MAX_ENTRIES: usize = 5_000;
const XLSX_MAX_TOTAL_UNCOMPRESSED: u64 = 200 * 1024 * 1024;
const XLSX_MAX_REQUIRED_XML: u64 = 20 * 1024 * 1024;

/// Directory comes from config/env, not the current working directory.
fn upload_dir() -> PathBuf {
    crate::config::paths::upload_dir()
}

// ── Errors ────────────────────────────────────────────────────────────────────
#[derive(Debug, Error)]
pub enum UploadError {
    #[error("File is empty")]
    Empty,
    #[error("File size exceeds limit (max {0} bytes)")]
    TooLarge(usize),
    #[error("File has no extension")]
    NoExtension,
    #[error("File type not allowed")]
    UnsupportedType,
    #[error("MIME type does not match the file extension")]
    MimeMismatch,
    #[error("File content does not match its extension")]
    InvalidContent,
    #[error("Image dimensions or memory requirements exceed limits")]
    ImageLimits,
    #[error("Spreadsheet is invalid or exceeds limits")]
    InvalidSpreadsheet,
    /// Detail is only for logs; never shown to the client.
    #[error("Internal server error")]
    Internal(String),
}

impl UploadError {
    /// Suggested HTTP status code for the caller to map to.
    pub fn status(&self) -> u16 {
        match self {
            Self::Empty | Self::NoExtension | Self::InvalidContent | Self::InvalidSpreadsheet => {
                400
            }
            Self::TooLarge(_) => 413,
            Self::UnsupportedType | Self::MimeMismatch => 415,
            Self::ImageLimits => 422,
            Self::Internal(_) => 500,
        }
    }

    fn internal(ctx: &str, e: impl std::fmt::Display) -> Self {
        Self::Internal(format!("{ctx}: {e}"))
    }
}

// ── File kinds ────────────────────────────────────────────────────────────────
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Jpeg,
    Png,
    Xlsx,
}

impl Kind {
    fn from_extension(ext: &str) -> Option<Self> {
        match ext {
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "png" => Some(Self::Png),
            "xlsx" => Some(Self::Xlsx),
            _ => None,
        }
    }

    fn allowed_mimes(self) -> &'static [&'static str] {
        match self {
            Self::Jpeg => &["image/jpeg", "image/jpg"],
            Self::Png => &["image/png"],
            Self::Xlsx => &["application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"],
        }
    }

    fn magic_ok(self, b: &[u8]) -> bool {
        match self {
            Self::Jpeg => b.starts_with(&[0xFF, 0xD8, 0xFF]),
            Self::Png => b.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
            Self::Xlsx => b.starts_with(&[0x50, 0x4B, 0x03, 0x04]),
        }
    }

    fn out_extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Xlsx => "xlsx",
        }
    }
}

// ── File input / policy ───────────────────────────────────────────────────────
/// File yang diunggah: isi, nama asli, dan MIME dari klien.
#[derive(Debug, Clone)]
pub struct UploadFile {
    pub bytes: Bytes,
    pub filename: String,
    pub mime: String,
}

/// Batasan upload yang dapat disesuaikan per fitur.
///
/// Default mengizinkan semua tipe yang didukung helper dengan batas global.
/// Gunakan [`UploadPolicy::image`] untuk endpoint yang hanya menerima gambar.
#[derive(Debug, Clone, Copy)]
pub struct UploadPolicy {
    pub max_size: usize,
    pub allow_jpeg: bool,
    pub allow_png: bool,
    pub allow_xlsx: bool,
}

impl Default for UploadPolicy {
    fn default() -> Self {
        Self {
            max_size: MAX_FILE_SIZE,
            allow_jpeg: true,
            allow_png: true,
            allow_xlsx: true,
        }
    }
}

impl UploadPolicy {
    /// Hanya JPEG/PNG dengan batas ukuran tertentu (mis. 5 MB untuk produk/QRIS).
    pub fn image(max_size: usize) -> Self {
        Self {
            max_size,
            allow_jpeg: true,
            allow_png: true,
            allow_xlsx: false,
        }
    }

    fn allows(&self, kind: Kind) -> bool {
        match kind {
            Kind::Jpeg => self.allow_jpeg,
            Kind::Png => self.allow_png,
            Kind::Xlsx => self.allow_xlsx,
        }
    }

    /// Validasi ringan (ukuran, ekstensi, MIME, magic bytes) tanpa decode.
    /// Dipakai pemanggil yang perlu memeriksa input sebelum proses mahal.
    pub fn check(&self, bytes: &[u8], filename: &str, mime: &str) -> Result<(), UploadError> {
        self.resolve(bytes, filename, mime).map(|_| ())
    }

    fn resolve(&self, bytes: &[u8], filename: &str, mime: &str) -> Result<Kind, UploadError> {
        // 1. Size
        if bytes.is_empty() {
            return Err(UploadError::Empty);
        }
        if bytes.len() > self.max_size {
            return Err(UploadError::TooLarge(self.max_size));
        }

        // 2. Extension (only the extension of the client name is ever used)
        let ext = Path::new(filename)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .ok_or(UploadError::NoExtension)?;
        let kind = Kind::from_extension(&ext).ok_or(UploadError::UnsupportedType)?;
        if !self.allows(kind) {
            return Err(UploadError::UnsupportedType);
        }

        // 3. MIME: client-supplied and advisory, but if present it must match exactly
        let mime_norm = mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !mime_norm.is_empty() && !kind.allowed_mimes().contains(&mime_norm.as_str()) {
            return Err(UploadError::MimeMismatch);
        }

        // 4. Magic bytes (cheap pre-check)
        if !kind.magic_ok(bytes) {
            return Err(UploadError::InvalidContent);
        }

        Ok(kind)
    }
}

// ── Public API ────────────────────────────────────────────────────────────────
/// Validates, sanitizes and stores an uploaded JPEG/PNG/XLSX using the default
/// policy. Returns the stored (random UUID) file name.
pub async fn process_upload(
    bytes: Bytes,
    filename: String,
    mime: String,
) -> Result<String, UploadError> {
    process_upload_with(bytes, filename, mime, &UploadPolicy::default()).await
}

/// Seperti [`process_upload`], tetapi memakai batasan/tipe file dari `policy`.
pub async fn process_upload_with(
    bytes: Bytes,
    filename: String,
    mime: String,
    policy: &UploadPolicy,
) -> Result<String, UploadError> {
    let kind = policy.resolve(&bytes, &filename, &mime)?;

    // Deep validation / sanitising on a blocking thread
    let (final_bytes, out_ext) = tokio::task::spawn_blocking(move || match kind {
        Kind::Jpeg | Kind::Png => process_raster(&bytes, kind),
        Kind::Xlsx => validate_xlsx(&bytes).map(|_| (bytes.to_vec(), kind.out_extension())),
    })
    .await
    .map_err(|e| UploadError::internal("worker task failed", e))??;

    // 6. Store
    let dir = upload_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| UploadError::internal("create upload dir", e))?;

    let unique_name = format!("{}.{}", Uuid::new_v4(), out_ext);
    let filepath = dir.join(&unique_name);

    if let Err(e) = write_file(&filepath, &final_bytes).await {
        let _ = tokio::fs::remove_file(&filepath).await; // no partial files left behind
        return Err(UploadError::internal("write file", e));
    }

    tracing::info!(
        stored_as = %unique_name,
        original_size = final_bytes.len(),
        "Upload stored"
    );
    Ok(unique_name)
}

/// Kompatibilitas: pembungkus `process_upload` dengan error berupa `String`.
///
/// Dipertahankan agar pemanggil lama (mis. spoofing) tidak perlu diubah;
/// validasi dan penyimpanan tetap memakai `process_upload`. Fitur yang butuh
/// batas khusus (produk, QRIS) sebaiknya memakai [`process_upload_with`].
pub async fn process_image(
    image_bytes: Bytes,
    filename: String,
    mime: String,
) -> Result<String, String> {
    process_upload(image_bytes, filename, mime)
        .await
        .map_err(|error| error.to_string())
}

async fn write_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true) // never overwrite an existing file
        .open(path)
        .await?;
    f.write_all(data).await?;
    f.flush().await?;
    f.sync_all().await
}

/// Hapus file hasil upload berdasarkan URL publik `/uploads/<nama>`.
///
/// Nama file divalidasi agar tidak bisa dipakai untuk path traversal. Bila URL
/// bukan berasal dari helper upload (mis. URL eksternal), file tidak disentuh.
pub async fn remove_local_upload(image_url: Option<&str>) {
    const UPLOAD_URL_PREFIX: &str = "/uploads/";

    let Some(filename) = image_url.and_then(|url| url.strip_prefix(UPLOAD_URL_PREFIX)) else {
        return;
    };

    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        tracing::warn!(filename, "Skip removing suspicious upload path");
        return;
    }

    let path = upload_dir().join(filename);
    if let Err(error) = tokio::fs::remove_file(&path).await {
        tracing::warn!(path = %path.display(), %error, "Gagal menghapus file upload lama");
    }
}

// ── Images ────────────────────────────────────────────────────────────────────
fn map_image_err(e: ImageError) -> UploadError {
    match e {
        ImageError::Limits(_) => UploadError::ImageLimits,
        _ => UploadError::InvalidContent,
    }
}

/// Decodes with hard limits, applies EXIF orientation, resizes and re-encodes.
/// Re-encoding drops all metadata (EXIF/GPS/XMP/ICC text chunks), so exiftool is not needed.
fn process_raster(bytes: &[u8], declared: Kind) -> Result<(Vec<u8>, &'static str), UploadError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| UploadError::InvalidContent)?;

    // Real format from content must match the declared extension
    let ok = matches!(
        (declared, reader.format()),
        (Kind::Jpeg, Some(ImageFormat::Jpeg)) | (Kind::Png, Some(ImageFormat::Png))
    );
    if !ok {
        return Err(UploadError::InvalidContent);
    }

    // Decompression-bomb protection
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);

    let mut decoder = reader.into_decoder().map_err(map_image_err)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(map_image_err)?;
    img.apply_orientation(orientation);

    if img.width() > RESIZE_TO || img.height() > RESIZE_TO {
        img = img.resize(RESIZE_TO, RESIZE_TO, image::imageops::FilterType::Lanczos3);
    }

    let mut out: Vec<u8> = Vec::new();
    match declared {
        Kind::Jpeg => {
            // JPEG has no alpha channel
            let rgb = DynamicImage::ImageRgb8(img.to_rgb8());
            let enc = JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
            rgb.write_with_encoder(enc)
                .map_err(|e| UploadError::internal("encode jpeg", e))?;
        }
        Kind::Png => {
            let enc =
                PngEncoder::new_with_quality(&mut out, CompressionType::Best, PngFilter::Adaptive);
            img.write_with_encoder(enc)
                .map_err(|e| UploadError::internal("encode png", e))?;
        }
        Kind::Xlsx => unreachable!(),
    }

    tracing::info!(
        original = bytes.len(),
        compressed = out.len(),
        "Image re-encoded"
    );
    Ok((out, declared.out_extension()))
}

// ── XLSX ──────────────────────────────────────────────────────────────────────
/// Structural check of the OOXML package. Does NOT decompress the whole archive.
/// Whatever parses the file later (e.g. calamine) must still enforce its own limits.
fn validate_xlsx(bytes: &[u8]) -> Result<(), UploadError> {
    let bad = |_| UploadError::InvalidSpreadsheet;

    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;

    if archive.len() == 0 || archive.len() > XLSX_MAX_ENTRIES {
        return Err(UploadError::InvalidSpreadsheet);
    }

    // Sum declared uncompressed sizes using raw entries (no decompression)
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let f = archive.by_index_raw(i).map_err(bad)?;
        let name = f.name().to_ascii_lowercase();

        // Zip-slip style names and macro payloads are never expected in .xlsx
        if name.contains("..") || name.starts_with('/') || name.contains('\\') {
            return Err(UploadError::InvalidSpreadsheet);
        }
        if name.ends_with("vbaproject.bin") {
            return Err(UploadError::InvalidSpreadsheet);
        }

        total = total.saturating_add(f.size());
        if total > XLSX_MAX_TOTAL_UNCOMPRESSED {
            return Err(UploadError::InvalidSpreadsheet);
        }
    }

    // Required parts must exist and decompress within a hard cap
    // (declared sizes can lie, so enforce the cap while actually reading).
    for required in ["[Content_Types].xml", "xl/workbook.xml"] {
        let entry = archive.by_name(required).map_err(bad)?;
        let mut limited = entry.take(XLSX_MAX_REQUIRED_XML + 1);
        let copied = std::io::copy(&mut limited, &mut std::io::sink())
            .map_err(|_| UploadError::InvalidSpreadsheet)?;
        if copied > XLSX_MAX_REQUIRED_XML {
            return Err(UploadError::InvalidSpreadsheet);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_HEADER: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00];

    #[test]
    fn image_policy_accepts_png() {
        let policy = UploadPolicy::image(1024);
        assert!(policy.check(PNG_HEADER, "gambar.png", "image/png").is_ok());
    }

    #[test]
    fn image_policy_rejects_spreadsheet() {
        let policy = UploadPolicy::image(1024);
        let result = policy.check(
            b"PK\x03\x04",
            "data.xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        );
        assert!(matches!(result, Err(UploadError::UnsupportedType)));
    }

    #[test]
    fn image_policy_uses_custom_size_limit() {
        let policy = UploadPolicy::image(4);
        let result = policy.check(PNG_HEADER, "gambar.png", "image/png");
        assert!(matches!(result, Err(UploadError::TooLarge(4))));
    }

    #[test]
    fn image_policy_rejects_mismatched_mime() {
        let policy = UploadPolicy::image(1024);
        let result = policy.check(PNG_HEADER, "gambar.png", "image/jpeg");
        assert!(matches!(result, Err(UploadError::MimeMismatch)));
    }
}

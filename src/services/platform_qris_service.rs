//! Service QRIS dinamis platform untuk pembayaran langganan.
//!
//! Gambar QRIS statis platform hanya diunggah SUPER_ADMIN, di-decode menjadi
//! payload EMVCo, lalu dipakai untuk membuat QR dinamis dengan nominal tagihan
//! langganan (harga paket + PPN) yang dipilih owner di halaman `/subscribe`.

use rust_decimal::Decimal;
use sea_orm::DatabaseConnection;

use crate::auth::AuthUser;
use crate::dtos::dto_platform_qris as dto;
use crate::helpers::qris;
use crate::helpers::upload::{self, UploadError, UploadPolicy};
use crate::repositories::platform_qris_repository::PlatformQrisRepository;

const MAX_QRIS_IMAGE_SIZE: usize = 5 * 1024 * 1024;
const UPLOAD_URL_PREFIX: &str = "/uploads/";

crate::feature_error! {
    pub enum PlatformQrisError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

/// QR dinamis siap tampil pada modal pembayaran langganan (PNG + metadata).
#[derive(Debug, Clone)]
pub struct DynamicQris {
    pub png: Vec<u8>,
    pub merchant_name: Option<String>,
}

pub struct PlatformQrisService;

impl PlatformQrisService {
    // ==================== BACA ====================

    /// Pengaturan QRIS platform (khusus SUPER_ADMIN).
    pub async fn get(
        db: &DatabaseConnection,
        auth: &AuthUser,
    ) -> Result<dto::PlatformQris, PlatformQrisError> {
        Self::ensure_super_admin(auth)?;

        let existing = PlatformQrisRepository::get(db)
            .await
            .map_err(|error| Self::internal("Gagal memuat QRIS langganan", error))?;

        Ok(Self::to_dto(existing))
    }

    // ==================== UNGGAH ====================

    /// Unggah/ganti gambar QRIS statis platform. Hanya SUPER_ADMIN.
    pub async fn upload(
        db: &DatabaseConnection,
        auth: &AuthUser,
        image: dto::PlatformQrisImageInput,
    ) -> Result<dto::PlatformQris, PlatformQrisError> {
        Self::ensure_super_admin(auth)?;

        // Validasi ringan sebelum decode agar input jelas tidak valid cepat
        // ditolak tanpa memproses gambar.
        let policy = UploadPolicy::image(MAX_QRIS_IMAGE_SIZE);
        policy
            .check(&image.bytes, &image.filename, &image.mime)
            .map_err(map_upload_error)?;

        // Decode QRIS di luar async worker (operasi CPU + image).
        let decode = tokio::task::spawn_blocking({
            let bytes = image.bytes.clone();
            move || qris::decode_image(&bytes)
        })
        .await
        .map_err(|error| Self::internal("Decode QRIS gagal", error))?;

        let payload = decode.map_err(PlatformQrisError::Validation)?;
        qris::validate_static(&payload).map_err(PlatformQrisError::Validation)?;

        let filename =
            upload::process_upload_with(image.bytes, image.filename, image.mime, &policy)
                .await
                .map_err(map_upload_error)?;
        let image_url = format!("{UPLOAD_URL_PREFIX}{filename}");
        let merchant_name = qris::merchant_name(&payload);

        let previous = PlatformQrisRepository::get(db)
            .await
            .map_err(|error| Self::internal("Gagal memuat QRIS lama", error))?;

        let saved = PlatformQrisRepository::upsert(
            db,
            Some(&image_url),
            &payload,
            merchant_name.as_deref(),
        )
        .await
        .map_err(|error| Self::internal("Gagal menyimpan QRIS langganan", error))?;

        // Gambar lama dihapus setelah pengaturan baru tersimpan.
        if let Some(old_url) = previous.and_then(|row| row.image_url) {
            if old_url != image_url {
                upload::remove_local_upload(Some(&old_url)).await;
            }
        }

        Ok(Self::to_dto(Some(saved)))
    }

    // ==================== AKTIF / NONAKTIF ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto::UpdatePlatformQrisDto,
    ) -> Result<dto::PlatformQris, PlatformQrisError> {
        Self::ensure_super_admin(auth)?;

        let existing = PlatformQrisRepository::get(db)
            .await
            .map_err(|error| Self::internal("Gagal memuat QRIS langganan", error))?
            .ok_or_else(|| {
                PlatformQrisError::NotFound("QRIS langganan belum diunggah".to_string())
            })?;

        if payload.is_active
            && existing
                .payload
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
        {
            return Err(PlatformQrisError::Validation(
                "Unggah gambar QRIS terlebih dahulu".to_string(),
            ));
        }

        let saved = PlatformQrisRepository::update_active(db, payload.is_active)
            .await
            .map_err(|error| Self::internal("Gagal memperbarui status QRIS", error))?
            .ok_or_else(|| {
                PlatformQrisError::NotFound("QRIS langganan belum diunggah".to_string())
            })?;

        Ok(Self::to_dto(Some(saved)))
    }

    // ==================== HAPUS ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
    ) -> Result<dto::MessageOutput, PlatformQrisError> {
        Self::ensure_super_admin(auth)?;

        let removed = PlatformQrisRepository::delete(db)
            .await
            .map_err(|error| Self::internal("Gagal menghapus QRIS langganan", error))?
            .ok_or_else(|| {
                PlatformQrisError::NotFound("QRIS langganan belum diunggah".to_string())
            })?;

        upload::remove_local_upload(removed.image_url.as_deref()).await;

        Ok(dto::MessageOutput {
            status: "success".to_string(),
            message: "QRIS langganan berhasil dihapus".to_string(),
        })
    }

    // ==================== MODAL PEMBAYARAN ====================

    /// Bangun QR dinamis untuk nominal tagihan langganan. `Ok(None)` bila
    /// SUPER_ADMIN belum mengunggah QRIS atau sedang menonaktifkannya.
    pub async fn build_dynamic(
        db: &DatabaseConnection,
        amount: Decimal,
    ) -> Result<Option<DynamicQris>, String> {
        if amount <= Decimal::ZERO {
            return Err("Nominal QRIS harus lebih dari nol".to_string());
        }
        if amount > Decimal::from(100_000_000_000i64) {
            return Err("Nominal QRIS terlalu besar".to_string());
        }

        let Some(settings) = PlatformQrisRepository::get(db).await? else {
            return Ok(None);
        };
        if !settings.is_active {
            return Ok(None);
        }

        let Some(static_payload) = settings
            .payload
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return Ok(None);
        };

        let payload = qris::build_dynamic_payload(static_payload, amount)?;
        let png = tokio::task::spawn_blocking(move || qris::render_qr_png(&payload))
            .await
            .map_err(|error| format!("Render QRIS gagal: {error}"))??;

        Ok(Some(DynamicQris {
            png,
            merchant_name: settings.merchant_name,
        }))
    }

    // ==================== HELPERS ====================

    fn ensure_super_admin(auth: &AuthUser) -> Result<(), PlatformQrisError> {
        if auth.is_global_scope() {
            Ok(())
        } else {
            Err(PlatformQrisError::Forbidden(
                "Hanya SUPER_ADMIN yang dapat mengatur QRIS langganan".to_string(),
            ))
        }
    }

    fn to_dto(model: Option<entity::platform_qris_settings::Model>) -> dto::PlatformQris {
        match model {
            Some(model) => dto::PlatformQris {
                image_url: model.image_url,
                merchant_name: model.merchant_name,
                is_active: model.is_active,
                updated_at: Some(model.updated_at.to_rfc3339()),
            },
            None => dto::PlatformQris {
                image_url: None,
                merchant_name: None,
                is_active: false,
                updated_at: None,
            },
        }
    }

    fn internal(context: &str, error: impl std::fmt::Display) -> PlatformQrisError {
        tracing::error!("{context}: {error}");
        PlatformQrisError::Internal(context.to_string())
    }
}

/// Petakan error helper upload ke error fitur QRIS langganan.
fn map_upload_error(error: UploadError) -> PlatformQrisError {
    match error {
        UploadError::Internal(detail) => {
            tracing::error!("QRIS langganan upload failed: {detail}");
            PlatformQrisError::Internal("Gagal menyimpan gambar QRIS".to_string())
        }
        other => PlatformQrisError::Validation(format!("Gambar QRIS tidak valid: {other}")),
    }
}

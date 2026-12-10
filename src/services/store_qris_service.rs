//! Service pengaturan QRIS dinamis per toko.
//!
//! Gambar QRIS statis diunggah lewat halaman pengaturan toko, di-decode
//! menjadi payload EMVCo, lalu dipakai untuk membuat QR dinamis pada setiap
//! order WhatsApp yang berhasil dibuat di toko tersebut.

use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, EntityTrait};
use std::str::FromStr;
use validator::Validate;

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_store_qris as dto;
use crate::helpers::qris;
use crate::helpers::upload::process_image;
use crate::repositories::store_qris_repository::StoreQrisRepository;
use crate::services::scope::{ensure_store_allowed, ScopeError};

const MAX_QRIS_IMAGE_SIZE: usize = 5 * 1024 * 1024;
const ALLOWED_IMAGE_EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "png"];
const UPLOAD_URL_PREFIX: &str = "/uploads/";

crate::feature_error! {
    pub enum StoreQrisError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for StoreQrisError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => StoreQrisError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(error) => {
                tracing::error!("Store QRIS scope resolution failed: {error}");
                StoreQrisError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

/// QR dinamis siap kirim (PNG + metadata).
#[derive(Debug, Clone)]
pub struct DynamicQris {
    pub png: Vec<u8>,
    pub merchant_name: Option<String>,
}

fn ensure_can_manage(auth: &AuthUser) -> Result<(), StoreQrisError> {
    match auth.parsed_role() {
        Some(Role::Owner) => Ok(()),
        Some(role) if role.is_global() => Ok(()),
        _ => Err(StoreQrisError::Forbidden(
            "Hanya owner yang dapat mengatur QRIS".to_string(),
        )),
    }
}

pub struct StoreQrisService;

impl StoreQrisService {
    // ==================== BACA ====================

    pub async fn get(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<dto::StoreQris, StoreQrisError> {
        ensure_store_allowed(db, auth, store_id).await?;
        Self::ensure_store_exists(db, store_id).await?;

        let existing = StoreQrisRepository::get_by_store(db, store_id)
            .await
            .map_err(|error| Self::internal("Gagal memuat QRIS", error))?;

        Ok(Self::to_dto(store_id, existing))
    }

    // ==================== UNGGAH ====================

    pub async fn upload(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
        image: dto::StoreQrisImageInput,
    ) -> Result<dto::StoreQris, StoreQrisError> {
        ensure_can_manage(auth)?;
        ensure_store_allowed(db, auth, store_id).await?;
        Self::ensure_store_exists(db, store_id).await?;

        Self::validate_image(&image)?;

        // Decode gambar QRIS di luar async worker (operasi CPU + image).
        let decode = tokio::task::spawn_blocking({
            let bytes = image.bytes.clone();
            move || qris::decode_image(&bytes)
        })
        .await
        .map_err(|error| Self::internal("Decode QRIS gagal", error))?;

        let payload = decode.map_err(StoreQrisError::Validation)?;
        qris::validate_static(&payload).map_err(StoreQrisError::Validation)?;

        let filename = process_image(image.bytes, image.filename, image.mime)
            .await
            .map_err(|error| {
                StoreQrisError::Validation(format!("Gagal menyimpan gambar: {error}"))
            })?;
        let image_url = format!("{UPLOAD_URL_PREFIX}{filename}");
        let merchant_name = qris::merchant_name(&payload);

        let previous = StoreQrisRepository::get_by_store(db, store_id)
            .await
            .map_err(|error| Self::internal("Gagal memuat QRIS lama", error))?;

        let saved = StoreQrisRepository::upsert(
            db,
            store_id,
            Some(&image_url),
            &payload,
            merchant_name.as_deref(),
        )
        .await
        .map_err(|error| Self::internal("Gagal menyimpan QRIS", error))?;

        // Gambar lama dihapus setelah pengaturan baru tersimpan.
        if let Some(old_url) = previous.and_then(|row| row.image_url) {
            if old_url != image_url {
                remove_local_upload_by_url(Some(&old_url)).await;
            }
        }

        Ok(Self::to_dto(store_id, Some(saved)))
    }

    // ==================== AKTIF / NONAKTIF ====================

    pub async fn update(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto::UpdateStoreQrisDto,
    ) -> Result<dto::StoreQris, StoreQrisError> {
        payload.validate()?;
        ensure_can_manage(auth)?;
        ensure_store_allowed(db, auth, payload.store_id).await?;
        Self::ensure_store_exists(db, payload.store_id).await?;

        let existing = StoreQrisRepository::get_by_store(db, payload.store_id)
            .await
            .map_err(|error| Self::internal("Gagal memuat QRIS", error))?
            .ok_or_else(|| StoreQrisError::NotFound("QRIS belum diunggah".to_string()))?;

        if (payload.is_active || payload.pos_enabled)
            && existing
                .payload
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
        {
            return Err(StoreQrisError::Validation(
                "Unggah gambar QRIS terlebih dahulu".to_string(),
            ));
        }

        let saved = StoreQrisRepository::update_flags(
            db,
            payload.store_id,
            payload.is_active,
            payload.pos_enabled,
        )
        .await
        .map_err(|error| Self::internal("Gagal memperbarui status QRIS", error))?
        .ok_or_else(|| StoreQrisError::NotFound("QRIS belum diunggah".to_string()))?;

        Ok(Self::to_dto(payload.store_id, Some(saved)))
    }

    // ==================== HAPUS ====================

    pub async fn delete(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<dto::MessageOutput, StoreQrisError> {
        ensure_can_manage(auth)?;
        ensure_store_allowed(db, auth, store_id).await?;
        Self::ensure_store_exists(db, store_id).await?;

        let removed = StoreQrisRepository::delete(db, store_id)
            .await
            .map_err(|error| Self::internal("Gagal menghapus QRIS", error))?
            .ok_or_else(|| StoreQrisError::NotFound("QRIS belum diunggah".to_string()))?;

        remove_local_upload_by_url(removed.image_url.as_deref()).await;

        Ok(dto::MessageOutput {
            status: "success".to_string(),
            message: "QRIS berhasil dihapus".to_string(),
        })
    }

    // ==================== UNTUK ORDER WHATSAPP ====================

    /// Bangun QR dinamis untuk nominal pesanan. `Ok(None)` bila toko belum
    /// mengunggah QRIS atau sedang menonaktifkannya.
    pub async fn build_dynamic_for_store(
        db: &DatabaseConnection,
        store_id: i32,
        amount: Decimal,
    ) -> Result<Option<DynamicQris>, String> {
        let Some(settings) = StoreQrisRepository::get_by_store(db, store_id).await? else {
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
        let png_payload = payload.clone();
        let png = tokio::task::spawn_blocking(move || qris::render_qr_png(&png_payload))
            .await
            .map_err(|error| format!("Render QRIS gagal: {error}"))??;

        Ok(Some(DynamicQris {
            png,
            merchant_name: settings.merchant_name,
        }))
    }

    // ==================== UNTUK KASIR (POS) ====================

    /// Bangun QR dinamis untuk nominal pembayaran di kasir. `Ok(None)` bila
    /// toko belum mengunggah QRIS atau menonaktifkan tampilan POS.
    pub async fn get_pos_qr(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
        amount: &str,
    ) -> Result<Option<dto::StoreQrisQr>, StoreQrisError> {
        ensure_store_allowed(db, auth, store_id).await?;

        let amount = Decimal::from_str(amount.trim())
            .map_err(|_| StoreQrisError::Validation("Nominal QRIS tidak valid".to_string()))?;
        if amount <= Decimal::ZERO {
            return Err(StoreQrisError::Validation(
                "Nominal QRIS harus lebih dari nol".to_string(),
            ));
        }
        if amount > Decimal::from(100_000_000_000i64) {
            return Err(StoreQrisError::Validation(
                "Nominal QRIS terlalu besar".to_string(),
            ));
        }

        let Some(settings) = StoreQrisRepository::get_by_store(db, store_id)
            .await
            .map_err(|error| Self::internal("Gagal memuat QRIS", error))?
        else {
            return Ok(None);
        };
        if !settings.pos_enabled {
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

        let amount_text = amount.round_dp(0).to_string();
        let payload = qris::build_dynamic_payload(static_payload, amount)
            .map_err(StoreQrisError::Validation)?;
        let png = tokio::task::spawn_blocking(move || qris::render_qr_png(&payload))
            .await
            .map_err(|error| Self::internal("Render QRIS gagal", error))?
            .map_err(StoreQrisError::Validation)?;

        use base64::Engine;
        let image_base64 = base64::engine::general_purpose::STANDARD.encode(png);

        Ok(Some(dto::StoreQrisQr {
            store_id,
            amount: amount_text,
            merchant_name: settings.merchant_name,
            image_base64,
        }))
    }

    // ==================== HELPERS ====================

    async fn ensure_store_exists(
        db: &DatabaseConnection,
        store_id: i32,
    ) -> Result<(), StoreQrisError> {
        entity::stores::Entity::find_by_id(store_id)
            .one(db)
            .await
            .map_err(|error| Self::internal("Gagal memuat toko", error))?
            .map(|_| ())
            .ok_or_else(|| StoreQrisError::NotFound("Toko tidak ditemukan".to_string()))
    }

    fn validate_image(image: &dto::StoreQrisImageInput) -> Result<(), StoreQrisError> {
        if image.bytes.is_empty() {
            return Err(StoreQrisError::Validation(
                "File gambar QRIS kosong".to_string(),
            ));
        }
        if image.bytes.len() > MAX_QRIS_IMAGE_SIZE {
            return Err(StoreQrisError::Validation(
                "Ukuran gambar QRIS maksimal 5 MB".to_string(),
            ));
        }

        let extension = std::path::Path::new(&image.filename)
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();

        if !ALLOWED_IMAGE_EXTENSIONS.contains(&extension.as_str()) {
            return Err(StoreQrisError::Validation(
                "Format gambar QRIS harus JPG atau PNG".to_string(),
            ));
        }

        Ok(())
    }

    fn to_dto(store_id: i32, model: Option<entity::store_qris_settings::Model>) -> dto::StoreQris {
        match model {
            Some(model) => dto::StoreQris {
                store_id,
                image_url: model.image_url,
                merchant_name: model.merchant_name,
                is_active: model.is_active,
                pos_enabled: model.pos_enabled,
                updated_at: Some(model.updated_at.to_rfc3339()),
            },
            None => dto::StoreQris {
                store_id,
                image_url: None,
                merchant_name: None,
                is_active: false,
                pos_enabled: false,
                updated_at: None,
            },
        }
    }

    fn internal(context: &str, error: impl std::fmt::Display) -> StoreQrisError {
        tracing::error!("{context}: {error}");
        StoreQrisError::Internal(format!("{context}"))
    }
}

/// Hapus file upload lokal dengan aman (tanpa path traversal).
async fn remove_local_upload_by_url(image_url: Option<&str>) {
    let Some(filename) = image_url.and_then(|url| url.strip_prefix(UPLOAD_URL_PREFIX)) else {
        return;
    };

    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        tracing::warn!(filename, "Skip removing suspicious QRIS upload path");
        return;
    }

    let path = crate::config::paths::upload_dir().join(filename);
    if let Err(error) = tokio::fs::remove_file(&path).await {
        tracing::warn!(path = %path.display(), %error, "Gagal menghapus gambar QRIS lama");
    }
}

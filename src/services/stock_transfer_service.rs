use chrono::{FixedOffset, Utc};
use sea_orm::DatabaseConnection;
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_stock_transfer;
use crate::repositories::stock_transfer_repository::{self as repo, StockTransferRepository};
use crate::services::scope::{
    accessible_store_scope, ensure_operational_store_allowed, ensure_store_allowed,
    resolve_store_scope, store_owner_id, ScopeError,
};

crate::feature_error! {
    pub enum StockTransferError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for StockTransferError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => {
                StockTransferError::Forbidden(denied.message().to_string())
            }
            ScopeError::Internal(e) => {
                tracing::error!("Stock transfer scope resolution failed: {}", e);
                StockTransferError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct StockTransferService;

impl StockTransferService {
    // ==================== CREATE ====================

    /// Membuat dokumen transfer berstatus `PENDING`.
    ///
    /// Aturan:
    /// - Toko asal **dan** tujuan wajib ada dalam lingkup user.
    /// - Toko asal != toko tujuan.
    /// - Semua produk wajib milik toko asal (tidak boleh mengirim produk
    ///   milik toko lain).
    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_stock_transfer::CreateStockTransferDto,
    ) -> Result<dto_stock_transfer::StockTransfer, StockTransferError> {
        payload.validate().map_err(|e| {
            StockTransferError::Validation(format!("Validation failed: {}", first_message(&e)))
        })?;

        if payload.from_store_id == payload.to_store_id {
            return Err(StockTransferError::Validation(
                "Source and destination store must be different".to_string(),
            ));
        }

        ensure_operational_store_allowed(db, auth, payload.from_store_id).await?;
        ensure_operational_store_allowed(db, auth, payload.to_store_id).await?;

        // Batas tenant: transfer hanya boleh antar toko milik OWNER yang sama.
        let from_owner = store_owner_id(db, payload.from_store_id)
            .await
            .map_err(|e| {
                tracing::error!("Resolve source store owner failed: {}", e);
                StockTransferError::Internal("Failed to resolve store owner".to_string())
            })?;
        let to_owner = store_owner_id(db, payload.to_store_id).await.map_err(|e| {
            tracing::error!("Resolve destination store owner failed: {}", e);
            StockTransferError::Internal("Failed to resolve store owner".to_string())
        })?;

        if from_owner != to_owner {
            return Err(StockTransferError::Forbidden(
                "Forbidden: stores belong to different owners".to_string(),
            ));
        }

        if payload.items.iter().any(|item| item.quantity <= 0) {
            return Err(StockTransferError::Validation(
                "Quantity must be greater than 0".to_string(),
            ));
        }

        let items =
            StockTransferRepository::resolve_items(db, payload.from_store_id, &payload.items)
                .await
                .map_err(|e| {
                    if e.starts_with("Product ")
                        && e.ends_with("does not belong to the source store")
                    {
                        StockTransferError::Validation(e)
                    } else {
                        tracing::error!("Resolve transfer items failed: {:?}", e);
                        StockTransferError::Internal(
                            "Failed to validate transfer items".to_string(),
                        )
                    }
                })?;

        let now: chrono::DateTime<FixedOffset> = Utc::now().into();
        // Nomor sementara unik; ID asli baru diketahui setelah insert.
        let temp_reference = format!("TRF-{}-{}", now.format("%Y%m%d"), uuid::Uuid::new_v4());

        let transfer_id =
            StockTransferRepository::create(db, payload, auth.id, &temp_reference, &items)
                .await
                .map_err(|e| {
                    tracing::error!("Create stock transfer failed: {:?}", e);
                    StockTransferError::Internal("Failed to create stock transfer".to_string())
                })?;

        let reference = StockTransferRepository::build_reference_number(transfer_id, now);
        StockTransferRepository::rename_reference(db, transfer_id, &reference)
            .await
            .map_err(|e| {
                tracing::error!("Set reference number failed: {:?}", e);
                StockTransferError::Internal("Failed to create stock transfer".to_string())
            })?;

        StockTransferRepository::get_by_id(db, transfer_id)
            .await
            .map_err(|e| {
                tracing::error!("Reload stock transfer failed: {:?}", e);
                StockTransferError::Internal("Failed to load stock transfer".to_string())
            })?
            .ok_or_else(|| StockTransferError::Internal("Stock transfer not found".to_string()))
    }

    // ==================== GET ALL ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_stock_transfer::StockTransferQueryParams,
    ) -> Result<(Vec<dto_stock_transfer::StockTransfer>, usize, usize), StockTransferError> {
        // Lingkup dari token. User tanpa toko tetap mendapat daftar kosong
        // (bukan error) agar halaman daftar tidak gagal terbuka.
        let scope = match resolve_store_scope(db, auth, None).await {
            Ok(scope) => scope,
            Err(ScopeError::Denied(_)) => accessible_store_scope(db, auth).await.map_err(|e| {
                tracing::error!("Stock transfer scope fallback failed: {}", e);
                StockTransferError::Internal("Failed to resolve store scope".to_string())
            })?,
            Err(ScopeError::Internal(e)) => {
                tracing::error!("Stock transfer scope resolution failed: {}", e);
                return Err(StockTransferError::Internal(
                    "Failed to resolve store scope".to_string(),
                ));
            }
        };

        StockTransferRepository::get_all(db, params, scope.ids().as_deref())
            .await
            .map_err(|e| Self::map_error("Get stock transfers", e))
    }

    // ==================== GET ONE ====================

    pub async fn get(
        db: &DatabaseConnection,
        auth: &AuthUser,
        transfer_id: i32,
    ) -> Result<dto_stock_transfer::StockTransfer, StockTransferError> {
        let transfer = Self::load_scoped(db, auth, transfer_id).await?;
        Ok(transfer)
    }

    // ==================== SEND ====================

    pub async fn send(
        db: &DatabaseConnection,
        auth: &AuthUser,
        transfer_id: i32,
    ) -> Result<dto_stock_transfer::StockTransfer, StockTransferError> {
        let transfer = StockTransferRepository::get_by_id(db, transfer_id)
            .await
            .map_err(|e| Self::map_error("Get stock transfer", e))?
            .ok_or_else(|| StockTransferError::NotFound(repo::NOT_FOUND_MSG.to_string()))?;

        ensure_operational_store_allowed(db, auth, transfer.from_store_id).await?;

        StockTransferRepository::send(db, transfer_id, auth.id)
            .await
            .map_err(|e| Self::map_error("Send stock transfer", e))?;

        StockTransferRepository::get_by_id(db, transfer_id)
            .await
            .map_err(|e| Self::map_error("Reload stock transfer", e))?
            .ok_or_else(|| StockTransferError::NotFound(repo::NOT_FOUND_MSG.to_string()))
    }

    // ==================== RECEIVE ====================

    pub async fn receive(
        db: &DatabaseConnection,
        auth: &AuthUser,
        transfer_id: i32,
        payload: &dto_stock_transfer::ReceiveStockTransferDto,
    ) -> Result<dto_stock_transfer::StockTransfer, StockTransferError> {
        payload.validate().map_err(|e| {
            StockTransferError::Validation(format!("Validation failed: {}", first_message(&e)))
        })?;

        let transfer = StockTransferRepository::get_by_id(db, transfer_id)
            .await
            .map_err(|e| Self::map_error("Get stock transfer", e))?
            .ok_or_else(|| StockTransferError::NotFound(repo::NOT_FOUND_MSG.to_string()))?;

        ensure_operational_store_allowed(db, auth, transfer.to_store_id).await?;

        let received = payload
            .items
            .iter()
            .map(|item| (item.product_id, item.received_quantity))
            .collect::<Vec<_>>();

        StockTransferRepository::receive(
            db,
            transfer_id,
            &received,
            payload.notes.as_deref(),
            auth.id,
        )
        .await
        .map_err(|e| Self::map_error("Receive stock transfer", e))?;

        StockTransferRepository::get_by_id(db, transfer_id)
            .await
            .map_err(|e| Self::map_error("Reload stock transfer", e))?
            .ok_or_else(|| StockTransferError::NotFound(repo::NOT_FOUND_MSG.to_string()))
    }

    // ==================== CANCEL ====================

    pub async fn cancel(
        db: &DatabaseConnection,
        auth: &AuthUser,
        transfer_id: i32,
    ) -> Result<dto_stock_transfer::StockTransfer, StockTransferError> {
        let transfer = StockTransferRepository::get_by_id(db, transfer_id)
            .await
            .map_err(|e| Self::map_error("Get stock transfer", e))?
            .ok_or_else(|| StockTransferError::NotFound(repo::NOT_FOUND_MSG.to_string()))?;

        // Pembatalan hanya menyangkut toko asal.
        ensure_operational_store_allowed(db, auth, transfer.from_store_id).await?;

        StockTransferRepository::cancel(db, transfer_id)
            .await
            .map_err(|e| Self::map_error("Cancel stock transfer", e))?;

        StockTransferRepository::get_by_id(db, transfer_id)
            .await
            .map_err(|e| Self::map_error("Reload stock transfer", e))?
            .ok_or_else(|| StockTransferError::NotFound(repo::NOT_FOUND_MSG.to_string()))
    }

    // ==================== HELPERS ====================

    /// Pastikan user punya akses ke minimal salah satu sisi dokumen.
    async fn load_scoped(
        db: &DatabaseConnection,
        auth: &AuthUser,
        transfer_id: i32,
    ) -> Result<dto_stock_transfer::StockTransfer, StockTransferError> {
        let transfer = StockTransferRepository::get_by_id(db, transfer_id)
            .await
            .map_err(|e| Self::map_error("Get stock transfer", e))?
            .ok_or_else(|| StockTransferError::NotFound(repo::NOT_FOUND_MSG.to_string()))?;

        let from_ok = ensure_store_allowed(db, auth, transfer.from_store_id)
            .await
            .is_ok();
        let to_ok = ensure_store_allowed(db, auth, transfer.to_store_id)
            .await
            .is_ok();

        if !from_ok && !to_ok {
            return Err(StockTransferError::NotFound(
                repo::NOT_FOUND_MSG.to_string(),
            ));
        }

        Ok(transfer)
    }

    fn map_error(action: &str, e: String) -> StockTransferError {
        if e == repo::NOT_FOUND_MSG {
            StockTransferError::NotFound(e)
        } else if e == repo::PRODUCT_NOT_FOUND_MSG
            || e == repo::ITEM_NOT_FOUND_MSG
            || e.starts_with("Product ")
            || e.starts_with("Quantity must")
        {
            StockTransferError::Validation(e)
        } else if e == repo::INVALID_STATUS_MSG
            || e == repo::NO_RECEIVABLE_ITEMS_MSG
            || e == repo::RECEIVE_OVERFLOW_MSG
            || e.starts_with("Insufficient stock")
        {
            StockTransferError::Conflict(e)
        } else {
            tracing::error!("{} failed: {:?}", action, e);
            StockTransferError::Internal(format!("{} failed", action))
        }
    }
}

/// Ambil pesan validasi pertama agar respons tidak membocorkan struktur internal.
fn first_message(errors: &validator::ValidationErrors) -> String {
    errors
        .field_errors()
        .iter()
        .filter_map(|(field, errs)| {
            errs.first()
                .map(|e| format!("{}: {}", field, e.message.as_deref().unwrap_or("invalid")))
        })
        .next()
        .unwrap_or_else(|| "invalid payload".to_string())
}

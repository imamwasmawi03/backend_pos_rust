use chrono::Utc;
use rust_decimal::Decimal;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use validator::Validate;

use crate::auth::AuthUser;
use crate::dtos::dto_return;
use crate::repositories::return_repository::{
    build_return_number, AuditRepository, ReturnRepository, INVALID_STATUS_MSG, NOT_FOUND_MSG,
};
use crate::services::scope::{ensure_store_allowed, resolve_store_scope, ScopeError};

crate::feature_error! {
    pub enum ReturnError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for ReturnError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => ReturnError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Return scope resolution failed: {}", e);
                ReturnError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

const INVOICE_NOT_FOUND: &str = "Invoice not found";

pub struct ReturnService;

impl ReturnService {
    // ==================== INVOICE LOOKUP ====================

    /// Cari invoice berdasarkan nomor invoice/ID dan tampilkan sisa qty
    /// yang masih bisa diretur. Kasir hanya bisa melihat invoice miliknya.
    pub async fn lookup_invoice(
        db: &DatabaseConnection,
        auth: &AuthUser,
        invoice_number: &str,
    ) -> Result<dto_return::InvoiceLookup, ReturnError> {
        let order = ReturnRepository::find_invoice(db, invoice_number)
            .await
            .map_err(|e| Self::internal("Get invoice", e))?
            .ok_or_else(|| ReturnError::NotFound(INVOICE_NOT_FOUND.to_string()))?;

        Self::ensure_invoice_access(db, auth, &order).await?;

        ReturnRepository::invoice_lookup(db, &order)
            .await
            .map_err(|e| Self::internal("Build invoice lookup", e))
    }

    // ==================== CREATE ====================

    /// Buat pengajuan retur (status `PENDING`).
    ///
    /// Stok dan kas belum berubah sampai manager menyetujui retur.
    pub async fn create(
        db: &DatabaseConnection,
        auth: &AuthUser,
        payload: &dto_return::CreateReturnDto,
    ) -> Result<dto_return::SalesReturn, ReturnError> {
        payload.validate()?;

        let items = payload
            .items
            .iter()
            .filter(|item| !item.condition.trim().is_empty())
            .count();
        if items != payload.items.len() {
            return Err(ReturnError::Validation(
                "Item condition is required (RESTOCK, QUARANTINE, or DAMAGED)".to_string(),
            ));
        }

        for item in &payload.items {
            let condition = item.condition.trim().to_uppercase();
            if !dto_return::RETURN_ITEM_CONDITIONS.contains(&condition.as_str()) {
                return Err(ReturnError::Validation(format!(
                    "Item condition must be one of: {}",
                    dto_return::RETURN_ITEM_CONDITIONS.join(", ")
                )));
            }
        }

        let reason = payload
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| ReturnError::Validation("Return reason is required".to_string()))?;

        let order = ReturnRepository::find_invoice(db, &payload.invoice_number)
            .await
            .map_err(|e| Self::internal("Get invoice", e))?
            .ok_or_else(|| ReturnError::NotFound(INVOICE_NOT_FOUND.to_string()))?;

        Self::ensure_invoice_access(db, auth, &order).await?;

        let return_number = build_return_number(Utc::now().into());

        let return_id =
            ReturnRepository::create(db, &order, payload, auth.id, reason, &return_number)
                .await
                .map_err(Self::map_error)?;

        ReturnRepository::get_by_id(db, return_id)
            .await
            .map_err(|e| Self::internal("Reload return", e))?
            .ok_or_else(|| ReturnError::Internal("Return not found after creation".to_string()))
    }

    // ==================== GET ====================

    pub async fn get(
        db: &DatabaseConnection,
        auth: &AuthUser,
        return_id: i32,
    ) -> Result<dto_return::SalesReturn, ReturnError> {
        // Pastikan akses (toko + kepemilikan) sebelum memuat detail.
        Self::load_scoped_model(db, auth, return_id).await?;

        ReturnRepository::get_by_id(db, return_id)
            .await
            .map_err(|e| Self::internal("Get return", e))?
            .ok_or_else(|| ReturnError::NotFound(NOT_FOUND_MSG.to_string()))
    }

    // ==================== LIST ====================

    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_return::ReturnQueryParams,
    ) -> Result<(Vec<dto_return::SalesReturn>, dto_return::PaginationMeta), ReturnError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let only_creator = Self::only_creator_filter(auth);

        let (data, total_items, total_pages) =
            ReturnRepository::list(db, params, scope.ids().as_deref(), only_creator)
                .await
                .map_err(|e| Self::internal("Get returns", e))?;

        Ok((
            data,
            dto_return::PaginationMeta {
                current_page: params.page.max(1),
                page_size: params.page_size.clamp(1, 100),
                total_items,
                total_pages,
            },
        ))
    }

    // ==================== APPROVE / REJECT ====================

    /// Persetujuan retur. Hanya MANAGER toko terkait (dan OWNER/SUPER_ADMIN).
    pub async fn approve(
        db: &DatabaseConnection,
        auth: &AuthUser,
        return_id: i32,
        payload: &dto_return::ApproveReturnDto,
    ) -> Result<dto_return::SalesReturn, ReturnError> {
        payload.validate()?;

        let ret = Self::load_scoped_model(db, auth, return_id).await?;
        Self::ensure_approver(db, auth, ret.store_id).await?;

        if ret.status != dto_return::RETURN_STATUS_PENDING {
            return Err(ReturnError::Conflict(INVALID_STATUS_MSG.to_string()));
        }

        if payload.refund_amount.is_some_and(|v| v < Decimal::ZERO) {
            return Err(ReturnError::Validation(
                "Refund amount cannot be negative".to_string(),
            ));
        }

        let refund_amount = payload.refund_amount.unwrap_or(ret.total_amount);

        if refund_amount > ret.total_amount {
            return Err(ReturnError::Validation(format!(
                "Refund amount cannot exceed the return total ({})",
                ret.total_amount
            )));
        }

        // Metode refund: dari payload; kosong = metode pembayaran invoice.
        let order = entity::orders::Entity::find()
            .filter(entity::orders::Column::Id.eq(ret.order_id))
            .one(db)
            .await
            .map_err(|e| Self::internal("Get invoice for refund method", e.to_string()))?
            .ok_or_else(|| ReturnError::NotFound(INVOICE_NOT_FOUND.to_string()))?;

        let refund_method = ReturnRepository::clean(payload.refund_method_id.as_deref())
            .or_else(|| ReturnRepository::clean(Some(order.payment_method_id.as_str())))
            .unwrap_or_else(|| "CASH".to_string())
            .to_uppercase();

        let is_cash = refund_method == "CASH";

        // Refund tunai wajib punya tujuan pencatatan kas.
        if is_cash && refund_amount > Decimal::ZERO {
            ensure_store_allowed(db, auth, ret.store_id).await?;
        }

        ReturnRepository::approve(
            db,
            return_id,
            auth.id,
            refund_amount,
            &refund_method,
            is_cash,
            payload.notes.as_deref(),
        )
        .await
        .map_err(Self::map_error)?;

        ReturnRepository::get_by_id(db, return_id)
            .await
            .map_err(|e| Self::internal("Reload return", e))?
            .ok_or_else(|| ReturnError::NotFound(NOT_FOUND_MSG.to_string()))
    }

    pub async fn reject(
        db: &DatabaseConnection,
        auth: &AuthUser,
        return_id: i32,
        payload: &dto_return::RejectReturnDto,
    ) -> Result<dto_return::SalesReturn, ReturnError> {
        payload.validate()?;

        let reason = payload.rejection_reason.trim();
        if reason.is_empty() {
            return Err(ReturnError::Validation(
                "Rejection reason is required".to_string(),
            ));
        }

        let ret = Self::load_scoped_model(db, auth, return_id).await?;
        Self::ensure_approver(db, auth, ret.store_id).await?;

        if ret.status != dto_return::RETURN_STATUS_PENDING {
            return Err(ReturnError::Conflict(INVALID_STATUS_MSG.to_string()));
        }

        ReturnRepository::reject(db, return_id, auth.id, reason)
            .await
            .map_err(Self::map_error)?;

        ReturnRepository::get_by_id(db, return_id)
            .await
            .map_err(|e| Self::internal("Reload return", e))?
            .ok_or_else(|| ReturnError::NotFound(NOT_FOUND_MSG.to_string()))
    }

    // ==================== AUDIT LOG ====================

    pub async fn audit_logs(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_return::AuditLogQueryParams,
    ) -> Result<(Vec<dto_return::AuditLog>, dto_return::PaginationMeta), ReturnError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;

        let (data, total_items, total_pages) =
            AuditRepository::list(db, params, scope.ids().as_deref())
                .await
                .map_err(|e| Self::internal("Get audit logs", e))?;

        Ok((
            data,
            dto_return::PaginationMeta {
                current_page: params.page.max(1),
                page_size: params.page_size.clamp(1, 100),
                total_items,
                total_pages,
            },
        ))
    }

    // ==================== HELPERS ====================

    /// Kasir/EMPLOYEE hanya melihat pengajuan yang ia buat sendiri.
    fn only_creator_filter(auth: &AuthUser) -> Option<i32> {
        if auth.can_view_all_store_data() {
            None
        } else {
            Some(auth.id)
        }
    }

    async fn load_scoped_model(
        db: &DatabaseConnection,
        auth: &AuthUser,
        return_id: i32,
    ) -> Result<entity::returns::Model, ReturnError> {
        let model = ReturnRepository::get_model(db, return_id)
            .await
            .map_err(|e| Self::internal("Get return", e))?
            .ok_or_else(|| ReturnError::NotFound(NOT_FOUND_MSG.to_string()))?;

        ensure_store_allowed(db, auth, model.store_id).await?;

        if !auth.can_view_all_store_data() && model.created_by != auth.id {
            return Err(ReturnError::Forbidden(
                "Forbidden: cashier can only access their own return requests".to_string(),
            ));
        }

        Ok(model)
    }

    /// Akses invoice untuk membuat/lookup retur.
    async fn ensure_invoice_access(
        db: &DatabaseConnection,
        auth: &AuthUser,
        order: &entity::orders::Model,
    ) -> Result<(), ReturnError> {
        ensure_store_allowed(db, auth, order.store_id).await?;

        // Kasir hanya bisa membuat retur untuk transaksi yang ia proses.
        if !auth.can_view_all_store_data() && order.user_id != auth.id {
            return Err(ReturnError::Forbidden(
                "Forbidden: cashier can only return their own transactions".to_string(),
            ));
        }

        Ok(())
    }

    /// Persetujuan retur hanya untuk MANAGER ke atas dalam lingkup toko.
    async fn ensure_approver(
        db: &DatabaseConnection,
        auth: &AuthUser,
        store_id: i32,
    ) -> Result<(), ReturnError> {
        let can_approve = matches!(
            auth.parsed_role(),
            Some(crate::auth::Role::SuperAdmin)
                | Some(crate::auth::Role::Owner)
                | Some(crate::auth::Role::Manager)
        );

        if !can_approve {
            return Err(ReturnError::Forbidden(
                "Forbidden: only a manager can approve or reject a return".to_string(),
            ));
        }

        ensure_store_allowed(db, auth, store_id).await?;

        Ok(())
    }

    fn map_error(message: String) -> ReturnError {
        if message == NOT_FOUND_MSG || message == INVOICE_NOT_FOUND {
            ReturnError::NotFound(message)
        } else if message == INVALID_STATUS_MSG {
            ReturnError::Conflict(message)
        } else if message.starts_with("Return quantity")
            || message.starts_with("Invoice item")
            || message.starts_with("Invoice is cancelled")
            || message.starts_with("Unknown item condition")
            || message.starts_with("Refund amount")
            || message.ends_with("is not assigned to this store; cannot restore stock")
        {
            ReturnError::Validation(message)
        } else if message.contains("uq_returns_return_number") {
            ReturnError::Conflict("Return number already exists, please retry".to_string())
        } else {
            tracing::error!("Return repository error: {}", message);
            ReturnError::Internal("Failed to process return".to_string())
        }
    }

    fn internal(action: &str, e: String) -> ReturnError {
        tracing::error!("{} failed: {}", action, e);
        ReturnError::Internal(format!("{} failed", action))
    }
}

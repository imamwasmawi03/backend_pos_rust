use sea_orm::DatabaseConnection;

use crate::auth::AuthUser;
use crate::dtos::dto_order;
use crate::repositories::order_repository::OrderRepository;
use crate::services::scope::{resolve_store_scope, ScopeError};

crate::feature_error! {
    pub enum OrderError {
        Validation,
        Forbidden,
        NotFound,
        Internal,
    }
}

impl From<ScopeError> for OrderError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => OrderError::Forbidden(denied.message().to_string()),
            ScopeError::Internal(e) => {
                tracing::error!("Order scope resolution failed: {}", e);
                OrderError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

pub struct OrderService;

impl OrderService {
    // ==================== LIST (PAGINATION) ====================

    /// OWNER/SUPER_ADMIN/MANAGER melihat seluruh transaksi di tokonya;
    /// CASHIER/EMPLOYEE hanya transaksi miliknya sendiri.
    pub async fn list(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto_order::QueryParams,
    ) -> Result<(Vec<dto_order::Order>, usize, usize), OrderError> {
        let scope = resolve_store_scope(db, auth, params.store_id).await?;
        let store_ids = scope.ids();
        let only_user = if auth.can_view_all_store_data() {
            None
        } else {
            Some(auth.id)
        };

        OrderRepository::get_all_orders(db, params, store_ids.as_deref(), only_user)
            .await
            .map_err(|e| {
                tracing::error!("Get all orders failed: {:?}", e);
                OrderError::Internal("Failed to get orders".to_string())
            })
    }
}

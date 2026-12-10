//! Aturan bisnis data publik halaman landing.

use sea_orm::DatabaseConnection;

use crate::dtos::dto_landing as dto;
use crate::dtos::dto_subscription::PlanItem;
use crate::repositories::landing_repository::LandingRepository;
use crate::repositories::subscription_repository::SubscriptionRepository;

const DEFAULT_STORE_LIMIT: u64 = 4;
const MAX_STORE_LIMIT: u64 = 12;

#[derive(Debug)]
pub enum LandingError {
    Internal,
}

impl LandingError {
    /// Pesan yang aman dikirim ke pengunjung publik.
    pub fn message(&self) -> String {
        match self {
            LandingError::Internal => "Internal server error".to_string(),
        }
    }
}

pub struct LandingService;

impl LandingService {
    /// Paket langganan aktif, diurutkan sesuai `sort_order`.
    pub async fn list_plans(db: &DatabaseConnection) -> Result<Vec<PlanItem>, LandingError> {
        SubscriptionRepository::list_plans(db).await.map_err(|e| {
            tracing::error!("List public subscription plans failed: {:?}", e);
            LandingError::Internal
        })
    }

    /// Daftar toko terbaru beserta total toko terdaftar.
    pub async fn list_stores(
        db: &DatabaseConnection,
        limit: Option<u64>,
    ) -> Result<dto::PublicStores, LandingError> {
        let limit = limit
            .unwrap_or(DEFAULT_STORE_LIMIT)
            .clamp(1, MAX_STORE_LIMIT);

        let total = LandingRepository::count_stores(db).await.map_err(|e| {
            tracing::error!("Count public stores failed: {:?}", e);
            LandingError::Internal
        })?;

        let stores = LandingRepository::list_recent_stores(db, limit)
            .await
            .map_err(|e| {
                tracing::error!("List public stores failed: {:?}", e);
                LandingError::Internal
            })?;

        Ok(dto::PublicStores { total, stores })
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_STORE_LIMIT, MAX_STORE_LIMIT};

    fn normalized_limit(limit: Option<u64>) -> u64 {
        limit
            .unwrap_or(DEFAULT_STORE_LIMIT)
            .clamp(1, MAX_STORE_LIMIT)
    }

    #[test]
    fn store_limit_is_bounded() {
        assert_eq!(normalized_limit(None), 4);
        assert_eq!(normalized_limit(Some(0)), 1);
        assert_eq!(normalized_limit(Some(8)), 8);
        assert_eq!(normalized_limit(Some(100)), 12);
    }
}

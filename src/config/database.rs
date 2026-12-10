use crate::config::constants::DATABASE_URL;
use crate::redis::redis::RedisManager;
use sea_orm::{Database, DatabaseConnection};
use std::error::Error;

// ==================== DATABASE ====================

pub async fn connect_db() -> Result<DatabaseConnection, Box<dyn Error>> {
    let conn_str = DATABASE_URL.clone();

    match Database::connect(conn_str).await {
        Ok(db) => {
            println!("✅ Database connection successful!");
            tracing::info!("Database connection successful");
            Ok(db)
        }
        Err(e) => {
            eprintln!("❌ Database connection failed: {}", e);
            tracing::error!("Database connection failed: {}", e);
            Err(e.into())
        }
    }
}

// ==================== REDIS ====================

pub async fn connect_redis() -> Result<RedisManager, Box<dyn Error>> {
    let redis = RedisManager::new().await?;

    match redis.test_connection().await {
        Ok(_) => println!("✅ Redis connection successful!"),
        Err(e) => {
            eprintln!("⚠️  Redis tidak tersedia: {e}");
            eprintln!(
                "   Server tetap berjalan, tetapi cache/rate-limit akan bermasalah. Periksa REDIS_URL di .env."
            );
            tracing::warn!("Redis connection failed: {e}");
        }
    }

    Ok(redis)
}

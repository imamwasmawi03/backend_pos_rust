use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, DatabaseTransaction,
    EntityTrait, QueryFilter, TransactionTrait,
};

use entity::{stores, users};

use crate::dtos::dto_register;

pub struct RegisterRepository;

impl RegisterRepository {
    // ==================== REGISTER USER + STORE ====================
    // One transaction, one commit.
    // Password must already be hashed by the service layer.

    pub async fn register(
        db: &DatabaseConnection,
        payload: &dto_register::RegisterDto,
        hashed_password: &str,
    ) -> Result<(i32, i32), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;

        let result = Self::register_transaction(&txn, payload, hashed_password).await;

        match result {
            Ok((user_id, store_id)) => {
                // Commit only once, after both inserts succeed.
                txn.commit().await.map_err(|e| e.to_string())?;

                Ok((user_id, store_id))
            }
            Err(err) => {
                // If either insert fails, undo all changes.
                let _ = txn.rollback().await;

                Err(err)
            }
        }
    }

    // ==================== TRANSACTION ====================

    async fn register_transaction(
        txn: &DatabaseTransaction,
        payload: &dto_register::RegisterDto,
        hashed_password: &str,
    ) -> Result<(i32, i32), String> {
        let now = Utc::now().fixed_offset();

        // 1. Create user.
        // The database generates users.id.
        let user_model = users::ActiveModel {
            full_name: ActiveValue::Set(payload.full_name.trim().to_string()),
            email: ActiveValue::Set(payload.email.trim().to_lowercase()),
            password: ActiveValue::Set(hashed_password.to_string()),
            role: ActiveValue::Set("OWNER".to_string()),
            // Akun baru belum aktif sampai email diverifikasi.
            status: ActiveValue::Set("PENDING".to_string()),
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
            ..Default::default()
        };

        let created_user = user_model.insert(txn).await.map_err(|e| e.to_string())?;

        // 2. Create store owned by the newly created user.
        // The database generates stores.id (auto_increment).
        let store_model = stores::ActiveModel {
            owner_id: ActiveValue::Set(created_user.id),
            name_store: ActiveValue::Set(payload.name_store.trim().to_string()),
            addres_store: ActiveValue::Set(payload.addres_store.trim().to_string()),
            number_store: ActiveValue::Set(payload.number_store.trim().to_string()),
            logo_store: ActiveValue::Set(payload.logo_store.clone().unwrap_or_default()),
            created_at: ActiveValue::Set(Some(now)),
            updated_at: ActiveValue::Set(Some(now)),
            ..Default::default()
        };

        let created_store = store_model.insert(txn).await.map_err(|e| e.to_string())?;

        // Return both generated/assigned IDs.
        Ok((created_user.id, created_store.id))
    }

    // ==================== CHECK EMAIL ====================

    pub async fn email_exists(db: &DatabaseConnection, email: &str) -> Result<bool, String> {
        let exists = users::Entity::find()
            .filter(users::Column::Email.eq(email.trim().to_lowercase()))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .is_some();

        Ok(exists)
    }
}

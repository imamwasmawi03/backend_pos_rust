use entity::users;
use sea_orm::{DatabaseConnection, EntityTrait};

use crate::repositories::user_repository::UserRepository;

pub struct ChangePasswordRepository;

impl ChangePasswordRepository {
    // ==================== FIND USER ====================

    pub async fn find_user(
        db: &DatabaseConnection,
        user_id: i32,
    ) -> Result<Option<users::Model>, String> {
        users::Entity::find_by_id(user_id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    // ==================== UPDATE PASSWORD ====================

    pub async fn update_password(
        db: &DatabaseConnection,
        user_id: i32,
        new_password_hash: &str,
    ) -> Result<(), String> {
        UserRepository::update_password(db, user_id, new_password_hash).await
    }
}

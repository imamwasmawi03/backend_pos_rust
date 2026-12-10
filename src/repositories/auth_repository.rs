use entity::users;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};

pub struct AuthRepository;

impl AuthRepository {
    pub async fn find_user_by_email(
        db: &DatabaseConnection,
        email: &str,
    ) -> Result<Option<users::Model>, String> {
        users::Entity::find()
            .filter(users::Column::Email.eq(email))
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn find_user_by_id(
        db: &DatabaseConnection,
        id: i32,
    ) -> Result<Option<users::Model>, String> {
        users::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())
    }
}

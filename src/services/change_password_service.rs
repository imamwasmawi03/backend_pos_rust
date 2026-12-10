use sea_orm::DatabaseConnection;

use crate::{
    helpers::password::{hash_password, verify_password},
    repositories::change_password_repository::ChangePasswordRepository,
};

#[derive(Debug)]
pub enum ChangePasswordError {
    NotFound,
    InvalidCurrentPassword,
    PasswordMismatch,
    SamePassword,
    Internal(String),
}

impl ChangePasswordError {
    pub fn message(&self) -> String {
        match self {
            ChangePasswordError::NotFound => "User account not found".to_string(),
            ChangePasswordError::InvalidCurrentPassword => {
                "Current password is incorrect".to_string()
            }
            ChangePasswordError::PasswordMismatch => {
                "New password confirmation does not match".to_string()
            }
            ChangePasswordError::SamePassword => {
                "New password must be different from the current password".to_string()
            }
            ChangePasswordError::Internal(m) => m.clone(),
        }
    }
}

pub struct ChangePasswordService;

impl ChangePasswordService {
    pub async fn change(
        db: &DatabaseConnection,
        user_id: i32,
        current_password: &str,
        new_password: &str,
        confirm_password: &str,
    ) -> Result<(), ChangePasswordError> {
        if new_password != confirm_password {
            return Err(ChangePasswordError::PasswordMismatch);
        }

        if current_password == new_password {
            return Err(ChangePasswordError::SamePassword);
        }

        let user = ChangePasswordRepository::find_user(db, user_id)
            .await
            .map_err(|e| {
                tracing::error!("Change password: find user failed: {:?}", e);
                ChangePasswordError::Internal("Failed to process request".to_string())
            })?
            .ok_or(ChangePasswordError::NotFound)?;

        // Argon2 itu CPU-bound, jalankan di thread blocking.
        let plain = current_password.to_owned();
        let hashed = user.password.clone();
        let valid = tokio::task::spawn_blocking(move || verify_password(&plain, &hashed))
            .await
            .map_err(|e| ChangePasswordError::Internal(format!("Password task failed: {}", e)))?
            .map_err(|e| {
                ChangePasswordError::Internal(format!("Password verification failed: {}", e))
            })?;

        if !valid {
            return Err(ChangePasswordError::InvalidCurrentPassword);
        }

        let new_owned = new_password.to_owned();
        let new_hash = tokio::task::spawn_blocking(move || hash_password(&new_owned))
            .await
            .map_err(|e| ChangePasswordError::Internal(format!("Password task failed: {}", e)))?
            .map_err(|e| {
                ChangePasswordError::Internal(format!("Password hashing failed: {}", e))
            })?;

        ChangePasswordRepository::update_password(db, user_id, &new_hash)
            .await
            .map_err(|e| {
                tracing::error!("Change password: update failed: {:?}", e);
                ChangePasswordError::Internal("Failed to update password".to_string())
            })?;

        tracing::info!("Password changed successfully for user_id={}", user_id);
        Ok(())
    }
}

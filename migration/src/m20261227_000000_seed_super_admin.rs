use argon2::password_hash::PasswordHasher;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const SUPER_ADMIN_FULL_NAME: &str = "Super Admin";
const SUPER_ADMIN_EMAIL: &str = "guest040310@gmail.com";
const SUPER_ADMIN_PASSWORD: &str = "Qwerty@#$89";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let password_hash = argon2::Argon2::default()
            .hash_password(SUPER_ADMIN_PASSWORD.as_bytes())
            .map_err(|error| DbErr::Custom(format!("gagal hash password super admin: {error}")))?
            .to_string();

        // Idempoten: hanya menyisipkan bila email belum ada. Akun yang sudah
        // ada (mis. password sudah diganti) tidak ditimpa.
        let sql = r#"
            INSERT INTO users (full_name, email, password, role, status, created_at, updated_at)
            SELECT $1, $2, $3, 'SUPER_ADMIN', 'ACTIVE', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP
            WHERE NOT EXISTS (
                SELECT 1 FROM users WHERE lower(email) = lower($2)
            )
        "#;

        manager
            .get_connection()
            .execute_raw(sea_orm::Statement::from_sql_and_values(
                manager.get_database_backend(),
                sql,
                [
                    SUPER_ADMIN_FULL_NAME.into(),
                    SUPER_ADMIN_EMAIL.into(),
                    password_hash.into(),
                ],
            ))
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Hanya hapus akun yang di-seed migration ini.
        manager
            .get_connection()
            .execute_unprepared(
                "DELETE FROM users \
                 WHERE lower(email) = lower('guest040310@gmail.com') \
                   AND role = 'SUPER_ADMIN'",
            )
            .await?;

        Ok(())
    }
}

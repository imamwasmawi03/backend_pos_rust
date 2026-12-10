use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Akun pengguna aplikasi (OWNER, SUPER_ADMIN, kasir, dsb).
///
/// Tabel ini dibuat manual di lingkungan pengembangan sehingga belum punya
/// migration. Migration ini bersifat idempoten (`IF NOT EXISTS`) agar aman pada
/// database baru maupun database yang sudah memiliki tabel `users`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Users::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Users::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Users::FullName).string_len(225).null())
                    .col(ColumnDef::new(Users::Email).string_len(225).null())
                    .col(ColumnDef::new(Users::Password).text().null())
                    .col(ColumnDef::new(Users::Role).string_len(225).null())
                    .col(ColumnDef::new(Users::Status).text().null())
                    .col(
                        ColumnDef::new(Users::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Users::UpdatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS users CASCADE;")
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
    FullName,
    Email,
    Password,
    Role,
    Status,
    CreatedAt,
    UpdatedAt,
}

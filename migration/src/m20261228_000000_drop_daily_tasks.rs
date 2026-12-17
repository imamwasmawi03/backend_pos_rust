use sea_orm_migration::prelude::*;

/// Menghapus fitur tugas harian (daily tasks) dari skema database.
///
/// Tabel `daily_tasks` sebelumnya dibuat bersama `attendances` pada migration
/// `m20261203_000000_create_attendance_tasks`. Migration ini dibuat terpisah
/// agar database yang sudah menerapkan migration lama tetap dapat menghapus
/// tabel tanpa mengubah riwayat migration.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(DailyTasks::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(DailyTasks::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(DailyTasks::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(DailyTasks::StoreId).integer().not_null())
                    .col(ColumnDef::new(DailyTasks::EmployeeId).big_integer().null())
                    .col(ColumnDef::new(DailyTasks::Title).string_len(200).not_null())
                    .col(ColumnDef::new(DailyTasks::Description).text().null())
                    .col(ColumnDef::new(DailyTasks::TaskDate).date().not_null())
                    .col(
                        ColumnDef::new(DailyTasks::Status)
                            .string_len(20)
                            .not_null()
                            .default("PENDING"),
                    )
                    .col(ColumnDef::new(DailyTasks::CreatedBy).integer().null())
                    .col(
                        ColumnDef::new(DailyTasks::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(DailyTasks::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_daily_tasks_store_date")
                    .table(DailyTasks::Table)
                    .col(DailyTasks::StoreId)
                    .col(DailyTasks::TaskDate)
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_daily_tasks_employee_id")
                    .table(DailyTasks::Table)
                    .col(DailyTasks::EmployeeId)
                    .to_owned(),
            )
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum DailyTasks {
    Table,
    Id,
    StoreId,
    EmployeeId,
    Title,
    Description,
    TaskDate,
    Status,
    CreatedBy,
    CreatedAt,
    UpdatedAt,
}

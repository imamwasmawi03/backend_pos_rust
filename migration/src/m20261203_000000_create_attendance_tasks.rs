use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== ATTENDANCES (PRESENSI PER TOKO) ====================
        // Satu baris = presensi satu karyawan pada satu tanggal di satu toko.
        manager
            .create_table(
                Table::create()
                    .table(Attendances::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Attendances::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Attendances::StoreId).integer().not_null())
                    .col(
                        ColumnDef::new(Attendances::EmployeeId)
                            .big_integer()
                            .not_null(),
                    )
                    // Akun login pemilik presensi (nullable untuk data lama).
                    .col(ColumnDef::new(Attendances::UserId).integer().null())
                    .col(
                        ColumnDef::new(Attendances::AttendanceDate)
                            .date()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Attendances::CheckInAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Attendances::CheckOutAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Attendances::Status)
                            .string_len(20)
                            .not_null()
                            .default("PRESENT"),
                    )
                    .col(ColumnDef::new(Attendances::Notes).text().null())
                    .col(ColumnDef::new(Attendances::CreatedBy).integer().null())
                    .col(
                        ColumnDef::new(Attendances::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Attendances::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // Satu karyawan hanya boleh punya satu presensi per tanggal per toko.
        manager
            .create_index(
                Index::create()
                    .name("uq_attendances_store_employee_date")
                    .table(Attendances::Table)
                    .col(Attendances::StoreId)
                    .col(Attendances::EmployeeId)
                    .col(Attendances::AttendanceDate)
                    .unique()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_attendances_store_date")
                    .table(Attendances::Table)
                    .col(Attendances::StoreId)
                    .col(Attendances::AttendanceDate)
                    .to_owned(),
            )
            .await?;

        // ==================== DAILY TASKS (TUGAS HARIAN) ====================
        // `employee_id` nullable: tugas tanpa penanggung jawab berlaku untuk
        // semua staf toko.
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

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(DailyTasks::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Attendances::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum Attendances {
    Table,
    Id,
    StoreId,
    EmployeeId,
    UserId,
    AttendanceDate,
    CheckInAt,
    CheckOutAt,
    Status,
    Notes,
    CreatedBy,
    CreatedAt,
    UpdatedAt,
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

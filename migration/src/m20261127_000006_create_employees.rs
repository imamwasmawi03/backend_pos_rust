use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Manajemen karyawan: data karyawan, penugasan ke toko, dan embedding wajah.
///
/// Ketiga tabel dibuat dalam satu migration karena saling terkait langsung dan
/// dibuat bersama pada saat yang sama di lingkungan pengembangan.
/// Idempoten (`IF NOT EXISTS`) untuk aman pada database yang sudah ada.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== EMPLOYEES ====================
        manager
            .create_table(
                Table::create()
                    .table(Employees::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Employees::Id)
                            .big_integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Employees::UserId).big_integer().null())
                    .col(ColumnDef::new(Employees::StoreId).big_integer().null())
                    .col(
                        ColumnDef::new(Employees::EmployeeCode)
                            .string_len(50)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Employees::FullName)
                            .string_len(150)
                            .not_null(),
                    )
                    .col(ColumnDef::new(Employees::Phone).string_len(30).null())
                    .col(ColumnDef::new(Employees::Email).string_len(150).null())
                    .col(ColumnDef::new(Employees::Address).text().null())
                    .col(ColumnDef::new(Employees::Position).string_len(50).null())
                    .col(ColumnDef::new(Employees::HireDate).date().null())
                    .col(ColumnDef::new(Employees::Salary).decimal_len(15, 2).null())
                    .col(
                        ColumnDef::new(Employees::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    // `timestamp` tanpa time zone, sesuai entity `DateTime`.
                    .col(
                        ColumnDef::new(Employees::CreatedAt)
                            .timestamp()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Employees::UpdatedAt)
                            .timestamp()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("employees_user_id_key")
                    .table(Employees::Table)
                    .col(Employees::UserId)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("employees_employee_code_key")
                    .table(Employees::Table)
                    .col(Employees::EmployeeCode)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_employees_employee_code")
                    .table(Employees::Table)
                    .col(Employees::EmployeeCode)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_employees_user_id")
                    .table(Employees::Table)
                    .col(Employees::UserId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_employees_phone")
                    .table(Employees::Table)
                    .col(Employees::Phone)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_employees_is_active")
                    .table(Employees::Table)
                    .col(Employees::IsActive)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== STORE EMPLOYEES ====================
        manager
            .create_table(
                Table::create()
                    .table(StoreEmployees::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StoreEmployees::Id)
                            .big_integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(StoreEmployees::StoreId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StoreEmployees::EmployeeId)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StoreEmployees::Role)
                            .string_len(30)
                            .not_null()
                            .default("CASHIER"),
                    )
                    .col(
                        ColumnDef::new(StoreEmployees::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(StoreEmployees::CreatedAt)
                            .timestamp()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(StoreEmployees::UpdatedAt)
                            .timestamp()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("uq_store_employee_active")
                    .table(StoreEmployees::Table)
                    .col(StoreEmployees::StoreId)
                    .col(StoreEmployees::EmployeeId)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_store_employees_store_id")
                    .table(StoreEmployees::Table)
                    .col(StoreEmployees::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_store_employees_employee_id")
                    .table(StoreEmployees::Table)
                    .col(StoreEmployees::EmployeeId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_store_employees_role")
                    .table(StoreEmployees::Table)
                    .col(StoreEmployees::Role)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== FACE EMBEDDINGS ====================
        manager
            .create_table(
                Table::create()
                    .table(FaceEmbeddings::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(FaceEmbeddings::EmployeeId)
                            .string_len(64)
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(FaceEmbeddings::Embedding).text().not_null())
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in ["face_embeddings", "store_employees", "employees"] {
            manager
                .get_connection()
                .execute_unprepared(&format!("DROP TABLE IF EXISTS {table} CASCADE;"))
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Employees {
    Table,
    Id,
    UserId,
    StoreId,
    EmployeeCode,
    FullName,
    Phone,
    Email,
    Address,
    Position,
    HireDate,
    Salary,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum StoreEmployees {
    Table,
    Id,
    StoreId,
    EmployeeId,
    Role,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum FaceEmbeddings {
    Table,
    EmployeeId,
    Embedding,
}

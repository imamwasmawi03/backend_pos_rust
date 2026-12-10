use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== STORE EXPENSES (PER TOKO) ====================
        // Setiap pengeluaran wajib terikat ke satu toko sehingga laporan
        // pengeluaran toko A tidak pernah tercampur dengan toko B.
        manager
            .create_table(
                Table::create()
                    .table(StoreExpenses::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StoreExpenses::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(StoreExpenses::StoreId).integer().not_null())
                    .col(ColumnDef::new(StoreExpenses::ExpenseDate).date().not_null())
                    .col(
                        ColumnDef::new(StoreExpenses::Category)
                            .string_len(50)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StoreExpenses::Description)
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StoreExpenses::Amount)
                            .decimal_len(14, 2)
                            .not_null(),
                    )
                    .col(ColumnDef::new(StoreExpenses::Notes).text().null())
                    // User yang mencatat; nullable agar data lama tetap aman.
                    .col(ColumnDef::new(StoreExpenses::CreatedBy).integer().null())
                    .col(
                        ColumnDef::new(StoreExpenses::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(StoreExpenses::UpdatedAt)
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
                    .name("idx_store_expenses_store_id")
                    .table(StoreExpenses::Table)
                    .col(StoreExpenses::StoreId)
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_store_expenses_expense_date")
                    .table(StoreExpenses::Table)
                    .col(StoreExpenses::ExpenseDate)
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(StoreExpenses::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum StoreExpenses {
    Table,
    Id,
    StoreId,
    ExpenseDate,
    Category,
    Description,
    Amount,
    Notes,
    CreatedBy,
    CreatedAt,
    UpdatedAt,
}

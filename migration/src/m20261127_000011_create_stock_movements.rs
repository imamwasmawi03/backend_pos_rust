use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Ledger pergerakan stok per toko & produk.
///
/// Mencatat setiap perubahan stok (penjualan, pembelian, transfer, retur, opname)
/// beserta referensi sumbernya. Idempoten untuk database yang sudah ada.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(StockMovements::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StockMovements::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(StockMovements::StoreId).integer().null())
                    .col(ColumnDef::new(StockMovements::ProductId).integer().null())
                    .col(ColumnDef::new(StockMovements::Type).string_len(225).null())
                    .col(ColumnDef::new(StockMovements::Quantity).integer().null())
                    .col(
                        ColumnDef::new(StockMovements::ReferenceType)
                            .string_len(225)
                            .null(),
                    )
                    .col(ColumnDef::new(StockMovements::ReferenceId).integer().null())
                    .col(ColumnDef::new(StockMovements::Notes).text().null())
                    .col(ColumnDef::new(StockMovements::CreatedBy).integer().null())
                    .col(
                        ColumnDef::new(StockMovements::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_movements_store_id")
                    .table(StockMovements::Table)
                    .col(StockMovements::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_movements_product_id")
                    .table(StockMovements::Table)
                    .col(StockMovements::ProductId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_movements_type")
                    .table(StockMovements::Table)
                    .col(StockMovements::Type)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_movements_reference")
                    .table(StockMovements::Table)
                    .col(StockMovements::ReferenceType)
                    .col(StockMovements::ReferenceId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_movements_created_at")
                    .table(StockMovements::Table)
                    .col(StockMovements::CreatedAt)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_movements_store_product")
                    .table(StockMovements::Table)
                    .col(StockMovements::StoreId)
                    .col(StockMovements::ProductId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_movements_store_product_date")
                    .table(StockMovements::Table)
                    .col(StockMovements::StoreId)
                    .col(StockMovements::ProductId)
                    .col(StockMovements::CreatedAt)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS stock_movements CASCADE;")
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum StockMovements {
    Table,
    Id,
    StoreId,
    ProductId,
    Type,
    Quantity,
    ReferenceType,
    ReferenceId,
    Notes,
    CreatedBy,
    CreatedAt,
}

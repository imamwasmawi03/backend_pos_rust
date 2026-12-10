use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== DISCOUNTS (PER TOKO) ====================
        // Setiap toko punya aturan diskonnya sendiri. store_id wajib diisi
        // sehingga diskon toko A tidak pernah berlaku untuk toko B.
        manager
            .create_table(
                Table::create()
                    .table(Discounts::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Discounts::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Discounts::StoreId).integer().not_null())
                    .col(ColumnDef::new(Discounts::Name).string_len(100).not_null())
                    // "PERCENTAGE" atau "FIXED"
                    .col(
                        ColumnDef::new(Discounts::DiscountType)
                            .string_len(20)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Discounts::Value)
                            .decimal_len(14, 2)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Discounts::MinPurchase)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    // Batas maksimal potongan untuk tipe PERCENTAGE.
                    .col(
                        ColumnDef::new(Discounts::MaxDiscount)
                            .decimal_len(14, 2)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Discounts::StartDate)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Discounts::EndDate)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Discounts::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(Discounts::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Discounts::UpdatedAt)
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
                    .name("idx_discounts_store_id")
                    .table(Discounts::Table)
                    .col(Discounts::StoreId)
                    .to_owned(),
            )
            .await?;

        // ==================== ORDERS: SNAPSHOT DISKON ====================
        // Simpan diskon yang dipakai agar laporan/struk lama tetap akurat
        // walau aturan diskon diubah atau dihapus.
        manager
            .alter_table(
                Table::alter()
                    .table(Orders::Table)
                    .add_column(ColumnDef::new(Orders::DiscountId).integer().null())
                    .add_column(ColumnDef::new(Orders::DiscountName).string_len(100).null())
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Orders::Table)
                    .drop_column(Orders::DiscountId)
                    .drop_column(Orders::DiscountName)
                    .to_owned(),
            )
            .await?;

        manager
            .drop_table(Table::drop().table(Discounts::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum Discounts {
    Table,
    Id,
    StoreId,
    Name,
    DiscountType,
    Value,
    MinPurchase,
    MaxDiscount,
    StartDate,
    EndDate,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Orders {
    Table,
    DiscountId,
    DiscountName,
}

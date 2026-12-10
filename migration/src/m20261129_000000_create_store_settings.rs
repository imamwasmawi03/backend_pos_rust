use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== STORE SETTINGS ====================
        // Pengaturan pajak & struk per toko (satu baris per toko).
        manager
            .create_table(
                Table::create()
                    .table(StoreSettings::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StoreSettings::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(StoreSettings::StoreId)
                            .integer()
                            .not_null()
                            .unique_key(),
                    )
                    // Pajak (PPN)
                    .col(
                        ColumnDef::new(StoreSettings::TaxEnabled)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(StoreSettings::TaxRate)
                            .decimal_len(5, 2)
                            .not_null()
                            .default(11),
                    )
                    // Biaya layanan
                    .col(
                        ColumnDef::new(StoreSettings::ServiceEnabled)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(
                        ColumnDef::new(StoreSettings::ServiceRate)
                            .decimal_len(5, 2)
                            .not_null()
                            .default(0),
                    )
                    // Struk
                    .col(
                        ColumnDef::new(StoreSettings::PaperSize)
                            .string_len(10)
                            .not_null()
                            .default("58mm"),
                    )
                    .col(ColumnDef::new(StoreSettings::ReceiptFooter).text().null())
                    .col(
                        ColumnDef::new(StoreSettings::ShowLogo)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(StoreSettings::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(StoreSettings::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // ==================== ORDERS: PAJAK & SERVICE ====================
        // Simpan rincian pajak/biaya layanan pada order agar struk lama tetap akurat.
        manager
            .alter_table(
                Table::alter()
                    .table(Orders::Table)
                    .add_column(
                        ColumnDef::new(Orders::TaxAmount)
                            .decimal_len(225, 0)
                            .null()
                            .default(0),
                    )
                    .add_column(
                        ColumnDef::new(Orders::ServiceCharge)
                            .decimal_len(225, 0)
                            .null()
                            .default(0),
                    )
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
                    .drop_column(Orders::TaxAmount)
                    .drop_column(Orders::ServiceCharge)
                    .to_owned(),
            )
            .await?;

        manager
            .drop_table(Table::drop().table(StoreSettings::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum StoreSettings {
    Table,
    Id,
    StoreId,
    TaxEnabled,
    TaxRate,
    ServiceEnabled,
    ServiceRate,
    PaperSize,
    ReceiptFooter,
    ShowLogo,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Orders {
    Table,
    TaxAmount,
    ServiceCharge,
}

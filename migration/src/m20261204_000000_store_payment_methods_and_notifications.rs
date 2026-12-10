use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== METODE PEMBAYARAN PER TOKO ====================
        // Metode pembayaran (payment_methods) tetap menjadi master, tetapi
        // status aktifnya disimpan per toko pada tabel ini.
        manager
            .create_table(
                Table::create()
                    .table(StorePaymentMethods::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StorePaymentMethods::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(StorePaymentMethods::StoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StorePaymentMethods::PaymentMethodId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StorePaymentMethods::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(StorePaymentMethods::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(StorePaymentMethods::UpdatedAt)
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
                    .name("uq_store_payment_methods_store_method")
                    .table(StorePaymentMethods::Table)
                    .col(StorePaymentMethods::StoreId)
                    .col(StorePaymentMethods::PaymentMethodId)
                    .unique()
                    .to_owned(),
            )
            .await?;

        // Isi awal: setiap toko mengikuti status global metode saat migrasi,
        // sehingga perilaku tidak berubah sampai owner mengubahnya.
        manager
            .get_connection()
            .execute_unprepared(
                "INSERT INTO store_payment_methods (store_id, payment_method_id, is_active) \
                 SELECT s.id, pm.id, (pm.is_active IN ('Y', 'y', 'true', '1')) \
                 FROM stores s CROSS JOIN payment_methods pm",
            )
            .await?;

        // ==================== PENGATURAN NOTIFIKASI PER TOKO ====================
        manager
            .alter_table(
                Table::alter()
                    .table(StoreSettings::Table)
                    .add_column(
                        ColumnDef::new(StoreSettings::LowStockAlert)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .add_column(
                        ColumnDef::new(StoreSettings::LowStockLimit)
                            .integer()
                            .not_null()
                            .default(10),
                    )
                    .add_column(
                        ColumnDef::new(StoreSettings::DailyReport)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .add_column(
                        ColumnDef::new(StoreSettings::NewOrderSound)
                            .boolean()
                            .not_null()
                            .default(false),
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
                    .table(StoreSettings::Table)
                    .drop_column(StoreSettings::LowStockAlert)
                    .drop_column(StoreSettings::LowStockLimit)
                    .drop_column(StoreSettings::DailyReport)
                    .drop_column(StoreSettings::NewOrderSound)
                    .to_owned(),
            )
            .await?;

        manager
            .drop_table(Table::drop().table(StorePaymentMethods::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum StorePaymentMethods {
    Table,
    Id,
    StoreId,
    PaymentMethodId,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum StoreSettings {
    Table,
    LowStockAlert,
    LowStockLimit,
    DailyReport,
    NewOrderSound,
}

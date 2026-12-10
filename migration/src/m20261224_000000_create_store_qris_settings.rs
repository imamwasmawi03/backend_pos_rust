use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Pengaturan QRIS dinamis per toko.
///
/// Gambar QRIS statis diunggah sekali per toko. Saat pelanggan membuat
/// pesanan lewat WhatsApp, payload QRIS ditukar dengan nominal pesanan lalu
/// di-render ulang menjadi QR dinamis yang dikirim ke pelanggan.
///
/// `payload` adalah isi QR hasil decode gambar (format EMVCo/QRIS) dan
/// `image_url` adalah gambar asli untuk pratinjau di dashboard.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(StoreQrisSettings::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StoreQrisSettings::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(StoreQrisSettings::StoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StoreQrisSettings::ImageUrl)
                            .string_len(255)
                            .null(),
                    )
                    .col(ColumnDef::new(StoreQrisSettings::Payload).text().null())
                    .col(
                        ColumnDef::new(StoreQrisSettings::MerchantName)
                            .string_len(150)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(StoreQrisSettings::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(StoreQrisSettings::PosEnabled)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(StoreQrisSettings::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(StoreQrisSettings::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_store_qris_settings_store")
                            .from(StoreQrisSettings::Table, StoreQrisSettings::StoreId)
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("uq_store_qris_settings_store")
                    .table(StoreQrisSettings::Table)
                    .col(StoreQrisSettings::StoreId)
                    .unique()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(StoreQrisSettings::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum StoreQrisSettings {
    Table,
    Id,
    StoreId,
    ImageUrl,
    Payload,
    MerchantName,
    IsActive,
    PosEnabled,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Stores {
    Table,
    Id,
}

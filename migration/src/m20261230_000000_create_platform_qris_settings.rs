use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// QRIS dinamis platform untuk pembayaran langganan.
///
/// Hanya SUPER_ADMIN yang mengunggah gambar QRIS statis milik platform
/// (satu baris / singleton). Nominal QR dinamis dibentuk dari total tagihan
/// paket langganan yang dipilih owner (harga + PPN).
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(PlatformQrisSettings::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(PlatformQrisSettings::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(PlatformQrisSettings::ImageUrl)
                            .string_len(255)
                            .null(),
                    )
                    .col(ColumnDef::new(PlatformQrisSettings::Payload).text().null())
                    .col(
                        ColumnDef::new(PlatformQrisSettings::MerchantName)
                            .string_len(150)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(PlatformQrisSettings::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(PlatformQrisSettings::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(PlatformQrisSettings::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(PlatformQrisSettings::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum PlatformQrisSettings {
    Table,
    Id,
    ImageUrl,
    Payload,
    MerchantName,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

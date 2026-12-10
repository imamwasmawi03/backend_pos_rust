use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Kategori produk.
///
/// Kolom `owner_id` (kepemilikan master data) dan `parent_id` (subkategori)
/// ditambahkan oleh `m20261206_000000_product_management_multistore`, jadi
/// tidak dibuat di sini. Migration idempoten untuk database yang sudah ada.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Categories::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Categories::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Categories::Category).string_len(225).null())
                    .col(ColumnDef::new(Categories::Status).string_len(225).null())
                    .col(ColumnDef::new(Categories::StoreId).integer().null())
                    .col(
                        ColumnDef::new(Categories::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Categories::UpdatedAt)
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
                    .name("idx_categories_store_id")
                    .table(Categories::Table)
                    .col(Categories::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // `idx_categories_owner_id` dan `idx_categories_parent_id` dibuat oleh
        // m20261206 setelah kolom owner_id/parent_id ditambahkan di sana.

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS categories CASCADE;")
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Categories {
    Table,
    Id,
    Category,
    Status,
    StoreId,
    CreatedAt,
    UpdatedAt,
}

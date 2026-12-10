use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Master produk.
///
/// Kolom `owner_id` dan `image_url` ditambahkan oleh `m20261206` dan
/// `m20261218`, jadi tidak dibuat di sini. FK `category_id -> categories.id`
/// dibuat di sini setelah tabel `categories` ada (urutan migration menjamin).
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        manager
            .create_table(
                Table::create()
                    .table(Products::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Products::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Products::StoreId).integer().null())
                    .col(ColumnDef::new(Products::CategoryId).integer().not_null())
                    .col(ColumnDef::new(Products::Name).text().null())
                    .col(ColumnDef::new(Products::Sku).text().null())
                    .col(ColumnDef::new(Products::Barcode).text().null())
                    .col(
                        ColumnDef::new(Products::PurchasePrice)
                            .decimal_len(11, 0)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Products::SellingPrice)
                            .decimal_len(11, 0)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Products::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Products::UpdatedAt)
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
                    .name("idx_products_store_id")
                    .table(Products::Table)
                    .col(Products::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_products_category_id")
                    .table(Products::Table)
                    .col(Products::CategoryId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // `idx_products_owner_id` dibuat m20261206 setelah kolom owner_id
        // ditambahkan di sana.

        manager
            .create_index(
                Index::create()
                    .name("idx_products_sku")
                    .table(Products::Table)
                    .col(Products::Sku)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_products_barcode")
                    .table(Products::Table)
                    .col(Products::Barcode)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // FK ke kategori. Idempoten agar tidak bentrok dengan constraint yang
        // dibuat migration lain (mis. m20261213).
        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_products_category_id_categories') THEN
                    ALTER TABLE products
                        ADD CONSTRAINT fk_products_category_id_categories
                        FOREIGN KEY (category_id) REFERENCES categories(id)
                        ON UPDATE CASCADE ON DELETE RESTRICT;
                END IF;
            END $$;
            "#,
        )
        .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS products CASCADE;")
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Products {
    Table,
    Id,
    StoreId,
    CategoryId,
    Name,
    Sku,
    Barcode,
    PurchasePrice,
    SellingPrice,
    CreatedAt,
    UpdatedAt,
}

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Penugasan produk ke toko beserta stok fisik per toko.
///
/// Kolom `selling_price` dan `is_active` ditambahkan oleh `m20261206`, jadi
/// tidak dibuat di sini. FK ke `stores`/`products` dibuat idempoten.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        manager
            .create_table(
                Table::create()
                    .table(StoreProducts::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StoreProducts::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(StoreProducts::StoreId).integer().not_null())
                    .col(
                        ColumnDef::new(StoreProducts::ProductId)
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(StoreProducts::Stock).integer().null())
                    .col(ColumnDef::new(StoreProducts::MinStock).integer().null())
                    .col(
                        ColumnDef::new(StoreProducts::QuarantineStock)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(StoreProducts::DamagedStock)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(StoreProducts::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(StoreProducts::UpdatedAt)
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
                    .name("uq_store_products_store_product")
                    .table(StoreProducts::Table)
                    .col(StoreProducts::StoreId)
                    .col(StoreProducts::ProductId)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_store_products_store_id")
                    .table(StoreProducts::Table)
                    .col(StoreProducts::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_store_products_product_id")
                    .table(StoreProducts::Table)
                    .col(StoreProducts::ProductId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_store_products_store_id_stores') THEN
                    ALTER TABLE store_products
                        ADD CONSTRAINT fk_store_products_store_id_stores
                        FOREIGN KEY (store_id) REFERENCES stores(id)
                        ON UPDATE CASCADE ON DELETE CASCADE;
                END IF;

                IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_store_products_product_id_products') THEN
                    ALTER TABLE store_products
                        ADD CONSTRAINT fk_store_products_product_id_products
                        FOREIGN KEY (product_id) REFERENCES products(id)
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
            .execute_unprepared("DROP TABLE IF EXISTS store_products CASCADE;")
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum StoreProducts {
    Table,
    Id,
    StoreId,
    ProductId,
    Stock,
    MinStock,
    QuarantineStock,
    DamagedStock,
    CreatedAt,
    UpdatedAt,
}

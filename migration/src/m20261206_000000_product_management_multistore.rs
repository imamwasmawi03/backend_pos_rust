use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Centralized Master Data + Store-Level Operations.
///
/// - `products.owner_id` / `categories.owner_id`: master data dimiliki OWNER,
///   bukan satu toko.
/// - `categories.parent_id`: dukungan parent category / subcategory.
/// - `store_products.selling_price`: harga jual khusus per toko (override).
/// - `store_products.is_active`: produk hanya tampil di POS toko setelah
///   di-assign dan diaktifkan oleh OWNER.
///
/// Kolom lama `products.store_id` / `categories.store_id` dipertahankan
/// (nullable) agar data dan API lama tetap kompatibel.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== PRODUCTS: OWNER SCOPE ====================
        manager
            .alter_table(
                Table::alter()
                    .table(Products::Table)
                    .add_column(ColumnDef::new(Products::OwnerId).integer().null())
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_products_owner_id")
                    .table(Products::Table)
                    .col(Products::OwnerId)
                    .to_owned(),
            )
            .await?;

        // ==================== CATEGORIES: OWNER + HIERARCHY ====================
        manager
            .alter_table(
                Table::alter()
                    .table(Categories::Table)
                    .add_column(ColumnDef::new(Categories::OwnerId).integer().null())
                    .add_column(ColumnDef::new(Categories::ParentId).integer().null())
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_categories_owner_id")
                    .table(Categories::Table)
                    .col(Categories::OwnerId)
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_categories_parent_id")
                    .table(Categories::Table)
                    .col(Categories::ParentId)
                    .to_owned(),
            )
            .await?;

        // ==================== STORE PRODUCTS: PRICE + ASSIGNMENT ====================
        manager
            .alter_table(
                Table::alter()
                    .table(StoreProducts::Table)
                    .add_column(
                        ColumnDef::new(StoreProducts::SellingPrice)
                            .decimal_len(11, 0)
                            .null(),
                    )
                    .add_column(
                        ColumnDef::new(StoreProducts::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_store_products_store_active")
                    .table(StoreProducts::Table)
                    .col(StoreProducts::StoreId)
                    .col(StoreProducts::IsActive)
                    .to_owned(),
            )
            .await?;

        // ==================== BACKFILL OWNER DARI TOKO LAMA ====================
        // Data lama menyimpan produk/kategori per toko. Pemilik data master
        // diturunkan dari `stores.owner_id` agar tidak ada data yatim.
        let db = manager.get_connection();
        db.execute_unprepared(
            r#"
            UPDATE products AS p
               SET owner_id = s.owner_id
              FROM stores AS s
             WHERE p.store_id = s.id
               AND p.owner_id IS NULL
            "#,
        )
        .await?;

        db.execute_unprepared(
            r#"
            UPDATE categories AS c
               SET owner_id = s.owner_id
              FROM stores AS s
             WHERE c.store_id = s.id
               AND c.owner_id IS NULL
            "#,
        )
        .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_index(
                Index::drop()
                    .name("idx_store_products_store_active")
                    .table(StoreProducts::Table)
                    .to_owned(),
            )
            .await?;

        manager
            .alter_table(
                Table::alter()
                    .table(StoreProducts::Table)
                    .drop_column(StoreProducts::SellingPrice)
                    .drop_column(StoreProducts::IsActive)
                    .to_owned(),
            )
            .await?;

        manager
            .drop_index(
                Index::drop()
                    .name("idx_categories_parent_id")
                    .table(Categories::Table)
                    .to_owned(),
            )
            .await?;

        manager
            .drop_index(
                Index::drop()
                    .name("idx_categories_owner_id")
                    .table(Categories::Table)
                    .to_owned(),
            )
            .await?;

        manager
            .alter_table(
                Table::alter()
                    .table(Categories::Table)
                    .drop_column(Categories::OwnerId)
                    .drop_column(Categories::ParentId)
                    .to_owned(),
            )
            .await?;

        manager
            .drop_index(
                Index::drop()
                    .name("idx_products_owner_id")
                    .table(Products::Table)
                    .to_owned(),
            )
            .await?;

        manager
            .alter_table(
                Table::alter()
                    .table(Products::Table)
                    .drop_column(Products::OwnerId)
                    .to_owned(),
            )
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum Products {
    Table,
    OwnerId,
}

#[derive(DeriveIden)]
enum Categories {
    Table,
    OwnerId,
    ParentId,
}

#[derive(DeriveIden)]
enum StoreProducts {
    Table,
    StoreId,
    SellingPrice,
    IsActive,
}

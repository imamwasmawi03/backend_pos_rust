use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Diskon per produk dan per grup produk.
///
/// Sebelumnya diskon hanya berlaku untuk total belanja (`scope = "ORDER"`).
/// Migration ini menambahkan:
/// - `discounts.scope` ("ORDER" | "PRODUCT" | "GROUP") sebagai pembeda jenis aturan.
/// - `discount_product_groups` + `discount_group_items`: grup produk yang ditunjuk
///   sebuah diskon bertipe GROUP. Item grup bisa berupa produk atau kategori
///   (kategori = "grup produk" berupa subkategori).
/// - Snapshot diskon per baris di `order_items` agar laporan/struk lama tetap
///   akurat walau aturan diskon diubah atau dihapus.
///
/// Semua langkah idempoten agar aman pada DB baru maupun DB yang sudah berjalan.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        // ==================== DISCOUNTS: SCOPE ====================
        // Default "ORDER" menjaga semua diskon lama tetap berjalan seperti biasa.
        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = 'public'
                      AND table_name = 'discounts'
                      AND column_name = 'scope'
                ) THEN
                    ALTER TABLE discounts
                        ADD COLUMN scope varchar(20) NOT NULL DEFAULT 'ORDER';
                END IF;
            END $$;
            "#,
        )
        .await?;

        // Produk yang ditunjuk diskon bertipe PRODUCT.
        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = 'public'
                      AND table_name = 'discounts'
                      AND column_name = 'product_id'
                ) THEN
                    ALTER TABLE discounts ADD COLUMN product_id integer NULL;
                END IF;
            END $$;
            "#,
        )
        .await?;

        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM pg_indexes
                    WHERE schemaname = 'public' AND indexname = 'idx_discounts_scope'
                ) THEN
                    CREATE INDEX idx_discounts_scope ON discounts (scope);
                END IF;

                IF NOT EXISTS (
                    SELECT 1 FROM pg_indexes
                    WHERE schemaname = 'public' AND indexname = 'idx_discounts_product_id'
                ) THEN
                    CREATE INDEX idx_discounts_product_id ON discounts (product_id);
                END IF;
            END $$;
            "#,
        )
        .await?;

        // FK produk nullable; ON DELETE SET NULL agar diskon tidak hilang saat
        // produk dihapus (diskon dapat dinonaktifkan manual).
        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint
                    WHERE conname = 'fk_discounts_product_id_products'
                ) THEN
                    ALTER TABLE discounts
                        ADD CONSTRAINT fk_discounts_product_id_products
                        FOREIGN KEY (product_id) REFERENCES products(id)
                        ON UPDATE CASCADE ON DELETE SET NULL;
                END IF;
            END $$;
            "#,
        )
        .await?;

        // ==================== GRUP PRODUK DISKON ====================
        manager
            .create_table(
                Table::create()
                    .table(DiscountProductGroups::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(DiscountProductGroups::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(DiscountProductGroups::DiscountId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(DiscountProductGroups::Name)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(DiscountProductGroups::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(DiscountProductGroups::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(DiscountGroupItems::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(DiscountGroupItems::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(DiscountGroupItems::GroupId)
                            .integer()
                            .not_null(),
                    )
                    // "PRODUCT" -> product_id terisi, "CATEGORY" -> category_id terisi
                    // (kategori berfungsi sebagai grup produk/subkategori).
                    .col(
                        ColumnDef::new(DiscountGroupItems::ItemType)
                            .string_len(20)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(DiscountGroupItems::ProductId)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(DiscountGroupItems::CategoryId)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(DiscountGroupItems::CreatedAt)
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
                    .name("idx_discount_product_groups_discount_id")
                    .table(DiscountProductGroups::Table)
                    .col(DiscountProductGroups::DiscountId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_discount_group_items_group_id")
                    .table(DiscountGroupItems::Table)
                    .col(DiscountGroupItems::GroupId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_discount_group_items_product_id")
                    .table(DiscountGroupItems::Table)
                    .col(DiscountGroupItems::ProductId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_discount_group_items_category_id")
                    .table(DiscountGroupItems::Table)
                    .col(DiscountGroupItems::CategoryId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint
                    WHERE conname = 'fk_discount_product_groups_discount_id_discounts'
                ) THEN
                    ALTER TABLE discount_product_groups
                        ADD CONSTRAINT fk_discount_product_groups_discount_id_discounts
                        FOREIGN KEY (discount_id) REFERENCES discounts(id)
                        ON UPDATE CASCADE ON DELETE CASCADE;
                END IF;

                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint
                    WHERE conname = 'fk_discount_group_items_group_id_groups'
                ) THEN
                    ALTER TABLE discount_group_items
                        ADD CONSTRAINT fk_discount_group_items_group_id_groups
                        FOREIGN KEY (group_id) REFERENCES discount_product_groups(id)
                        ON UPDATE CASCADE ON DELETE CASCADE;
                END IF;

                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint
                    WHERE conname = 'fk_discount_group_items_product_id_products'
                ) THEN
                    ALTER TABLE discount_group_items
                        ADD CONSTRAINT fk_discount_group_items_product_id_products
                        FOREIGN KEY (product_id) REFERENCES products(id)
                        ON UPDATE CASCADE ON DELETE CASCADE;
                END IF;

                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint
                    WHERE conname = 'fk_discount_group_items_category_id_categories'
                ) THEN
                    ALTER TABLE discount_group_items
                        ADD CONSTRAINT fk_discount_group_items_category_id_categories
                        FOREIGN KEY (category_id) REFERENCES categories(id)
                        ON UPDATE CASCADE ON DELETE CASCADE;
                END IF;
            END $$;
            "#,
        )
        .await?;

        // ==================== ORDER ITEMS: SNAPSHOT DISKON ====================
        // Nominal diskon per baris (informasi), scalar tidak diubah agar subtotal
        // pesanan tetap konsisten dengan diskon tingkat order.
        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = 'public'
                      AND table_name = 'order_items'
                      AND column_name = 'discount_amount'
                ) THEN
                    ALTER TABLE order_items ADD COLUMN discount_amount decimal(14,2) NULL;
                END IF;

                IF NOT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = 'public'
                      AND table_name = 'order_items'
                      AND column_name = 'discount_id'
                ) THEN
                    ALTER TABLE order_items ADD COLUMN discount_id integer NULL;
                END IF;

                IF NOT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = 'public'
                      AND table_name = 'order_items'
                      AND column_name = 'discount_name'
                ) THEN
                    ALTER TABLE order_items ADD COLUMN discount_name varchar(100) NULL;
                END IF;
            END $$;
            "#,
        )
        .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        db.execute_unprepared(
            "ALTER TABLE order_items
                DROP COLUMN IF EXISTS discount_amount,
                DROP COLUMN IF EXISTS discount_id,
                DROP COLUMN IF EXISTS discount_name;",
        )
        .await?;

        db.execute_unprepared("DROP TABLE IF EXISTS discount_group_items CASCADE;")
            .await?;
        db.execute_unprepared("DROP TABLE IF EXISTS discount_product_groups CASCADE;")
            .await?;

        db.execute_unprepared(
            "ALTER TABLE discounts
                DROP CONSTRAINT IF EXISTS fk_discounts_product_id_products;",
        )
        .await?;

        db.execute_unprepared(
            "ALTER TABLE discounts
                DROP COLUMN IF EXISTS product_id,
                DROP COLUMN IF EXISTS scope;",
        )
        .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum DiscountProductGroups {
    Table,
    Id,
    DiscountId,
    Name,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum DiscountGroupItems {
    Table,
    Id,
    GroupId,
    ItemType,
    ProductId,
    CategoryId,
    CreatedAt,
}

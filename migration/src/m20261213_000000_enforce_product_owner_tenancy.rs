use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Menegakkan batas tenant OWNER pada master product & category.
///
/// Sebelumnya `products.owner_id` / `categories.owner_id` hanya diisi oleh
/// service dan masih nullable. Migration ini:
/// 1. Melengkapi owner dari toko asal untuk data lama.
/// 2. Menjadikan `owner_id` wajib (NOT NULL).
/// 3. Menambahkan foreign key agar master data tidak bisa yatim.
/// 4. Menambahkan trigger yang menolak produk/kategori lintas owner.
/// 5. Menambahkan index komposit yang selalu diawali `owner_id`.
///
/// Tidak ada tabel baru: katalog tetap memakai `products`, `categories`, dan
/// `store_products` yang sudah ada.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        // ==================== BACKFILL DATA LAMA ====================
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

        // Gagal dengan pesan jelas bila masih ada baris tanpa owner.
        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF EXISTS (SELECT 1 FROM products WHERE owner_id IS NULL) THEN
                    RAISE EXCEPTION
                        'products.owner_id cannot be enforced: % row(s) have no owner/store',
                        (SELECT COUNT(*) FROM products WHERE owner_id IS NULL);
                END IF;

                IF EXISTS (SELECT 1 FROM categories WHERE owner_id IS NULL) THEN
                    RAISE EXCEPTION
                        'categories.owner_id cannot be enforced: % row(s) have no owner/store',
                        (SELECT COUNT(*) FROM categories WHERE owner_id IS NULL);
                END IF;

                IF EXISTS (SELECT 1 FROM products WHERE category_id IS NULL) THEN
                    RAISE EXCEPTION
                        'products.category_id cannot be enforced: % row(s) have no category',
                        (SELECT COUNT(*) FROM products WHERE category_id IS NULL);
                END IF;

                IF EXISTS (SELECT 1 FROM store_products WHERE store_id IS NULL OR product_id IS NULL) THEN
                    RAISE EXCEPTION
                        'store_products cannot be enforced: % row(s) have no store/product',
                        (SELECT COUNT(*) FROM store_products WHERE store_id IS NULL OR product_id IS NULL);
                END IF;
            END $$;
            "#,
        )
        .await?;

        // ==================== OWNER WAJIB ====================
        db.execute_unprepared(
            r#"
            ALTER TABLE products
                ALTER COLUMN owner_id SET NOT NULL,
                ALTER COLUMN category_id SET NOT NULL;

            ALTER TABLE categories
                ALTER COLUMN owner_id SET NOT NULL;

            ALTER TABLE store_products
                ALTER COLUMN store_id SET NOT NULL,
                ALTER COLUMN product_id SET NOT NULL;
            "#,
        )
        .await?;

        // ==================== FOREIGN KEY ====================
        //
        // `stores.id` belum punya primary key / unique constraint, padahal FK
        // membutuhkannya. Tabel ini sudah ada sebelum migration ini, jadi
        // tambahkan unique index tanpa mengubah strategi ID yang berjalan.
        db.execute_unprepared(
            r#"
            CREATE UNIQUE INDEX IF NOT EXISTS uq_stores_id ON stores (id);
            "#,
        )
        .await?;

        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_products_owner_id_users') THEN
                    ALTER TABLE products
                        ADD CONSTRAINT fk_products_owner_id_users
                        FOREIGN KEY (owner_id) REFERENCES users(id)
                        ON UPDATE CASCADE ON DELETE RESTRICT;
                END IF;

                IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_categories_owner_id_users') THEN
                    ALTER TABLE categories
                        ADD CONSTRAINT fk_categories_owner_id_users
                        FOREIGN KEY (owner_id) REFERENCES users(id)
                        ON UPDATE CASCADE ON DELETE RESTRICT;
                END IF;

                IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_products_category_id_categories') THEN
                    ALTER TABLE products
                        ADD CONSTRAINT fk_products_category_id_categories
                        FOREIGN KEY (category_id) REFERENCES categories(id)
                        ON UPDATE CASCADE ON DELETE RESTRICT;
                END IF;

                IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_categories_parent_id_categories') THEN
                    ALTER TABLE categories
                        ADD CONSTRAINT fk_categories_parent_id_categories
                        FOREIGN KEY (parent_id) REFERENCES categories(id)
                        ON UPDATE CASCADE ON DELETE SET NULL;
                END IF;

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

        // ==================== TRIGGER BATAS OWNER ====================
        //
        // FK biasa tidak bisa membandingkan `owner_id` antar tabel, jadi
        // konsistensi tenant ditegakkan lewat trigger. Ini mencegah assignment
        // produk milik owner lain bahkan bila baris ditulis langsung ke DB.
        db.execute_unprepared(
            r#"
            CREATE OR REPLACE FUNCTION fn_products_owner_category_check()
            RETURNS trigger AS $$
            DECLARE
                category_owner integer;
            BEGIN
                SELECT owner_id INTO category_owner
                  FROM categories
                 WHERE id = NEW.category_id;

                IF category_owner IS DISTINCT FROM NEW.owner_id THEN
                    RAISE EXCEPTION
                        'product category % belongs to another owner', NEW.category_id
                        USING ERRCODE = '23514';
                END IF;

                RETURN NEW;
            END;
            $$ LANGUAGE plpgsql;

            DROP TRIGGER IF EXISTS trg_products_owner_category_check ON products;
            CREATE TRIGGER trg_products_owner_category_check
                BEFORE INSERT OR UPDATE OF owner_id, category_id ON products
                FOR EACH ROW
                EXECUTE FUNCTION fn_products_owner_category_check();

            CREATE OR REPLACE FUNCTION fn_categories_owner_parent_check()
            RETURNS trigger AS $$
            DECLARE
                parent_owner integer;
            BEGIN
                IF NEW.parent_id IS NULL THEN
                    RETURN NEW;
                END IF;

                IF NEW.parent_id = NEW.id THEN
                    RAISE EXCEPTION 'category cannot be its own parent'
                        USING ERRCODE = '23514';
                END IF;

                SELECT owner_id INTO parent_owner
                  FROM categories
                 WHERE id = NEW.parent_id;

                IF parent_owner IS DISTINCT FROM NEW.owner_id THEN
                    RAISE EXCEPTION
                        'parent category % belongs to another owner', NEW.parent_id
                        USING ERRCODE = '23514';
                END IF;

                RETURN NEW;
            END;
            $$ LANGUAGE plpgsql;

            DROP TRIGGER IF EXISTS trg_categories_owner_parent_check ON categories;
            CREATE TRIGGER trg_categories_owner_parent_check
                BEFORE INSERT OR UPDATE OF owner_id, parent_id ON categories
                FOR EACH ROW
                EXECUTE FUNCTION fn_categories_owner_parent_check();

            CREATE OR REPLACE FUNCTION fn_store_products_owner_check()
            RETURNS trigger AS $$
            DECLARE
                store_owner integer;
                product_owner integer;
            BEGIN
                SELECT owner_id INTO store_owner
                  FROM stores
                 WHERE id = NEW.store_id;

                SELECT owner_id INTO product_owner
                  FROM products
                 WHERE id = NEW.product_id;

                IF store_owner IS DISTINCT FROM product_owner THEN
                    RAISE EXCEPTION
                        'store % and product % belong to different owners',
                        NEW.store_id, NEW.product_id
                        USING ERRCODE = '23514';
                END IF;

                RETURN NEW;
            END;
            $$ LANGUAGE plpgsql;

            DROP TRIGGER IF EXISTS trg_store_products_owner_check ON store_products;
            CREATE TRIGGER trg_store_products_owner_check
                BEFORE INSERT OR UPDATE OF store_id, product_id ON store_products
                FOR EACH ROW
                EXECUTE FUNCTION fn_store_products_owner_check();
            "#,
        )
        .await?;

        // ==================== INDEX ====================
        db.execute_unprepared(
            r#"
            CREATE INDEX IF NOT EXISTS idx_products_owner_category
                ON products (owner_id, category_id);
            CREATE INDEX IF NOT EXISTS idx_products_owner_name
                ON products (owner_id, name);
            CREATE INDEX IF NOT EXISTS idx_products_owner_sku
                ON products (owner_id, sku);
            CREATE INDEX IF NOT EXISTS idx_categories_owner_category
                ON categories (owner_id, category);
            CREATE INDEX IF NOT EXISTS idx_store_products_store_product_active
                ON store_products (store_id, product_id, is_active);
            "#,
        )
        .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        db.execute_unprepared(
            r#"
            DROP TRIGGER IF EXISTS trg_store_products_owner_check ON store_products;
            DROP FUNCTION IF EXISTS fn_store_products_owner_check();

            DROP TRIGGER IF EXISTS trg_categories_owner_parent_check ON categories;
            DROP FUNCTION IF EXISTS fn_categories_owner_parent_check();

            DROP TRIGGER IF EXISTS trg_products_owner_category_check ON products;
            DROP FUNCTION IF EXISTS fn_products_owner_category_check();

            DROP INDEX IF EXISTS idx_store_products_store_product_active;
            DROP INDEX IF EXISTS idx_categories_owner_category;
            DROP INDEX IF EXISTS idx_products_owner_sku;
            DROP INDEX IF EXISTS idx_products_owner_name;
            DROP INDEX IF EXISTS idx_products_owner_category;

            ALTER TABLE store_products DROP CONSTRAINT IF EXISTS fk_store_products_product_id_products;
            ALTER TABLE store_products DROP CONSTRAINT IF EXISTS fk_store_products_store_id_stores;
            ALTER TABLE categories DROP CONSTRAINT IF EXISTS fk_categories_parent_id_categories;
            ALTER TABLE products DROP CONSTRAINT IF EXISTS fk_products_category_id_categories;
            ALTER TABLE categories DROP CONSTRAINT IF EXISTS fk_categories_owner_id_users;
            ALTER TABLE products DROP CONSTRAINT IF EXISTS fk_products_owner_id_users;

            -- Index unik ini hanya dipakai sebagai target FK, jadi baru boleh
            -- dihapus setelah seluruh constraint yang bergantung dihapus.
            DROP INDEX IF EXISTS uq_stores_id;

            ALTER TABLE store_products
                ALTER COLUMN product_id DROP NOT NULL,
                ALTER COLUMN store_id DROP NOT NULL;

            ALTER TABLE categories
                ALTER COLUMN owner_id DROP NOT NULL;

            ALTER TABLE products
                ALTER COLUMN category_id DROP NOT NULL,
                ALTER COLUMN owner_id DROP NOT NULL;
            "#,
        )
        .await?;

        Ok(())
    }
}

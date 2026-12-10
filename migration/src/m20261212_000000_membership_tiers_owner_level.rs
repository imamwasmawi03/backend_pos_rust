use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

/// Jalankan SQL mentah (DDL/DML) melalui koneksi migration.
async fn raw(manager: &SchemaManager<'_>, sql: &str) -> Result<(), DbErr> {
    manager
        .get_connection()
        .execute_unprepared(sql)
        .await
        .map(|_| ())
}

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== TIER MEMBER MENJADI OWNER-LEVEL ====================
        // Sebelumnya satu set tier dibuat per toko sehingga owner dengan banyak
        // toko memiliki aturan diskon yang terduplikasi. Tier kini dimiliki
        // owner (`users.id`) dan berlaku lintas toko milik owner tersebut.
        raw(
            manager,
            "ALTER TABLE membership_tiers ADD COLUMN IF NOT EXISTS owner_id integer NULL",
        )
        .await?;

        // Turunkan owner dari toko asal tiap tier.
        raw(
            manager,
            r#"
            UPDATE membership_tiers mt
            SET owner_id = s.owner_id
            FROM stores s
            WHERE s.id = mt.store_id
              AND mt.owner_id IS NULL
            "#,
        )
        .await?;

        // Tier yatim (toko asal sudah tidak ada) tidak punya owner yang valid.
        // Lepas referensi pelanggan lalu hapus agar kolom bisa NOT NULL.
        raw(
            manager,
            r#"
            UPDATE customers c
            SET membership_tier_id = NULL
            WHERE c.membership_tier_id IN (
                SELECT id FROM membership_tiers WHERE owner_id IS NULL
            )
            "#,
        )
        .await?;
        raw(
            manager,
            "DELETE FROM membership_tiers WHERE owner_id IS NULL",
        )
        .await?;

        // ==================== DEDUPE TIER PER OWNER ====================
        // Tier identik (nama, minimal poin, dan diskon sama) pada owner yang
        // sama digabung ke id terkecil. Referensi pelanggan dipindahkan lebih
        // dulu agar tidak menunjuk baris yang dihapus.
        raw(
            manager,
            r#"
            WITH ranked AS (
                SELECT
                    id,
                    FIRST_VALUE(id) OVER (
                        PARTITION BY owner_id, name, min_points, discount_percent
                        ORDER BY id
                    ) AS keep_id
                FROM membership_tiers
                WHERE owner_id IS NOT NULL
            )
            UPDATE customers c
            SET membership_tier_id = ranked.keep_id
            FROM ranked
            WHERE c.membership_tier_id = ranked.id
              AND ranked.id <> ranked.keep_id
            "#,
        )
        .await?;

        raw(
            manager,
            r#"
            WITH ranked AS (
                SELECT
                    id,
                    ROW_NUMBER() OVER (
                        PARTITION BY owner_id, name, min_points, discount_percent
                        ORDER BY id
                    ) AS rn
                FROM membership_tiers
                WHERE owner_id IS NOT NULL
            )
            DELETE FROM membership_tiers mt
            USING ranked
            WHERE mt.id = ranked.id
              AND ranked.rn > 1
            "#,
        )
        .await?;

        // ==================== GANTI STORE_ID DENGAN OWNER_ID ====================
        raw(
            manager,
            "ALTER TABLE membership_tiers ALTER COLUMN owner_id SET NOT NULL",
        )
        .await?;

        raw(
            manager,
            "DROP INDEX IF EXISTS idx_membership_tiers_store_id",
        )
        .await?;

        raw(
            manager,
            "ALTER TABLE membership_tiers DROP COLUMN IF EXISTS store_id",
        )
        .await?;

        // Catatan: `stores.owner_id` di data lama tidak selalu punya baris
        // `users` (toko warisan/yatim), jadi FK owner tidak dipaksakan di sini
        // agar migrasi tidak gagal pada data yang sudah ada.

        raw(
            manager,
            "CREATE INDEX IF NOT EXISTS idx_membership_tiers_owner_id
                ON membership_tiers (owner_id)",
        )
        .await?;

        // Satu owner tidak boleh punya dua tier dengan nama yang sama.
        raw(
            manager,
            "CREATE UNIQUE INDEX IF NOT EXISTS uq_membership_tiers_owner_name
                ON membership_tiers (owner_id, name)",
        )
        .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        raw(
            manager,
            "DROP INDEX IF EXISTS uq_membership_tiers_owner_name",
        )
        .await?;
        raw(
            manager,
            "DROP INDEX IF EXISTS idx_membership_tiers_owner_id",
        )
        .await?;
        raw(
            manager,
            "ALTER TABLE membership_tiers DROP CONSTRAINT IF EXISTS fk_membership_tiers_owner",
        )
        .await?;

        raw(
            manager,
            "ALTER TABLE membership_tiers ADD COLUMN IF NOT EXISTS store_id integer NULL",
        )
        .await?;

        // Kembalikan ke satu toko per owner (toko dengan id terkecil).
        raw(
            manager,
            r#"
            UPDATE membership_tiers mt
            SET store_id = (
                SELECT MIN(s.id)
                FROM stores s
                WHERE s.owner_id = mt.owner_id
            )
            WHERE mt.store_id IS NULL
            "#,
        )
        .await?;

        raw(
            manager,
            "CREATE INDEX IF NOT EXISTS idx_membership_tiers_store_id
                ON membership_tiers (store_id)",
        )
        .await?;

        raw(
            manager,
            "ALTER TABLE membership_tiers DROP COLUMN IF EXISTS owner_id",
        )
        .await?;

        Ok(())
    }
}

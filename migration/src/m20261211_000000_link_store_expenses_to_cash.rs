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
        // ==================== HUBUNGKAN PENGELUARAN KE KAS ====================
        // `store_expenses` tetap menjadi sumber utama (P&L). Kolom ini hanya
        // menandai sesi kas yang membayar pengeluaran tersebut; transaksi
        // kasnya disimpan append-only di `cash_transactions` dengan
        // `reference_type = 'STORE_EXPENSE'`.
        raw(
            manager,
            "ALTER TABLE store_expenses ADD COLUMN IF NOT EXISTS cash_session_id integer NULL",
        )
        .await?;

        // FK opsional: jika sesi kas dihapus, tautan pada pengeluaran dibiarkan
        // kosong (pengeluaran tetap ada dan tetap masuk laporan laba rugi).
        raw(
            manager,
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint
                    WHERE conname = 'fk_store_expenses_cash_session'
                ) THEN
                    ALTER TABLE store_expenses
                        ADD CONSTRAINT fk_store_expenses_cash_session
                        FOREIGN KEY (cash_session_id)
                        REFERENCES cash_sessions(id)
                        ON DELETE SET NULL
                        ON UPDATE CASCADE;
                END IF;
            END $$;
            "#,
        )
        .await?;

        raw(
            manager,
            "CREATE INDEX IF NOT EXISTS idx_store_expenses_cash_session_id
                ON store_expenses (cash_session_id)",
        )
        .await?;

        // Satu pengeluaran hanya boleh punya satu transaksi kas. Partial index
        // dipakai agar tipe referensi lain (mis. ORDER) tidak ikut dibatasi.
        raw(
            manager,
            "CREATE UNIQUE INDEX IF NOT EXISTS uq_cash_transactions_store_expense
                ON cash_transactions (reference_type, reference_id)
                WHERE reference_type = 'STORE_EXPENSE' AND reference_id IS NOT NULL",
        )
        .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        raw(
            manager,
            "DROP INDEX IF EXISTS uq_cash_transactions_store_expense",
        )
        .await?;
        raw(
            manager,
            "DROP INDEX IF EXISTS idx_store_expenses_cash_session_id",
        )
        .await?;
        raw(
            manager,
            "ALTER TABLE store_expenses DROP CONSTRAINT IF EXISTS fk_store_expenses_cash_session",
        )
        .await?;
        raw(
            manager,
            "ALTER TABLE store_expenses DROP COLUMN IF EXISTS cash_session_id",
        )
        .await?;

        Ok(())
    }
}

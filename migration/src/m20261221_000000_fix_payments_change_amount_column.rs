use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Rename kolom historis `payments."change_amount "` (dengan spasi di akhir)
/// menjadi `payments.change_amount`.
///
/// Entity `payments` memakai nama kolom tanpa spasi, sementara database lama
/// masih menyimpan nama berspasi. Idempoten: tidak melakukan apa pun bila nama
/// sudah benar atau kolom berspasi tidak ada.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                DO $$
                BEGIN
                    IF EXISTS (
                        SELECT 1 FROM information_schema.columns
                        WHERE table_schema = 'public'
                          AND table_name = 'payments'
                          AND column_name = 'change_amount '
                    ) AND NOT EXISTS (
                        SELECT 1 FROM information_schema.columns
                        WHERE table_schema = 'public'
                          AND table_name = 'payments'
                          AND column_name = 'change_amount'
                    ) THEN
                        ALTER TABLE payments RENAME COLUMN "change_amount " TO change_amount;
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
            .execute_unprepared(
                r#"
                DO $$
                BEGIN
                    IF EXISTS (
                        SELECT 1 FROM information_schema.columns
                        WHERE table_schema = 'public'
                          AND table_name = 'payments'
                          AND column_name = 'change_amount'
                    ) AND NOT EXISTS (
                        SELECT 1 FROM information_schema.columns
                        WHERE table_schema = 'public'
                          AND table_name = 'payments'
                          AND column_name = 'change_amount '
                    ) THEN
                        ALTER TABLE payments RENAME COLUMN change_amount TO "change_amount ";
                    END IF;
                END $$;
                "#,
            )
            .await?;
        Ok(())
    }
}

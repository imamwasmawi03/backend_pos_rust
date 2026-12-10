use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Toko milik OWNER (`owner_id` -> `users.id`).
///
/// Migration idempoten agar aman dijalankan pada database baru maupun database
/// yang sudah memiliki tabel `stores` (dibuat manual sebelumnya).
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Stores::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Stores::Id)
                            .integer()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Stores::OwnerId).integer().null())
                    .col(ColumnDef::new(Stores::NameStore).text().null())
                    .col(ColumnDef::new(Stores::AddresStore).text().null())
                    .col(ColumnDef::new(Stores::NumberStore).text().null())
                    .col(ColumnDef::new(Stores::LogoStore).text().null())
                    .col(
                        ColumnDef::new(Stores::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Stores::UpdatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // `stores.id` memakai sequence (bukan IDENTITY) agar konsisten dengan
        // `m20261128_000000_stores_id_auto_increment`, yang mengelola sequence
        // `stores_id_seq` dan bisa di-rollback dengan `ALTER COLUMN DROP DEFAULT`.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                DO $$
                BEGIN
                    IF NOT EXISTS (
                        SELECT 1 FROM information_schema.columns
                        WHERE table_schema = 'public'
                          AND table_name = 'stores'
                          AND column_name = 'id'
                          AND (column_default IS NOT NULL OR is_identity = 'YES')
                    ) THEN
                        CREATE SEQUENCE IF NOT EXISTS public.stores_id_seq;
                        ALTER TABLE public.stores
                            ALTER COLUMN id SET DEFAULT nextval('public.stores_id_seq');
                        ALTER SEQUENCE public.stores_id_seq OWNED BY public.stores.id;
                    END IF;
                END
                $$;
                "#,
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stores_owner_id")
                    .table(Stores::Table)
                    .col(Stores::OwnerId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // Unique index dipakai sebagai target FK dari `store_products`.
        // (m20261213 juga memastikan index ini ada untuk DB lama.)
        manager
            .create_index(
                Index::create()
                    .name("uq_stores_id")
                    .table(Stores::Table)
                    .col(Stores::Id)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS stores CASCADE;")
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Stores {
    Table,
    Id,
    OwnerId,
    NameStore,
    AddresStore,
    NumberStore,
    LogoStore,
    CreatedAt,
    UpdatedAt,
}

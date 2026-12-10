use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Make `stores.id` auto-increment on PostgreSQL.
        // Idempotent: skips when the column already uses a sequence or is identity.
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                DO $$
                DECLARE
                    has_auto boolean;
                BEGIN
                    SELECT (column_default IS NOT NULL OR is_identity = 'YES')
                    INTO has_auto
                    FROM information_schema.columns
                    WHERE table_schema = 'public'
                      AND table_name = 'stores'
                      AND column_name = 'id';

                    IF has_auto IS DISTINCT FROM TRUE THEN
                        CREATE SEQUENCE IF NOT EXISTS public.stores_id_seq;
                        ALTER TABLE public.stores
                            ALTER COLUMN id SET DEFAULT nextval('public.stores_id_seq');
                        ALTER SEQUENCE public.stores_id_seq OWNED BY public.stores.id;
                        PERFORM setval(
                            'public.stores_id_seq',
                            GREATEST(COALESCE((SELECT MAX(id) FROM public.stores), 0) + 1, 1),
                            false
                        );
                    END IF;
                END
                $$;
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
                ALTER TABLE public.stores ALTER COLUMN id DROP DEFAULT;
                DROP SEQUENCE IF EXISTS public.stores_id_seq;
                "#,
            )
            .await?;
        Ok(())
    }
}

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Pembayaran pesanan dan master metode pembayaran.
///
/// Kolom `change_amount` dahulu dibuat dengan spasi di akhir
/// (`"change_amount "`) dan di-rename lewat migrasi terpisah
/// `m20261221_000000_fix_payments_change_amount_column`. Untuk database baru
/// kolom dibuat langsung dengan nama yang benar.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();

        // ==================== PAYMENTS ====================
        manager
            .create_table(
                Table::create()
                    .table(Payments::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Payments::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Payments::OrderId).integer().null())
                    .col(
                        ColumnDef::new(Payments::PaymentMethodId)
                            .string_len(225)
                            .null(),
                    )
                    .col(ColumnDef::new(Payments::Amount).decimal_len(225, 0).null())
                    .col(
                        ColumnDef::new(Payments::PaidAmount)
                            .decimal_len(225, 0)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Payments::ChangeAmount)
                            .decimal_len(225, 0)
                            .null(),
                    )
                    .col(ColumnDef::new(Payments::ReferenceNumber).text().null())
                    .col(ColumnDef::new(Payments::Status).string_len(225).null())
                    .col(
                        ColumnDef::new(Payments::PaidAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(ColumnDef::new(Payments::CreatedBy).integer().null())
                    .col(
                        ColumnDef::new(Payments::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Payments::UpdatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // Database lama mungkin masih memakai nama historis berspasi; migrasi
        // `m20261221_000000_fix_payments_change_amount_column` yang merapikannya.
        db.execute_unprepared(
            r#"
            DO $$
            BEGIN
                IF EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = 'public'
                      AND table_name = 'payments'
                      AND column_name = 'change_amount_with_space'
                ) AND NOT EXISTS (
                    SELECT 1 FROM information_schema.columns
                    WHERE table_schema = 'public'
                      AND table_name = 'payments'
                      AND column_name = 'change_amount'
                ) THEN
                    ALTER TABLE payments RENAME COLUMN change_amount_with_space TO change_amount;
                END IF;
            END $$;
            "#,
        )
        .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_payments_order_id")
                    .table(Payments::Table)
                    .col(Payments::OrderId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_payments_payment_method_id")
                    .table(Payments::Table)
                    .col(Payments::PaymentMethodId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_payments_status")
                    .table(Payments::Table)
                    .col(Payments::Status)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_payments_paid_at")
                    .table(Payments::Table)
                    .col(Payments::PaidAt)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_payments_created_by")
                    .table(Payments::Table)
                    .col(Payments::CreatedBy)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== PAYMENT METHODS ====================
        manager
            .create_table(
                Table::create()
                    .table(PaymentMethods::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(PaymentMethods::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(PaymentMethods::Name).text().null())
                    .col(ColumnDef::new(PaymentMethods::Code).text().null())
                    .col(ColumnDef::new(PaymentMethods::Description).text().null())
                    .col(
                        ColumnDef::new(PaymentMethods::IsActive)
                            .string_len(255)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(PaymentMethods::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(PaymentMethods::UpdatedAt)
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
                    .name("uq_payment_methods_code")
                    .table(PaymentMethods::Table)
                    .col(PaymentMethods::Code)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_payment_methods_is_active")
                    .table(PaymentMethods::Table)
                    .col(PaymentMethods::IsActive)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in ["payments", "payment_methods"] {
            manager
                .get_connection()
                .execute_unprepared(&format!("DROP TABLE IF EXISTS {table} CASCADE;"))
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Payments {
    Table,
    Id,
    OrderId,
    PaymentMethodId,
    Amount,
    PaidAmount,
    ChangeAmount,
    ReferenceNumber,
    Status,
    PaidAt,
    CreatedBy,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum PaymentMethods {
    Table,
    Id,
    Name,
    Code,
    Description,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

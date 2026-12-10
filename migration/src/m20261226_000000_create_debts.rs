use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Hutang pelanggan (piutang/kasbon) dan pembayaran cicilannya.
///
/// - `debts` adalah header hutang: nilai pokok, nilai yang sudah dibayar,
///   sisa hutang, status, jatuh tempo, dan rencana cicilan.
/// - `debt_payments` mencatat setiap pembayaran/cicilan yang masuk.
///
/// Sisa hutang (`remaining_amount`) selalu dihitung `principal_amount - paid_amount`
/// oleh service, sehingga status (`UNPAID`/`PARTIAL`/`PAID`/`CANCELLED`)
/// konsisten dengan total pembayaran.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== DEBTS ====================
        manager
            .create_table(
                Table::create()
                    .table(Debts::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Debts::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Debts::StoreId).integer().not_null())
                    // Denormalisasi owner untuk laporan lintas toko milik owner.
                    .col(ColumnDef::new(Debts::OwnerId).integer().null())
                    .col(ColumnDef::new(Debts::CustomerId).integer().not_null())
                    // Salinan identitas pelanggan agar riwayat hutang tetap
                    // terbaca walau data pelanggan diubah/dihapus.
                    .col(
                        ColumnDef::new(Debts::CustomerName)
                            .string_len(150)
                            .not_null(),
                    )
                    .col(ColumnDef::new(Debts::CustomerPhone).string_len(50).null())
                    // Bila hutang berasal dari invoice/POS, simpan order_id.
                    .col(ColumnDef::new(Debts::OrderId).integer().null())
                    .col(ColumnDef::new(Debts::DebtNumber).string_len(50).not_null())
                    .col(
                        ColumnDef::new(Debts::PrincipalAmount)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Debts::PaidAmount)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Debts::RemainingAmount)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    // UNPAID | PARTIAL | PAID | CANCELLED
                    .col(
                        ColumnDef::new(Debts::Status)
                            .string_len(20)
                            .not_null()
                            .default("UNPAID"),
                    )
                    .col(ColumnDef::new(Debts::DueDate).date().null())
                    // Rencana cicilan (opsional): jumlah cicilan & nominal per cicilan.
                    .col(ColumnDef::new(Debts::InstallmentCount).integer().null())
                    .col(
                        ColumnDef::new(Debts::InstallmentAmount)
                            .decimal_len(14, 2)
                            .null(),
                    )
                    .col(ColumnDef::new(Debts::Note).text().null())
                    .col(ColumnDef::new(Debts::CreatedBy).integer().not_null())
                    .col(
                        ColumnDef::new(Debts::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Debts::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_debts_store")
                            .from(Debts::Table, Debts::StoreId)
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_debts_customer")
                            .from(Debts::Table, Debts::CustomerId)
                            .to(Customers::Table, Customers::Id)
                            .on_delete(ForeignKeyAction::Restrict),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("uq_debts_debt_number")
                    .table(Debts::Table)
                    .col(Debts::DebtNumber)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        for (name, column) in [
            ("idx_debts_store_id", Debts::StoreId),
            ("idx_debts_owner_id", Debts::OwnerId),
            ("idx_debts_customer_id", Debts::CustomerId),
            ("idx_debts_status", Debts::Status),
            ("idx_debts_due_date", Debts::DueDate),
            ("idx_debts_created_at", Debts::CreatedAt),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table(Debts::Table)
                        .col(column)
                        .if_not_exists()
                        .to_owned(),
                )
                .await?;
        }

        // ==================== DEBT PAYMENTS ====================
        manager
            .create_table(
                Table::create()
                    .table(DebtPayments::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(DebtPayments::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(DebtPayments::DebtId).integer().not_null())
                    .col(ColumnDef::new(DebtPayments::StoreId).integer().not_null())
                    .col(
                        ColumnDef::new(DebtPayments::Amount)
                            .decimal_len(14, 2)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(DebtPayments::PaymentMethodId)
                            .string_len(50)
                            .not_null()
                            .default("CASH"),
                    )
                    .col(
                        ColumnDef::new(DebtPayments::ReferenceNumber)
                            .string_len(100)
                            .null(),
                    )
                    .col(ColumnDef::new(DebtPayments::Note).text().null())
                    .col(
                        ColumnDef::new(DebtPayments::PaidAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(ColumnDef::new(DebtPayments::CreatedBy).integer().not_null())
                    .col(
                        ColumnDef::new(DebtPayments::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_debt_payments_debt")
                            .from(DebtPayments::Table, DebtPayments::DebtId)
                            .to(Debts::Table, Debts::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_debt_payments_store")
                            .from(DebtPayments::Table, DebtPayments::StoreId)
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        for (name, column) in [
            ("idx_debt_payments_debt_id", DebtPayments::DebtId),
            ("idx_debt_payments_store_id", DebtPayments::StoreId),
            ("idx_debt_payments_paid_at", DebtPayments::PaidAt),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table(DebtPayments::Table)
                        .col(column)
                        .if_not_exists()
                        .to_owned(),
                )
                .await?;
        }

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(DebtPayments::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(Debts::Table).if_exists().to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Debts {
    Table,
    Id,
    StoreId,
    OwnerId,
    CustomerId,
    CustomerName,
    CustomerPhone,
    OrderId,
    DebtNumber,
    PrincipalAmount,
    PaidAmount,
    RemainingAmount,
    Status,
    DueDate,
    InstallmentCount,
    InstallmentAmount,
    Note,
    CreatedBy,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum DebtPayments {
    Table,
    Id,
    DebtId,
    StoreId,
    Amount,
    PaymentMethodId,
    ReferenceNumber,
    Note,
    PaidAt,
    CreatedBy,
    CreatedAt,
}

#[derive(DeriveIden)]
enum Stores {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum Customers {
    Table,
    Id,
}

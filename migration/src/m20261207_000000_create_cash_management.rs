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
        // ==================== CASH REGISTERS (SATU PER TOKO) ====================
        // Setiap toko memiliki satu cash register. Register dipakai sebagai
        // identitas laci kas fisik tempat sesi kas dibuka/ditutup.
        manager
            .create_table(
                Table::create()
                    .table(CashRegisters::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(CashRegisters::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(CashRegisters::StoreId).integer().not_null())
                    .col(
                        ColumnDef::new(CashRegisters::Name)
                            .string_len(100)
                            .not_null()
                            .default("Cash Register"),
                    )
                    .col(
                        ColumnDef::new(CashRegisters::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(CashRegisters::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(CashRegisters::UpdatedAt)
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
                    .name("uq_cash_registers_store_id")
                    .table(CashRegisters::Table)
                    .col(CashRegisters::StoreId)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== CASH SESSIONS ====================
        // Satu sesi dimiliki satu kasir pada satu toko. Sesi yang sudah
        // ditutup tidak boleh diubah lagi; nilai total disimpan sebagai
        // snapshot saat closing agar laporan historis stabil.
        manager
            .create_table(
                Table::create()
                    .table(CashSessions::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(CashSessions::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(CashSessions::StoreId).integer().not_null())
                    .col(
                        ColumnDef::new(CashSessions::CashRegisterId)
                            .integer()
                            .not_null(),
                    )
                    // Pemilik sesi (kasir yang membuka sesi).
                    .col(ColumnDef::new(CashSessions::CashierId).integer().not_null())
                    .col(
                        ColumnDef::new(CashSessions::Status)
                            .string_len(20)
                            .not_null()
                            .default("OPEN"),
                    )
                    .col(
                        ColumnDef::new(CashSessions::OpeningCash)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(CashSessions::TotalCashSales)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(CashSessions::TotalCashIn)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(CashSessions::TotalCashOut)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(CashSessions::TotalExpense)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(CashSessions::TotalRefund)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(CashSessions::ExpectedCash)
                            .decimal_len(14, 2)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(CashSessions::ActualCash)
                            .decimal_len(14, 2)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(CashSessions::CashDifference)
                            .decimal_len(14, 2)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(CashSessions::OpenedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(CashSessions::ClosedAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    // User yang menutup sesi (bisa kasir sendiri / manajer).
                    .col(ColumnDef::new(CashSessions::ClosedBy).integer().null())
                    .col(ColumnDef::new(CashSessions::Notes).text().null())
                    .col(
                        ColumnDef::new(CashSessions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(CashSessions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // Satu kasir hanya boleh punya satu sesi OPEN per toko. Partial unique
        // index memastikan aturan ini juga berlaku saat ada request bersamaan.
        raw(
            manager,
            "CREATE UNIQUE INDEX IF NOT EXISTS uq_cash_sessions_open_cashier \
             ON cash_sessions (store_id, cashier_id) WHERE status = 'OPEN'",
        )
        .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_cash_sessions_store_id")
                    .table(CashSessions::Table)
                    .col(CashSessions::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_cash_sessions_cashier_id")
                    .table(CashSessions::Table)
                    .col(CashSessions::CashierId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_cash_sessions_status")
                    .table(CashSessions::Table)
                    .col(CashSessions::Status)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_cash_sessions_opened_at")
                    .table(CashSessions::Table)
                    .col(CashSessions::OpenedAt)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== CASH TRANSACTIONS ====================
        // Histori kas bersifat append-only. Tidak ada endpoint update/delete;
        // koreksi dilakukan dengan transaksi baru agar jejak audit tetap utuh.
        //
        // `transaction_type`:
        //   - CASH_SALE : penjualan tunai (dibuat otomatis saat checkout CASH)
        //   - CASH_IN   : uang masuk manual
        //   - CASH_OUT  : uang keluar manual
        //   - EXPENSE   : pengeluaran kas
        //   - REFUND    : pengembalian uang ke pelanggan
        manager
            .create_table(
                Table::create()
                    .table(CashTransactions::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(CashTransactions::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(CashTransactions::SessionId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(CashTransactions::StoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(CashTransactions::TransactionType)
                            .string_len(20)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(CashTransactions::Amount)
                            .decimal_len(14, 2)
                            .not_null(),
                    )
                    .col(ColumnDef::new(CashTransactions::Description).text().null())
                    .col(
                        ColumnDef::new(CashTransactions::ReferenceType)
                            .string_len(30)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(CashTransactions::ReferenceId)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(CashTransactions::CreatedBy)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(CashTransactions::CreatedAt)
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
                    .name("idx_cash_transactions_session_id")
                    .table(CashTransactions::Table)
                    .col(CashTransactions::SessionId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_cash_transactions_store_id")
                    .table(CashTransactions::Table)
                    .col(CashTransactions::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_cash_transactions_type")
                    .table(CashTransactions::Table)
                    .col(CashTransactions::TransactionType)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_cash_transactions_created_at")
                    .table(CashTransactions::Table)
                    .col(CashTransactions::CreatedAt)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(CashTransactions::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(CashSessions::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(CashRegisters::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum CashRegisters {
    Table,
    Id,
    StoreId,
    Name,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum CashSessions {
    Table,
    Id,
    StoreId,
    CashRegisterId,
    CashierId,
    Status,
    OpeningCash,
    TotalCashSales,
    TotalCashIn,
    TotalCashOut,
    TotalExpense,
    TotalRefund,
    ExpectedCash,
    ActualCash,
    CashDifference,
    OpenedAt,
    ClosedAt,
    ClosedBy,
    Notes,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum CashTransactions {
    Table,
    Id,
    SessionId,
    StoreId,
    TransactionType,
    Amount,
    Description,
    ReferenceType,
    ReferenceId,
    CreatedBy,
    CreatedAt,
}

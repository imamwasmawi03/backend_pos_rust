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
        // ==================== STOK KARANTINA / RUSAK ====================
        // Barang retur tidak selalu layak dijual lagi. Stok yang masuk kembali
        // ke toko harus dibedakan: `stock` = tersedia untuk dijual,
        // `quarantine_stock` = menunggu pemeriksaan, `damaged_stock` = rusak.
        // Stok tersedia tidak boleh ditambah untuk barang rusak.
        raw(
            manager,
            "ALTER TABLE store_products \
             ADD COLUMN IF NOT EXISTS quarantine_stock integer NOT NULL DEFAULT 0",
        )
        .await?;

        raw(
            manager,
            "ALTER TABLE store_products \
             ADD COLUMN IF NOT EXISTS damaged_stock integer NOT NULL DEFAULT 0",
        )
        .await?;

        // ==================== RETURNS (DOKUMEN) ====================
        // Satu dokumen retur terhubung ke satu invoice (order). Status:
        //   PENDING  : retur dibuat kasir, menunggu persetujuan manager
        //   APPROVED : disetujui, stok & kas sudah diperbarui
        //   REJECTED : ditolak manager, tidak ada perubahan stok/kas
        manager
            .create_table(
                Table::create()
                    .table(Returns::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Returns::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Returns::ReturnNumber)
                            .string_len(50)
                            .not_null(),
                    )
                    .col(ColumnDef::new(Returns::StoreId).integer().not_null())
                    .col(ColumnDef::new(Returns::OrderId).integer().not_null())
                    .col(
                        ColumnDef::new(Returns::OrderNumber)
                            .string_len(225)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Returns::Status)
                            .string_len(20)
                            .not_null()
                            .default("PENDING"),
                    )
                    // Total nilai barang yang diretur (sebelum pembulatan).
                    .col(
                        ColumnDef::new(Returns::TotalAmount)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    // Jumlah uang yang benar-benar dikembalikan ke pelanggan.
                    .col(
                        ColumnDef::new(Returns::RefundAmount)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Returns::RefundMethodId)
                            .string_len(50)
                            .null(),
                    )
                    .col(ColumnDef::new(Returns::Reason).text().not_null())
                    .col(ColumnDef::new(Returns::Notes).text().null())
                    .col(ColumnDef::new(Returns::CreatedBy).integer().not_null())
                    .col(ColumnDef::new(Returns::ApprovedBy).integer().null())
                    .col(
                        ColumnDef::new(Returns::ApprovedAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(ColumnDef::new(Returns::RejectionReason).text().null())
                    // Sesi kas kasir pembuat retur, dipakai untuk REFUND tunai.
                    .col(ColumnDef::new(Returns::CashSessionId).integer().null())
                    .col(
                        ColumnDef::new(Returns::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Returns::UpdatedAt)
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
                    .name("uq_returns_return_number")
                    .table(Returns::Table)
                    .col(Returns::ReturnNumber)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        for (name, column) in [
            ("idx_returns_store_id", Returns::StoreId),
            ("idx_returns_order_id", Returns::OrderId),
            ("idx_returns_status", Returns::Status),
            ("idx_returns_created_at", Returns::CreatedAt),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table(Returns::Table)
                        .col(column)
                        .if_not_exists()
                        .to_owned(),
                )
                .await?;
        }

        // ==================== RETURN ITEMS ====================
        // Jumlah barang yang sudah diretur per baris invoice disimpan di sini.
        // Validasi "tidak boleh melebihi qty invoice" dilakukan di service
        // dengan row lock pada invoice.
        manager
            .create_table(
                Table::create()
                    .table(ReturnItems::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ReturnItems::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(ReturnItems::ReturnId).integer().not_null())
                    .col(
                        ColumnDef::new(ReturnItems::OrderItemId)
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(ReturnItems::ProductId).integer().not_null())
                    .col(ColumnDef::new(ReturnItems::ProductName).text().not_null())
                    .col(
                        ColumnDef::new(ReturnItems::Price)
                            .decimal_len(14, 2)
                            .not_null(),
                    )
                    .col(ColumnDef::new(ReturnItems::Qty).integer().not_null())
                    .col(
                        ColumnDef::new(ReturnItems::Subtotal)
                            .decimal_len(14, 2)
                            .not_null(),
                    )
                    // RESTOCK | QUARANTINE | DAMAGED
                    .col(
                        ColumnDef::new(ReturnItems::Condition)
                            .string_len(20)
                            .not_null(),
                    )
                    .col(ColumnDef::new(ReturnItems::Notes).text().null())
                    .col(
                        ColumnDef::new(ReturnItems::CreatedAt)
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
                    .name("idx_return_items_return_id")
                    .table(ReturnItems::Table)
                    .col(ReturnItems::ReturnId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_return_items_order_item_id")
                    .table(ReturnItems::Table)
                    .col(ReturnItems::OrderItemId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== AUDIT LOG ====================
        // Jejak audit generik untuk aksi sensitif (retur/refund, kas, dsb.).
        // Append-only: tidak ada endpoint update/delete.
        manager
            .create_table(
                Table::create()
                    .table(AuditLogs::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(AuditLogs::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    // Modul, mis. RETURN, STOCK, CASH.
                    .col(ColumnDef::new(AuditLogs::Module).string_len(50).not_null())
                    .col(ColumnDef::new(AuditLogs::Action).string_len(50).not_null())
                    // Jenis entity, mis. RETURN, ORDER, STOCK_MOVEMENT.
                    .col(
                        ColumnDef::new(AuditLogs::EntityType)
                            .string_len(50)
                            .not_null(),
                    )
                    .col(ColumnDef::new(AuditLogs::EntityId).integer().null())
                    .col(ColumnDef::new(AuditLogs::StoreId).integer().null())
                    .col(ColumnDef::new(AuditLogs::UserId).integer().not_null())
                    .col(ColumnDef::new(AuditLogs::Description).text().null())
                    .col(ColumnDef::new(AuditLogs::Metadata).json_binary().null())
                    .col(
                        ColumnDef::new(AuditLogs::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        for (name, column) in [
            ("idx_audit_logs_module", AuditLogs::Module),
            ("idx_audit_logs_entity", AuditLogs::EntityType),
            ("idx_audit_logs_store_id", AuditLogs::StoreId),
            ("idx_audit_logs_user_id", AuditLogs::UserId),
            ("idx_audit_logs_created_at", AuditLogs::CreatedAt),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table(AuditLogs::Table)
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
            .drop_table(Table::drop().table(AuditLogs::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ReturnItems::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Returns::Table).to_owned())
            .await?;

        raw(
            manager,
            "ALTER TABLE store_products DROP COLUMN IF EXISTS damaged_stock",
        )
        .await?;
        raw(
            manager,
            "ALTER TABLE store_products DROP COLUMN IF EXISTS quarantine_stock",
        )
        .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum Returns {
    Table,
    Id,
    ReturnNumber,
    StoreId,
    OrderId,
    OrderNumber,
    Status,
    TotalAmount,
    RefundAmount,
    RefundMethodId,
    Reason,
    Notes,
    CreatedBy,
    ApprovedBy,
    ApprovedAt,
    RejectionReason,
    CashSessionId,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum ReturnItems {
    Table,
    Id,
    ReturnId,
    OrderItemId,
    ProductId,
    ProductName,
    Price,
    Qty,
    Subtotal,
    Condition,
    Notes,
    CreatedAt,
}

#[derive(DeriveIden)]
enum AuditLogs {
    Table,
    Id,
    Module,
    Action,
    EntityType,
    EntityId,
    StoreId,
    UserId,
    Description,
    Metadata,
    CreatedAt,
}

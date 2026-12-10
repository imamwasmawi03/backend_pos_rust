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
        // ==================== STOCK TRANSFERS (ANTAR TOKO) ====================
        // Satu dokumen transfer menghubungkan toko asal dan toko tujuan.
        //
        // `status`:
        //   - `PENDING`  : dibuat, stok asal belum dikurangi (bisa dibatalkan).
        //   - `IN_TRANSIT`: stok asal sudah dikurangi, menunggu diterima.
        //   - `RECEIVED` : stok tujuan sudah bertambah (selesai).
        //   - `CANCELLED`: dibatalkan sebelum dikirim; stok tidak pernah berubah.
        //
        // Catatan: kedua tabel ini pernah dibuat manual di lingkungan
        // pengembangan, sehingga migration ditulis idempoten (kolom/index yang
        // sudah ada tidak dibuat ulang) agar aman dijalankan di DB baru
        // maupun di DB yang sudah memiliki tabel tersebut.
        manager
            .create_table(
                Table::create()
                    .table(StockTransfers::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StockTransfers::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(StockTransfers::FromStoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StockTransfers::ToStoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StockTransfers::Status)
                            .string_len(20)
                            .not_null()
                            .default("PENDING"),
                    )
                    .col(
                        ColumnDef::new(StockTransfers::ReferenceNumber)
                            .string_len(50)
                            .not_null(),
                    )
                    .col(ColumnDef::new(StockTransfers::Notes).text().null())
                    .col(
                        ColumnDef::new(StockTransfers::CreatedBy)
                            .integer()
                            .not_null(),
                    )
                    // Diisi saat dokumen diterima; null selama belum diterima.
                    .col(ColumnDef::new(StockTransfers::ApprovedBy).integer().null())
                    .col(
                        ColumnDef::new(StockTransfers::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(StockTransfers::UpdatedAt)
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
                    .name("uq_stock_transfers_reference_number")
                    .table(StockTransfers::Table)
                    .col(StockTransfers::ReferenceNumber)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_transfers_from_store_id")
                    .table(StockTransfers::Table)
                    .col(StockTransfers::FromStoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_transfers_to_store_id")
                    .table(StockTransfers::Table)
                    .col(StockTransfers::ToStoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_transfers_status")
                    .table(StockTransfers::Table)
                    .col(StockTransfers::Status)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== STOCK TRANSFER ITEMS ====================
        // `quantity` = jumlah yang dikirim; `received_quantity` = jumlah yang
        // benar-benar diterima toko tujuan (bisa kurang bila rusak/hilang).
        manager
            .create_table(
                Table::create()
                    .table(StockTransferItems::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(StockTransferItems::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(StockTransferItems::TransferId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StockTransferItems::ProductId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StockTransferItems::Quantity)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(StockTransferItems::ReceivedQuantity)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(StockTransferItems::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(StockTransferItems::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    // Menghapus dokumen induk ikut menghapus itemnya.
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_stock_transfer_items_transfer_id")
                            .from(StockTransferItems::Table, StockTransferItems::TransferId)
                            .to(StockTransfers::Table, StockTransfers::Id)
                            .on_delete(ForeignKeyAction::Cascade)
                            .on_update(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        // Kedua tabel sudah ada (baru dibuat atau sudah ada sebelumnya):
        // rapikan bila berasal dari tabel manual lama.
        Self::align_existing_transfers(manager).await?;

        // Satu produk hanya boleh muncul sekali per dokumen.
        manager
            .create_index(
                Index::create()
                    .name("uq_stock_transfer_items_transfer_product")
                    .table(StockTransferItems::Table)
                    .col(StockTransferItems::TransferId)
                    .col(StockTransferItems::ProductId)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_stock_transfer_items_product_id")
                    .table(StockTransferItems::Table)
                    .col(StockTransferItems::ProductId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(StockTransferItems::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .drop_table(
                Table::drop()
                    .table(StockTransfers::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }
}

impl Migration {
    /// Rapikan tabel lama (dibuat manual) agar cocok dengan entity.
    ///
    /// Hanya menyentuh tabel yang sudah ada sebelum migration ini berjalan;
    /// pada DB baru langkah ini tidak mengubah apa pun.
    async fn align_existing_transfers(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
        // Kosongkan nilai NULL agar kolom bisa dijadikan NOT NULL.
        raw(
            manager,
            r#"
            UPDATE stock_transfers
               SET status = COALESCE(status, 'PENDING'),
                   reference_number = COALESCE(reference_number, 'TRF-' || id),
                   created_by = COALESCE(created_by, 0),
                   created_at = COALESCE(created_at, now()),
                   updated_at = COALESCE(updated_at, now())
             WHERE status IS NULL
                OR reference_number IS NULL
                OR created_by IS NULL
                OR created_at IS NULL
                OR updated_at IS NULL
            "#,
        )
        .await?;

        for column in [
            "from_store_id",
            "to_store_id",
            "status",
            "reference_number",
            "created_by",
            "created_at",
            "updated_at",
        ] {
            raw(
                manager,
                &format!(
                    r#"ALTER TABLE "stock_transfers" ALTER COLUMN "{}" SET NOT NULL"#,
                    column
                ),
            )
            .await?;
        }

        // `status` memakai varchar(20), bukan varchar(225).
        raw(
            manager,
            r#"ALTER TABLE "stock_transfers" ALTER COLUMN "status" TYPE varchar(20)"#,
        )
        .await?;

        // Nomor referensi cukup 50 karakter (format `TRF-YYYYMMDD-000123`).
        raw(
            manager,
            r#"ALTER TABLE "stock_transfers" ALTER COLUMN "reference_number" TYPE varchar(50)"#,
        )
        .await?;

        // ==================== TABEL ITEM ====================
        // Tabel item lama juga dibuat manual: rapikan kolomnya.
        raw(
            manager,
            r#"
            UPDATE stock_transfer_items
               SET transfer_id = COALESCE(transfer_id, 0),
                   product_id = COALESCE(product_id, 0),
                   quantity = COALESCE(quantity, 0),
                   received_quantity = COALESCE(received_quantity, 0),
                   created_at = COALESCE(created_at, now()),
                   updated_at = COALESCE(updated_at, now())
             WHERE transfer_id IS NULL
                OR product_id IS NULL
                OR quantity IS NULL
                OR received_quantity IS NULL
                OR created_at IS NULL
                OR updated_at IS NULL
            "#,
        )
        .await?;

        for column in [
            "transfer_id",
            "product_id",
            "quantity",
            "received_quantity",
            "created_at",
            "updated_at",
        ] {
            raw(
                manager,
                &format!(
                    r#"ALTER TABLE "stock_transfer_items" ALTER COLUMN "{}" SET NOT NULL"#,
                    column
                ),
            )
            .await?;
        }

        // Tabel item lama tanpa foreign key: tambahkan bila belum ada.
        raw(
            manager,
            r#"
            DO $$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1
                      FROM information_schema.table_constraints
                     WHERE constraint_name = 'fk_stock_transfer_items_transfer_id'
                ) THEN
                    ALTER TABLE "stock_transfer_items"
                      ADD CONSTRAINT "fk_stock_transfer_items_transfer_id"
                      FOREIGN KEY ("transfer_id") REFERENCES "stock_transfers" ("id")
                      ON DELETE CASCADE ON UPDATE CASCADE;
                END IF;
            END
            $$;
            "#,
        )
        .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum StockTransfers {
    Table,
    Id,
    FromStoreId,
    ToStoreId,
    Status,
    ReferenceNumber,
    Notes,
    CreatedBy,
    ApprovedBy,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum StockTransferItems {
    Table,
    Id,
    TransferId,
    ProductId,
    Quantity,
    ReceivedQuantity,
    CreatedAt,
    UpdatedAt,
}

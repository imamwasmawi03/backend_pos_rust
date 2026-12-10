use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait;

/// Jalankan SQL mentah (DDL/DML) melalui koneksi migration.
/// PostgreSQL tidak mendukung `ADD COLUMN ... NOT NULL DEFAULT` yang aman di
/// semua versi dalam satu `ALTER` melalui SeaORM, jadi SQL eksplisit dipakai.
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
        // ==================== OWNER LOYALTY SETTINGS ====================
        // Pengaturan loyalty milik OWNER (satu baris per owner), dipakai oleh
        // semua toko milik owner tersebut. `store_settings` tetap ada untuk
        // pajak/struk; sumber rasio & konversi point dipisah di sini supaya
        // tidak membuka kembali migrasi lama.
        manager
            .create_table(
                Table::create()
                    .table(OwnerLoyaltySettings::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::OwnerId)
                            .integer()
                            .not_null()
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::LoyaltyEnabled)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    // Rasio perolehan: 1 point untuk setiap N rupiah (nilai
                    // transaksi setelah diskon, sebelum/service/pajak dihitung
                    // sebagai bagian total yang dibayar).
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::EarnRate)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(10000),
                    )
                    // Nilai 1 point bila ditukar menjadi rupiah.
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::RedeemValue)
                            .decimal_len(14, 2)
                            .not_null()
                            .default(100),
                    )
                    // Minimum point yang boleh ditukar dalam satu transaksi.
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::MinRedeem)
                            .decimal_len(14, 0)
                            .not_null()
                            .default(10),
                    )
                    // Masa berlaku point (hari). NULL / 0 = tanpa kedaluwarsa.
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::ExpiryDays)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(OwnerLoyaltySettings::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // ==================== CUSTOMERS: MEMBER ASAL OWNER ====================
        // `customers.store_id` = toko tempat pelanggan didaftarkan (legacy & POS).
        // Member sekarang milik OWNER: nomor keanggotaan unik per owner dan
        // saldo point dipakai di semua toko owner tersebut.
        raw(
            manager,
            "ALTER TABLE customers \
             ADD COLUMN IF NOT EXISTS owner_id integer NULL, \
             ADD COLUMN IF NOT EXISTS membership_number varchar(32) NULL, \
             ADD COLUMN IF NOT EXISTS member_since timestamptz NULL, \
             ADD COLUMN IF NOT EXISTS member_notes text NULL",
        )
        .await?;

        // Backfill owner dari toko asal. Data member lama langsung berstatus
        // member milik owner yang sesuai.
        raw(
            manager,
            "UPDATE customers c \
             SET owner_id = s.owner_id \
             FROM stores s \
             WHERE s.id = c.store_id AND c.owner_id IS NULL",
        )
        .await?;

        raw(
            manager,
            "UPDATE customers \
             SET membership_number = 'MBR-' || LPAD(id::text, 6, '0') \
             WHERE is_member = true AND membership_number IS NULL",
        )
        .await?;

        raw(
            manager,
            "UPDATE customers \
             SET member_since = created_at \
             WHERE is_member = true AND member_since IS NULL",
        )
        .await?;

        // Nomor keanggotaan unik per owner (hanya untuk member). Non-member
        // bernilai NULL sehingga tidak saling bentrok.
        manager
            .create_index(
                Index::create()
                    .name("uq_customers_owner_membership_number")
                    .table(Customers::Table)
                    .col(Customers::OwnerId)
                    .col(Customers::MembershipNumber)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_customers_owner_id")
                    .table(Customers::Table)
                    .col(Customers::OwnerId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== LOYALTY POINTS (LEDGER) ====================
        // Satu baris per peristiwa point (earn, redeem, adjustment, reversal).
        // Saldo di `customers.points` SELALU diturunkan dari ledger ini di
        // dalam transaksi yang sama, sehingga histori dan saldo konsisten.
        manager
            .create_table(
                Table::create()
                    .table(LoyaltyPoints::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(LoyaltyPoints::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(LoyaltyPoints::OwnerId).integer().not_null())
                    .col(
                        ColumnDef::new(LoyaltyPoints::CustomerId)
                            .integer()
                            .not_null(),
                    )
                    // Toko tempat peristiwa terjadi (opsional untuk adjustment).
                    .col(ColumnDef::new(LoyaltyPoints::StoreId).integer().null())
                    // EARN | REDEEM | ADJUSTMENT | REVERSAL
                    .col(
                        ColumnDef::new(LoyaltyPoints::TransactionType)
                            .string_len(20)
                            .not_null(),
                    )
                    // Selalu positif; arah ditentukan transaction_type.
                    .col(
                        ColumnDef::new(LoyaltyPoints::Points)
                            .decimal_len(14, 0)
                            .not_null(),
                    )
                    // Sumber peristiwa: ORDER, RETURN, MANUAL, EXPIRE.
                    .col(
                        ColumnDef::new(LoyaltyPoints::ReferenceType)
                            .string_len(20)
                            .null(),
                    )
                    .col(ColumnDef::new(LoyaltyPoints::ReferenceId).integer().null())
                    .col(ColumnDef::new(LoyaltyPoints::OrderId).integer().null())
                    .col(
                        ColumnDef::new(LoyaltyPoints::OrderNumber)
                            .string_len(100)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(LoyaltyPoints::BalanceBefore)
                            .decimal_len(14, 0)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(LoyaltyPoints::BalanceAfter)
                            .decimal_len(14, 0)
                            .not_null()
                            .default(0),
                    )
                    .col(ColumnDef::new(LoyaltyPoints::Description).text().null())
                    .col(ColumnDef::new(LoyaltyPoints::CreatedBy).integer().null())
                    .col(
                        ColumnDef::new(LoyaltyPoints::ExpiresAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(LoyaltyPoints::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        for (name, column) in [
            ("idx_loyalty_points_customer_id", LoyaltyPoints::CustomerId),
            ("idx_loyalty_points_owner_id", LoyaltyPoints::OwnerId),
            ("idx_loyalty_points_order_id", LoyaltyPoints::OrderId),
            ("idx_loyalty_points_type", LoyaltyPoints::TransactionType),
            ("idx_loyalty_points_created_at", LoyaltyPoints::CreatedAt),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table(LoyaltyPoints::Table)
                        .col(column)
                        .if_not_exists()
                        .to_owned(),
                )
                .await?;
        }

        // Anti-duplikasi: satu EARN atau satu REDEEM per order. Retry checkout
        // atau pemrosesan ulang tidak boleh menambah point dua kali. Partial
        // index dipakai karena REVERSAL/ADJUSTMENT boleh lebih dari satu.
        raw(
            manager,
            "CREATE UNIQUE INDEX IF NOT EXISTS uq_loyalty_points_order_type \
             ON loyalty_points (order_id, transaction_type) \
             WHERE order_id IS NOT NULL \
               AND transaction_type IN ('EARN', 'REDEEM')",
        )
        .await?;

        // ==================== ORDERS: SNAPSHOT REDEEM ====================
        // Disimpan di order agar reversal saat refund dapat menghitung
        // proporsi point yang didapat dan point yang ditukar.
        raw(
            manager,
            "ALTER TABLE orders \
             ADD COLUMN IF NOT EXISTS points_redeemed decimal(14,0) NULL, \
             ADD COLUMN IF NOT EXISTS redeem_discount decimal(14,0) NULL, \
             ADD COLUMN IF NOT EXISTS points_reversed decimal(14,0) NULL, \
             ADD COLUMN IF NOT EXISTS redeem_reversed decimal(14,0) NULL",
        )
        .await?;

        // ==================== RETURNS: SNAPSHOT POINT ====================
        // Point yang dibatalkan saat retur disetujui (audit & struk).
        raw(
            manager,
            "ALTER TABLE returns \
             ADD COLUMN IF NOT EXISTS points_reversed decimal(14,0) NULL, \
             ADD COLUMN IF NOT EXISTS redeem_reversed decimal(14,0) NULL",
        )
        .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        raw(
            manager,
            "ALTER TABLE returns \
             DROP COLUMN IF EXISTS redeem_reversed, \
             DROP COLUMN IF EXISTS points_reversed",
        )
        .await?;

        raw(
            manager,
            "ALTER TABLE orders \
             DROP COLUMN IF EXISTS redeem_reversed, \
             DROP COLUMN IF EXISTS points_reversed, \
             DROP COLUMN IF EXISTS redeem_discount, \
             DROP COLUMN IF EXISTS points_redeemed",
        )
        .await?;

        manager
            .drop_table(Table::drop().table(LoyaltyPoints::Table).to_owned())
            .await?;

        raw(
            manager,
            "DROP INDEX IF EXISTS uq_customers_owner_membership_number; \
             DROP INDEX IF EXISTS idx_customers_owner_id; \
             ALTER TABLE customers \
             DROP COLUMN IF EXISTS member_notes, \
             DROP COLUMN IF EXISTS member_since, \
             DROP COLUMN IF EXISTS membership_number, \
             DROP COLUMN IF EXISTS owner_id",
        )
        .await?;

        manager
            .drop_table(Table::drop().table(OwnerLoyaltySettings::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum OwnerLoyaltySettings {
    Table,
    Id,
    OwnerId,
    LoyaltyEnabled,
    EarnRate,
    RedeemValue,
    MinRedeem,
    ExpiryDays,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum LoyaltyPoints {
    Table,
    Id,
    OwnerId,
    CustomerId,
    StoreId,
    TransactionType,
    Points,
    ReferenceType,
    ReferenceId,
    OrderId,
    OrderNumber,
    BalanceBefore,
    BalanceAfter,
    Description,
    CreatedBy,
    ExpiresAt,
    CreatedAt,
}

#[derive(DeriveIden)]
enum Customers {
    Table,
    OwnerId,
    MembershipNumber,
}

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== SUPPLIERS ====================
        // Master data supplier milik OWNER (bukan per toko), sama seperti
        // `products`/`categories`. Semua toko milik owner yang sama memakai
        // daftar supplier yang sama.
        //
        // `code` unik per owner (unique index parsial), sehingga dua owner
        // boleh memakai kode supplier yang sama tanpa saling bentrok.
        manager
            .create_table(
                Table::create()
                    .table(Suppliers::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Suppliers::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    // Pemilik master data (role OWNER).
                    .col(ColumnDef::new(Suppliers::OwnerId).integer().not_null())
                    // Toko tempat supplier pertama didaftarkan (informasi asal).
                    // Bukan batas akses: supplier tetap bisa dipakai semua
                    // toko milik owner yang sama.
                    .col(ColumnDef::new(Suppliers::StoreId).integer().null())
                    .col(ColumnDef::new(Suppliers::Code).string_len(50).not_null())
                    .col(ColumnDef::new(Suppliers::Name).string_len(150).not_null())
                    // Nama orang/penanggung jawab di supplier.
                    .col(
                        ColumnDef::new(Suppliers::ContactPerson)
                            .string_len(150)
                            .null(),
                    )
                    .col(ColumnDef::new(Suppliers::Phone).string_len(30).null())
                    .col(ColumnDef::new(Suppliers::Email).string_len(150).null())
                    .col(ColumnDef::new(Suppliers::Address).text().null())
                    .col(ColumnDef::new(Suppliers::City).string_len(100).null())
                    // NPWP / nomor pajak.
                    .col(ColumnDef::new(Suppliers::TaxNumber).string_len(50).null())
                    // Termin pembayaran (hari). NULL = tunai/langsung.
                    .col(ColumnDef::new(Suppliers::PaymentTermDays).integer().null())
                    .col(
                        ColumnDef::new(Suppliers::BankAccount)
                            .string_len(100)
                            .null(),
                    )
                    // Status aktif: supplier nonaktif tidak ditawarkan saat
                    // membuat dokumen pembelian.
                    .col(
                        ColumnDef::new(Suppliers::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(ColumnDef::new(Suppliers::Notes).text().null())
                    .col(ColumnDef::new(Suppliers::CreatedBy).integer().null())
                    .col(
                        ColumnDef::new(Suppliers::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Suppliers::UpdatedAt)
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
                    .name("uq_suppliers_owner_code")
                    .table(Suppliers::Table)
                    .col(Suppliers::OwnerId)
                    .col(Suppliers::Code)
                    .unique()
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        for (name, column) in [
            ("idx_suppliers_owner_id", Suppliers::OwnerId),
            ("idx_suppliers_name", Suppliers::Name),
            ("idx_suppliers_is_active", Suppliers::IsActive),
        ] {
            manager
                .create_index(
                    Index::create()
                        .name(name)
                        .table(Suppliers::Table)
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
            .drop_table(Table::drop().table(Suppliers::Table).to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Suppliers {
    Table,
    Id,
    OwnerId,
    StoreId,
    Code,
    Name,
    ContactPerson,
    Phone,
    Email,
    Address,
    City,
    TaxNumber,
    PaymentTermDays,
    BankAccount,
    IsActive,
    Notes,
    CreatedBy,
    CreatedAt,
    UpdatedAt,
}

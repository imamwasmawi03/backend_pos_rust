use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Data pelanggan (member & non-member) per toko.
///
/// Kolom membership (`is_member`, `membership_tier_id`, `owner_id`,
/// `membership_number`, `member_since`, `member_notes`) ditambahkan oleh
/// `m20261201` dan `m20261210`, jadi tidak dibuat di sini.
/// Idempoten untuk database yang sudah ada.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Customers::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Customers::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Customers::StoreId).integer().null())
                    .col(ColumnDef::new(Customers::CustomerCode).text().null())
                    .col(ColumnDef::new(Customers::Name).text().null())
                    .col(ColumnDef::new(Customers::Phone).text().null())
                    .col(ColumnDef::new(Customers::Email).text().null())
                    .col(ColumnDef::new(Customers::Address).text().null())
                    .col(ColumnDef::new(Customers::Gender).string_len(225).null())
                    .col(ColumnDef::new(Customers::DateOfBirth).date().null())
                    .col(ColumnDef::new(Customers::Points).decimal_len(225, 0).null())
                    .col(
                        ColumnDef::new(Customers::CreditLimit)
                            .decimal_len(225, 0)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Customers::Balance)
                            .decimal_len(225, 0)
                            .null(),
                    )
                    .col(ColumnDef::new(Customers::IsActive).string_len(225).null())
                    .col(
                        ColumnDef::new(Customers::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Customers::UpdatedAt)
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
                    .name("idx_customers_store_id")
                    .table(Customers::Table)
                    .col(Customers::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // `idx_customers_owner_id` dan `uq_customers_owner_membership_number`
        // dibuat m20261210 setelah kolom owner_id/membership_number ada.

        manager
            .create_index(
                Index::create()
                    .name("idx_customers_name")
                    .table(Customers::Table)
                    .col(Customers::Name)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_customers_phone")
                    .table(Customers::Table)
                    .col(Customers::Phone)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE IF EXISTS customers CASCADE;")
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Customers {
    Table,
    Id,
    StoreId,
    CustomerCode,
    Name,
    Phone,
    Email,
    Address,
    Gender,
    DateOfBirth,
    Points,
    CreditLimit,
    Balance,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

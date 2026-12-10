use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== MEMBERSHIP TIERS (PER TOKO) ====================
        // Tingkatan member beserta minimal poin dan persentase diskon.
        manager
            .create_table(
                Table::create()
                    .table(MembershipTiers::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(MembershipTiers::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(MembershipTiers::StoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(MembershipTiers::Name)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(MembershipTiers::MinPoints)
                            .decimal_len(14, 0)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(MembershipTiers::DiscountPercent)
                            .decimal_len(6, 2)
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(MembershipTiers::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(MembershipTiers::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(MembershipTiers::UpdatedAt)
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
                    .name("idx_membership_tiers_store_id")
                    .table(MembershipTiers::Table)
                    .col(MembershipTiers::StoreId)
                    .to_owned(),
            )
            .await?;

        // ==================== CUSTOMERS: STATUS MEMBER ====================
        manager
            .alter_table(
                Table::alter()
                    .table(Customers::Table)
                    .add_column(
                        ColumnDef::new(Customers::IsMember)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .add_column(ColumnDef::new(Customers::MembershipTierId).integer().null())
                    .to_owned(),
            )
            .await?;

        // ==================== ORDERS: SNAPSHOT MEMBER ====================
        // Disimpan agar struk/laporan lama tetap akurat walau tier berubah.
        manager
            .alter_table(
                Table::alter()
                    .table(Orders::Table)
                    .add_column(ColumnDef::new(Orders::CustomerId).integer().null())
                    .add_column(
                        ColumnDef::new(Orders::MemberDiscount)
                            .decimal_len(14, 2)
                            .null(),
                    )
                    .add_column(
                        ColumnDef::new(Orders::MembershipTierName)
                            .string_len(100)
                            .null(),
                    )
                    .add_column(
                        ColumnDef::new(Orders::PointsEarned)
                            .decimal_len(14, 0)
                            .null(),
                    )
                    .to_owned(),
            )
            .await?;

        // ==================== DEFAULT TIER UNTUK TOKO YANG SUDAH ADA ====================
        for (name, min_points, discount_percent) in
            [("Member", 0, 5), ("Gold", 500, 10), ("Platinum", 2000, 15)]
        {
            let seed = format!(
                "INSERT INTO membership_tiers \
                 (store_id, name, min_points, discount_percent, is_active) \
                 SELECT id, '{}', {}, {}, true FROM stores",
                name, min_points, discount_percent
            );
            manager.get_connection().execute_unprepared(&seed).await?;
        }

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Orders::Table)
                    .drop_column(Orders::CustomerId)
                    .drop_column(Orders::MemberDiscount)
                    .drop_column(Orders::MembershipTierName)
                    .drop_column(Orders::PointsEarned)
                    .to_owned(),
            )
            .await?;

        manager
            .alter_table(
                Table::alter()
                    .table(Customers::Table)
                    .drop_column(Customers::IsMember)
                    .drop_column(Customers::MembershipTierId)
                    .to_owned(),
            )
            .await?;

        manager
            .drop_table(Table::drop().table(MembershipTiers::Table).to_owned())
            .await?;

        Ok(())
    }
}

#[derive(DeriveIden)]
enum MembershipTiers {
    Table,
    Id,
    StoreId,
    Name,
    MinPoints,
    DiscountPercent,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Customers {
    Table,
    IsMember,
    MembershipTierId,
}

#[derive(DeriveIden)]
enum Orders {
    Table,
    CustomerId,
    MemberDiscount,
    MembershipTierName,
    PointsEarned,
}

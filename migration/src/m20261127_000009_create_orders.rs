use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Pesanan penjualan dan item pesanan.
///
/// Kolom snapshot tambahan (pajak, service charge, diskon, member, loyalty)
/// ditambahkan oleh `m20261129`, `m20261130`, `m20261201`, dan `m20261210`,
/// jadi tidak dibuat di sini. Idempoten untuk database yang sudah ada.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== ORDERS ====================
        manager
            .create_table(
                Table::create()
                    .table(Orders::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Orders::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Orders::UserId).integer().null())
                    .col(ColumnDef::new(Orders::StoreId).integer().null())
                    .col(ColumnDef::new(Orders::OrderNumber).string_len(225).null())
                    .col(ColumnDef::new(Orders::Status).string_len(225).null())
                    .col(ColumnDef::new(Orders::Subtotal).decimal_len(225, 0).null())
                    .col(
                        ColumnDef::new(Orders::ShippingCost)
                            .decimal_len(225, 0)
                            .null(),
                    )
                    .col(ColumnDef::new(Orders::Discount).decimal_len(225, 0).null())
                    .col(ColumnDef::new(Orders::Total).decimal_len(225, 0).null())
                    .col(ColumnDef::new(Orders::ShippingName).string_len(225).null())
                    .col(ColumnDef::new(Orders::ShippingPhone).string_len(225).null())
                    .col(ColumnDef::new(Orders::ShippingAddress).text().null())
                    .col(
                        ColumnDef::new(Orders::PaymentMethodId)
                            .string_len(225)
                            .null(),
                    )
                    .col(ColumnDef::new(Orders::PaymentStatus).string_len(225).null())
                    .col(
                        ColumnDef::new(Orders::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Orders::UpdatedAt)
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
                    .name("idx_orders_store_id")
                    .table(Orders::Table)
                    .col(Orders::StoreId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_orders_user_id")
                    .table(Orders::Table)
                    .col(Orders::UserId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_orders_status")
                    .table(Orders::Table)
                    .col(Orders::Status)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_orders_payment_status")
                    .table(Orders::Table)
                    .col(Orders::PaymentStatus)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_orders_created_at")
                    .table(Orders::Table)
                    .col(Orders::CreatedAt)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_orders_store_created")
                    .table(Orders::Table)
                    .col(Orders::StoreId)
                    .col(Orders::CreatedAt)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        // ==================== ORDER ITEMS ====================
        manager
            .create_table(
                Table::create()
                    .table(OrderItems::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(OrderItems::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(OrderItems::OrderId).integer().null())
                    .col(ColumnDef::new(OrderItems::ProductId).integer().null())
                    .col(ColumnDef::new(OrderItems::ProductName).text().null())
                    .col(ColumnDef::new(OrderItems::Price).decimal_len(11, 0).null())
                    .col(ColumnDef::new(OrderItems::Qty).integer().null())
                    .col(
                        ColumnDef::new(OrderItems::Subtotal)
                            .decimal_len(11, 0)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(OrderItems::CreatedAt)
                            .timestamp_with_time_zone()
                            .null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(OrderItems::UpdatedAt)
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
                    .name("idx_order_items_order_id")
                    .table(OrderItems::Table)
                    .col(OrderItems::OrderId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_order_items_product_id")
                    .table(OrderItems::Table)
                    .col(OrderItems::ProductId)
                    .if_not_exists()
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in ["order_items", "orders"] {
            manager
                .get_connection()
                .execute_unprepared(&format!("DROP TABLE IF EXISTS {table} CASCADE;"))
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Orders {
    Table,
    Id,
    UserId,
    StoreId,
    OrderNumber,
    Status,
    Subtotal,
    ShippingCost,
    Discount,
    Total,
    ShippingName,
    ShippingPhone,
    ShippingAddress,
    PaymentMethodId,
    PaymentStatus,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum OrderItems {
    Table,
    Id,
    OrderId,
    ProductId,
    ProductName,
    Price,
    Qty,
    Subtotal,
    CreatedAt,
    UpdatedAt,
}

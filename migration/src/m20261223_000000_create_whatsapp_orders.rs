use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Order yang masuk lewat chat WhatsApp.
///
/// - `whatsapp_order_conversations` menyimpan keranjang sementara per
///   `(session_id, phone_number)`. Baris dihapus setelah pesanan dibuat atau
///   dibatalkan sehingga percakapan selalu mulai dari keadaan bersih.
/// - `whatsapp_orders` menautkan satu `orders` biasa ke asal percakapan
///   WhatsApp agar daftar/pembatalan bisa dibatasi ke order WhatsApp saja.
///
/// Tidak ada kredensial WhatsApp di sini; kredensial tetap di SQLite
/// `whatsapp-rust`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== CONVERSATIONS ====================
        manager
            .create_table(
                Table::create()
                    .table(WhatsappOrderConversations::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::StoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::SessionId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::PhoneNumber)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::PushName)
                            .string_len(100)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::CustomerId)
                            .integer()
                            .null(),
                    )
                    // DRAFT | AWAITING_CONFIRMATION
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::State)
                            .string_len(24)
                            .not_null()
                            .default("DRAFT"),
                    )
                    // Snapshot keranjang: [{product_id,name,price,qty}].
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::DraftItems)
                            .json_binary()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrderConversations::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_order_conv_store")
                            .from(
                                WhatsappOrderConversations::Table,
                                WhatsappOrderConversations::StoreId,
                            )
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_order_conv_session")
                            .from(
                                WhatsappOrderConversations::Table,
                                WhatsappOrderConversations::SessionId,
                            )
                            .to(WhatsappSessions::Table, WhatsappSessions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_order_conv_customer")
                            .from(
                                WhatsappOrderConversations::Table,
                                WhatsappOrderConversations::CustomerId,
                            )
                            .to(Customers::Table, Customers::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("uq_whatsapp_order_conv_session_phone")
                    .table(WhatsappOrderConversations::Table)
                    .col(WhatsappOrderConversations::SessionId)
                    .col(WhatsappOrderConversations::PhoneNumber)
                    .unique()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_whatsapp_order_conv_store")
                    .table(WhatsappOrderConversations::Table)
                    .col(WhatsappOrderConversations::StoreId)
                    .to_owned(),
            )
            .await?;

        // ==================== WHATSAPP ORDERS ====================
        manager
            .create_table(
                Table::create()
                    .table(WhatsappOrders::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(WhatsappOrders::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(WhatsappOrders::OrderId).integer().not_null())
                    .col(ColumnDef::new(WhatsappOrders::StoreId).integer().not_null())
                    .col(
                        ColumnDef::new(WhatsappOrders::SessionId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrders::ConversationId)
                            .integer()
                            .null(),
                    )
                    .col(ColumnDef::new(WhatsappOrders::CustomerId).integer().null())
                    .col(
                        ColumnDef::new(WhatsappOrders::PhoneNumber)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrders::PushName)
                            .string_len(100)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappOrders::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_orders_order")
                            .from(WhatsappOrders::Table, WhatsappOrders::OrderId)
                            .to(Orders::Table, Orders::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_orders_store")
                            .from(WhatsappOrders::Table, WhatsappOrders::StoreId)
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_orders_session")
                            .from(WhatsappOrders::Table, WhatsappOrders::SessionId)
                            .to(WhatsappSessions::Table, WhatsappSessions::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_orders_conversation")
                            .from(WhatsappOrders::Table, WhatsappOrders::ConversationId)
                            .to(
                                WhatsappOrderConversations::Table,
                                WhatsappOrderConversations::Id,
                            )
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_orders_customer")
                            .from(WhatsappOrders::Table, WhatsappOrders::CustomerId)
                            .to(Customers::Table, Customers::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("uq_whatsapp_orders_order")
                    .table(WhatsappOrders::Table)
                    .col(WhatsappOrders::OrderId)
                    .unique()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_whatsapp_orders_store")
                    .table(WhatsappOrders::Table)
                    .col(WhatsappOrders::StoreId)
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_whatsapp_orders_phone")
                    .table(WhatsappOrders::Table)
                    .col(WhatsappOrders::StoreId)
                    .col(WhatsappOrders::PhoneNumber)
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(WhatsappOrders::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(WhatsappOrderConversations::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum WhatsappOrderConversations {
    Table,
    Id,
    StoreId,
    SessionId,
    PhoneNumber,
    PushName,
    CustomerId,
    State,
    DraftItems,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum WhatsappOrders {
    Table,
    Id,
    OrderId,
    StoreId,
    SessionId,
    ConversationId,
    CustomerId,
    PhoneNumber,
    PushName,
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

#[derive(DeriveIden)]
enum WhatsappSessions {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum Orders {
    Table,
    Id,
}

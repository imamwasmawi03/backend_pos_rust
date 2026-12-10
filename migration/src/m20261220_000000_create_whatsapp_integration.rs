use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Integrasi WhatsApp per toko.
///
/// Menambahkan tiga tabel **aplikasi** (bukan milik `whatsapp-rust`):
/// - `whatsapp_sessions`: akun WhatsApp (device tertaut) milik satu toko.
///   Kredensial pairing TIDAK disimpan di sini; `device_slot` hanya menunjuk
///   slot di database SQLite milik crate `whatsapp-rust` (lihat konfigurasi
///   `WHATSAPP_STORE_PATH`/`WHATSAPP_DB_PATH`), sehingga secret tidak pernah
///   ikut ke API/dump PostgreSQL.
/// - `whatsapp_message_logs`: riwayat pesan keluar (struk/notifikasi/manual)
///   untuk status kirim + retry.
/// - `whatsapp_store_settings`: saklar fitur notifikasi per toko.
///
/// Semua langkah idempoten agar aman pada DB baru maupun DB yang sudah berjalan.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== WHATSAPP SESSIONS ====================
        manager
            .create_table(
                Table::create()
                    .table(WhatsappSessions::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(WhatsappSessions::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::StoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::Name)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::PhoneNumber)
                            .string_len(32)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::Status)
                            .string_len(24)
                            .not_null()
                            .default("CREATED"),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::DeviceSlot)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::IsDefault)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::Enabled)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::PushName)
                            .string_len(100)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::LastError)
                            .string_len(32)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::LastConnectedAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::LastDisconnectedAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(ColumnDef::new(WhatsappSessions::CreatedBy).integer().null())
                    .col(
                        ColumnDef::new(WhatsappSessions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(WhatsappSessions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_sessions_store")
                            .from(WhatsappSessions::Table, WhatsappSessions::StoreId)
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        // Satu slot device `whatsapp-rust` hanya boleh dipakai satu akun.
        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("uq_whatsapp_sessions_device_slot")
                    .table(WhatsappSessions::Table)
                    .col(WhatsappSessions::DeviceSlot)
                    .unique()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_whatsapp_sessions_store")
                    .table(WhatsappSessions::Table)
                    .col(WhatsappSessions::StoreId)
                    .to_owned(),
            )
            .await?;

        // ==================== WHATSAPP MESSAGE LOGS ====================
        manager
            .create_table(
                Table::create()
                    .table(WhatsappMessageLogs::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::StoreId)
                            .integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::SessionId)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::TransactionId)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::CustomerId)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::RecipientPhone)
                            .string_len(32)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::MessageType)
                            .string_len(24)
                            .not_null()
                            .default("MANUAL"),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::MessageContent)
                            .text()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::Status)
                            .string_len(16)
                            .not_null()
                            .default("PENDING"),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::ErrorMessage)
                            .string_len(255)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::WhatsappMessageId)
                            .string_len(128)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::CreatedBy)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(WhatsappMessageLogs::SentAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_logs_store")
                            .from(WhatsappMessageLogs::Table, WhatsappMessageLogs::StoreId)
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_whatsapp_message_logs_store_created")
                    .table(WhatsappMessageLogs::Table)
                    .col(WhatsappMessageLogs::StoreId)
                    .col(WhatsappMessageLogs::CreatedAt)
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_whatsapp_message_logs_transaction")
                    .table(WhatsappMessageLogs::Table)
                    .col(WhatsappMessageLogs::TransactionId)
                    .to_owned(),
            )
            .await?;

        // ==================== WHATSAPP STORE SETTINGS ====================
        manager
            .create_table(
                Table::create()
                    .table(WhatsappStoreSettings::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(WhatsappStoreSettings::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(WhatsappStoreSettings::StoreId)
                            .integer()
                            .not_null()
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(WhatsappStoreSettings::ReceiptEnabled)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(
                        ColumnDef::new(WhatsappStoreSettings::SaleNotificationEnabled)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(
                        ColumnDef::new(WhatsappStoreSettings::RefundNotificationEnabled)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(
                        ColumnDef::new(WhatsappStoreSettings::DefaultSessionId)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(WhatsappStoreSettings::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(WhatsappStoreSettings::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_settings_store")
                            .from(WhatsappStoreSettings::Table, WhatsappStoreSettings::StoreId)
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_wa_settings_default_session")
                            .from(
                                WhatsappStoreSettings::Table,
                                WhatsappStoreSettings::DefaultSessionId,
                            )
                            .to(WhatsappSessions::Table, WhatsappSessions::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(
                Table::drop()
                    .table(WhatsappStoreSettings::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(WhatsappMessageLogs::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(WhatsappSessions::Table)
                    .if_exists()
                    .to_owned(),
            )
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum WhatsappSessions {
    Table,
    Id,
    StoreId,
    Name,
    PhoneNumber,
    Status,
    DeviceSlot,
    IsDefault,
    Enabled,
    PushName,
    LastError,
    LastConnectedAt,
    LastDisconnectedAt,
    CreatedBy,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum WhatsappMessageLogs {
    Table,
    Id,
    StoreId,
    SessionId,
    TransactionId,
    CustomerId,
    RecipientPhone,
    MessageType,
    MessageContent,
    Status,
    ErrorMessage,
    WhatsappMessageId,
    CreatedBy,
    CreatedAt,
    SentAt,
}

#[derive(DeriveIden)]
enum WhatsappStoreSettings {
    Table,
    Id,
    StoreId,
    ReceiptEnabled,
    SaleNotificationEnabled,
    RefundNotificationEnabled,
    DefaultSessionId,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Stores {
    Table,
    Id,
}

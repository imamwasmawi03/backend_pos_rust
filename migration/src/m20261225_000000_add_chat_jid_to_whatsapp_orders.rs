use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Menyimpan JID asli percakapan WhatsApp pada order.
///
/// `phone_number` hanya menyimpan bagian user (bisa berupa nomor telepon atau
/// LID). Saat mengirim pesan susulan dari dashboard (mis. konfirmasi
/// pembayaran), backend perlu alamat yang persis sama dengan chat asal agar
/// tidak salah menentukan tipe JID (PN vs LID) yang berujung `400 bad-request`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(WhatsappOrders::Table)
                    .add_column(
                        ColumnDef::new(WhatsappOrders::ChatJid)
                            .string_len(64)
                            .null(),
                    )
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(WhatsappOrders::Table)
                    .drop_column(WhatsappOrders::ChatJid)
                    .to_owned(),
            )
            .await
    }
}

#[derive(DeriveIden)]
enum WhatsappOrders {
    Table,
    ChatJid,
}

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(ComplaintTickets::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(ComplaintTickets::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::TicketNumber)
                            .string_len(40)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::UserId)
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(ComplaintTickets::StoreId).integer().null())
                    .col(
                        ColumnDef::new(ComplaintTickets::Subject)
                            .string_len(200)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::Category)
                            .string_len(30)
                            .not_null()
                            .default("OTHER"),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::Priority)
                            .string_len(20)
                            .not_null()
                            .default("MEDIUM"),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::Description)
                            .text()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::Status)
                            .string_len(20)
                            .not_null()
                            .default("OPEN"),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::AdminResponse)
                            .text()
                            .null(),
                    )
                    .col(ColumnDef::new(ComplaintTickets::HandledBy).integer().null())
                    .col(
                        ColumnDef::new(ComplaintTickets::HandledAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(ComplaintTickets::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_complaint_tickets_user")
                            .from(ComplaintTickets::Table, ComplaintTickets::UserId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_complaint_tickets_store")
                            .from(ComplaintTickets::Table, ComplaintTickets::StoreId)
                            .to(Stores::Table, Stores::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_complaint_tickets_handler")
                            .from(ComplaintTickets::Table, ComplaintTickets::HandledBy)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("uq_complaint_tickets_number")
                    .table(ComplaintTickets::Table)
                    .col(ComplaintTickets::TicketNumber)
                    .unique()
                    .to_owned(),
            )
            .await?;

        // Mempercepat daftar tiket per pelapor dan filter status.
        manager
            .create_index(
                Index::create()
                    .name("idx_complaint_tickets_user")
                    .table(ComplaintTickets::Table)
                    .col(ComplaintTickets::UserId)
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_complaint_tickets_status")
                    .table(ComplaintTickets::Table)
                    .col(ComplaintTickets::Status)
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(ComplaintTickets::Table).to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum ComplaintTickets {
    Table,
    Id,
    TicketNumber,
    UserId,
    StoreId,
    Subject,
    Category,
    Priority,
    Description,
    Status,
    AdminResponse,
    HandledBy,
    HandledAt,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

#[derive(DeriveIden)]
enum Stores {
    Table,
    Id,
}

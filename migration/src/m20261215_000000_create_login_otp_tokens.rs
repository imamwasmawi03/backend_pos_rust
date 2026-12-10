use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(LoginOtpTokens::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(LoginOtpTokens::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(LoginOtpTokens::UserId).integer().not_null())
                    // Challenge publik yang dikirim ke client. OTP sendiri tidak
                    // pernah disimpan dalam bentuk plaintext.
                    .col(
                        ColumnDef::new(LoginOtpTokens::ChallengeId)
                            .string_len(36)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(LoginOtpTokens::OtpHash)
                            .string_len(64)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(LoginOtpTokens::ExpiresAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(LoginOtpTokens::Used)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(LoginOtpTokens::Attempts)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(LoginOtpTokens::CreatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(LoginOtpTokens::UpdatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_login_otp_tokens_user")
                            .from(LoginOtpTokens::Table, LoginOtpTokens::UserId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("uq_login_otp_tokens_challenge")
                    .table(LoginOtpTokens::Table)
                    .col(LoginOtpTokens::ChallengeId)
                    .unique()
                    .to_owned(),
            )
            .await?;

        // Percepat invalidasi token lama milik satu user.
        manager
            .create_index(
                Index::create()
                    .name("idx_login_otp_tokens_user")
                    .table(LoginOtpTokens::Table)
                    .col(LoginOtpTokens::UserId)
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(LoginOtpTokens::Table).to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum LoginOtpTokens {
    Table,
    Id,
    UserId,
    ChallengeId,
    OtpHash,
    ExpiresAt,
    Used,
    Attempts,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

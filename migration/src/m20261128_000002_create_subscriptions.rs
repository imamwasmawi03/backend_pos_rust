use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== SUBSCRIPTION PLANS ====================
        // Daftar paket langganan beserta harga per bulan dan fitur-fiturnya.
        manager
            .create_table(
                Table::create()
                    .table(SubscriptionPlans::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(SubscriptionPlans::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::Code)
                            .string_len(50)
                            .not_null()
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::Name)
                            .string_len(100)
                            .not_null(),
                    )
                    .col(ColumnDef::new(SubscriptionPlans::Description).text().null())
                    .col(
                        ColumnDef::new(SubscriptionPlans::MonthlyPrice)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::YearlyDiscountPercent)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::Features)
                            .json()
                            .not_null()
                            .default(Expr::cust("'[]'::json")),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::MaxStores)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::MaxEmployees)
                            .integer()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::IsPopular)
                            .boolean()
                            .not_null()
                            .default(false),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::SortOrder)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::CreatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(SubscriptionPlans::UpdatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // ==================== SUBSCRIPTIONS ====================
        // Satu baris = satu pembelian langganan (invoice) milik owner.
        // Paket aktif owner = baris terbaru dengan payment_status = 'PAID'.
        manager
            .create_table(
                Table::create()
                    .table(Subscriptions::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Subscriptions::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Subscriptions::OwnerId).integer().not_null())
                    .col(ColumnDef::new(Subscriptions::PlanId).integer().not_null())
                    .col(
                        ColumnDef::new(Subscriptions::BillingCycle)
                            .string_len(20)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::InvoiceNumber)
                            .string_len(50)
                            .not_null()
                            .unique_key(),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::BaseAmount)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::TaxAmount)
                            .big_integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::TotalAmount)
                            .big_integer()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::PaymentMethod)
                            .string_len(50)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::PaymentStatus)
                            .string_len(20)
                            .not_null()
                            .default("PAID"),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::PeriodStart)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::PeriodEnd)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Subscriptions::UpdatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_subscriptions_owner")
                            .from(Subscriptions::Table, Subscriptions::OwnerId)
                            .to(Users::Table, Users::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_subscriptions_plan")
                            .from(Subscriptions::Table, Subscriptions::PlanId)
                            .to(SubscriptionPlans::Table, SubscriptionPlans::Id)
                            .on_delete(ForeignKeyAction::Restrict),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("idx_subscriptions_owner_created")
                    .table(Subscriptions::Table)
                    .col(Subscriptions::OwnerId)
                    .col(Subscriptions::CreatedAt)
                    .to_owned(),
            )
            .await?;

        // ==================== SEED PAKET ====================
        // Paket bawaan harus sama dengan daftar paket di frontend.
        // Dijalankan dengan guard WHERE NOT EXISTS agar idempoten.
        let seed = r#"
            INSERT INTO subscription_plans
                (code, name, description, monthly_price, yearly_discount_percent,
                 features, max_stores, max_employees, is_popular, sort_order, is_active)
            SELECT v.code, v.name, v.description, v.monthly_price, v.yearly_discount_percent,
                   v.features::json, v.max_stores, v.max_employees, v.is_popular, v.sort_order, TRUE
            FROM (VALUES
                ('starter', 'Starter',
                 'Untuk warung atau toko kecil yang baru mulai',
                 99000, 20,
                 '["1 toko","Hingga 3 karyawan","100 produk","Laporan penjualan harian","Struk digital"]',
                 1, 3, FALSE, 0),
                ('business', 'Business',
                 'Untuk usaha yang mulai berkembang',
                 249000, 20,
                 '["Hingga 5 toko","Hingga 15 karyawan","Produk tanpa batas","Manajemen pelanggan & tier","Laporan mingguan & bulanan","Peringatan stok menipis"]',
                 5, 15, TRUE, 1),
                ('enterprise', 'Enterprise',
                 'Untuk jaringan cabang dengan kebutuhan khusus',
                 499000, 20,
                 '["Toko tanpa batas","Karyawan tanpa batas","Produk tanpa batas","Hak akses per peran","Ekspor laporan lengkap","Dukungan prioritas"]',
                 NULL, NULL, FALSE, 2)
            ) AS v(code, name, description, monthly_price, yearly_discount_percent,
                   features, max_stores, max_employees, is_popular, sort_order)
            WHERE NOT EXISTS (
                SELECT 1 FROM subscription_plans p WHERE p.code = v.code
            )
        "#;

        manager.get_connection().execute_unprepared(seed).await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(Subscriptions::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(SubscriptionPlans::Table).to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum SubscriptionPlans {
    Table,
    Id,
    Code,
    Name,
    Description,
    MonthlyPrice,
    YearlyDiscountPercent,
    Features,
    MaxStores,
    MaxEmployees,
    IsPopular,
    SortOrder,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Subscriptions {
    Table,
    Id,
    OwnerId,
    PlanId,
    BillingCycle,
    InvoiceNumber,
    BaseAmount,
    TaxAmount,
    TotalAmount,
    PaymentMethod,
    PaymentStatus,
    PeriodStart,
    PeriodEnd,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Id,
}

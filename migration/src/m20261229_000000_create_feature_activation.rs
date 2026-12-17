use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Aktivasi fitur dinamis berbasis paket langganan.
///
/// - `features` adalah katalog fitur platform (mis. multi toko, poin loyalitas,
///   integrasi WhatsApp). Fitur dikelola SUPER_ADMIN tanpa perlu migration.
/// - `plan_features` memetakan fitur mana saja yang aktif pada sebuah paket
///   (`starter`, `business`, `enterprise`, dst). Satu pasangan
///   `(plan_id, feature_id)` hanya boleh muncul sekali.
///
/// Paket aktif seorang owner ditentukan oleh baris `subscriptions` terakhir
/// yang berstatus `PAID` dan belum melewati `period_end`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // ==================== FEATURES (KATALOG FITUR) ====================
        manager
            .create_table(
                Table::create()
                    .table(Features::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(Features::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Features::Code)
                            .string_len(50)
                            .not_null()
                            .unique_key(),
                    )
                    .col(ColumnDef::new(Features::Name).string_len(100).not_null())
                    .col(ColumnDef::new(Features::Description).text().null())
                    // Pengelompokan untuk tampilan (core, operation, report, marketing, ...).
                    .col(ColumnDef::new(Features::Category).string_len(50).null())
                    .col(ColumnDef::new(Features::Icon).string_len(100).null())
                    .col(
                        ColumnDef::new(Features::SortOrder)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(Features::IsActive)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    .col(
                        ColumnDef::new(Features::CreatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(Features::UpdatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .to_owned(),
            )
            .await?;

        // ==================== PLAN FEATURES (PEMETAAN) ====================
        manager
            .create_table(
                Table::create()
                    .table(PlanFeatures::Table)
                    .if_not_exists()
                    .col(
                        ColumnDef::new(PlanFeatures::Id)
                            .integer()
                            .not_null()
                            .auto_increment()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(PlanFeatures::PlanId).integer().not_null())
                    .col(ColumnDef::new(PlanFeatures::FeatureId).integer().not_null())
                    // Nonaktifkan sementara tanpa menghapus konfigurasi.
                    .col(
                        ColumnDef::new(PlanFeatures::IsEnabled)
                            .boolean()
                            .not_null()
                            .default(true),
                    )
                    // Kuota opsional untuk fitur berbasis batas (mis. jumlah toko).
                    .col(ColumnDef::new(PlanFeatures::LimitValue).integer().null())
                    .col(
                        ColumnDef::new(PlanFeatures::SortOrder)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .col(
                        ColumnDef::new(PlanFeatures::CreatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .col(
                        ColumnDef::new(PlanFeatures::UpdatedAt)
                            .timestamp_with_time_zone()
                            .default(Expr::current_timestamp()),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_plan_features_plan")
                            .from(PlanFeatures::Table, PlanFeatures::PlanId)
                            .to(SubscriptionPlans::Table, SubscriptionPlans::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_plan_features_feature")
                            .from(PlanFeatures::Table, PlanFeatures::FeatureId)
                            .to(Features::Table, Features::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("uq_plan_features_plan_feature")
                    .table(PlanFeatures::Table)
                    .col(PlanFeatures::PlanId)
                    .col(PlanFeatures::FeatureId)
                    .unique()
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_plan_features_feature")
                    .table(PlanFeatures::Table)
                    .col(PlanFeatures::FeatureId)
                    .to_owned(),
            )
            .await?;

        // ==================== SEED KATALOG FITUR ====================
        // Idempoten: kode yang sudah ada tidak ditimpa.
        let seed_features = r#"
            INSERT INTO features
                (code, name, description, category, icon, sort_order, is_active)
            VALUES
                ('multi_store', 'Multi Toko',
                 'Kelola lebih dari satu toko dalam satu akun', 'operation', 'store', 10, TRUE),
                ('employee_management', 'Manajemen Karyawan',
                 'Kelola data karyawan, jadwal, dan absensi', 'operation', 'users', 20, TRUE),
                ('product_management', 'Manajemen Produk',
                 'Kelola produk, kategori, dan stok', 'core', 'box', 30, TRUE),
                ('daily_sales_report', 'Laporan Penjualan Harian',
                 'Ringkasan penjualan harian', 'report', 'chart', 40, TRUE),
                ('digital_receipt', 'Struk Digital',
                 'Kirim struk digital ke pelanggan', 'core', 'receipt', 50, TRUE),
                ('customer_management', 'Manajemen Pelanggan',
                 'Data pelanggan dan riwayat transaksi', 'operation', 'user', 60, TRUE),
                ('loyalty_points', 'Poin Loyalitas',
                 'Program poin dan tier pelanggan', 'marketing', 'gift', 70, TRUE),
                ('stock_alert', 'Peringatan Stok',
                 'Notifikasi saat stok menipis', 'operation', 'bell', 80, TRUE),
                ('role_permission', 'Hak Akses Peran',
                 'Atur hak akses setiap peran pengguna', 'security', 'shield', 90, TRUE),
                ('export_report', 'Ekspor Laporan',
                 'Unduh laporan lengkap dalam berbagai format', 'report', 'download', 100, TRUE),
                ('whatsapp_integration', 'Integrasi WhatsApp',
                 'Kirim pesan dan struk melalui WhatsApp', 'marketing', 'message', 110, TRUE),
                ('priority_support', 'Dukungan Prioritas',
                 'Dukungan pelanggan prioritas', 'support', 'headset', 120, TRUE)
            ON CONFLICT (code) DO NOTHING
        "#;
        manager
            .get_connection()
            .execute_unprepared(seed_features)
            .await?;

        // ==================== SEED PEMETAAN PAKET ====================
        // Paket bawaan langsung mendapat fitur yang sesuai. Bila paket belum
        // ada (mis. database kosong), tidak ada baris yang dimasukkan.
        let seed_plan_features = r#"
            INSERT INTO plan_features (plan_id, feature_id, is_enabled, sort_order)
            SELECT p.id, f.id, TRUE, f.sort_order
            FROM subscription_plans p
            JOIN features f ON (
                (p.code = 'starter' AND f.code IN (
                    'employee_management', 'product_management',
                    'daily_sales_report', 'digital_receipt'
                ))
                OR (p.code = 'business' AND f.code IN (
                    'multi_store', 'employee_management', 'product_management',
                    'daily_sales_report', 'digital_receipt', 'customer_management',
                    'loyalty_points', 'stock_alert', 'whatsapp_integration'
                ))
                OR (p.code = 'enterprise')
            )
            ON CONFLICT (plan_id, feature_id) DO NOTHING
        "#;
        manager
            .get_connection()
            .execute_unprepared(seed_plan_features)
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(PlanFeatures::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Features::Table).to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Features {
    Table,
    Id,
    Code,
    Name,
    Description,
    Category,
    Icon,
    SortOrder,
    IsActive,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum PlanFeatures {
    Table,
    Id,
    PlanId,
    FeatureId,
    IsEnabled,
    LimitValue,
    SortOrder,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SubscriptionPlans {
    Table,
    Id,
}

pub use sea_orm_migration::prelude::*;

mod m20261127_000001_create_users;
mod m20261127_000002_create_stores;
mod m20261127_000003_create_categories;
mod m20261127_000004_create_products;
mod m20261127_000005_create_store_products;
mod m20261127_000006_create_employees;
mod m20261127_000007_create_customers;
mod m20261127_000008_create_carts;
mod m20261127_000009_create_orders;
mod m20261127_000010_create_payments;
mod m20261127_000011_create_stock_movements;
mod m20261127_000012_create_auth_tokens;
mod m20261128_000000_stores_id_auto_increment;
mod m20261128_000001_create_password_reset_tokens;
mod m20261128_000002_create_subscriptions;
mod m20261129_000000_create_store_settings;
mod m20261130_000000_create_discounts;
mod m20261201_000000_create_member_system;
mod m20261202_000000_create_store_expenses;
mod m20261203_000000_create_attendance_tasks;
mod m20261204_000000_store_payment_methods_and_notifications;
mod m20261205_000000_create_stock_transfers;
mod m20261206_000000_product_management_multistore;
mod m20261207_000000_create_cash_management;
mod m20261208_000000_create_returns_refunds;
mod m20261209_000000_create_suppliers;
mod m20261210_000000_create_loyalty_points;
mod m20261211_000000_link_store_expenses_to_cash;
mod m20261212_000000_membership_tiers_owner_level;
mod m20261213_000000_enforce_product_owner_tenancy;
mod m20261214_000000_create_email_verification_tokens;
mod m20261215_000000_create_login_otp_tokens;
mod m20261216_000000_create_complaint_tickets;
mod m20261217_000000_create_notifications;
mod m20261218_000000_add_product_image_url;
mod m20261219_000000_product_discounts;
mod m20261220_000000_create_whatsapp_integration;
mod m20261221_000000_fix_payments_change_amount_column;
mod m20261222_000000_create_whatsapp_messaging;
mod m20261223_000000_create_whatsapp_orders;
mod m20261224_000000_create_store_qris_settings;
mod m20261225_000000_add_chat_jid_to_whatsapp_orders;
mod m20261226_000000_create_debts;
mod m20261227_000000_seed_super_admin;
mod m20261228_000000_drop_daily_tasks;
mod m20261229_000000_create_feature_activation;
mod m20261230_000000_create_platform_qris_settings;
mod m20261231_000000_seed_payment_methods;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261127_000001_create_users::Migration),
            Box::new(m20261127_000002_create_stores::Migration),
            Box::new(m20261127_000003_create_categories::Migration),
            Box::new(m20261127_000004_create_products::Migration),
            Box::new(m20261127_000005_create_store_products::Migration),
            Box::new(m20261127_000006_create_employees::Migration),
            Box::new(m20261127_000007_create_customers::Migration),
            Box::new(m20261127_000008_create_carts::Migration),
            Box::new(m20261127_000009_create_orders::Migration),
            Box::new(m20261127_000010_create_payments::Migration),
            Box::new(m20261127_000011_create_stock_movements::Migration),
            Box::new(m20261127_000012_create_auth_tokens::Migration),
            Box::new(m20261128_000000_stores_id_auto_increment::Migration),
            Box::new(m20261128_000001_create_password_reset_tokens::Migration),
            Box::new(m20261128_000002_create_subscriptions::Migration),
            Box::new(m20261129_000000_create_store_settings::Migration),
            Box::new(m20261130_000000_create_discounts::Migration),
            Box::new(m20261201_000000_create_member_system::Migration),
            Box::new(m20261202_000000_create_store_expenses::Migration),
            Box::new(m20261203_000000_create_attendance_tasks::Migration),
            Box::new(m20261204_000000_store_payment_methods_and_notifications::Migration),
            Box::new(m20261205_000000_create_stock_transfers::Migration),
            Box::new(m20261206_000000_product_management_multistore::Migration),
            Box::new(m20261207_000000_create_cash_management::Migration),
            Box::new(m20261208_000000_create_returns_refunds::Migration),
            Box::new(m20261209_000000_create_suppliers::Migration),
            Box::new(m20261210_000000_create_loyalty_points::Migration),
            Box::new(m20261211_000000_link_store_expenses_to_cash::Migration),
            Box::new(m20261212_000000_membership_tiers_owner_level::Migration),
            Box::new(m20261213_000000_enforce_product_owner_tenancy::Migration),
            Box::new(m20261214_000000_create_email_verification_tokens::Migration),
            Box::new(m20261215_000000_create_login_otp_tokens::Migration),
            Box::new(m20261216_000000_create_complaint_tickets::Migration),
            Box::new(m20261217_000000_create_notifications::Migration),
            Box::new(m20261218_000000_add_product_image_url::Migration),
            Box::new(m20261219_000000_product_discounts::Migration),
            Box::new(m20261220_000000_create_whatsapp_integration::Migration),
            Box::new(m20261221_000000_fix_payments_change_amount_column::Migration),
            Box::new(m20261222_000000_create_whatsapp_messaging::Migration),
            Box::new(m20261223_000000_create_whatsapp_orders::Migration),
            Box::new(m20261224_000000_create_store_qris_settings::Migration),
            Box::new(m20261225_000000_add_chat_jid_to_whatsapp_orders::Migration),
            Box::new(m20261226_000000_create_debts::Migration),
            Box::new(m20261227_000000_seed_super_admin::Migration),
            Box::new(m20261228_000000_drop_daily_tasks::Migration),
            Box::new(m20261229_000000_create_feature_activation::Migration),
            Box::new(m20261230_000000_create_platform_qris_settings::Migration),
            Box::new(m20261231_000000_seed_payment_methods::Migration),
        ]
    }
}

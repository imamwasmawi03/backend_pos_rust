use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Seed metode pembayaran bawaan POS.
///
/// `payment_methods` adalah tabel master lintas toko, sedangkan status
/// aktif/nonaktif per toko disimpan di `store_payment_methods`. Migration ini
/// mengisi master dengan metode yang paling umum dipakai dan menyiapkan baris
/// status per toko untuk data yang sudah ada.
///
/// Idempoten: kode yang sudah ada tidak ditimpa, sehingga perubahan yang
/// dilakukan admin/owner tidak hilang saat migration dijalankan ulang.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Samakan sequence dengan id terbesar. Database lama bisa saja diisi
        // manual tanpa memakai sequence, sehingga insert berikutnya bentrok
        // primary key.
        manager
            .get_connection()
            .execute_unprepared(
                "SELECT setval( \
                     pg_get_serial_sequence('payment_methods', 'id'), \
                     COALESCE((SELECT MAX(id) FROM payment_methods), 0) + 1, \
                     false \
                 )",
            )
            .await?;

        // Metode dasar. DEBT sengaja tidak di-seed karena hutang/kasbon
        // merupakan alur checkout tersendiri, bukan metode pembayaran biasa.
        // WHERE NOT EXISTS menjaga data lama tetap utuh.
        let seed = r#"
            INSERT INTO payment_methods (name, code, description, is_active)
            SELECT v.name, v.code, v.description, 'Y'
            FROM (VALUES
                (1, 'Tunai', 'CASH',
                 'Pembayaran tunai di kasir'),
                (2, 'Transfer Bank', 'BANK_TRANSFER',
                 'Transfer antar bank ke rekening toko'),
                (3, 'QRIS', 'QRIS',
                 'Pembayaran QRIS melalui QR dinamis toko'),
                (4, 'GoPay', 'GOPAY',
                 'Pembayaran melalui aplikasi GoPay'),
                (5, 'OVO', 'OVO',
                 'Pembayaran melalui aplikasi OVO'),
                (6, 'DANA', 'DANA',
                 'Pembayaran melalui aplikasi DANA'),
                (7, 'ShopeePay', 'SHOPEEPAY',
                 'Pembayaran melalui aplikasi ShopeePay'),
                (8, 'Kartu Debit', 'DEBIT',
                 'Pembayaran kartu debit melalui mesin EDC')
            ) AS v(ord, name, code, description)
            WHERE NOT EXISTS (
                SELECT 1 FROM payment_methods pm WHERE pm.code = v.code
            )
            ORDER BY v.ord
        "#;
        manager.get_connection().execute_unprepared(seed).await?;

        // Samakan sequence tabel pemetaan sebelum backfill.
        manager
            .get_connection()
            .execute_unprepared(
                "SELECT setval( \
                     pg_get_serial_sequence('store_payment_methods', 'id'), \
                     COALESCE((SELECT MAX(id) FROM store_payment_methods), 0) + 1, \
                     false \
                 )",
            )
            .await?;

        // Siapkan status per toko untuk seluruh metode master. Baris yang
        // sudah ada (mis. owner pernah menonaktifkan metode) tidak diubah.
        let seed_store_status = r#"
            INSERT INTO store_payment_methods (store_id, payment_method_id, is_active)
            SELECT s.id, pm.id, (pm.is_active IN ('Y', 'y', 'true', '1'))
            FROM stores s
            CROSS JOIN payment_methods pm
            WHERE NOT EXISTS (
                SELECT 1
                FROM store_payment_methods spm
                WHERE spm.store_id = s.id
                  AND spm.payment_method_id = pm.id
            )
        "#;
        manager
            .get_connection()
            .execute_unprepared(seed_store_status)
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Tidak menghapus apa pun. Metode pembayaran bisa saja sudah ada
        // sebelum migration ini (dan sudah dipakai transaksi), sehingga
        // rollback yang menghapus berdasarkan kode berisiko menghilangkan data
        // operasional. Seed ini aman dijalankan ulang karena idempoten.
        let _ = manager;
        Ok(())
    }
}

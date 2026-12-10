//! Penyusun teks struk WhatsApp.
//!
//! **Tidak ada perhitungan ulang.** Semua angka diambil apa adanya dari order
//! yang sudah tersimpan (`orders`, `order_items`, `payments`, `customers`,
//! `store_settings`), jadi struk WhatsApp selalu identik dengan struk cetak
//! dan tidak bisa berbeda karena harga/diskon berubah setelah transaksi.

use chrono::{DateTime, FixedOffset, Utc};
use rust_decimal::Decimal;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
/// Batas karakter pesan WhatsApp (~65k) dijaga jauh lebih kecil.
const MAX_MESSAGE_CHARS: usize = 12_000;

/// Data order yang dibutuhkan untuk menyusun struk.
#[derive(Debug, Clone)]
pub struct ReceiptData {
    pub store_name: String,
    pub store_address: Option<String>,
    pub store_phone: Option<String>,
    pub receipt_footer: Option<String>,
    pub order_number: String,
    pub order_time: DateTime<FixedOffset>,
    pub cashier_name: Option<String>,
    pub customer_name: Option<String>,
    pub items: Vec<ReceiptLine>,
    pub subtotal: Decimal,
    pub discount: Decimal,
    pub discount_name: Option<String>,
    pub member_discount: Decimal,
    pub redeem_discount: Decimal,
    pub tax: Decimal,
    pub service_charge: Decimal,
    pub shipping_cost: Decimal,
    pub total: Decimal,
    pub payment_method: String,
    pub payment_status: String,
    pub paid_amount: Option<Decimal>,
    pub change_amount: Option<Decimal>,
}

/// Satu baris item struk.
#[derive(Debug, Clone)]
pub struct ReceiptLine {
    pub name: String,
    pub qty: i32,
    pub price: Decimal,
    pub subtotal: Decimal,
    pub discount_amount: Decimal,
}

impl ReceiptData {
    /// Susun teks pesan WhatsApp (markdown sederhana WhatsApp: `*tebal*`).
    pub fn to_message(&self) -> String {
        let mut out = String::with_capacity(1024);
        out.push_str("*🧾 STRUK PEMBELIAN*\n");
        out.push_str(&format!("{}\n", self.store_name));

        if let Some(address) = self
            .store_address
            .as_deref()
            .filter(|v| !v.trim().is_empty())
        {
            out.push_str(&format!("{}\n", address.trim()));
        }
        if let Some(phone) = self.store_phone.as_deref().filter(|v| !v.trim().is_empty()) {
            out.push_str(&format!("Telp: {}\n", phone.trim()));
        }

        out.push_str("--------------------------------\n");
        out.push_str(&format!("No.    : {}\n", self.order_number));
        out.push_str(&format!(
            "Tanggal: {}\n",
            self.order_time.format("%d/%m/%Y %H:%M")
        ));
        if let Some(cashier) = self
            .cashier_name
            .as_deref()
            .filter(|v| !v.trim().is_empty())
        {
            out.push_str(&format!("Kasir  : {}\n", cashier.trim()));
        }
        if let Some(customer) = self
            .customer_name
            .as_deref()
            .filter(|v| !v.trim().is_empty())
        {
            out.push_str(&format!("Pelanggan: {}\n", customer.trim()));
        }

        out.push_str("--------------------------------\n");
        for line in &self.items {
            out.push_str(&format!("{}\n", line.name));
            let mut detail = format!(
                "  {} x {} = {}",
                line.qty,
                format_money(line.price),
                format_money(line.subtotal)
            );
            if line.discount_amount > Decimal::ZERO {
                detail.push_str(&format!(" (-{})", format_money(line.discount_amount)));
            }
            out.push_str(&detail);
            out.push('\n');
        }
        out.push_str("--------------------------------\n");

        out.push_str(&format!(
            "Subtotal      : {}\n",
            format_money(self.subtotal)
        ));
        if self.discount > Decimal::ZERO {
            let label = self.discount_name.as_deref().unwrap_or("Diskon");
            out.push_str(&format!(
                "{}: -{}\n",
                truncate_label(label, 12),
                format_money(self.discount)
            ));
        }
        if self.member_discount > Decimal::ZERO {
            out.push_str(&format!(
                "Diskon Member : -{}\n",
                format_money(self.member_discount)
            ));
        }
        if self.redeem_discount > Decimal::ZERO {
            out.push_str(&format!(
                "Tukar Point   : -{}\n",
                format_money(self.redeem_discount)
            ));
        }
        if self.service_charge > Decimal::ZERO {
            out.push_str(&format!(
                "Biaya Layanan : {}\n",
                format_money(self.service_charge)
            ));
        }
        if self.tax > Decimal::ZERO {
            out.push_str(&format!("Pajak         : {}\n", format_money(self.tax)));
        }
        if self.shipping_cost > Decimal::ZERO {
            out.push_str(&format!(
                "Ongkir        : {}\n",
                format_money(self.shipping_cost)
            ));
        }

        out.push_str(&format!("*TOTAL         : {}*\n", format_money(self.total)));
        out.push_str(&format!("Metode        : {}\n", self.payment_method));

        if let Some(paid) = self.paid_amount {
            out.push_str(&format!("Dibayar       : {}\n", format_money(paid)));
        }
        if let Some(change) = self.change_amount {
            if change > Decimal::ZERO {
                out.push_str(&format!("Kembalian     : {}\n", format_money(change)));
            }
        }

        if !self.payment_status.eq_ignore_ascii_case("PAID")
            && !self.payment_status.eq_ignore_ascii_case("SUCCESS")
            && !self.payment_status.eq_ignore_ascii_case("LUNAS")
        {
            out.push_str(&format!("Status        : {}\n", self.payment_status));
        }

        if let Some(footer) = self
            .receipt_footer
            .as_deref()
            .filter(|v| !v.trim().is_empty())
        {
            out.push_str("--------------------------------\n");
            out.push_str(footer.trim());
            out.push('\n');
        }

        out.push_str("\nTerima kasih atas kunjungan Anda 🙏");

        if out.chars().count() > MAX_MESSAGE_CHARS {
            out = out.chars().take(MAX_MESSAGE_CHARS).collect();
            out.push_str("\n\n(…pesan dipotong)");
        }

        out
    }
}

/// Ambil data struk untuk satu order, dengan batas toko (anti-dilusi tenant).
pub async fn build_for_order(
    db: &DatabaseConnection,
    store_id: i32,
    order_id: i32,
) -> Result<Option<ReceiptData>, String> {
    let Some(order) = entity::orders::Entity::find_by_id(order_id)
        .filter(entity::orders::Column::StoreId.eq(store_id))
        .one(db)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };

    let store = entity::stores::Entity::find_by_id(store_id)
        .one(db)
        .await
        .map_err(|e| e.to_string())?;

    let settings = entity::store_settings::Entity::find()
        .filter(entity::store_settings::Column::StoreId.eq(store_id))
        .one(db)
        .await
        .map_err(|e| e.to_string())?;

    let items = entity::order_items::Entity::find()
        .filter(entity::order_items::Column::OrderId.eq(order.id))
        .order_by_asc(entity::order_items::Column::Id)
        .all(db)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|item| ReceiptLine {
            name: item.product_name,
            qty: item.qty,
            price: item.price.unwrap_or_default(),
            subtotal: item.subtotal.unwrap_or_default(),
            discount_amount: item.discount_amount.unwrap_or_default(),
        })
        .collect::<Vec<_>>();

    let customer_name = match order.customer_id {
        Some(id) => entity::customers::Entity::find_by_id(id)
            .filter(entity::customers::Column::StoreId.eq(store_id))
            .one(db)
            .await
            .map_err(|e| e.to_string())?
            .map(|c| c.name),
        None => None,
    };

    let cashier_name = entity::users::Entity::find_by_id(order.user_id)
        .one(db)
        .await
        .map_err(|e| e.to_string())?
        .map(|u| u.full_name);

    // Pembayaran: jumlah dibayar & kembalian bila ada (tanpa menghitung ulang
    // total; hanya menjumlahkan baris pembayaran yang memang tercatat).
    let payment = PaymentSummary::find_by_order(db, order.id).await?;

    let order_time = order
        .created_at
        .map(|t| t.fixed_offset())
        .unwrap_or_else(|| Utc::now().fixed_offset());

    Ok(Some(ReceiptData {
        store_name: store
            .as_ref()
            .map(|s| s.name_store.clone())
            .unwrap_or_else(|| format!("Toko #{store_id}")),
        store_address: store
            .as_ref()
            .map(|s| s.addres_store.clone())
            .filter(|v| !v.trim().is_empty()),
        store_phone: store
            .as_ref()
            .map(|s| s.number_store.clone())
            .filter(|v| !v.trim().is_empty()),
        receipt_footer: settings.and_then(|s| s.receipt_footer),
        order_number: order.order_number,
        order_time,
        cashier_name,
        customer_name,
        items,
        subtotal: order.subtotal.unwrap_or_default(),
        discount: order.discount.unwrap_or_default(),
        discount_name: order.discount_name,
        member_discount: order.member_discount.unwrap_or_default(),
        redeem_discount: order.redeem_discount.unwrap_or_default(),
        tax: order.tax_amount.unwrap_or_default(),
        service_charge: order.service_charge.unwrap_or_default(),
        shipping_cost: order.shipping_cost.unwrap_or_default(),
        total: order.total.unwrap_or_default(),
        payment_method: payment.method_label(),
        payment_status: order.payment_status,
        paid_amount: payment.paid_total,
        change_amount: payment.change_amount,
    }))
}

/// Ringkasan pembayaran satu order (read-only, tanpa menghitung ulang).
#[derive(Debug, Clone, Default)]
struct PaymentSummary {
    paid_total: Option<Decimal>,
    change_amount: Option<Decimal>,
    method: Option<String>,
}

impl PaymentSummary {
    async fn find_by_order(db: &DatabaseConnection, order_id: i32) -> Result<Self, String> {
        let rows = entity::payments::Entity::find()
            .filter(entity::payments::Column::OrderId.eq(order_id))
            .all(db)
            .await
            .map_err(|e| e.to_string())?;

        // Hanya menjumlahkan baris pembayaran yang memang tercatat (termasuk
        // split payment). Tidak menghitung ulang total order dari harga produk.
        let paid = rows
            .iter()
            .filter_map(|r| r.paid_amount.or(r.amount))
            .fold(Decimal::ZERO, |acc, v| acc + v);

        let change = rows
            .iter()
            .filter_map(|r| r.change_amount)
            .fold(Decimal::ZERO, |acc, v| acc + v);

        let method = resolve_payment_method_label(db, &rows).await;

        Ok(Self {
            paid_total: if paid > Decimal::ZERO {
                Some(paid)
            } else {
                None
            },
            change_amount: if change > Decimal::ZERO {
                Some(change)
            } else {
                None
            },
            method,
        })
    }

    fn method_label(&self) -> String {
        self.method.clone().unwrap_or_else(|| "CASH".to_string())
    }
}

/// Nama metode pembayaran dari `payment_methods` (fallback: kode mentah).
async fn resolve_payment_method_label(
    db: &DatabaseConnection,
    rows: &[entity::payments::Model],
) -> Option<String> {
    let raw = rows.first()?.payment_method_id.trim().to_string();
    if raw.is_empty() {
        return None;
    }

    if let Ok(id) = raw.parse::<i32>() {
        if let Ok(Some(method)) = entity::payment_methods::Entity::find_by_id(id)
            .one(db)
            .await
        {
            return Some(method.name);
        }
    }

    Some(raw)
}

/// Format nominal Rupiah tanpa desimal bila bulat.
pub fn format_money(value: Decimal) -> String {
    let rounded = value.round_dp(0);
    let negative = rounded < Decimal::ZERO;
    let whole = rounded.abs().trunc();
    let digits = whole.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    let chars: Vec<char> = digits.chars().collect();
    for (index, ch) in chars.iter().enumerate() {
        if index > 0 && (chars.len() - index) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(*ch);
    }
    if negative {
        format!("-Rp{grouped}")
    } else {
        format!("Rp{grouped}")
    }
}

fn truncate_label(label: &str, max: usize) -> String {
    let trimmed = label.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        trimmed
            .chars()
            .take(max.saturating_sub(1))
            .collect::<String>()
            + "…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample() -> ReceiptData {
        ReceiptData {
            store_name: "Toko Trixora".into(),
            store_address: Some("Jl. Merdeka 1".into()),
            store_phone: Some("08123".into()),
            receipt_footer: Some("Barang yang sudah dibeli tidak dapat ditukar".into()),
            order_number: "INV-001".into(),
            order_time: chrono::FixedOffset::east_opt(7 * 3600)
                .unwrap()
                .with_ymd_and_hms(2026, 12, 8, 14, 30, 0)
                .unwrap(),
            cashier_name: Some("Andi".into()),
            customer_name: Some("Budi".into()),
            items: vec![ReceiptLine {
                name: "Kopi Susu".into(),
                qty: 2,
                price: Decimal::new(18_000, 0),
                subtotal: Decimal::new(36_000, 0),
                discount_amount: Decimal::new(2_000, 0),
            }],
            subtotal: Decimal::new(36_000, 0),
            discount: Decimal::new(3_600, 0),
            discount_name: Some("Promo Akhir Tahun".into()),
            member_discount: Decimal::ZERO,
            redeem_discount: Decimal::ZERO,
            tax: Decimal::new(3_564, 0),
            service_charge: Decimal::ZERO,
            shipping_cost: Decimal::ZERO,
            total: Decimal::new(35_964, 0),
            payment_method: "CASH".into(),
            payment_status: "PAID".into(),
            paid_amount: Some(Decimal::new(40_000, 0)),
            change_amount: Some(Decimal::new(4_036, 0)),
        }
    }

    #[test]
    fn formats_rupiah_with_thousand_separator() {
        assert_eq!(format_money(Decimal::new(1_234_567, 0)), "Rp1.234.567");
        assert_eq!(format_money(Decimal::new(0, 0)), "Rp0");
        assert_eq!(format_money(Decimal::new(999, 0)), "Rp999");
        assert_eq!(format_money(Decimal::new(-1_000, 0)), "-Rp1.000");
    }

    #[test]
    fn message_contains_key_sections_and_stored_numbers() {
        let message = sample().to_message();
        assert!(message.contains("STRUK PEMBELIAN"));
        assert!(message.contains("INV-001"));
        assert!(message.contains("Kopi Susu"));
        assert!(message.contains("Rp36.000"));
        assert!(message.contains("Rp35.964"));
        assert!(message.contains("Kembalian"));
        assert!(message.contains("Terima kasih"));
    }

    #[test]
    fn message_uses_valid_whatsapp_markdown() {
        let message = sample().to_message();
        // Bold WhatsApp memakai satu bintang: jumlah bintang harus genap agar
        // tidak muncul format menggantung.
        assert_eq!(message.matches('*').count() % 2, 0);
    }
}

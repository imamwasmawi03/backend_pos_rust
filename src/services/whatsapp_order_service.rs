//! Order dari chat WhatsApp (masuk).
//!
//! Pelanggan mengirim perintah ke akun WhatsApp toko:
//!
//! ```text
//! #menu
//! #order
//! 1x Indomie Goreng
//! 2x Kopi Susu
//! #ya
//! #batal
//! #status
//! ```
//!
//! Service ini berjalan di dalam worker WhatsApp yang sudah hidup (dipanggil
//! dari handler event `Event::Messages`), jadi tidak membuka koneksi baru.
//! Pesan yang tidak diawali `#` **tidak** dibalas agar chat biasa tidak
//! terganggu.
//!
//! Harga dan stok divalidasi ulang saat `#ya` di dalam satu transaksi. Order
//! yang dibuat berstatus `PENDING` (belum dibayar) dan bisa dikonfirmasi atau
//! dibatalkan dari dashboard.

use std::sync::Arc;

use chrono::Utc;
use rust_decimal::Decimal;
use sea_orm::{DatabaseConnection, EntityTrait};
use tracing::{info, warn};
use whatsapp_rust::Jid;

use crate::auth::{AuthUser, Role};
use crate::dtos::dto_whatsapp_order as dto;
use crate::repositories::whatsapp_order_repository::{
    DraftItem, SellableProduct, WhatsAppOrderRepository, WhatsAppOrderView,
};
use crate::repositories::whatsapp_repository::WhatsAppRepository;
use crate::services::scope::{accessible_store_scope, ensure_store_allowed, ScopeError};
use crate::services::whatsapp::WhatsAppManager;
use crate::services::whatsapp_service::normalize_phone;

crate::feature_error! {
    pub enum WhatsAppOrderError {
        Validation,
        Forbidden,
        NotFound,
        Conflict,
        Internal,
    }
}

impl From<ScopeError> for WhatsAppOrderError {
    fn from(err: ScopeError) -> Self {
        match err {
            ScopeError::Denied(denied) => {
                WhatsAppOrderError::Forbidden(denied.message().to_string())
            }
            ScopeError::Internal(e) => {
                tracing::error!("WhatsApp order scope resolution failed: {e}");
                WhatsAppOrderError::Internal("Failed to resolve store scope".to_string())
            }
        }
    }
}

impl From<String> for WhatsAppOrderError {
    fn from(value: String) -> Self {
        tracing::error!("WhatsApp order internal error: {value}");
        WhatsAppOrderError::Internal("Internal error while processing WhatsApp order".into())
    }
}

fn ensure_can_manage(auth: &AuthUser) -> Result<(), WhatsAppOrderError> {
    match auth.parsed_role() {
        Some(Role::Owner) | Some(Role::Manager) => Ok(()),
        Some(role) if role.is_global() => Ok(()),
        _ => Err(WhatsAppOrderError::Forbidden(
            "Forbidden: only owner or manager can manage WhatsApp orders".into(),
        )),
    }
}

// ==================== FORMAT & PARSER ====================

/// `1234567.89` -> `Rp1.234.568` (pembulatan ke rupiah).
fn format_money(value: Decimal) -> String {
    let rounded = value.round_dp(0);
    let negative = rounded.is_sign_negative() && rounded != Decimal::ZERO;
    let text = rounded.abs().to_string();
    let digits = text.split('.').next().unwrap_or("0");
    let mut reversed = String::new();
    for (index, ch) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            reversed.push('.');
        }
        reversed.push(ch);
    }
    let formatted: String = reversed.chars().rev().collect();
    if negative {
        format!("-Rp{formatted}")
    } else {
        format!("Rp{formatted}")
    }
}

fn strip_bullet(line: &str) -> &str {
    let mut value = line.trim();
    loop {
        let next = value
            .trim_start_matches(|c: char| c == '-' || c == '*' || c == '•' || c == '·')
            .trim_start();
        if next.len() == value.len() {
            break;
        }
        value = next;
    }
    if let Some(position) = value.find(['.', ')']) {
        let (head, rest) = value.split_at(position);
        if !head.trim().is_empty() && head.trim().chars().all(|c| c.is_ascii_digit()) {
            value = rest[1..].trim_start();
        }
    }
    value
}

/// `"2x Indomie"` / `"Indomie 2"` / `"Indomie x2"` -> `("Indomie", 2)`.
fn parse_item_line(raw: &str) -> Option<(String, i32)> {
    let line = strip_bullet(raw);
    if line.is_empty() {
        return None;
    }

    let mut tokens: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    let mut qty: Option<i32> = None;

    for index in 0..tokens.len() {
        let lowered = tokens[index].to_ascii_lowercase();
        if let Some(digits) = lowered
            .strip_prefix('x')
            .or_else(|| lowered.strip_suffix('x'))
        {
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(parsed) = digits.parse::<i32>() {
                    qty = Some(parsed);
                    tokens.remove(index);
                    break;
                }
            }
        }
    }

    if qty.is_none() && tokens.len() > 1 {
        let first_is_number = tokens[0].chars().all(|c| c.is_ascii_digit());
        let last_is_number = tokens
            .last()
            .map(|token| token.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false);

        if first_is_number {
            qty = tokens.remove(0).parse::<i32>().ok();
        } else if last_is_number {
            qty = tokens.pop().and_then(|token| token.parse::<i32>().ok());
        }
    }

    let name = tokens.join(" ").trim().to_string();
    if name.is_empty() {
        return None;
    }
    let qty = qty.unwrap_or(1);
    Some((name, if qty > 0 { qty } else { 1 }))
}

/// Pisahkan `#perintah` dan isi pesan.
fn command_and_body(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned = trimmed.trim_matches(|c: char| c == '*' || c.is_whitespace());
    let first_end = cleaned.find(char::is_whitespace).unwrap_or(cleaned.len());
    let (first, rest) = cleaned.split_at(first_end);
    let first = first.trim();
    if !first.starts_with('#') {
        return None;
    }
    let command = first.trim_start_matches('#').to_ascii_lowercase();
    if command.is_empty() {
        return None;
    }
    Some((command, rest.trim().to_string()))
}

enum ProductLookup {
    One(SellableProduct),
    Many(Vec<SellableProduct>),
    None,
}

/// Hasil konfirmasi `#ya`. Bila order berhasil dibuat, service juga mengirim
/// QRIS dinamis berisi nominal pesanan.
enum ConfirmOutcome {
    Created {
        reply: String,
        order_id: i32,
        total: Decimal,
        order_number: String,
    },
    Rejected(String),
}

fn lookup_product(products: &[SellableProduct], query: &str) -> ProductLookup {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return ProductLookup::None;
    }

    let by_sku: Vec<SellableProduct> = products
        .iter()
        .filter(|product| product.sku.to_lowercase() == query)
        .cloned()
        .collect();
    if by_sku.len() == 1 {
        return ProductLookup::One(by_sku.into_iter().next().expect("len == 1"));
    }

    let by_name: Vec<SellableProduct> = products
        .iter()
        .filter(|product| product.name.to_lowercase() == query)
        .cloned()
        .collect();
    if by_name.len() == 1 {
        return ProductLookup::One(by_name.into_iter().next().expect("len == 1"));
    }

    let partial: Vec<SellableProduct> = products
        .iter()
        .filter(|product| product.name.to_lowercase().contains(&query))
        .cloned()
        .collect();

    match partial.len() {
        0 => ProductLookup::None,
        1 => ProductLookup::One(partial.into_iter().next().expect("len == 1")),
        _ => ProductLookup::Many(partial),
    }
}

fn help_message() -> String {
    [
        "*Cara pesan lewat WhatsApp*",
        "",
        "1. Kirim *#menu* untuk melihat produk.",
        "2. Kirim *#order* lalu daftar pesanan, contoh:",
        "```",
        "#order",
        "1x Indomie Goreng",
        "2x Kopi Susu",
        "```",
        "3. Balas *#ya* untuk membuat pesanan.",
        "4. Kirim *#batal* untuk membatalkan.",
        "5. Kirim *#status* untuk melihat pesanan terakhir.",
        "",
        "Gunakan SKU atau nama produk. Jumlah bisa ditulis `2x Nama` atau `Nama 2`.",
    ]
    .join("\n")
}

// ==================== SERVICE ====================

pub struct WhatsAppOrderService;

impl WhatsAppOrderService {
    // ==================== PESAN MASUK ====================

    /// Dipanggil dari event worker WhatsApp. Tidak pernah mengembalikan error
    /// ke protokol; kegagalan hanya dicatat di log.
    pub async fn handle_incoming(
        manager: Arc<WhatsAppManager>,
        session_id: i32,
        chat: Jid,
        push_name: String,
        text: String,
    ) {
        let Some((command, body)) = command_and_body(&text) else {
            return;
        };

        let db = manager.pg().clone();
        let session = match entity::whatsapp_sessions::Entity::find_by_id(session_id)
            .one(&db)
            .await
        {
            Ok(Some(session)) => session,
            Ok(None) => return,
            Err(error) => {
                warn!("WA order: gagal memuat sesi {session_id}: {error}");
                return;
            }
        };

        if !session.enabled {
            return;
        }

        let store = match entity::stores::Entity::find_by_id(session.store_id)
            .one(&db)
            .await
        {
            Ok(Some(store)) => store,
            _ => return,
        };

        let phone = chat.user_base().to_string();
        let push_name = push_name.trim().to_string();
        let push_opt = if push_name.is_empty() {
            None
        } else {
            Some(push_name.as_str())
        };

        // Diisi bila `#ya` berhasil membuat order; QRIS dinamis dikirim setelah
        // balasan teks.
        let mut qris_order: Option<(i32, Decimal, String)> = None;

        let reply = match command.as_str() {
            "menu" | "produk" | "katalog" => {
                Self::render_menu(&db, store.id, &store.name_store).await
            }
            "order" | "pesan" => {
                Self::handle_order(
                    &db,
                    store.id,
                    session_id,
                    &phone,
                    push_opt,
                    &store.name_store,
                    &body,
                )
                .await
            }
            "ya" | "konfirmasi" | "ok" => {
                let chat_jid = chat.to_string();
                match Self::handle_confirm(
                    &db,
                    store.id,
                    session_id,
                    &phone,
                    Some(chat_jid.as_str()),
                    push_opt,
                )
                .await
                {
                    ConfirmOutcome::Created {
                        reply,
                        order_id,
                        total,
                        order_number,
                    } => {
                        qris_order = Some((order_id, total, order_number));
                        reply
                    }
                    ConfirmOutcome::Rejected(reply) => reply,
                }
            }
            "batal" | "cancel" => {
                match WhatsAppOrderRepository::delete_conversation(&db, session_id, &phone).await {
                    Ok(()) => "*Dibatalkan*\nKeranjang pesanan Anda sudah dikosongkan.".to_string(),
                    Err(error) => format!("Gagal membatalkan pesanan: {error}"),
                }
            }
            "status" | "cek" => Self::render_status(&db, store.id, &phone).await,
            _ => help_message(),
        };

        Self::send_reply(&manager, &session, &chat, &phone, reply).await;

        if let Some((order_id, total, order_number)) = qris_order {
            Self::send_qris(
                &manager,
                &session,
                &chat,
                &phone,
                store.id,
                order_id,
                total,
                &order_number,
            )
            .await;
        }
    }

    async fn handle_order(
        db: &DatabaseConnection,
        store_id: i32,
        session_id: i32,
        phone: &str,
        push_name: Option<&str>,
        store_name: &str,
        body: &str,
    ) -> String {
        let products = match WhatsAppOrderRepository::list_sellable_products(db, store_id).await {
            Ok(products) => products,
            Err(error) => return format!("Gagal memuat produk: {error}"),
        };

        if products.is_empty() {
            return "*Belum ada produk*\nToko ini belum memiliki produk yang bisa dijual lewat WhatsApp."
                .to_string();
        }

        let mut items: Vec<DraftItem> = Vec::new();
        for line in body.split(['\n', ';']) {
            let Some((query, qty)) = parse_item_line(line) else {
                continue;
            };

            match lookup_product(&products, &query) {
                ProductLookup::One(product) => {
                    if product.stock < qty {
                        return format!(
                            "*Stok tidak cukup*\n{} tersedia {}, Anda meminta {}.",
                            product.name, product.stock, qty
                        );
                    }
                    if let Some(existing) = items
                        .iter_mut()
                        .find(|item| item.product_id == product.product_id)
                    {
                        existing.qty += qty;
                    } else {
                        items.push(DraftItem {
                            product_id: product.product_id,
                            name: product.name,
                            price: product.price,
                            qty,
                        });
                    }
                }
                ProductLookup::Many(candidates) => {
                    let mut lines = vec![format!("*Produk `{query}` ambigu*")];
                    for product in candidates.iter().take(5) {
                        lines.push(format!(
                            "• {} - {} - {}",
                            product.sku,
                            product.name,
                            format_money(product.price)
                        ));
                    }
                    lines.push("Balas dengan SKU yang tepat.".to_string());
                    return lines.join("\n");
                }
                ProductLookup::None => {
                    return format!(
                        "*Produk tidak ditemukan*\n`{query}` tidak ada di menu {store_name}.\nKirim *#menu* untuk melihat daftar produk."
                    );
                }
            }
        }

        if items.is_empty() {
            return [
                "*Format pesanan*",
                "Kirim *#order* diikuti daftar pesanan, contoh:",
                "```",
                "#order",
                "1x Indomie Goreng",
                "2x Kopi Susu",
                "```",
            ]
            .join("\n");
        }

        let customer = WhatsAppOrderRepository::find_customer_by_phone(db, store_id, phone)
            .await
            .ok()
            .flatten();
        let customer_id = customer.as_ref().map(|row| row.id);

        if let Err(error) = WhatsAppOrderRepository::upsert_conversation(
            db,
            store_id,
            session_id,
            phone,
            push_name,
            "AWAITING_CONFIRMATION",
            customer_id,
            &items,
        )
        .await
        {
            return format!("Gagal menyimpan keranjang: {error}");
        }

        let mut total = Decimal::ZERO;
        let mut lines = vec!["*Pesanan Anda*".to_string()];
        for (index, item) in items.iter().enumerate() {
            let line_total = item.price * Decimal::from(item.qty);
            total += line_total;
            lines.push(format!(
                "{}. {} x{} = {}",
                index + 1,
                item.name,
                item.qty,
                format_money(line_total)
            ));
        }
        lines.push(String::new());
        lines.push(format!("*Total: {}*", format_money(total)));
        lines.push(String::new());
        lines
            .push("Balas *#ya* untuk membuat pesanan atau *#batal* untuk membatalkan.".to_string());
        lines.join("\n")
    }

    async fn handle_confirm(
        db: &DatabaseConnection,
        store_id: i32,
        session_id: i32,
        phone: &str,
        chat_jid: Option<&str>,
        push_name: Option<&str>,
    ) -> ConfirmOutcome {
        match WhatsAppOrderRepository::create_order_from_conversation(
            db, store_id, session_id, phone, chat_jid, push_name,
        )
        .await
        {
            Ok(created) => {
                let total = created.order.total.unwrap_or(Decimal::ZERO);
                let order_number = created.order.order_number.clone();
                info!(
                    "WA order: order {} ({} item, link #{}) dibuat dari sesi {} untuk {}",
                    order_number,
                    created.items.len(),
                    created.link.id,
                    session_id,
                    phone
                );
                ConfirmOutcome::Created {
                    reply: format!(
                        "*Pesanan berhasil dibuat*\nNomor: *{}*\nTotal: *{}*\nStatus: *PENDING* (belum dibayar)\n\nSilakan lakukan pembayaran di kasir atau sesuai instruksi toko. Tunjukkan nomor pesanan ini.",
                        order_number,
                        format_money(total)
                    ),
                    order_id: created.order.id,
                    total,
                    order_number,
                }
            }
            Err(error) => ConfirmOutcome::Rejected(format!(
                "*Tidak bisa membuat pesanan*\n{error}\n\nKirim *#order* untuk menyusun pesanan baru."
            )),
        }
    }

    async fn render_menu(db: &DatabaseConnection, store_id: i32, store_name: &str) -> String {
        let products = match WhatsAppOrderRepository::list_sellable_products(db, store_id).await {
            Ok(products) => products,
            Err(error) => return format!("Gagal memuat menu: {error}"),
        };

        if products.is_empty() {
            return format!("*Menu {store_name}*\nBelum ada produk yang tersedia.");
        }

        let mut lines = vec![format!("*Menu {store_name}*")];
        for product in products.iter().filter(|p| p.stock > 0).take(20) {
            lines.push(format!(
                "• {} - {} - {}",
                product.sku,
                product.name,
                format_money(product.price)
            ));
        }
        if products.iter().filter(|p| p.stock > 0).count() > 20 {
            lines.push("… dan produk lainnya.".to_string());
        }
        lines.push(String::new());
        lines.push("Pesan dengan *#order*, contoh:".to_string());
        lines.push("```".to_string());
        lines.push("#order".to_string());
        lines.push("1x Nama Produk".to_string());
        lines.push("```".to_string());
        lines.join("\n")
    }

    async fn render_status(db: &DatabaseConnection, store_id: i32, phone: &str) -> String {
        match WhatsAppOrderRepository::last_order_for_phone(db, store_id, phone).await {
            Ok(Some(view)) => format!(
                "*Pesanan terakhir*\nNomor: *{}*\nStatus: *{}*\nPembayaran: *{}*\nTotal: *{}*",
                view.order.order_number,
                view.order.status,
                view.order.payment_status,
                format_money(view.order.total.unwrap_or(Decimal::ZERO))
            ),
            Ok(None) => {
                "*Belum ada pesanan*\nAnda belum memiliki pesanan WhatsApp di toko ini.".to_string()
            }
            Err(error) => format!("Gagal memuat status pesanan: {error}"),
        }
    }

    async fn send_reply(
        manager: &Arc<WhatsAppManager>,
        session: &entity::whatsapp_sessions::Model,
        chat: &Jid,
        phone: &str,
        content: String,
    ) {
        let db = manager.pg();
        let content =
            crate::services::whatsapp::header::apply(db, session.store_id, &content).await;
        let log = match WhatsAppRepository::insert_log(
            db,
            session.store_id,
            Some(session.id),
            None,
            None,
            phone,
            "ORDER_BOT",
            &content,
            None,
        )
        .await
        {
            Ok(log) => log,
            Err(error) => {
                warn!("WA order: gagal mencatat balasan: {error}");
                return;
            }
        };

        let Some(client) = manager.client_if_ready(session.id).await else {
            let _ =
                WhatsAppRepository::mark_failed(db, log.id, "WhatsApp account is not connected")
                    .await;
            return;
        };

        match client.send_text(chat.clone(), content).await {
            Ok(result) => {
                let _ =
                    WhatsAppRepository::mark_sent(db, log.id, Some(result.message_id.to_string()))
                        .await;
            }
            Err(error) => {
                warn!("WA order: gagal mengirim balasan: {error}");
                let _ = WhatsAppRepository::mark_failed(db, log.id, &error.to_string()).await;
            }
        }
    }

    /// Kabari pelanggan bahwa pembayaran order sudah dikonfirmasi.
    ///
    /// Best-effort: kegagalan kirim hanya dicatat di log dan tidak
    /// menggagalkan proses konfirmasi di dashboard.
    async fn send_payment_confirmed(manager: &Arc<WhatsAppManager>, view: &WhatsAppOrderView) {
        let db = manager.pg();
        let session_id = view.link.session_id;

        let session = match entity::whatsapp_sessions::Entity::find_by_id(session_id)
            .one(db)
            .await
        {
            Ok(Some(session)) => session,
            Ok(None) => {
                warn!("WA order: sesi {session_id} tidak ditemukan saat kirim konfirmasi");
                return;
            }
            Err(error) => {
                warn!("WA order: gagal memuat sesi {session_id}: {error}");
                return;
            }
        };
        if !session.enabled {
            return;
        }

        let phone = view.link.phone_number.clone();
        let content = format!(
            "*Pembayaran terkonfirmasi* ✅\nPesanan: *{}*\nTotal: *{}*\n\nPembayaran Anda sudah berhasil dan terkonfirmasi. Terima kasih!",
            view.order.order_number,
            format_money(view.order.total.unwrap_or(Decimal::ZERO)),
        );
        let content =
            crate::services::whatsapp::header::apply(db, view.link.store_id, &content).await;

        let log = match WhatsAppRepository::insert_log(
            db,
            session.store_id,
            Some(session.id),
            Some(view.order.id),
            None,
            &phone,
            "ORDER_PAID",
            &content,
            None,
        )
        .await
        {
            Ok(log) => log,
            Err(error) => {
                warn!("WA order: gagal mencatat konfirmasi pembayaran: {error}");
                return;
            }
        };

        let Some(client) = manager.client_if_ready(session.id).await else {
            let _ =
                WhatsAppRepository::mark_failed(db, log.id, "WhatsApp account is not connected")
                    .await;
            return;
        };

        // Utamakan JID asli percakapan (bisa `@lid` atau `@s.whatsapp.net`).
        // Membangun ulang dari digit saja bisa salah tipe dan memicu
        // `400 bad-request` dari server.
        let jid = match view
            .link
            .chat_jid
            .as_deref()
            .and_then(|raw| raw.parse::<Jid>().ok())
        {
            Some(jid) => jid,
            None => {
                let normalized = match normalize_phone(&phone) {
                    Ok(normalized) => normalized,
                    Err(error) => {
                        warn!("WA order: nomor {phone} tidak valid: {error}");
                        let _ = WhatsAppRepository::mark_failed(db, log.id, "Invalid phone number")
                            .await;
                        return;
                    }
                };

                // Order lama belum menyimpan `chat_jid`. Bila user id tersebut
                // dikenal sebagai LID, kirim sebagai LID; selain itu PN.
                if matches!(
                    client.get_lid_pn_entry(&Jid::lid(normalized.clone())).await,
                    Ok(Some(_))
                ) {
                    Jid::lid(normalized)
                } else {
                    Jid::pn(normalized)
                }
            }
        };

        match client.send_text(jid, content).await {
            Ok(result) => {
                let _ =
                    WhatsAppRepository::mark_sent(db, log.id, Some(result.message_id.to_string()))
                        .await;
            }
            Err(error) => {
                warn!("WA order: gagal mengirim konfirmasi pembayaran: {error}");
                let _ = WhatsAppRepository::mark_failed(db, log.id, &error.to_string()).await;
            }
        }
    }

    /// Kirim QRIS dinamis (nominal = total order) setelah order dibuat.
    ///
    /// Bila owner belum mengunggah/mengaktifkan QRIS, fungsi ini tidak
    /// melakukan apa-apa.
    #[allow(clippy::too_many_arguments)]
    async fn send_qris(
        manager: &Arc<WhatsAppManager>,
        session: &entity::whatsapp_sessions::Model,
        chat: &Jid,
        phone: &str,
        store_id: i32,
        order_id: i32,
        total: Decimal,
        order_number: &str,
    ) {
        let db = manager.pg();

        let dynamic =
            match crate::services::store_qris_service::StoreQrisService::build_dynamic_for_store(
                db, store_id, total,
            )
            .await
            {
                Ok(Some(dynamic)) => dynamic,
                Ok(None) => return,
                Err(error) => {
                    warn!("WA order: gagal membuat QRIS untuk {order_number}: {error}");
                    return;
                }
            };

        let mut caption = format!(
            "*Pembayaran QRIS*\nPesanan: *{order_number}*\nTotal: *{}*",
            format_money(total)
        );
        if let Some(merchant) = dynamic
            .merchant_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            caption.push_str(&format!("\nMerchant: {merchant}"));
        }
        caption.push_str(
            "\n\nScan QR di atas dengan aplikasi bank/e-wallet Anda. Setelah membayar, tunjukkan bukti pembayaran ke kasir.",
        );
        let caption =
            crate::services::whatsapp::header::apply(db, session.store_id, &caption).await;

        let log = match WhatsAppRepository::insert_log(
            db,
            session.store_id,
            Some(session.id),
            Some(order_id),
            None,
            phone,
            "ORDER_QRIS",
            &caption,
            None,
        )
        .await
        {
            Ok(log) => log,
            Err(error) => {
                warn!("WA order: gagal mencatat QRIS: {error}");
                return;
            }
        };

        let Some(client) = manager.client_if_ready(session.id).await else {
            let _ =
                WhatsAppRepository::mark_failed(db, log.id, "WhatsApp account is not connected")
                    .await;
            return;
        };

        let upload = match client
            .upload(
                dynamic.png,
                whatsapp_rust::download::MediaType::Image,
                whatsapp_rust::upload::UploadOptions::default(),
            )
            .await
        {
            Ok(upload) => upload,
            Err(error) => {
                warn!("WA order: gagal upload QRIS: {error}");
                let _ = WhatsAppRepository::mark_failed(db, log.id, &error.to_string()).await;
                return;
            }
        };

        let message = whatsapp_rust::media::image_message(
            upload,
            whatsapp_rust::media::ImageOptions::default()
                .with_caption(caption)
                .with_mimetype("image/png"),
        );

        match client.send_message(chat.clone(), message).await {
            Ok(result) => {
                let _ =
                    WhatsAppRepository::mark_sent(db, log.id, Some(result.message_id.to_string()))
                        .await;
            }
            Err(error) => {
                warn!("WA order: gagal mengirim QRIS: {error}");
                let _ = WhatsAppRepository::mark_failed(db, log.id, &error.to_string()).await;
            }
        }
    }

    // ==================== ADMIN ====================

    pub async fn list_orders(
        db: &DatabaseConnection,
        auth: &AuthUser,
        params: &dto::WhatsAppOrderQueryParams,
    ) -> Result<dto::WhatsAppOrderListOutput, WhatsAppOrderError> {
        let scope = accessible_store_scope(db, auth).await?;
        if let Some(store_id) = params.store_id {
            ensure_store_allowed(db, auth, store_id).await?;
        }

        let allowed = scope.ids();
        let (views, pagination) = WhatsAppOrderRepository::list_orders(
            db,
            allowed.as_deref(),
            params.store_id,
            &params.search,
            &params.status,
            params.page,
            params.page_size,
        )
        .await
        .map_err(|error| {
            tracing::error!("List WhatsApp orders failed: {error}");
            WhatsAppOrderError::Internal("Failed to list WhatsApp orders".into())
        })?;

        Ok(dto::WhatsAppOrderListOutput {
            status: "success".into(),
            data: views.into_iter().map(Self::to_dto).collect(),
            pagination,
        })
    }

    pub async fn cancel_order(
        db: &DatabaseConnection,
        auth: &AuthUser,
        order_id: i32,
    ) -> Result<dto::WhatsAppOrderResponse, WhatsAppOrderError> {
        ensure_can_manage(auth)?;
        let link = Self::require_link(db, order_id).await?;
        ensure_store_allowed(db, auth, link.store_id).await?;

        WhatsAppOrderRepository::cancel_order(db, order_id)
            .await
            .map_err(Self::map_action_error)?;

        let view = WhatsAppOrderRepository::get_order_view(db, order_id)
            .await?
            .ok_or_else(|| WhatsAppOrderError::NotFound("WhatsApp order not found".into()))?;

        Ok(dto::WhatsAppOrderResponse {
            status: "success".into(),
            message: "WhatsApp order cancelled successfully".into(),
            data: Self::to_dto(view),
        })
    }

    pub async fn confirm_order(
        db: &DatabaseConnection,
        auth: &AuthUser,
        order_id: i32,
        whatsapp: Option<&Arc<WhatsAppManager>>,
    ) -> Result<dto::WhatsAppOrderResponse, WhatsAppOrderError> {
        ensure_can_manage(auth)?;
        let link = Self::require_link(db, order_id).await?;
        ensure_store_allowed(db, auth, link.store_id).await?;

        let (_, changed) = WhatsAppOrderRepository::confirm_order(db, order_id)
            .await
            .map_err(Self::map_action_error)?;

        let view = WhatsAppOrderRepository::get_order_view(db, order_id)
            .await?
            .ok_or_else(|| WhatsAppOrderError::NotFound("WhatsApp order not found".into()))?;

        // Beri tahu pelanggan bahwa pembayaran sudah terkonfirmasi. Best-effort:
        // kegagalan kirim tidak membatalkan konfirmasi.
        if changed {
            if let Some(manager) = whatsapp {
                Self::send_payment_confirmed(manager, &view).await;
            }
        }

        Ok(dto::WhatsAppOrderResponse {
            status: "success".into(),
            message: "WhatsApp order confirmed successfully".into(),
            data: Self::to_dto(view),
        })
    }

    async fn require_link(
        db: &DatabaseConnection,
        order_id: i32,
    ) -> Result<entity::whatsapp_orders::Model, WhatsAppOrderError> {
        WhatsAppOrderRepository::find_link_by_order(db, order_id)
            .await?
            .ok_or_else(|| {
                WhatsAppOrderError::NotFound("WhatsApp order not found for this order id".into())
            })
    }

    fn map_action_error(error: String) -> WhatsAppOrderError {
        if error.contains("tidak ditemukan") || error.contains("not found") {
            WhatsAppOrderError::NotFound(error)
        } else if error.contains("sudah") || error.contains("tidak bisa") {
            WhatsAppOrderError::Conflict(error)
        } else {
            tracing::error!("WhatsApp order action failed: {error}");
            WhatsAppOrderError::Internal("Failed to update WhatsApp order".into())
        }
    }

    fn to_dto(view: WhatsAppOrderView) -> dto::WhatsAppOrderData {
        dto::WhatsAppOrderData {
            id: view.link.id,
            order_id: view.order.id,
            store_id: view.link.store_id,
            session_id: view.link.session_id,
            customer_id: view.link.customer_id,
            phone_number: view.link.phone_number,
            push_name: view.link.push_name,
            order_number: view.order.order_number,
            status: view.order.status,
            payment_status: view.order.payment_status,
            subtotal: view.order.subtotal,
            total: view.order.total,
            items: view
                .items
                .into_iter()
                .map(|item| dto::WhatsAppOrderItemData {
                    id: item.id,
                    product_id: item.product_id,
                    product_name: item.product_name,
                    price: item.price,
                    qty: item.qty,
                    subtotal: item.subtotal,
                })
                .collect(),
            created_at: view.link.created_at.to_rfc3339(),
            updated_at: view
                .order
                .updated_at
                .map(|value| value.to_rfc3339())
                .unwrap_or_else(|| Utc::now().to_rfc3339()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_qty_prefix_and_suffix() {
        assert_eq!(
            parse_item_line("2x Indomie Goreng"),
            Some(("Indomie Goreng".to_string(), 2))
        );
        assert_eq!(
            parse_item_line("Indomie Goreng x2"),
            Some(("Indomie Goreng".to_string(), 2))
        );
        assert_eq!(
            parse_item_line("- 2 Indomie"),
            Some(("Indomie".to_string(), 2))
        );
        assert_eq!(
            parse_item_line("1. Indomie 3"),
            Some(("Indomie".to_string(), 3))
        );
        assert_eq!(parse_item_line("Indomie"), Some(("Indomie".to_string(), 1)));
    }

    #[test]
    fn only_hashed_commands_are_handled() {
        assert_eq!(
            command_and_body("#order 1x Kopi"),
            Some(("order".to_string(), "1x Kopi".to_string()))
        );
        assert_eq!(command_and_body("halo kak"), None);
        assert_eq!(command_and_body(""), None);
    }

    #[test]
    fn formats_rupiah() {
        assert_eq!(format_money(Decimal::from(1234567)), "Rp1.234.567");
        assert_eq!(format_money(Decimal::ZERO), "Rp0");
    }

    #[test]
    fn product_lookup_prefers_sku_then_name() {
        let products = vec![
            SellableProduct {
                product_id: 1,
                name: "Kopi Susu".into(),
                sku: "KOPI-01".into(),
                stock: 10,
                price: Decimal::from(15000),
            },
            SellableProduct {
                product_id: 2,
                name: "Kopi Hitam".into(),
                sku: "KOPI-02".into(),
                stock: 10,
                price: Decimal::from(10000),
            },
        ];

        match lookup_product(&products, "KOPI-02") {
            ProductLookup::One(product) => assert_eq!(product.product_id, 2),
            _ => panic!("expected exact sku match"),
        }
        match lookup_product(&products, "susu") {
            ProductLookup::One(product) => assert_eq!(product.product_id, 1),
            _ => panic!("expected single partial match"),
        }
        match lookup_product(&products, "kopi") {
            ProductLookup::Many(items) => assert_eq!(items.len(), 2),
            _ => panic!("expected ambiguous match"),
        }
    }
}

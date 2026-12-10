//! Pengelola runtime sesi WhatsApp.
//!
//! Satu `WhatsAppManager` hidup selama proses server. Ia memegang:
//! - `SqliteDatabase` milik `whatsapp-rust` (satu file untuk semua akun, satu
//!   slot device per akun),
//! - registry `session_id -> SessionRuntime` (handle bot + channel realtime),
//! - channel event WebSocket per sesi (`broadcast::Sender`).
//!
//! Aturan penting:
//! - **Satu koneksi per sesi.** `start` idempoten: bila worker sudah berjalan
//!   untuk sesi tersebut, permintaan baru tidak membuat koneksi kedua.
//! - **Tidak ada koneksi per request HTTP.** Worker hidup di task Tokio
//!   (`Bot::spawn`) dan hanya dimatikan lewat `stop`/`logout`/shutdown.
//! - **Kredensial tidak pernah keluar.** Hanya disimpan di SQLite crate; REST
//!   hanya melihat metadata `whatsapp_sessions`.
//!
//! Perubahan status ditulis ke PostgreSQL oleh task penulis terpisah agar
//! handler event (yang berjalan di jalur dispatch protokol) tidak memblokir.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use sea_orm::{ActiveModelTrait, DatabaseConnection};
use tokio::sync::{broadcast, mpsc, Mutex, OnceCell, RwLock};
use tracing::{info, warn};

use whatsapp_rust::bot::{BotBuilder, Provided};
use whatsapp_rust::prelude::*;
use whatsapp_rust::store::{SqliteDatabase, SqliteDatabaseConfig};
use whatsapp_rust::types::events::Event;

use crate::config::whatsapp as wa_config;
use crate::services::whatsapp::status::SessionStatus;

/// Kapasitas buffer event realtime per sesi.
const BROADCAST_CAPACITY: usize = 128;
/// Jeda penggabungan perubahan status sebelum menulis ke PostgreSQL.
const STATUS_FLUSH_DELAY: Duration = Duration::from_millis(200);

/// Pesan realtime yang dikirim ke klien lewat WebSocket.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WhatsAppWsEvent {
    /// QR baru siap discan.
    Qr {
        session_id: i32,
        code: String,
        timeout_secs: u64,
    },
    /// Status sesi berubah.
    Status {
        session_id: i32,
        status: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

/// Ambil teks dari pesan masuk; `None` untuk media/struktur lain.
fn extract_inbound_text(message: &whatsapp_rust::waproto::whatsapp::Message) -> Option<String> {
    if let Some(text) = message.conversation.as_deref() {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(extended) = message.extended_text_message.as_option() {
        if let Some(text) = extended.text.as_deref() {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Perubahan yang perlu dipersist ke `whatsapp_sessions`.
enum StatusUpdate {
    Set {
        session_id: i32,
        status: SessionStatus,
        error: Option<String>,
    },
    Linked {
        session_id: i32,
        phone_number: String,
        push_name: Option<String>,
    },
    Unlinked {
        session_id: i32,
    },
}

impl StatusUpdate {
    fn session_id(&self) -> i32 {
        match self {
            StatusUpdate::Set { session_id, .. }
            | StatusUpdate::Linked { session_id, .. }
            | StatusUpdate::Unlinked { session_id } => *session_id,
        }
    }

    /// Perubahan identitas menang atas perubahan status biasa agar nomor yang
    /// baru tertaut tidak tertimpa oleh event `Connected` berurutan.
    fn priority(&self) -> u8 {
        match self {
            StatusUpdate::Set { .. } => 0,
            StatusUpdate::Unlinked { .. } => 1,
            StatusUpdate::Linked { .. } => 2,
        }
    }
}

/// Runtime satu sesi yang sedang/sudah hidup.
struct SessionRuntime {
    /// Client aktif. `None` sampai bot dibangun.
    client: OnceCell<Arc<Client>>,
    /// Hasil `Bot::spawn`; dipakai untuk shutdown graceful.
    handle: Mutex<Option<BotHandle>>,
    /// Channel realtime untuk WebSocket.
    events: broadcast::Sender<WhatsAppWsEvent>,
    /// QR terakhir yang diterbitkan (dikirim ke klien yang terlambat masuk).
    last_qr: Mutex<Option<(String, u64)>>,
    /// Sinyal berhenti ke task pemantau.
    stop_tx: mpsc::UnboundedSender<()>,
    /// Penerima sinyal stop; diambil sekali oleh task pemantau.
    stop_rx: Mutex<Option<mpsc::UnboundedReceiver<()>>>,
}

impl SessionRuntime {
    fn new() -> Self {
        let (events, _) = broadcast::channel(BROADCAST_CAPACITY);
        let (stop_tx, stop_rx) = mpsc::unbounded_channel();
        Self {
            client: OnceCell::new(),
            handle: Mutex::new(None),
            events,
            last_qr: Mutex::new(None),
            stop_tx,
            stop_rx: Mutex::new(Some(stop_rx)),
        }
    }
}

/// Manajer runtime sesi WhatsApp (satu per proses).
pub struct WhatsAppManager {
    db: SqliteDatabase,
    sessions: RwLock<HashMap<i32, Arc<SessionRuntime>>>,
    /// Serialisasi start/stop supaya tidak ada inisialisasi duplikat.
    lifecycle: Mutex<()>,
    pg: DatabaseConnection,
    status_tx: mpsc::UnboundedSender<StatusUpdate>,
}

impl WhatsAppManager {
    /// Buka database SQLite `whatsapp-rust` dan mulai penulis status.
    pub async fn new(pg: DatabaseConnection) -> Result<Arc<Self>, String> {
        let path = wa_config::WHATSAPP_DB_PATH.clone();
        if let Some(parent) = std::path::Path::new(&path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("gagal membuat folder whatsapp {}: {e}", parent.display())
                })?;
            }
        }

        let database = SqliteDatabase::open(&path, SqliteDatabaseConfig::default())
            .await
            .map_err(|e| format!("gagal membuka database whatsapp {path}: {e}"))?;

        let (status_tx, status_rx) = mpsc::unbounded_channel();
        tokio::spawn(
            StatusWriter {
                pg: pg.clone(),
                rx: status_rx,
            }
            .run(),
        );

        info!("WhatsApp manager siap (db: {path})");

        Ok(Arc::new(Self {
            db: database,
            sessions: RwLock::new(HashMap::new()),
            lifecycle: Mutex::new(()),
            pg,
            status_tx,
        }))
    }

    /// Referensi ke koneksi PostgreSQL.
    pub fn pg(&self) -> &DatabaseConnection {
        &self.pg
    }

    /// Alokasikan slot device baru di SQLite crate.
    pub async fn allocate_slot(&self) -> Result<i32, String> {
        let store = self
            .db
            .create_device()
            .await
            .map_err(|e| format!("gagal mengalokasikan slot device whatsapp: {e}"))?;
        Ok(store.device_id())
    }

    /// Lepas slot device (dipanggil saat akun dihapus).
    pub async fn release_slot(&self, slot: i32) {
        let exists = self.db.device_exists(slot).await.unwrap_or(false);
        if exists {
            if let Err(e) = self.db.remove_device(slot).await {
                warn!("Gagal menghapus slot device whatsapp {slot}: {e}");
            }
        }
    }

    /// Hapus data slot lalu buat ulang (untuk restart/pairing ulang).
    pub async fn reset_slot(&self, slot: i32) -> Result<(), String> {
        let exists = self
            .db
            .device_exists(slot)
            .await
            .map_err(|e| format!("gagal memeriksa slot device whatsapp: {e}"))?;
        if exists {
            self.db
                .reset_device(slot)
                .await
                .map_err(|e| format!("gagal mereset slot device whatsapp {slot}: {e}"))?;
        } else {
            self.db
                .provision_device(slot)
                .await
                .map_err(|e| format!("gagal menyiapkan slot device whatsapp {slot}: {e}"))?;
        }
        Ok(())
    }

    /// Apakah worker sesi saat ini berjalan.
    pub async fn is_running(&self, session_id: i32) -> bool {
        self.sessions.read().await.contains_key(&session_id)
    }

    /// Client bila sesi sudah login & siap mengirim.
    pub async fn client_if_ready(&self, session_id: i32) -> Option<Arc<Client>> {
        let sessions = self.sessions.read().await;
        sessions
            .get(&session_id)
            .and_then(|rt| rt.client.get())
            .filter(|client| client.is_logged_in())
            .cloned()
    }

    /// Pastikan slot device untuk sesi ini ada di SQLite crate.
    async fn ensure_device(&self, slot: i32) -> Result<SqliteStore, String> {
        let exists = self
            .db
            .device_exists(slot)
            .await
            .map_err(|e| format!("gagal memeriksa slot device whatsapp: {e}"))?;
        if exists {
            return Ok(self.db.store(slot));
        }
        self.db
            .provision_device(slot)
            .await
            .map_err(|e| format!("gagal menyiapkan slot device whatsapp {slot}: {e}"))
    }

    /// Mulai (atau lanjutkan) worker untuk satu sesi.
    ///
    /// Idempoten: bila worker sudah hidup, langsung kembali `Ok(false)`
    /// (tidak membuat koneksi kedua).
    pub async fn start(self: &Arc<Self>, session_id: i32, slot: i32) -> Result<bool, String> {
        let _guard = self.lifecycle.lock().await;
        if self.sessions.read().await.contains_key(&session_id) {
            return Ok(false);
        }

        let store = self.ensure_device(slot).await?;
        self.set_status(session_id, SessionStatus::Initializing, None);

        let runtime = Arc::new(SessionRuntime::new());
        self.sessions
            .write()
            .await
            .insert(session_id, runtime.clone());

        let builder = Self::build_bot(self, session_id, Arc::new(store))?;
        let bot = builder
            .build()
            .await
            .map_err(|e| format!("gagal membangun bot whatsapp: {e}"))?;
        let handle = bot.spawn();

        // Simpan client & handle. Urutan penting: client harus terpasang
        // sebelum `Bot::run` menyelesaikan login, agar `client_if_ready`
        // langsung melihatnya.
        let _ = runtime.client.set(handle.client());
        *runtime.handle.lock().await = Some(handle);

        // Task pemantau: tunggu sinyal stop dari manager atau berhenti sendiri.
        let manager = self.clone();
        let mut stop_rx = runtime
            .stop_rx
            .lock()
            .await
            .take()
            .ok_or_else(|| "stop channel sesi whatsapp tidak tersedia".to_string())?;

        tokio::spawn(async move {
            let Some(handle) = runtime.handle.lock().await.take() else {
                return;
            };
            let mut handle = Box::pin(handle);
            let client = runtime.client.get().cloned();

            tokio::select! {
                _ = stop_rx.recv() => {
                    // Graceful: minta client menutup koneksi & mem-flush state,
                    // lalu tunggu task bot benar-benar selesai.
                    if let Some(client) = client {
                        let _ = client.shutdown().await;
                    }
                    let outcome = handle.await;
                    info!("Worker sesi {} dihentikan: {:?}", session_id, outcome);
                }
                outcome = &mut handle => {
                    info!("Worker sesi {} berhenti sendiri: {:?}", session_id, outcome);
                }
            }

            manager.sessions.write().await.remove(&session_id);
            manager.set_status(session_id, SessionStatus::Disconnected, None);
            info!("Runtime sesi {} dilepas", session_id);
        });

        Ok(true)
    }

    /// Bangun builder `Bot` dengan handler event.
    ///
    /// `Bot::builder()` belum lengkap sampai `.on_event()` dipanggil, jadi
    /// `skip_history_sync` dipasang setelahnya dan fungsi ini mengembalikan
    /// builder lengkap yang siap `.spawn()`.
    fn build_bot(
        manager: &Arc<Self>,
        session_id: i32,
        backend: Arc<dyn whatsapp_rust::store::traits::Backend>,
    ) -> Result<BotBuilder<Provided, Provided, Provided, Provided>, String> {
        let qr_manager = manager.clone();
        let event_manager = manager.clone();
        let connected_manager = manager.clone();

        let bot = Bot::builder()
            .with_backend_arc(backend)
            .on_qr_code(move |code, timeout| {
                let manager = qr_manager.clone();
                async move {
                    manager.on_qr(session_id, code, timeout.as_secs()).await;
                }
            })
            .on_connected(move |client| {
                let manager = connected_manager.clone();
                async move {
                    manager.on_connected(session_id, client).await;
                }
            })
            .on_event(move |event, _client| {
                let manager = event_manager.clone();
                async move {
                    match &*event {
                        Event::PairSuccess(success) => {
                            manager.on_pair_success(session_id, &success.id);
                        }
                        Event::PairError(err) => {
                            manager.on_failure(session_id, &err.error);
                        }
                        Event::Disconnected(_) => manager.on_disconnected(session_id),
                        Event::ConnectFailure(failure) => {
                            manager.set_status(
                                session_id,
                                SessionStatus::Reconnecting,
                                Some(format!("connect failure: {:?}", failure.reason)),
                            );
                        }
                        Event::LoggedOut(_) => manager.on_logged_out(session_id),
                        Event::StreamReplaced(_) => {
                            manager.on_failure(session_id, "session replaced by another device");
                        }
                        Event::ClientOutdated(_) => {
                            manager.on_failure(session_id, "client version outdated");
                        }
                        Event::QrScannedWithoutMultidevice(_) => {
                            manager.on_failure(session_id, "device does not support multi-device");
                        }
                        Event::Messages(batch) => {
                            // Bot order hanya bereaksi pada chat pribadi yang
                            // dikirim pelanggan dan berisi perintah `#...`.
                            // Pesan dalam satu batch diproses berurutan agar
                            // `#order` tidak balapan dengan `#ya`.
                            let manager = manager.clone();
                            let mut pending = Vec::new();
                            for message in batch.messages.iter() {
                                let info = message.info.clone();
                                if info.source.is_from_me || info.source.is_group {
                                    continue;
                                }
                                let Some(text) = extract_inbound_text(&message.message)
                                else {
                                    continue;
                                };
                                pending.push((
                                    info.source.chat.clone(),
                                    info.push_name.to_string(),
                                    text,
                                ));
                            }
                            if !pending.is_empty() {
                                tokio::spawn(async move {
                                    for (chat, push_name, text) in pending {
                                        crate::services::whatsapp_order_service::WhatsAppOrderService::handle_incoming(
                                            manager.clone(),
                                            session_id,
                                            chat,
                                            push_name,
                                            text,
                                        )
                                        .await;
                                    }
                                });
                            }
                        }
                        _ => {}
                    }
                }
            });

        Ok(if *wa_config::WHATSAPP_SKIP_HISTORY_SYNC {
            bot.skip_history_sync()
        } else {
            bot
        })
    }

    /// QR baru diterbitkan: status menunggu scan + kirim ke WebSocket.
    async fn on_qr(&self, session_id: i32, code: String, timeout_secs: u64) {
        self.set_status(session_id, SessionStatus::WaitingForQr, None);
        let runtime = {
            let sessions = self.sessions.read().await;
            sessions.get(&session_id).cloned()
        };
        if let Some(runtime) = runtime {
            *runtime.last_qr.lock().await = Some((code.clone(), timeout_secs));
        }
        self.broadcast(
            session_id,
            WhatsAppWsEvent::Qr {
                session_id,
                code,
                timeout_secs,
            },
        );
    }

    /// QR terakhir yang masih berlaku untuk sesi ini (untuk klien WS baru).
    pub async fn last_qr(&self, session_id: i32) -> Option<(String, u64)> {
        let runtime = {
            let sessions = self.sessions.read().await;
            sessions.get(&session_id).cloned()?
        };
        let guard = runtime.last_qr.lock().await;
        guard.clone()
    }

    /// Login selesai: simpan nomor/profil, lalu tandai terhubung.
    async fn on_connected(&self, session_id: i32, client: Arc<Client>) {
        let phone = client.pn().map(|jid| jid.user_base().to_string());
        let push_name = {
            let name = client.push_name();
            let trimmed = name.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };

        if let Some(phone) = phone {
            let _ = self.status_tx.send(StatusUpdate::Linked {
                session_id,
                phone_number: phone,
                push_name,
            });
        }

        self.set_status(session_id, SessionStatus::Connected, None);
    }

    /// Pairing sukses (event bisa datang sebelum `Connected`): simpan nomor.
    fn on_pair_success(&self, session_id: i32, jid: &Jid) {
        let _ = self.status_tx.send(StatusUpdate::Linked {
            session_id,
            phone_number: jid.user_base().to_string(),
            push_name: None,
        });
    }

    /// Koneksi putus (jaringan/server). Worker tetap hidup dan reconnects
    /// sendiri, jadi status menjadi `RECONNECTING`.
    fn on_disconnected(&self, session_id: i32) {
        self.set_status(session_id, SessionStatus::Reconnecting, None);
    }

    /// Sesi dicabut dari HP: kredensial tidak lagi valid.
    fn on_logged_out(&self, session_id: i32) {
        let _ = self.status_tx.send(StatusUpdate::Unlinked { session_id });
        self.set_status(session_id, SessionStatus::LoggedOut, None);
    }

    /// Kegagalan yang butuh perhatian admin.
    fn on_failure(&self, session_id: i32, message: &str) {
        self.set_status(session_id, SessionStatus::Error, Some(message.to_string()));
    }

    /// Tulis status ke DB (async task) dan siarkan ke WebSocket.
    pub fn set_status(&self, session_id: i32, status: SessionStatus, error: Option<String>) {
        let _ = self.status_tx.send(StatusUpdate::Set {
            session_id,
            status,
            error: error.clone(),
        });
        self.broadcast(
            session_id,
            WhatsAppWsEvent::Status {
                session_id,
                status: status.as_str().to_string(),
                error,
            },
        );
    }

    fn broadcast(&self, session_id: i32, event: WhatsAppWsEvent) {
        // `try_read` supaya handler event tidak bisa deadlock dengan writer
        // registry; bila registry sedang dikunci, event dilewati.
        if let Ok(guard) = self.sessions.try_read() {
            if let Some(rt) = guard.get(&session_id) {
                let _ = rt.events.send(event);
            }
        }
    }

    /// Berlangganan event realtime satu sesi.
    ///
    /// Bila worker belum berjalan, mengembalikan receiver yang tidak akan
    /// menerima apa pun (endpoint WS tetap bisa mengirim snapshot terakhir).
    pub async fn subscribe(&self, session_id: i32) -> Option<broadcast::Receiver<WhatsAppWsEvent>> {
        let sessions = self.sessions.read().await;
        sessions.get(&session_id).map(|rt| rt.events.subscribe())
    }

    /// Minta stop graceful (shutdown client). Idempoten.
    pub async fn stop(&self, session_id: i32) -> bool {
        let runtime = {
            let sessions = self.sessions.read().await;
            sessions.get(&session_id).cloned()
        };
        match runtime {
            Some(runtime) => {
                let _ = runtime.stop_tx.send(());
                true
            }
            None => false,
        }
    }

    /// Logout: berhenti, hapus data slot, tandai `LOGGED_OUT`.
    ///
    /// Setelah ini akun harus dipasangkan ulang lewat QR.
    pub async fn logout(&self, session_id: i32, slot: i32) -> Result<(), String> {
        self.stop(session_id).await;
        for _ in 0..50 {
            if !self.is_running(session_id).await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        self.release_slot(slot).await;

        let _ = self.status_tx.send(StatusUpdate::Unlinked { session_id });
        self.set_status(session_id, SessionStatus::LoggedOut, None);
        Ok(())
    }

    /// Hentikan semua sesi (dipanggil saat shutdown server).
    pub async fn shutdown_all(&self) {
        let ids: Vec<i32> = self.sessions.read().await.keys().copied().collect();
        for id in ids {
            let _ = self.stop(id).await;
        }
        // Tunggu singkat agar penyimpanan kredensial selesai di-flush.
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Penulis status async ke PostgreSQL (coalescing per sesi).
struct StatusWriter {
    pg: DatabaseConnection,
    rx: mpsc::UnboundedReceiver<StatusUpdate>,
}

impl StatusWriter {
    async fn run(mut self) {
        while let Some(first) = self.rx.recv().await {
            tokio::time::sleep(STATUS_FLUSH_DELAY).await;
            let mut pending: HashMap<i32, StatusUpdate> = HashMap::new();
            Self::merge(&mut pending, first);
            while let Ok(next) = self.rx.try_recv() {
                Self::merge(&mut pending, next);
            }

            for update in pending.into_values() {
                if let Err(e) = self.apply(update).await {
                    warn!("Gagal menyimpan status whatsapp: {e}");
                }
            }
        }
    }

    fn merge(pending: &mut HashMap<i32, StatusUpdate>, update: StatusUpdate) {
        let key = update.session_id();
        match pending.get(&key) {
            Some(existing) if existing.priority() > update.priority() => {}
            _ => {
                pending.insert(key, update);
            }
        }
    }

    async fn apply(&self, update: StatusUpdate) -> Result<(), String> {
        match update {
            StatusUpdate::Set {
                session_id,
                status,
                error,
            } => {
                let now = Utc::now().fixed_offset();
                let mut active = entity::whatsapp_sessions::ActiveModel {
                    id: sea_orm::ActiveValue::Unchanged(session_id),
                    status: sea_orm::Set(status.as_str().to_string()),
                    updated_at: sea_orm::Set(now),
                    ..Default::default()
                };
                if let Some(err) = error {
                    active.last_error = sea_orm::Set(Some(truncate(&err, 32)));
                }
                if status == SessionStatus::Connected {
                    active.last_connected_at = sea_orm::Set(Some(now));
                    active.last_error = sea_orm::Set(None);
                }
                if matches!(
                    status,
                    SessionStatus::Disconnected | SessionStatus::LoggedOut
                ) {
                    active.last_disconnected_at = sea_orm::Set(Some(now));
                }

                active.update(&self.pg).await.map_err(|e| e.to_string())?;
                Ok(())
            }
            StatusUpdate::Linked {
                session_id,
                phone_number,
                push_name,
            } => {
                let active = entity::whatsapp_sessions::ActiveModel {
                    id: sea_orm::ActiveValue::Unchanged(session_id),
                    phone_number: sea_orm::Set(Some(phone_number)),
                    push_name: sea_orm::Set(push_name),
                    updated_at: sea_orm::Set(Utc::now().fixed_offset()),
                    ..Default::default()
                };
                active.update(&self.pg).await.map_err(|e| e.to_string())?;
                Ok(())
            }
            StatusUpdate::Unlinked { session_id } => {
                let active = entity::whatsapp_sessions::ActiveModel {
                    id: sea_orm::ActiveValue::Unchanged(session_id),
                    phone_number: sea_orm::Set(None),
                    push_name: sea_orm::Set(None),
                    updated_at: sea_orm::Set(Utc::now().fixed_offset()),
                    ..Default::default()
                };
                active.update(&self.pg).await.map_err(|e| e.to_string())?;
                Ok(())
            }
        }
    }
}

/// Potong teks agar muat di kolom pendek (`last_error` 32 char).
pub(crate) fn truncate(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

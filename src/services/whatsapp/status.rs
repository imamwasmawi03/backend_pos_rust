//! Status sesi WhatsApp yang dipakai API dan event handler.
//!
//! Status ini adalah representasi **aplikasi** (bukan tipe internal crate) dan
//! yang disimpan pada `whatsapp_sessions.status`.

/// Status siklus hidup satu sesi WhatsApp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStatus {
    /// Baris dibuat, worker belum mulai.
    Created,
    /// Worker dibangun / sedang membuka penyimpanan.
    Initializing,
    /// Menunggu QR discan.
    WaitingForQr,
    /// Socket terbuka, handshake/login berjalan.
    Connecting,
    /// Login selesai dan siap mengirim pesan.
    Connected,
    /// Terputus (manual atau jaringan).
    Disconnected,
    /// Backoff menuju percobaan sambung ulang.
    Reconnecting,
    /// Sesi dicabut (logout / device removed).
    LoggedOut,
    /// Error terminal yang butuh interaksi admin.
    Error,
}

impl SessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            SessionStatus::Created => "CREATED",
            SessionStatus::Initializing => "INITIALIZING",
            SessionStatus::WaitingForQr => "WAITING_FOR_QR",
            SessionStatus::Connecting => "CONNECTING",
            SessionStatus::Connected => "CONNECTED",
            SessionStatus::Disconnected => "DISCONNECTED",
            SessionStatus::Reconnecting => "RECONNECTING",
            SessionStatus::LoggedOut => "LOGGED_OUT",
            SessionStatus::Error => "ERROR",
        }
    }

    /// Parse status dari DB; nilai tak dikenal dianggap `Created` agar data
    /// lama/rusak tidak membuat endpoint gagal.
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "INITIALIZING" => SessionStatus::Initializing,
            "WAITING_FOR_QR" => SessionStatus::WaitingForQr,
            "CONNECTING" => SessionStatus::Connecting,
            "CONNECTED" => SessionStatus::Connected,
            "DISCONNECTED" => SessionStatus::Disconnected,
            "RECONNECTING" => SessionStatus::Reconnecting,
            "LOGGED_OUT" => SessionStatus::LoggedOut,
            "ERROR" => SessionStatus::Error,
            _ => SessionStatus::Created,
        }
    }
}

impl std::fmt::Display for SessionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

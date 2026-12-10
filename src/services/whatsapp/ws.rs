//! Endpoint WebSocket untuk QR dan status sesi WhatsApp realtime.
//!
//! Klien melihat status akun lewat REST, lalu berlangganan WebSocket untuk
//! menerima QR baru. Otorisasi tetap lewat scope tenant: sesi hanya boleh
//! diakses bila tokonya dalam lingkup user.

use std::sync::Arc;

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
};
use futures::{SinkExt, StreamExt};
use sea_orm::EntityTrait;

use crate::auth::AuthUser;
use crate::dtos::dto_app_state::AppState;
use crate::services::scope::ensure_store_allowed;
use crate::services::whatsapp::manager::{WhatsAppManager, WhatsAppWsEvent};

/// Kirim snapshot awal supaya UI langsung tahu status meski QR belum keluar.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WsMessage {
    Ready {
        session_id: i32,
        status: String,
        phone_number: Option<String>,
    },
    Qr {
        session_id: i32,
        code: String,
        timeout_secs: u64,
    },
    Status {
        session_id: i32,
        status: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Error {
        message: String,
    },
}

impl From<WhatsAppWsEvent> for WsMessage {
    fn from(event: WhatsAppWsEvent) -> Self {
        match event {
            WhatsAppWsEvent::Qr {
                session_id,
                code,
                timeout_secs,
            } => WsMessage::Qr {
                session_id,
                code,
                timeout_secs,
            },
            WhatsAppWsEvent::Status {
                session_id,
                status,
                error,
            } => WsMessage::Status {
                session_id,
                status,
                error,
            },
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/web/whatsapp/sessions/{session_id}/ws",
    params(("session_id" = i32, Path, description = "ID akun WhatsApp")),
    security(("bearer_auth" = [])),
    responses(
        (status = 101, description = "WebSocket terbuka (QR/status realtime)"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Forbidden"),
        (status = 404, description = "Not found"),
    ),
    tag = "WhatsApp",
)]
pub async fn session_ws(
    user: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<i32>,
    upgrade: WebSocketUpgrade,
) -> Response {
    // Validasi tenant sebelum upgrade.
    let session = match entity::whatsapp_sessions::Entity::find_by_id(session_id)
        .one(&state.db)
        .await
    {
        Ok(Some(session)) => session,
        Ok(None) => return (StatusCode::NOT_FOUND, "WhatsApp account not found").into_response(),
        Err(e) => {
            tracing::error!("WS lookup whatsapp session failed: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load WhatsApp account",
            )
                .into_response();
        }
    };

    if let Err(_denied) = ensure_store_allowed(&state.db, &user, session.store_id).await {
        return (StatusCode::FORBIDDEN, "Forbidden").into_response();
    }

    let manager = state.whatsapp.get().cloned();
    upgrade.on_upgrade(move |socket| async move {
        handle_socket(
            socket,
            manager,
            session.id,
            session.status,
            session.phone_number,
        )
        .await;
    })
}

async fn handle_socket(
    socket: WebSocket,
    manager: Option<Arc<WhatsAppManager>>,
    session_id: i32,
    status: String,
    phone_number: Option<String>,
) {
    let (mut sender, mut receiver) = socket.split();

    // Snapshot awal.
    let ready = WsMessage::Ready {
        session_id,
        status,
        phone_number,
    };
    if let Ok(text) = serde_json::to_string(&ready) {
        if sender.send(Message::Text(text.into())).await.is_err() {
            return;
        }
    }

    let Some(manager) = manager else {
        let _ = send_error(&mut sender, "WhatsApp integration is not available").await;
        return;
    };

    let Some(mut events) = manager.subscribe(session_id).await else {
        let _ = send_error(
            &mut sender,
            "Session worker is not running; call connect first",
        )
        .await;
        return;
    };

    // Kirim QR terakhir (bila ada) supaya klien yang terlambat tetap bisa scan.
    if let Some((code, timeout_secs)) = manager.last_qr(session_id).await {
        let payload = WsMessage::Qr {
            session_id,
            code,
            timeout_secs,
        };
        if let Ok(text) = serde_json::to_string(&payload) {
            if sender.send(Message::Text(text.into())).await.is_err() {
                return;
            }
        }
    }

    loop {
        tokio::select! {
            incoming = receiver.next() => {
                match incoming {
                    // Klien menutup / ping ditangani protokol.
                    None | Some(Ok(Message::Close(_))) => break,
                    Some(Err(_)) => break,
                    Some(Ok(Message::Ping(payload))) => {
                        if sender.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) | Some(Ok(Message::Text(_))) | Some(Ok(Message::Binary(_))) => {}
                }
            }
            event = events.recv() => {
                match event {
                    Ok(event) => {
                        let payload = WsMessage::from(event);
                        match serde_json::to_string(&payload) {
                            Ok(text) => {
                                if sender.send(Message::Text(text.into())).await.is_err() {
                                    break;
                                }
                            }
                            Err(_) => continue,
                        }
                    }
                    // Tertinggal event: beri tahu klien untuk muat ulang status.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        tracing::warn!(
                            "WS whatsapp sesi {session_id} tertinggal {skipped} event"
                        );
                        let _ = send_error(&mut sender, "Event backlog; refresh status").await;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

async fn send_error<S>(sender: &mut S, message: &str) -> Result<(), S::Error>
where
    S: futures::Sink<Message> + Unpin,
{
    let payload = WsMessage::Error {
        message: message.to_string(),
    };
    let text = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    sender.send(Message::Text(text.into())).await
}

//! Antrean pengiriman pesan WhatsApp.
//!
//! Dua backend tersedia:
//! - **RabbitMQ** (`RABBITMQ_ENABLED=true`): queue durable `pos.whatsapp.messaging`.
//! - **In-process** (fallback): `tokio::sync::mpsc` dengan worker Tokio.
//!
//! Backend dipilih sekali saat startup. Bila RabbitMQ gagal dihubungi, server
//! tetap berjalan memakai antrean in-process dan mencatat warning.
//!
//! Job bersifat *at-least-once*. Setiap consumer mengklaim baris penerima
//! (`PENDING -> QUEUED`) secara atomik sebelum mengirim sehingga duplikat dari
//! broker tidak menyebabkan pesan terkirim dua kali.

pub mod memory;
pub mod rabbit;

use std::sync::Arc;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::config::messaging as cfg;
use crate::services::whatsapp::WhatsAppManager;
use sea_orm::DatabaseConnection;

/// Pekerjaan pengiriman satu pesan WhatsApp.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagingJob {
    pub store_id: i32,
    pub session_id: Option<i32>,
    pub customer_id: Option<i32>,
    /// Nomor tujuan yang sudah dinormalisasi (digit, tanpa `+`).
    pub phone_number: String,
    /// BROADCAST | CAMPAIGN | REMINDER
    pub message_type: String,
    /// Isi pesan final (placeholder sudah dirender).
    pub content: String,
    pub broadcast_recipient_id: Option<i32>,
    pub campaign_recipient_id: Option<i32>,
    pub reminder_id: Option<i32>,
    pub created_by: Option<i32>,
}

/// Publisher antrean yang bisa dipakai dari handler/service.
#[derive(Clone)]
pub enum QueuePublisher {
    Rabbit(Arc<rabbit::RabbitQueue>),
    Memory(Arc<memory::MemoryQueue>),
}

impl QueuePublisher {
    pub async fn publish(&self, job: &MessagingJob) -> Result<(), String> {
        match self {
            QueuePublisher::Rabbit(queue) => queue.publish(job).await,
            QueuePublisher::Memory(queue) => queue.publish(job).await,
        }
    }

    pub fn backend(&self) -> &'static str {
        match self {
            QueuePublisher::Rabbit(_) => "rabbitmq",
            QueuePublisher::Memory(_) => "in-process",
        }
    }
}

/// Runtime antrean yang hidup selama proses server.
pub struct QueueRuntime {
    publisher: QueuePublisher,
}

impl QueueRuntime {
    /// Pilih backend, nyalakan consumer + scheduler.
    pub async fn start(
        db: DatabaseConnection,
        whatsapp: Arc<OnceLock<Arc<WhatsAppManager>>>,
    ) -> Self {
        if *cfg::RABBITMQ_ENABLED {
            match rabbit::connect().await {
                Ok((queue, consumer)) => {
                    let publisher = QueuePublisher::Rabbit(Arc::new(queue));
                    tracing::info!(
                        queue = %cfg::RABBITMQ_QUEUE.as_str(),
                        "Antrean WhatsApp memakai RabbitMQ"
                    );
                    tokio::spawn(rabbit::run_consumer(consumer, db.clone(), whatsapp));
                    spawn_scheduler(db, publisher.clone());
                    return Self { publisher };
                }
                Err(error) => {
                    tracing::warn!("RabbitMQ tidak tersedia ({error}); memakai antrean in-process");
                }
            }
        }

        let (queue, receiver) = memory::channel();
        let publisher = QueuePublisher::Memory(Arc::new(queue));
        tracing::info!("Antrean WhatsApp memakai in-process fallback");
        for _ in 0..2 {
            tokio::spawn(memory::run_worker(
                receiver.clone(),
                db.clone(),
                whatsapp.clone(),
            ));
        }
        spawn_scheduler(db, publisher.clone());
        Self { publisher }
    }

    pub fn publisher(&self) -> QueuePublisher {
        self.publisher.clone()
    }
}

/// Jalankan scheduler reminder, broadcast, dan campaign terjadwal.
fn spawn_scheduler(db: DatabaseConnection, publisher: QueuePublisher) {
    tokio::spawn(async move {
        let interval =
            std::time::Duration::from_secs((*cfg::MESSAGING_SCHEDULER_INTERVAL_SECS).max(5));
        loop {
            if let Err(error) =
                crate::services::whatsapp_messaging_service::run_scheduler_tick(&db, &publisher)
                    .await
            {
                tracing::warn!("Scheduler WhatsApp gagal: {error}");
            }
            tokio::time::sleep(interval).await;
        }
    });
}

/// Saluran in-process dipakai oleh `memory.rs`.
pub(crate) fn memory_channel() -> (mpsc::Sender<MessagingJob>, mpsc::Receiver<MessagingJob>) {
    mpsc::channel(4096)
}

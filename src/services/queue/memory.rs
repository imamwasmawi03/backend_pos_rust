//! Backend antrean in-process (fallback bila RabbitMQ tidak tersedia).

use std::sync::Arc;

use tokio::sync::{mpsc, Mutex};

use super::{memory_channel, MessagingJob};

pub struct MemoryQueue {
    sender: mpsc::Sender<MessagingJob>,
}

pub type SharedReceiver = Arc<Mutex<mpsc::Receiver<MessagingJob>>>;

/// Buat publisher + receiver bersama untuk beberapa worker.
pub fn channel() -> (MemoryQueue, SharedReceiver) {
    let (sender, receiver) = memory_channel();
    (MemoryQueue { sender }, Arc::new(Mutex::new(receiver)))
}

impl MemoryQueue {
    pub async fn publish(&self, job: &MessagingJob) -> Result<(), String> {
        self.sender
            .send(job.clone())
            .await
            .map_err(|_| "in-process queue is closed".to_string())
    }
}

/// Worker: ambil job (singkat, sambil memegang lock) lalu proses di luar lock
/// agar beberapa worker bisa mengirim paralel.
pub async fn run_worker(
    receiver: SharedReceiver,
    db: sea_orm::DatabaseConnection,
    whatsapp: Arc<std::sync::OnceLock<Arc<crate::services::whatsapp::WhatsAppManager>>>,
) {
    loop {
        let job = {
            let mut guard = receiver.lock().await;
            guard.recv().await
        };
        let Some(job) = job else {
            break;
        };
        if let Err(error) =
            crate::services::whatsapp::dispatch::process_job(&db, &whatsapp, job).await
        {
            tracing::warn!("Job WhatsApp gagal diproses: {error}");
        }
    }
}

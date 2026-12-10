//! Backend antrean RabbitMQ (lapin).
//!
//! Queue bersifat durable. Bila RabbitMQ tidak dapat dihubungi saat startup,
//! `connect` mengembalikan error dan `QueueRuntime` memakai fallback in-process.

use std::sync::Arc;

use futures::StreamExt;
use lapin::{
    options::{
        BasicAckOptions, BasicConsumeOptions, BasicPublishOptions, BasicQosOptions,
        QueueDeclareOptions,
    },
    types::FieldTable,
    BasicProperties, Channel, Connection, ConnectionProperties, Consumer,
};

use crate::config::messaging as cfg;
use crate::services::whatsapp::WhatsAppManager;

use super::MessagingJob;

pub struct RabbitQueue {
    channel: Channel,
    queue: String,
}

impl RabbitQueue {
    pub async fn publish(&self, job: &MessagingJob) -> Result<(), String> {
        let payload = serde_json::to_vec(job).map_err(|e| e.to_string())?;
        self.channel
            .basic_publish(
                "".into(),
                self.queue.clone().into(),
                BasicPublishOptions::default(),
                &payload,
                BasicProperties::default().with_delivery_mode(2),
            )
            .await
            .map_err(|e| format!("rabbitmq publish: {e}"))?;
        Ok(())
    }
}

/// Hubungkan ke RabbitMQ, deklarasikan queue, lalu buat consumer.
pub async fn connect() -> Result<(RabbitQueue, Consumer), String> {
    let connection = Connection::connect(&cfg::RABBITMQ_URL, ConnectionProperties::default())
        .await
        .map_err(|e| format!("rabbitmq connect: {e}"))?;
    let channel = connection
        .create_channel()
        .await
        .map_err(|e| format!("rabbitmq channel: {e}"))?;

    channel
        .queue_declare(
            cfg::RABBITMQ_QUEUE.clone().into(),
            QueueDeclareOptions::durable(),
            FieldTable::default(),
        )
        .await
        .map_err(|e| format!("rabbitmq queue_declare: {e}"))?;

    channel
        .basic_qos((*cfg::RABBITMQ_PREFETCH).max(1), BasicQosOptions::default())
        .await
        .map_err(|e| format!("rabbitmq basic_qos: {e}"))?;

    let consumer = channel
        .basic_consume(
            cfg::RABBITMQ_QUEUE.clone().into(),
            "pos-whatsapp-messaging".into(),
            BasicConsumeOptions::default(),
            FieldTable::default(),
        )
        .await
        .map_err(|e| format!("rabbitmq basic_consume: {e}"))?;

    Ok((
        RabbitQueue {
            channel,
            queue: cfg::RABBITMQ_QUEUE.clone(),
        },
        consumer,
    ))
}

/// Konsumsi job dari RabbitMQ. Pesan yang gagal di-deserialize di-ack agar
/// tidak menjadi poison message; kegagalan pengiriman tetap tercatat di DB.
pub async fn run_consumer(
    mut consumer: Consumer,
    db: sea_orm::DatabaseConnection,
    whatsapp: Arc<std::sync::OnceLock<Arc<WhatsAppManager>>>,
) {
    while let Some(item) = consumer.next().await {
        let delivery = match item {
            Ok(delivery) => delivery,
            Err(error) => {
                tracing::warn!("RabbitMQ consumer error: {error}");
                break;
            }
        };

        match serde_json::from_slice::<MessagingJob>(&delivery.data) {
            Ok(job) => {
                if let Err(error) =
                    crate::services::whatsapp::dispatch::process_job(&db, &whatsapp, job).await
                {
                    tracing::warn!("Job WhatsApp gagal diproses: {error}");
                }
            }
            Err(error) => {
                tracing::warn!("Job WhatsApp tidak valid, dibuang: {error}");
            }
        }

        if let Err(error) = delivery.ack(BasicAckOptions::default()).await {
            tracing::warn!("RabbitMQ ack gagal: {error}");
            break;
        }
    }
}

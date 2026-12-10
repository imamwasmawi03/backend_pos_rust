use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{fmt, EnvFilter, Registry};

use crate::config::constants::DISCORD_LOGGING;
use crate::config::discord::DiscordLayer;

/// Initialise file + Discord logging.
///
/// The returned guard MUST be kept alive for the whole lifetime of the
/// program (store it in `main`), otherwise log lines stop being written.
pub fn init_logging() -> WorkerGuard {
    let file_appender = rolling::daily("src/storage/logs", "app.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let discord_logging = DISCORD_LOGGING.clone();
    let discord_layer = DiscordLayer::new(&discord_logging);

    let subscriber = Registry::default()
        .with(
            fmt::Layer::default()
                .with_writer(non_blocking)
                .with_filter(EnvFilter::from_default_env()),
        )
        .with(discord_layer);

    tracing::subscriber::set_global_default(subscriber).expect("Failed to set subscriber");

    guard
}

use std::error::Error;
use std::net::SocketAddr;

mod auth;
mod config;
mod dtos;
mod handlers;
mod helpers;
mod middlewares;
mod redis;
mod repositories;
mod routes;
mod services;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("Failed to install crypto provider");
    dotenv::dotenv().ok();
    // Keep the guard alive, otherwise file logging stops.
    let _log_guard = config::logging::init_logging();

    // Secret JWT dibaca terpusat di `config::constants::TOKEN` (env `JWT_SECRET`).
    // Validasi lebih awal supaya server gagal start bila secret kosong.
    let _ = config::constants::TOKEN.clone();

    let db = config::database::connect_db().await?;
    let redis = config::database::connect_redis().await?;
    let models = config::models::load_models()?;

    let state = config::state::build_state(db, redis, models);

    // Integrasi WhatsApp: buka database SQLite `whatsapp-rust` sekali di awal.
    // Kegagalan di sini tidak mematikan POS; endpoint WhatsApp mengembalikan 503
    // dan fitur lain tetap berjalan.
    if *config::whatsapp::WHATSAPP_ENABLED {
        match services::whatsapp::WhatsAppManager::new(state.db.clone()).await {
            Ok(manager) => {
                let _ = state.whatsapp.set(manager.clone());
                if *config::whatsapp::WHATSAPP_AUTOSTART {
                    services::whatsapp::autostart(manager.clone()).await;
                }
            }
            Err(e) => {
                tracing::error!("WhatsApp integration disabled: {e}");
            }
        }
    }

    // Antrean broadcast/campaign/reminder. RabbitMQ dipilih bila tersedia;
    // bila tidak, backend jatuh ke in-process agar POS tetap berjalan.
    let queue =
        services::queue::QueueRuntime::start(state.db.clone(), state.whatsapp.clone()).await;
    let _ = state.messaging.set(queue.publisher());

    // Simpan manager untuk shutdown graceful (kredensial WhatsApp di-flush).
    let whatsapp_manager = state.whatsapp.get().cloned();
    let app = routes::app::build_app(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 3030));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let port = listener.local_addr()?.port();
    println!("🚀 Server running on http://localhost:{port}  (Swagger: http://localhost:{port}/swagger-ui/)");

    let serve = axum::serve(listener, app).with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    });
    serve.await?;

    if let Some(manager) = whatsapp_manager {
        manager.shutdown_all().await;
    }
    Ok(())
}

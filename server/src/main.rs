use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use vibegram_server::state::{AppState, Config};
use vibegram_server::{app, create_pool, db, handlers};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // .env подхватываем минимальным парсером, чтобы не тащить dotenv в прод-цепочку.
    load_dotenv(".env");
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cfg = Config::from_env();
    cfg.validate()
        .map_err(|e| anyhow::anyhow!("ошибка конфигурации: {e}"))?;
    if cfg.dev_show_codes {
        tracing::warn!(
            "DEV_SHOW_CODES=true: коды подтверждения возвращаются в API — не используйте в продакшене"
        );
    } else {
        tracing::warn!(
            "DEV_SHOW_CODES=false, но отправка email/SMS не встроена: коды подтверждения \
             печатаются только в лог сервера"
        );
    }
    let pool = create_pool(&cfg.database_url).await?;
    db::init_db(&pool).await?;
    let (tx, _) = broadcast::channel(1024);
    let state = AppState {
        cfg: cfg.clone(),
        pool,
        tx,
        online: Arc::new(Mutex::new(HashMap::new())),
        rate: Arc::new(Mutex::new(HashMap::new())),
    };
    handlers::warm_dummy_hash();
    let app = app(state);
    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await?;
    tracing::info!(
        "VibeGram server: http://{} (UI: http://{}/ )",
        cfg.bind_addr,
        cfg.bind_addr
    );
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;
    Ok(())
}

fn load_dotenv(path: &str) {
    if let Ok(content) = std::fs::read_to_string(path) {
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let v = v.trim().trim_matches('"').trim_matches('\'');
                if std::env::var(k.trim()).is_err() {
                    std::env::set_var(k.trim(), v);
                }
            }
        }
    }
}

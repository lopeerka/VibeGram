use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::{broadcast, Mutex};
use vibegram_core::WsEvent;

#[derive(Clone)]
pub struct Config {
    pub bind_addr: String,
    pub database_url: String,
    pub jwt_secret: String,
    pub access_ttl_secs: i64,
    pub refresh_ttl_days: i64,
    pub upload_dir: String,
    pub dev_show_codes: bool,
    pub web_ui_dir: String,
    pub smtp_host: Option<String>,
    pub smtp_port: u16,
    pub smtp_user: Option<String>,
    pub smtp_pass: Option<String>,
    pub smtp_from: Option<String>,
}
impl Config {
    pub fn from_env() -> Self {
        Self {
            bind_addr: std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".into()),
            database_url: std::env::var("DATABASE_URL")
                .unwrap_or_else(|_| "sqlite://vibegram.db?mode=rwc".into()),
            jwt_secret: std::env::var("JWT_SECRET").unwrap_or_default(),
            access_ttl_secs: std::env::var("ACCESS_TTL_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(900),
            refresh_ttl_days: std::env::var("REFRESH_TTL_DAYS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(30),
            upload_dir: std::env::var("UPLOAD_DIR").unwrap_or_else(|_| "uploads".into()),
            // Безопасный дефолт: dev_code не возвращается API, пока явно не включено.
            dev_show_codes: std::env::var("DEV_SHOW_CODES")
                .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
                .unwrap_or(false),
            web_ui_dir: std::env::var("WEB_UI_DIR").unwrap_or_else(|_| "client/web-ui".into()),
            smtp_host: std::env::var("SMTP_HOST")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            smtp_port: std::env::var("SMTP_PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(587),
            smtp_user: std::env::var("SMTP_USER")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            smtp_pass: std::env::var("SMTP_PASS")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            smtp_from: std::env::var("SMTP_FROM")
                .ok()
                .filter(|v| !v.trim().is_empty()),
        }
    }

    /// Проверки, без которых сервер не должен стартовать.
    pub fn validate(&self) -> Result<(), String> {
        let secret = self.jwt_secret.trim();
        if secret.len() < 32 {
            return Err(
                "JWT_SECRET не задан или короче 32 символов; сгенерируйте: openssl rand -hex 32"
                    .into(),
            );
        }
        let lower = secret.to_ascii_lowercase();
        if lower.contains("change-me")
            || lower.contains("dev-only")
            || lower.contains("replace-with")
            || lower.contains("placeholder")
        {
            return Err("JWT_SECRET выглядит как шаблонный — замените его на случайный".into());
        }
        if !(60..=86_400).contains(&self.access_ttl_secs) {
            return Err("ACCESS_TTL_SECS должен быть в диапазоне 60..86400".into());
        }
        if !(1..=365).contains(&self.refresh_ttl_days) {
            return Err("REFRESH_TTL_DAYS должен быть в диапазоне 1..365".into());
        }
        if self.upload_dir.trim().is_empty() || self.web_ui_dir.trim().is_empty() {
            return Err("UPLOAD_DIR и WEB_UI_DIR не могут быть пустыми".into());
        }
        if !self.database_url.starts_with("sqlite:") {
            return Err(
                "поддерживается только SQLite: DATABASE_URL=sqlite://vibegram.db?mode=rwc".into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct AppState {
    pub cfg: Config,
    pub pool: sqlx::SqlitePool,
    /// Broadcast событий; каждое соединение фильтрует и персонализирует их под себя.
    pub tx: broadcast::Sender<WsEvent>,
    /// user_id -> число активных WS-соединений (присутствие)
    pub online: Arc<Mutex<HashMap<String, usize>>>,
    /// rate-limit: ключ -> метки попыток за последнюю минуту
    pub rate: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}
impl AppState {
    pub fn emit(&self, ev: WsEvent) {
        let _ = self.tx.send(ev);
    }
    /// Проверка рейт-лимита (in-memory, для одного процесса сервера).
    pub async fn rate_ok(&self, key: &str, limit: usize) -> bool {
        let now = Instant::now();
        let mut m = self.rate.lock().await;
        if m.len() > 4096 {
            m.retain(|_, v| {
                v.retain(|t| now.duration_since(*t).as_secs() < 60);
                !v.is_empty()
            });
        }
        let v = m.entry(key.to_string()).or_default();
        v.retain(|t| now.duration_since(*t).as_secs() < 60);
        if v.len() >= limit {
            return false;
        }
        v.push(now);
        true
    }
    pub async fn set_online(&self, user_id: &str, delta: i32) -> bool {
        let mut m = self.online.lock().await;
        let e = m.entry(user_id.to_string()).or_insert(0);
        *e = (*e as i32 + delta).max(0) as usize;
        let on = *e > 0;
        if !on {
            m.remove(user_id);
        }
        on
    }
    pub async fn is_online(&self, user_id: &str) -> bool {
        self.online.lock().await.get(user_id).copied().unwrap_or(0) > 0
    }
}

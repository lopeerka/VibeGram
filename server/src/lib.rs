pub mod auth;
pub mod chats;
pub mod db;
pub mod error;
pub mod handlers;
pub mod media;
pub mod smtp;
pub mod state;
pub mod ws;

use axum::routing::{delete, get, patch, post};
use axum::Router;
use state::AppState;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;

pub fn app(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(handlers::health))
        // auth
        .route("/auth/request-code", post(handlers::request_code))
        .route("/auth/register", post(handlers::register))
        .route("/auth/login", post(handlers::login))
        .route("/auth/refresh", post(handlers::refresh))
        .route("/auth/logout", post(handlers::logout))
        .route("/auth/reset-password", post(handlers::reset_password))
        .route("/auth/me", get(handlers::me))
        .route("/users/me", patch(handlers::update_profile))
        .route(
            "/users/me/avatar",
            post(handlers::upload_avatar)
                .delete(handlers::delete_avatar)
                .layer(axum::extract::DefaultBodyLimit::max(6 * 1024 * 1024)),
        )
        .route(
            "/users/by-username/{username}",
            get(handlers::get_user_by_username),
        )
        .route("/users/{id}", get(handlers::get_user_by_id))
        .route(
            "/blocks",
            get(handlers::list_blocks).post(handlers::add_block),
        )
        .route("/blocks/{id}", delete(handlers::remove_block))
        .route("/sessions", get(handlers::list_sessions))
        .route("/sessions/{id}", delete(handlers::revoke_session))
        .route("/search", get(handlers::search))
        .route(
            "/media/upload",
            post(handlers::upload_media)
                .layer(axum::extract::DefaultBodyLimit::max(26 * 1024 * 1024)),
        )
        // chats
        .route("/chats", get(chats::list_chats).post(chats::create_chat))
        .route("/chats/dm", post(chats::create_dm))
        .route("/chats/join-by-username", post(chats::join_by_username))
        .route("/chats/join-by-token", post(chats::join_by_token))
        .route(
            "/chats/{id}",
            get(chats::get_chat_by_id).patch(chats::update_chat),
        )
        .route("/chats/{id}/join", post(chats::join_chat))
        .route(
            "/chats/{id}/members",
            get(chats::list_members).post(chats::add_member_handler),
        )
        .route(
            "/chats/{id}/members/{user_id}",
            patch(chats::update_member).delete(chats::remove_member),
        )
        .route("/chats/{id}/pin", post(chats::set_pin))
        .route("/chats/{id}/mute", post(chats::mute_chat))
        .route(
            "/chats/{id}/messages",
            get(chats::list_messages).post(chats::create_message),
        )
        .route("/chats/{id}/messages/search", get(chats::search_in_chat))
        .route("/chats/{id}/read", post(chats::mark_read))
        .route("/chats/{id}/typing", post(chats::typing))
        .route(
            "/messages/{id}",
            patch(chats::edit_message).delete(chats::delete_message),
        )
        .route("/messages/{id}/react", post(chats::react_message))
        .route("/messages/{id}/forward", post(chats::forward_message));

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let mut router = Router::new()
        .nest("/api", api)
        .route("/media/{file}", get(handlers::serve_media))
        .route("/ws", get(ws::ws_handler))
        .layer(cors)
        .with_state(state.clone());

    // Медиа раздаётся обработчиком /media/{file} (см. handlers::serve_media) —
    // здесь только статика веб-клиента, если папка существует.
    let ui_dir = std::path::Path::new(&state.cfg.web_ui_dir);
    if ui_dir.is_dir() {
        router =
            router.fallback_service(ServeDir::new(ui_dir).append_index_html_on_directories(true));
    }
    router
}

pub async fn create_pool(database_url: &str) -> Result<sqlx::SqlitePool, sqlx::Error> {
    if !database_url.starts_with("sqlite:") {
        return Err(sqlx::Error::Configuration(
            "поддерживается только SQLite: DATABASE_URL=sqlite://vibegram.db?mode=rwc".into(),
        ));
    }
    let opts: sqlx::sqlite::SqliteConnectOptions = database_url
        .parse::<sqlx::sqlite::SqliteConnectOptions>()
        .map_err(|e| sqlx::Error::Configuration(e.into()))?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .busy_timeout(std::time::Duration::from_secs(5));
    sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(opts)
        .await
}

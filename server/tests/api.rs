use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use tower::ServiceExt;
use vibegram_server::state::{AppState, Config};
use vibegram_server::{app, db};

async fn test_app() -> axum::Router {
    test_app_with_state().await.0
}

async fn test_app_with_state() -> (axum::Router, AppState) {
    let url = "sqlite::memory:".to_string();
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .expect("pool");
    db::init_db(&pool).await.expect("init");
    let (tx, _) = broadcast::channel(1024);
    let upload_dir = std::env::temp_dir().join(format!("vibegram-test-{}", uuid::Uuid::new_v4()));
    let cfg = Config {
        bind_addr: "127.0.0.1:0".into(),
        database_url: url,
        jwt_secret: "test-secret-for-integration-0123456789abcdef".into(),
        access_ttl_secs: 900,
        refresh_ttl_days: 30,
        upload_dir: upload_dir.to_string_lossy().to_string(),
        dev_show_codes: true,
        web_ui_dir: "/nonexistent-vibegram-ui".into(),
        smtp_host: None,
        smtp_port: 587,
        smtp_user: None,
        smtp_pass: None,
        smtp_from: None,
    };
    let state = AppState {
        cfg,
        pool,
        tx,
        online: Arc::new(Mutex::new(HashMap::new())),
        rate: Arc::new(Mutex::new(HashMap::new())),
    };
    (app(state.clone()), state)
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<serde_json::Value>,
) -> (axum::http::StatusCode, serde_json::Value) {
    let mut req = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let body_bytes = body.map(|b| b.to_string()).unwrap_or_default();
    let mut req = req.body(axum::body::Body::from(body_bytes)).expect("req");
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo::<SocketAddr>(SocketAddr::from(
            ([127, 0, 0, 1], 9),
        )));
    let res = app.clone().oneshot(req).await.expect("oneshot");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .expect("body");
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(serde_json::json!({}));
    (status, v)
}

async fn register_user(
    app: &axum::Router,
    email: &str,
    name: &str,
    username: &str,
) -> (String, serde_json::Value) {
    let (st, v) = call(
        app,
        "POST",
        "/api/auth/request-code",
        None,
        Some(serde_json::json!({ "target": email, "purpose": "register" })),
    )
    .await;
    assert_eq!(st, 200, "request-code: {v}");
    let code = v["dev_code"].as_str().expect("dev_code");
    let (st, v) = call(app, "POST", "/api/auth/register", None,
        Some(serde_json::json!({ "target": email, "code": code, "password": "password123", "display_name": name, "username": username }))).await;
    assert_eq!(st, 200, "register {username}: {v}");
    (v["access_token"].as_str().unwrap().to_string(), v)
}

#[tokio::test]
async fn full_flow_auth_dm_message_reaction_search() {
    let app = test_app().await;
    let (tok_a, ua) = register_user(&app, "a@example.com", "Alice", "alice_a").await;
    let (_tok_b, ub) = register_user(&app, "b@example.com", "Bob", "bob_b").await;
    let a_id = ua["user"]["id"].as_str().unwrap().to_string();
    let b_id = ub["user"]["id"].as_str().unwrap().to_string();

    // Email обязателен для регистрации; телефон — необязателен и нормализуется.
    let (st, c) = call(
        &app,
        "POST",
        "/api/auth/request-code",
        None,
        Some(serde_json::json!({ "target": "c@example.com", "purpose": "register" })),
    )
    .await;
    assert_eq!(st, 200, "email code: {c}");
    let (st, created) = call(
        &app,
        "POST",
        "/api/auth/register",
        None,
        Some(serde_json::json!({
            "target": "c@example.com", "phone": "+1 (202) 555-0100",
            "code": c["dev_code"], "password": "password123", "display_name": "Casey"
        })),
    )
    .await;
    assert_eq!(st, 200, "email + optional phone registration: {created}");
    assert_eq!(created["user"]["phone"], "+12025550100");
    let (st, phone_login) = call(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(serde_json::json!({ "identifier": "+1 (202) 555-0100", "password": "password123" })),
    )
    .await;
    assert_eq!(st, 200, "optional phone login: {phone_login}");
    let (st, _) = call(
        &app,
        "POST",
        "/api/auth/request-code",
        None,
        Some(serde_json::json!({ "target": "+12025550100", "purpose": "register" })),
    )
    .await;
    assert_eq!(st, 400, "phone-only signup is rejected");

    // Refresh-ротация атомарна: старый refresh-токен нельзя переиспользовать.
    let old_refresh = ua["refresh_token"].as_str().unwrap();
    let (st, rotated) = call(
        &app,
        "POST",
        "/api/auth/refresh",
        None,
        Some(serde_json::json!({ "refresh_token": old_refresh })),
    )
    .await;
    assert_eq!(st, 200, "refresh: {rotated}");
    let (st, _) = call(
        &app,
        "POST",
        "/api/auth/refresh",
        None,
        Some(serde_json::json!({ "refresh_token": old_refresh })),
    )
    .await;
    assert_eq!(st, 401, "old refresh token must be rejected");

    // Логин
    let (st, v) = call(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(serde_json::json!({ "identifier": "alice_a", "password": "password123" })),
    )
    .await;
    assert_eq!(st, 200, "login: {v}");

    // DM
    let (st, chat) = call(
        &app,
        "POST",
        "/api/chats/dm",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "dm", "user_id": b_id })),
    )
    .await;
    assert_eq!(st, 200, "dm: {chat}");
    let chat_id = chat["id"].as_str().unwrap().to_string();
    assert_eq!(chat["kind"], "dm");

    // Сообщение + чтение у второго (нужен его токен — логинимся)
    let (st, msg) = call(
        &app,
        "POST",
        &format!("/api/chats/{chat_id}/messages"),
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "text", "body": "привет!" })),
    )
    .await;
    assert_eq!(st, 200, "send: {msg}");
    let mid = msg["id"].as_str().unwrap().to_string();

    let (st, v) = call(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(serde_json::json!({ "identifier": "b@example.com", "password": "password123" })),
    )
    .await;
    let tok_b2 = v["access_token"].as_str().unwrap().to_string();
    let _ = st;
    let (st, list) = call(
        &app,
        "GET",
        &format!("/api/chats/{chat_id}/messages"),
        Some(&tok_b2),
        None,
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(list["messages"][0]["body"], "привет!");
    assert_eq!(list["messages"][0]["read_by_count"], 0);
    let (st, _) = call(
        &app,
        "POST",
        &format!("/api/chats/{chat_id}/read"),
        Some(&tok_b2),
        Some(serde_json::json!({ "message_id": mid })),
    )
    .await;
    assert_eq!(st, 200);
    let (_st, list2) = call(
        &app,
        "GET",
        &format!("/api/chats/{chat_id}/messages"),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(
        list2["messages"][0]["read_by_count"], 1,
        "read receipt: {list2}"
    );

    // Реакция + редактирование + поиск
    let (st, v) = call(
        &app,
        "POST",
        &format!("/api/messages/{mid}/react"),
        Some(&tok_b2),
        Some(serde_json::json!({ "emoji": "❤️" })),
    )
    .await;
    assert_eq!(st, 200, "react: {v}");
    assert_eq!(v["reactions"][0]["count"], 1);
    let (st, v) = call(
        &app,
        "PATCH",
        &format!("/api/messages/{mid}"),
        Some(&tok_a),
        Some(serde_json::json!({ "body": "привет, отредактировано" })),
    )
    .await;
    assert_eq!(st, 200, "edit: {v}");
    let (st, v) = call(&app, "GET", "/api/search?q=alice", Some(&tok_b2), None).await;
    assert_eq!(st, 200);
    assert_eq!(v["users"][0]["username"], "alice_a");

    // Группа + закрепление
    let (st, g) = call(&app, "POST", "/api/chats", Some(&tok_a),
        Some(serde_json::json!({ "kind": "group", "title": "Тестовая группа", "is_public": true, "username": "test_group_vg" }))).await;
    assert_eq!(st, 200, "group: {g}");
    let gid = g["id"].as_str().unwrap().to_string();
    let (st, gm) = call(
        &app,
        "POST",
        &format!("/api/chats/{gid}/messages"),
        Some(&tok_a),
        Some(serde_json::json!({ "body": "закреплённое" })),
    )
    .await;
    assert_eq!(st, 200);
    let gmid = gm["id"].as_str().unwrap().to_string();
    let (st, _) = call(
        &app,
        "POST",
        &format!("/api/chats/{gid}/pin"),
        Some(&tok_a),
        Some(serde_json::json!({ "message_id": gmid })),
    )
    .await;
    assert_eq!(st, 200);

    // Валидация username отклоняется на уровне профиля
    let (st, v) = call(
        &app,
        "PATCH",
        "/api/users/me",
        Some(&tok_a),
        Some(serde_json::json!({ "username": "bad" })),
    )
    .await;
    assert_eq!(st, 400, "short username must fail: {v}");

    // Непрослушанная страница без токена
    let (st, _) = call(&app, "GET", "/api/chats", None, None).await;
    assert_eq!(st, 401);
    let _ = a_id;
    let _ = b_id;
}

#[tokio::test]
async fn privacy_dm_sessions_and_invite_rules() {
    let (app, _state) = test_app_with_state().await;
    let (tok_a, ua) = register_user(&app, "a2@example.com", "Alice", "alice_two").await;
    let (tok_b, ub) = register_user(&app, "b2@example.com", "Bob", "bob_two").await;
    let (tok_c, uc) = register_user(&app, "c2@example.com", "Carol", "carol_two").await;
    let a_id = ua["user"]["id"].as_str().unwrap().to_string();
    let b_id = ub["user"]["id"].as_str().unwrap().to_string();
    let c_id = uc["user"]["id"].as_str().unwrap().to_string();

    // DM уникален для пары пользователей.
    let (st, dm1) = call(
        &app,
        "POST",
        "/api/chats/dm",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "dm", "user_id": b_id })),
    )
    .await;
    assert_eq!(st, 200, "dm1: {dm1}");
    let dm_id = dm1["id"].as_str().unwrap().to_string();
    let (st, dm2) = call(
        &app,
        "POST",
        "/api/chats/dm",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "dm", "user_id": b_id })),
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(
        dm2["id"], dm1["id"],
        "second DM with the same peer must reuse chat"
    );

    // Mute принимает {muted: bool} и сохраняется.
    let (st, m) = call(
        &app,
        "POST",
        &format!("/api/chats/{dm_id}/mute"),
        Some(&tok_a),
        Some(serde_json::json!({ "muted": true })),
    )
    .await;
    assert_eq!(st, 200, "mute: {m}");
    assert_eq!(m["muted"], true);
    let (st, d) = call(
        &app,
        "GET",
        &format!("/api/chats/{dm_id}"),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(d["muted"], true);
    let (st, m) = call(
        &app,
        "POST",
        &format!("/api/chats/{dm_id}/mute"),
        Some(&tok_a),
        Some(serde_json::json!({ "muted": false })),
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(m["muted"], false);

    // Личное удаление скрывает сообщение только у одного пользователя.
    let (st, msg) = call(
        &app,
        "POST",
        &format!("/api/chats/{dm_id}/messages"),
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "text", "body": "one" })),
    )
    .await;
    assert_eq!(st, 200, "send: {msg}");
    let m1 = msg["id"].as_str().unwrap().to_string();
    let (st, _) = call(
        &app,
        "DELETE",
        &format!("/api/messages/{m1}?scope=me"),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(st, 200);
    let (_, lb) = call(
        &app,
        "GET",
        &format!("/api/chats/{dm_id}/messages"),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(lb["messages"].as_array().unwrap().len(), 0);
    let (_, la) = call(
        &app,
        "GET",
        &format!("/api/chats/{dm_id}/messages"),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(la["messages"].as_array().unwrap().len(), 1);

    // В личном чате удалять «у всех» может только автор.
    let (st, _) = call(
        &app,
        "DELETE",
        &format!("/api/messages/{m1}?scope=all"),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(st, 403);
    let (st, _) = call(
        &app,
        "DELETE",
        &format!("/api/messages/{m1}?scope=all"),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(st, 200);

    // Блокировка запрещает писать, открывать DM и находить пользователя в поиске.
    let (st, _) = call(
        &app,
        "POST",
        "/api/blocks",
        Some(&tok_b),
        Some(serde_json::json!({ "user_id": a_id })),
    )
    .await;
    assert_eq!(st, 200);
    let (st, _) = call(
        &app,
        "POST",
        &format!("/api/chats/{dm_id}/messages"),
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "text", "body": "blocked?" })),
    )
    .await;
    assert_eq!(st, 403);
    let (st, _) = call(
        &app,
        "POST",
        "/api/chats/dm",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "dm", "user_id": b_id })),
    )
    .await;
    assert_eq!(st, 403);
    let (st, sr) = call(&app, "GET", "/api/search?q=bob_two", Some(&tok_a), None).await;
    assert_eq!(st, 200);
    assert_eq!(
        sr["users"].as_array().unwrap().len(),
        0,
        "blocked user must be hidden from search: {sr}"
    );
    let (st, _) = call(
        &app,
        "DELETE",
        &format!("/api/blocks/{a_id}"),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(st, 200);

    // Правила username для чатов.
    let (st, gpriv) = call(
        &app,
        "POST",
        "/api/chats",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "group", "title": "Private" })),
    )
    .await;
    assert_eq!(st, 200, "private group: {gpriv}");
    let gpriv_id = gpriv["id"].as_str().unwrap().to_string();
    assert!(gpriv["username"].is_null());
    let (st, _) = call(
        &app,
        "POST",
        "/api/chats",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "group", "title": "Bad", "is_public": false, "username": "private_name" })),
    )
    .await;
    assert_eq!(st, 400);
    let (st, _) = call(
        &app,
        "POST",
        "/api/chats",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "group", "title": "Bad", "is_public": true })),
    )
    .await;
    assert_eq!(st, 400);
    let (st, _) = call(
        &app,
        "POST",
        "/api/chats",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "group", "title": "Bad", "is_public": true, "username": "ab" })),
    )
    .await;
    assert_eq!(st, 400);
    let (st, pubg) = call(
        &app,
        "POST",
        "/api/chats",
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "group", "title": "Public", "is_public": true, "username": "public_group_two" })),
    )
    .await;
    assert_eq!(st, 200, "public group: {pubg}");
    let pubg_id = pubg["id"].as_str().unwrap().to_string();

    // invite_privacy соблюдается и для владельца группы.
    let (st, _) = call(
        &app,
        "PATCH",
        "/api/users/me",
        Some(&tok_c),
        Some(serde_json::json!({ "invite_privacy": "nobody" })),
    )
    .await;
    assert_eq!(st, 200);
    let (st, _) = call(
        &app,
        "POST",
        &format!("/api/chats/{gpriv_id}/members"),
        Some(&tok_a),
        Some(serde_json::json!({ "user_id": c_id })),
    )
    .await;
    assert_eq!(st, 403, "nobody forbids adding even by group owner");
    let (st, _) = call(
        &app,
        "PATCH",
        "/api/users/me",
        Some(&tok_c),
        Some(serde_json::json!({ "invite_privacy": "contacts" })),
    )
    .await;
    assert_eq!(st, 200);
    let (st, _) = call(
        &app,
        "POST",
        &format!("/api/chats/{gpriv_id}/members"),
        Some(&tok_a),
        Some(serde_json::json!({ "user_id": c_id })),
    )
    .await;
    assert_eq!(st, 403, "contacts only allows people with a shared DM");
    let (st, _) = call(
        &app,
        "PATCH",
        "/api/users/me",
        Some(&tok_c),
        Some(serde_json::json!({ "invite_privacy": "everyone" })),
    )
    .await;
    assert_eq!(st, 200);
    let (st, _) = call(
        &app,
        "POST",
        &format!("/api/chats/{gpriv_id}/members"),
        Some(&tok_a),
        Some(serde_json::json!({ "user_id": c_id })),
    )
    .await;
    assert_eq!(st, 200);

    // Закреп не раскрывается пользователю, скрывшему сообщение лично у себя.
    let (st, gm) = call(
        &app,
        "POST",
        &format!("/api/chats/{pubg_id}/messages"),
        Some(&tok_a),
        Some(serde_json::json!({ "kind": "text", "body": "pin me" })),
    )
    .await;
    assert_eq!(st, 200);
    let pmid = gm["id"].as_str().unwrap().to_string();
    let (st, _) = call(
        &app,
        "POST",
        &format!("/api/chats/{pubg_id}/pin"),
        Some(&tok_a),
        Some(serde_json::json!({ "message_id": pmid })),
    )
    .await;
    assert_eq!(st, 200);
    let (st, _) = call(
        &app,
        "POST",
        &format!("/api/chats/{pubg_id}/join"),
        Some(&tok_b),
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(st, 200);
    let (st, _) = call(
        &app,
        "DELETE",
        &format!("/api/messages/{pmid}?scope=me"),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(st, 200);
    let (st, ga) = call(
        &app,
        "GET",
        &format!("/api/chats/{pubg_id}"),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(st, 200);
    assert!(
        ga["pinned_message_id"].is_null(),
        "hidden pinned message must not leak: {ga}"
    );
    let (st, gb) = call(
        &app,
        "GET",
        &format!("/api/chats/{pubg_id}"),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(gb["pinned_message_id"], serde_json::json!(pmid));

    // Logout отзывает access-токен именно этой сессии, не затрагивая другие.
    let (st, login) = call(
        &app,
        "POST",
        "/api/auth/login",
        None,
        Some(serde_json::json!({ "identifier": "alice_two", "password": "password123" })),
    )
    .await;
    assert_eq!(st, 200, "login: {login}");
    let tok_a2 = login["access_token"].as_str().unwrap().to_string();
    let refresh2 = login["refresh_token"].as_str().unwrap().to_string();
    let (st, _) = call(&app, "GET", "/api/chats", Some(&tok_a2), None).await;
    assert_eq!(st, 200);
    let (st, _) = call(
        &app,
        "POST",
        "/api/auth/logout",
        None,
        Some(serde_json::json!({ "refresh_token": refresh2 })),
    )
    .await;
    assert_eq!(st, 200);
    let (st, _) = call(&app, "GET", "/api/chats", Some(&tok_a2), None).await;
    assert_eq!(st, 401, "access token of revoked session must fail");
    let (st, _) = call(&app, "GET", "/api/chats", Some(&tok_a), None).await;
    assert_eq!(st, 200, "other session must stay active");
}

#[tokio::test]
async fn chat_avatar_cleanup_respects_references() {
    let (app, state) = test_app_with_state().await;
    let (tok, _u) = register_user(&app, "ava@example.com", "Ava", "ava_owner").await;
    let dir = std::path::PathBuf::from(&state.cfg.upload_dir);
    tokio::fs::create_dir_all(&dir).await.expect("mkdir");
    let old = dir.join("oldavatar.png");
    tokio::fs::write(&old, b"x").await.expect("write old");

    let (st, g) = call(
        &app,
        "POST",
        "/api/chats",
        Some(&tok),
        Some(serde_json::json!({
            "kind": "group", "title": "Avatars", "is_public": true,
            "username": "avatar_group_vg", "avatar_url": "/media/oldavatar.png"
        })),
    )
    .await;
    assert_eq!(st, 200, "group: {g}");
    let gid = g["id"].as_str().unwrap().to_string();

    let new = dir.join("newavatar.png");
    tokio::fs::write(&new, b"x").await.expect("write new");
    let (st, g2) = call(
        &app,
        "PATCH",
        &format!("/api/chats/{gid}"),
        Some(&tok),
        Some(serde_json::json!({ "avatar_url": "/media/newavatar.png" })),
    )
    .await;
    assert_eq!(st, 200, "patch avatar: {g2}");
    assert!(
        !old.exists(),
        "old chat avatar must be deleted after replacement"
    );

    // Файл, на который ссылается сообщение, нельзя удалять при смене аватара.
    let (st, msg) = call(
        &app,
        "POST",
        &format!("/api/chats/{gid}/messages"),
        Some(&tok),
        Some(serde_json::json!({ "kind": "photo", "media_url": "/media/newavatar.png" })),
    )
    .await;
    assert_eq!(st, 200, "photo message: {msg}");
    let (st, _) = call(
        &app,
        "PATCH",
        &format!("/api/chats/{gid}"),
        Some(&tok),
        Some(serde_json::json!({ "avatar_url": null })),
    )
    .await;
    assert_eq!(st, 200);
    assert!(new.exists(), "media referenced by a message must be kept");
    let _ = tokio::fs::remove_dir_all(&dir).await;
}

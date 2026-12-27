use crate::auth::*;
use crate::db::*;
use crate::error::{conflict_or_internal, ApiError, ApiResult};
use crate::media::*;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{ConnectInfo, Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Response, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::OnceLock;
use vibegram_core::*;

pub async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "service": "vibegram-server", "version": env!("CARGO_PKG_VERSION") }))
}

#[derive(Deserialize)]
pub struct TargetReq {
    pub target: String,
    pub purpose: Option<String>, // register | reset
}
#[derive(Deserialize)]
pub struct RegisterReq {
    pub target: String,
    #[serde(default)]
    pub phone: Option<String>,
    pub code: String,
    pub password: String,
    pub display_name: Option<String>,
    pub username: Option<String>,
}
#[derive(Deserialize)]
pub struct LoginReq {
    pub identifier: String,
    pub password: String,
}
#[derive(Deserialize)]
pub struct RefreshReq {
    pub refresh_token: String,
}
#[derive(Deserialize)]
pub struct ResetReq {
    pub target: String,
    pub code: String,
    pub new_password: String,
}

fn client_ip(addr: &SocketAddr) -> String {
    addr.ip().to_string()
}

fn device_name(headers: &HeaderMap) -> (String, String) {
    let ua: String = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect();
    let device = if ua.contains("Windows") {
        "Windows"
    } else if ua.contains("Macintosh") {
        "macOS"
    } else if ua.contains("Linux") && !ua.contains("Android") {
        "Linux"
    } else if ua.contains("Android") {
        "Android"
    } else if ua.contains("iPhone") || ua.contains("iPad") {
        "iOS"
    } else {
        "Web"
    }
    .to_string();
    (device, ua)
}

pub async fn issue_session(
    state: &AppState,
    user_id: &str,
    headers: &HeaderMap,
    ip: &str,
) -> ApiResult<(String, String, String)> {
    let refresh = random_token();
    let (device, ua) = device_name(headers);
    let sid = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO sessions(id,user_id,refresh_hash,device,ip,user_agent,created_at,expires_at,revoked) VALUES(?,?,?,?,?,?,?,?,0)",
    )
    .bind(&sid)
    .bind(user_id)
    .bind(sha256_hex(&refresh))
    .bind(device)
    .bind(ip)
    .bind(ua)
    .bind(now())
    .bind(now_plus_days(state.cfg.refresh_ttl_days))
    .execute(&state.pool)
    .await?;
    let access = make_access(state, user_id, &sid)?;
    Ok((access, refresh, sid))
}

/// Атомарно помечает код использованным внутри транзакции.
async fn consume_code_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    target: &str,
    purpose: &str,
    code: &str,
) -> ApiResult<()> {
    let code_hash = sha256_hex(code.trim());
    let verified: Option<(String,)> = sqlx::query_as(
        "UPDATE auth_codes SET used=1 WHERE id=( \
           SELECT id FROM auth_codes WHERE target=? AND purpose=? AND code_hash=? AND used=0 AND expires_at>=? \
           ORDER BY created_at DESC LIMIT 1 \
         ) AND used=0 RETURNING id",
    )
    .bind(target)
    .bind(purpose)
    .bind(&code_hash)
    .bind(now())
    .fetch_optional(&mut **tx)
    .await?;
    verified
        .map(|row| row.0)
        .map(|_| ())
        .ok_or_else(|| ApiError::BadRequest("код неверен, использован или истёк".into()))
}

pub async fn request_code(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<TargetReq>,
) -> ApiResult<Json<Value>> {
    let purpose = req.purpose.as_deref().unwrap_or("register");
    if !matches!(purpose, "register" | "reset") {
        return Err(ApiError::BadRequest("purpose: register|reset".into()));
    }
    let (kind, target) = normalize_target(&req.target).map_err(ApiError::from)?;
    if purpose == "register" && kind != "email" {
        return Err(ApiError::BadRequest(
            "регистрация доступна по email; телефон можно добавить дополнительно".into(),
        ));
    }
    let ip = addr.ip().to_string();
    if !state.rate_ok(&format!("code:{target}"), 5).await
        || !state.rate_ok(&format!("code-ip:{ip}"), 30).await
    {
        return Err(ApiError::TooMany);
    }
    let code = random_code();
    let mut tx = state.pool.begin().await?;
    // Новый код отменяет все прежние неиспользованные коды для этой цели.
    sqlx::query("UPDATE auth_codes SET used=1 WHERE target=? AND purpose=? AND used=0")
        .bind(&target)
        .bind(purpose)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO auth_codes(id,target,kind,code_hash,purpose,expires_at,used,created_at) VALUES(?,?,?,?,?,?,0,?)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&target)
    .bind(&kind)
    .bind(sha256_hex(&code))
    .bind(purpose)
    .bind(now_plus_minutes(10))
    .bind(now())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    // Доставка письмом, если настроен SMTP (SMTP_HOST и др.).
    if state.cfg.smtp_host.is_some() {
        let subject = if purpose == "register" {
            "Подтверждение регистрации VibeGram"
        } else {
            "Сброс пароля VibeGram"
        };
        let body = format!("Ваш код подтверждения: {code}\nОн действителен 10 минут.");
        match crate::smtp::send_email(&state.cfg, &target, subject, &body) {
            Ok(()) => tracing::info!("SMTP: письмо отправлено на {target}"),
            Err(e) => tracing::error!("SMTP: не удалось отправить письмо на {target}: {e}"),
        }
    } else {
        // Встроенной отправки email/SMS нет: код всегда попадает в лог
        // сервера, а в API возвращается только при явном DEV_SHOW_CODES=true.
        tracing::info!(
            "[VibeGram] код подтверждения для {target} ({purpose}): {code} \
             (SMTP не настроен — см. лог сервера)"
        );
    }
    let mut out = json!({ "ok": true, "kind": kind, "expires_in_min": 10 });
    if state.cfg.dev_show_codes {
        out["dev_code"] = json!(code);
    }
    Ok(Json(out))
}

pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<RegisterReq>,
) -> ApiResult<Json<Value>> {
    validate_password(&req.password).map_err(ApiError::from)?;
    let (kind, target) = normalize_target(&req.target).map_err(ApiError::from)?;
    if kind != "email" {
        return Err(ApiError::BadRequest("для регистрации нужен email".into()));
    }
    let phone = match req.phone.as_deref().filter(|p| !p.trim().is_empty()) {
        Some(raw) => {
            let (phone_kind, normalized) = normalize_target(raw).map_err(ApiError::from)?;
            if phone_kind != "phone" {
                return Err(ApiError::BadRequest("укажите корректный телефон".into()));
            }
            Some(normalized)
        }
        None => None,
    };
    let ip = client_ip(&addr);
    if !state.rate_ok(&format!("reg:{target}"), 5).await
        || !state.rate_ok(&format!("reg-ip:{ip}"), 20).await
    {
        return Err(ApiError::TooMany);
    }
    // Всю валидацию выполняем ДО расхода кода подтверждения.
    let username = match &req.username {
        Some(u) if !u.trim().is_empty() => {
            let u = normalize_username(u).map_err(ApiError::from)?;
            check_reserved(&u).map_err(ApiError::from)?;
            Some(u)
        }
        _ => None,
    };
    let display_name = match req.display_name.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(name) => validate_title(name).map_err(ApiError::from)?,
        None => validate_title(target.split('@').next().unwrap_or("Пользователь"))
            .map_err(ApiError::from)?,
    };
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE email=?")
        .bind(&target)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_some() {
        return Err(ApiError::Conflict("аккаунт уже существует, войдите".into()));
    }
    if let Some(phone) = &phone {
        let phone_exists: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE phone=?")
            .bind(phone)
            .fetch_optional(&state.pool)
            .await?;
        if phone_exists.is_some() {
            return Err(ApiError::Conflict("телефон уже привязан к аккаунту".into()));
        }
    }
    if let Some(u) = &username {
        let taken: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE username=?")
            .bind(u)
            .fetch_optional(&state.pool)
            .await?;
        if taken.is_some() {
            return Err(ApiError::Conflict("username занят".into()));
        }
    }
    let uid = uuid::Uuid::new_v4().to_string();
    let hash = hash_password(&req.password)?;
    let mut tx = state.pool.begin().await?;
    consume_code_tx(&mut tx, &target, "register", &req.code).await?;
    sqlx::query(
        "INSERT INTO users(id,email,phone,username,password_hash,display_name,bio,avatar_url,last_seen_at,created_at) \
         VALUES(?,?,?,?,?,?, '',NULL,?,?)",
    )
    .bind(&uid)
    .bind(Some(target.as_str()))
    .bind(phone.as_deref())
    .bind(username.as_deref())
    .bind(hash)
    .bind(display_name)
    .bind(now())
    .bind(now())
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        conflict_or_internal(e, "не удалось создать аккаунт (занят email/телефон/username)")
    })?;
    tx.commit().await?;
    let (access, refresh, sid) = match issue_session(&state, &uid, &headers, &ip).await {
        Ok(v) => v,
        Err(e) => {
            // Не оставляем аккаунт без сессии, если создание сессии не удалось.
            let _ = sqlx::query("DELETE FROM users WHERE id=?")
                .bind(&uid)
                .execute(&state.pool)
                .await;
            return Err(e);
        }
    };
    let user = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    Ok(Json(json!({
        "access_token": access, "refresh_token": refresh, "session_id": sid,
        "user": serde_json::to_value(user_dto(&state, &user, &uid).await)?
    })))
}

static DUMMY_HASH: OnceLock<String> = OnceLock::new();

/// Прогревает фиктивный Argon2-хеш, чтобы вход с несуществующим логином
/// не отличался по времени от входа с неверным паролем.
pub fn warm_dummy_hash() {
    let _ = DUMMY_HASH.get_or_init(|| {
        hash_password("timing-equalizer-not-a-password")
            .unwrap_or_else(|_| "not-a-valid-hash".to_string())
    });
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<LoginReq>,
) -> ApiResult<Json<Value>> {
    let idf = req.identifier.trim().to_lowercase();
    let phone_idf = normalize_target(&req.identifier)
        .ok()
        .filter(|(kind, _)| kind == "phone")
        .map(|(_, target)| target);
    let login_key = phone_idf
        .clone()
        .unwrap_or_else(|| idf.trim_start_matches('@').to_string());
    let ip = client_ip(&addr);
    if !state.rate_ok(&format!("login:{login_key}"), 10).await
        || !state.rate_ok(&format!("login-ip:{ip}"), 30).await
    {
        return Err(ApiError::TooMany);
    }
    let lookup_phone = login_key.as_str();
    let user: Option<UserRow> = sqlx::query_as::<_, UserRow>(
        "SELECT * FROM users WHERE lower(email)=? OR phone=? OR lower(username)=?",
    )
    .bind(&login_key)
    .bind(lookup_phone)
    .bind(&login_key)
    .fetch_optional(&state.pool)
    .await?;
    // Одинаковое по стоимости вычисление Argon2 для несуществующего пользователя,
    // чтобы не выдавать наличие аккаунта по времени ответа.
    let user = match user {
        Some(u) => {
            if !verify_password(&req.password, &u.password_hash) {
                return Err(ApiError::Unauthorized);
            }
            u
        }
        None => {
            let dummy = DUMMY_HASH.get_or_init(|| {
                hash_password("timing-equalizer-not-a-password").unwrap_or_default()
            });
            let _ = verify_password(&req.password, dummy);
            return Err(ApiError::Unauthorized);
        }
    };
    sqlx::query("UPDATE users SET last_seen_at=? WHERE id=?")
        .bind(now())
        .bind(&user.id)
        .execute(&state.pool)
        .await?;
    let (access, refresh, sid) = issue_session(&state, &user.id, &headers, &ip).await?;
    let user = get_user(&state.pool, &user.id)
        .await
        .ok_or(ApiError::NotFound)?;
    Ok(Json(json!({
        "access_token": access, "refresh_token": refresh, "session_id": sid,
        "user": serde_json::to_value(user_dto(&state, &user, &user.id).await)?
    })))
}

pub async fn refresh(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<RefreshReq>,
) -> ApiResult<Json<Value>> {
    let ip = client_ip(&addr);
    if !state.rate_ok(&format!("refresh-ip:{ip}"), 60).await {
        return Err(ApiError::TooMany);
    }
    let new_refresh = random_token();
    #[derive(sqlx::FromRow)]
    struct SRow {
        id: String,
        user_id: String,
    }
    // Ротация в той же сессии: старый refresh сразу перестаёт работать,
    // а access-токены этой сессии остаются привязаны к тому же sid.
    let row: Option<SRow> = sqlx::query_as::<_, SRow>(
        "UPDATE sessions SET refresh_hash=?, expires_at=? WHERE refresh_hash=? AND revoked=0 AND expires_at>=? \
         RETURNING id, user_id",
    )
    .bind(sha256_hex(&new_refresh))
    .bind(now_plus_days(state.cfg.refresh_ttl_days))
    .bind(sha256_hex(&req.refresh_token))
    .bind(now())
    .fetch_optional(&state.pool)
    .await?;
    let row = row.ok_or(ApiError::Unauthorized)?;
    let user = get_user(&state.pool, &row.user_id)
        .await
        .ok_or(ApiError::Unauthorized)?;
    let access = make_access(&state, &row.user_id, &row.id)?;
    let dto = user_dto(&state, &user, &row.user_id).await;
    Ok(Json(json!({
        "access_token": access, "refresh_token": new_refresh, "session_id": row.id,
        "user": serde_json::to_value(dto)?
    })))
}

pub async fn logout(
    State(state): State<AppState>,
    Json(req): Json<RefreshReq>,
) -> ApiResult<Json<Value>> {
    sqlx::query("UPDATE sessions SET revoked=1 WHERE refresh_hash=?")
        .bind(sha256_hex(&req.refresh_token))
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn reset_password(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(req): Json<ResetReq>,
) -> ApiResult<Json<Value>> {
    validate_password(&req.new_password).map_err(ApiError::from)?;
    let (kind, target) = normalize_target(&req.target).map_err(ApiError::from)?;
    let ip = client_ip(&addr);
    if !state.rate_ok(&format!("reset:{target}"), 5).await
        || !state.rate_ok(&format!("reset-ip:{ip}"), 20).await
    {
        return Err(ApiError::TooMany);
    }
    let hash = hash_password(&req.new_password)?;
    let mut tx = state.pool.begin().await?;
    consume_code_tx(&mut tx, &target, "reset", &req.code).await?;
    let user: Option<(String,)> = if kind == "email" {
        sqlx::query_as("SELECT id FROM users WHERE email=?")
            .bind(&target)
            .fetch_optional(&mut *tx)
            .await?
    } else {
        sqlx::query_as("SELECT id FROM users WHERE phone=?")
            .bind(&target)
            .fetch_optional(&mut *tx)
            .await?
    };
    let (uid,) = user.ok_or_else(|| ApiError::BadRequest("аккаунт не найден".into()))?;
    sqlx::query("UPDATE users SET password_hash=? WHERE id=?")
        .bind(&hash)
        .bind(&uid)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE sessions SET revoked=1 WHERE user_id=?")
        .bind(&uid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
// ---------------- Пользователи / профиль ----------------

pub async fn me(State(state): State<AppState>, Auth(uid): Auth) -> ApiResult<Json<Value>> {
    let u = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::to_value(
        user_dto(&state, &u, &uid).await,
    )?))
}

pub async fn get_user_by_id(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let u = get_user(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    if u.id != uid && is_blocked(&state.pool, &uid, &u.id).await {
        return Err(ApiError::Forbidden);
    }
    Ok(Json(serde_json::to_value(
        user_dto(&state, &u, &uid).await,
    )?))
}

pub async fn get_user_by_username(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(name): Path<String>,
) -> ApiResult<Json<Value>> {
    let clean = name.trim().trim_start_matches('@').to_lowercase();
    let u: Option<UserRow> = sqlx::query_as("SELECT * FROM users WHERE username=?")
        .bind(&clean)
        .fetch_optional(&state.pool)
        .await?;
    let u = u.ok_or(ApiError::NotFound)?;
    if u.id != uid && is_blocked(&state.pool, &uid, &u.id).await {
        return Err(ApiError::Forbidden);
    }
    Ok(Json(serde_json::to_value(
        user_dto(&state, &u, &uid).await,
    )?))
}

async fn cleanup_unused_avatar(state: &AppState, old_avatar: Option<&str>) {
    let Some(url) = old_avatar else { return };
    if media_in_use(&state.pool, url).await {
        return;
    }
    cleanup_avatar_file(&state.cfg.upload_dir, Some(url)).await;
}

pub async fn update_profile(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Json(req): Json<UpdateProfileReq>,
) -> ApiResult<Json<Value>> {
    // Сначала проверяем ВСЁ, и только потом пишем — никаких частичных сохранений при 400.
    let display_name = match &req.display_name {
        Some(name) => Some(validate_title(name).map_err(ApiError::from)?),
        None => None,
    };
    let bio = match &req.bio {
        Some(bio) => Some(validate_bio(bio).map_err(ApiError::from)?),
        None => None,
    };
    let username: Option<Option<String>> = match &req.username {
        Some(raw) if raw.trim().is_empty() => Some(None),
        Some(raw) => {
            let u = normalize_username(raw).map_err(ApiError::from)?;
            check_reserved(&u).map_err(ApiError::from)?;
            Some(Some(u))
        }
        None => None,
    };
    let avatar: Option<Option<String>> = match &req.avatar_url {
        Some(Some(url)) => {
            if !is_safe_avatar_ref(url) {
                return Err(ApiError::BadRequest("недопустимый URL аватара".into()));
            }
            Some(Some(url.clone()))
        }
        Some(None) => Some(None),
        None => None,
    };
    if req
        .theme
        .as_deref()
        .is_some_and(|v| !matches!(v, "dark" | "light"))
    {
        return Err(ApiError::BadRequest("theme: dark|light".into()));
    }
    if req
        .lang
        .as_deref()
        .is_some_and(|v| !matches!(v, "ru" | "en"))
    {
        return Err(ApiError::BadRequest("lang: ru|en".into()));
    }
    if req.accent.as_deref().is_some_and(|v| {
        v.len() != 7 || !v.starts_with('#') || !v[1..].bytes().all(|b| b.is_ascii_hexdigit())
    }) {
        return Err(ApiError::BadRequest(
            "accent должен быть цветом #RRGGBB".into(),
        ));
    }
    if req.font_size.is_some_and(|fs| !(13..=22).contains(&fs)) {
        return Err(ApiError::BadRequest(
            "font_size должен быть в диапазоне 13..22".into(),
        ));
    }
    for value in [
        req.last_seen_privacy.as_deref(),
        req.photo_privacy.as_deref(),
        req.invite_privacy.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if !matches!(value, "everyone" | "contacts" | "nobody") {
            return Err(ApiError::BadRequest(
                "privacy: everyone|contacts|nobody".into(),
            ));
        }
    }

    let old = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    let old_avatar = old.avatar_url.clone();
    let mut tx = state.pool.begin().await?;
    if let Some(v) = &display_name {
        sqlx::query("UPDATE users SET display_name=? WHERE id=?")
            .bind(v)
            .bind(&uid)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(v) = &bio {
        sqlx::query("UPDATE users SET bio=? WHERE id=?")
            .bind(v)
            .bind(&uid)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(v) = &username {
        sqlx::query("UPDATE users SET username=? WHERE id=?")
            .bind(v.as_deref())
            .bind(&uid)
            .execute(&mut *tx)
            .await
            .map_err(|e| conflict_or_internal(e, "username занят"))?;
    }
    if let Some(v) = &avatar {
        sqlx::query("UPDATE users SET avatar_url=? WHERE id=?")
            .bind(v.as_deref())
            .bind(&uid)
            .execute(&mut *tx)
            .await?;
    }
    for (value, col) in [
        (req.theme.as_deref(), "theme"),
        (req.accent.as_deref(), "accent"),
        (req.lang.as_deref(), "lang"),
        (req.last_seen_privacy.as_deref(), "last_seen_privacy"),
        (req.photo_privacy.as_deref(), "photo_privacy"),
        (req.invite_privacy.as_deref(), "invite_privacy"),
    ] {
        if let Some(v) = value {
            let v = if col == "accent" {
                v.to_ascii_lowercase()
            } else {
                v.to_string()
            };
            sqlx::query(&format!("UPDATE users SET {col}=? WHERE id=?"))
                .bind(v)
                .bind(&uid)
                .execute(&mut *tx)
                .await?;
        }
    }
    if let Some(fs) = req.font_size {
        sqlx::query("UPDATE users SET font_size=? WHERE id=?")
            .bind(fs)
            .bind(&uid)
            .execute(&mut *tx)
            .await?;
    }
    for (value, col) in [
        (req.notif_enabled, "notif_enabled"),
        (req.notif_sound, "notif_sound"),
        (req.notif_preview, "notif_preview"),
    ] {
        if let Some(v) = value {
            sqlx::query(&format!("UPDATE users SET {col}=? WHERE id=?"))
                .bind(if v { 1 } else { 0 })
                .bind(&uid)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    if let Some(Some(new_av)) = &avatar {
        if old_avatar.as_deref() != Some(new_av.as_str()) {
            cleanup_unused_avatar(&state, old_avatar.as_deref()).await;
        }
    } else if let Some(None) = &avatar {
        cleanup_unused_avatar(&state, old_avatar.as_deref()).await;
    }
    let u = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::to_value(
        user_dto(&state, &u, &uid).await,
    )?))
}

// ---------------- Медиа ----------------

/// Раздача медиа с безопасными заголовками. Файлы с активным содержимым (HTML/SVG/JS)
/// не принимаются при загрузке, а документы отдаются только как attachment.
pub async fn serve_media(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response<Body>, ApiError> {
    if !is_valid_media_filename(&file) {
        return Err(ApiError::NotFound);
    }
    let path = std::path::Path::new(&state.cfg.upload_dir).join(&file);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let (mime, inline) = serve_mime(&file);
    let disposition = if inline {
        "inline".to_string()
    } else {
        format!("attachment; filename=\"{file}\"")
    };
    let disp =
        HeaderValue::from_str(&disposition).map_err(|e| ApiError::Internal(e.to_string()))?;
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        )
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .header(header::CONTENT_DISPOSITION, disp);
    // Явный Content-Length (serve_media используется и для Range-less отдачи).
    builder = builder.header(header::CONTENT_LENGTH, bytes.len());
    builder
        .body(Body::from(bytes))
        .map_err(|e| ApiError::Internal(e.to_string()))
}

pub async fn upload_media(
    State(state): State<AppState>,
    Auth(uid): Auth,
    mut mp: Multipart,
) -> ApiResult<Json<Value>> {
    if !state.rate_ok(&format!("upload:{uid}"), 30).await {
        return Err(ApiError::TooMany);
    }
    let mut saved: Option<Value> = None;
    while let Some(field) = mp
        .next_field()
        .await
        .map_err(|e| ApiError::BadRequest(e.to_string()))?
    {
        let is_file_field = field.name() == Some("file");
        let raw_name = field.file_name().map(|s| s.to_string());
        let bytes = field
            .bytes()
            .await
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        if !is_file_field || raw_name.is_none() {
            continue;
        }
        if bytes.is_empty() {
            return Err(ApiError::BadRequest("пустой файл".into()));
        }
        if bytes.len() > MAX_UPLOAD {
            return Err(ApiError::BadRequest(format!(
                "файл больше {} МБ",
                MAX_UPLOAD / 1024 / 1024
            )));
        }
        let display_name = sanitize_original_name(raw_name.as_deref().unwrap_or("file"));
        let Some(ext) = ext_of_name(&display_name) else {
            return Err(ApiError::BadRequest(
                "файл без расширения или с недопустимым расширением".into(),
            ));
        };
        let Some(mime) = mime_for_name(&display_name) else {
            return Err(ApiError::BadRequest(
                "этот тип файла нельзя загрузить (HTML/SVG/JS и подобные запрещены)".into(),
            ));
        };
        if is_image_ext(&ext) && !image_bytes_match_ext(&ext, &bytes) {
            return Err(ApiError::BadRequest(
                "содержимое изображения не совпадает с его расширением".into(),
            ));
        }
        tokio::fs::create_dir_all(&state.cfg.upload_dir)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        let fname = format!("{}.{}", uuid::Uuid::new_v4(), ext);
        let path = std::path::Path::new(&state.cfg.upload_dir).join(&fname);
        tokio::fs::write(&path, &bytes)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        saved = Some(json!({
            "url": format!("/media/{fname}"), "name": display_name, "size": bytes.len() as i64, "mime": mime
        }));
        break;
    }
    saved
        .map(Json)
        .ok_or_else(|| ApiError::BadRequest("поле file обязательно".into()))
}

pub async fn upload_avatar(
    State(state): State<AppState>,
    Auth(uid): Auth,
    mut mp: Multipart,
) -> ApiResult<Json<Value>> {
    if !state.rate_ok(&format!("avatar:{uid}"), 10).await {
        return Err(ApiError::TooMany);
    }
    let mut saved: Option<(String, Option<String>)> = None;
    while let Some(field) = mp
        .next_field()
        .await
        .map_err(|e| ApiError::BadRequest(e.to_string()))?
    {
        let is_file_field = field.name() == Some("file") && field.file_name().is_some();
        let bytes = field
            .bytes()
            .await
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        if !is_file_field {
            continue;
        }
        if bytes.len() > MAX_AVATAR {
            return Err(ApiError::BadRequest("аватар больше 5 МБ".into()));
        }
        let Some((ext, _mime)) = detect_image(&bytes) else {
            return Err(ApiError::BadRequest(
                "аватар должен быть настоящим JPEG, PNG, GIF или WebP".into(),
            ));
        };
        tokio::fs::create_dir_all(&state.cfg.upload_dir)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        let fname = format!("ava_{}.{}", uuid::Uuid::new_v4(), ext);
        let path = std::path::Path::new(&state.cfg.upload_dir).join(&fname);
        tokio::fs::write(&path, &bytes)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        saved = Some((format!("/media/{fname}"), Some(fname)));
        break;
    }
    let (url, _) = saved.ok_or_else(|| ApiError::BadRequest("поле file обязательно".into()))?;
    let old = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    sqlx::query("UPDATE users SET avatar_url=? WHERE id=?")
        .bind(&url)
        .bind(&uid)
        .execute(&state.pool)
        .await?;
    cleanup_unused_avatar(&state, old.avatar_url.as_deref()).await;
    let u = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::to_value(
        user_dto(&state, &u, &uid).await,
    )?))
}

pub async fn delete_avatar(
    State(state): State<AppState>,
    Auth(uid): Auth,
) -> ApiResult<Json<Value>> {
    let old = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    sqlx::query("UPDATE users SET avatar_url=NULL WHERE id=?")
        .bind(&uid)
        .execute(&state.pool)
        .await?;
    cleanup_unused_avatar(&state, old.avatar_url.as_deref()).await;
    let u = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::to_value(
        user_dto(&state, &u, &uid).await,
    )?))
}

// ---------------- Сессии / блокировки / поиск ----------------

pub async fn list_sessions(
    State(state): State<AppState>,
    SessionAuth {
        user_id,
        session_id,
    }: SessionAuth,
) -> ApiResult<Json<Value>> {
    #[derive(sqlx::FromRow)]
    struct SRow {
        id: String,
        device: String,
        ip: String,
        user_agent: String,
        created_at: String,
        expires_at: String,
    }
    let rows: Vec<SRow> = sqlx::query_as(
        "SELECT id,device,ip,user_agent,created_at,expires_at FROM sessions \
         WHERE user_id=? AND revoked=0 AND expires_at>=? ORDER BY created_at DESC",
    )
    .bind(&user_id)
    .bind(now())
    .fetch_all(&state.pool)
    .await?;
    let list: Vec<SessionDto> = rows
        .into_iter()
        .map(|r| SessionDto {
            current: r.id == session_id,
            id: r.id,
            device: r.device,
            ip: r.ip,
            user_agent: r.user_agent,
            created_at: r.created_at,
            expires_at: r.expires_at,
        })
        .collect();
    Ok(Json(json!({ "sessions": list })))
}

pub async fn revoke_session(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let res = sqlx::query("UPDATE sessions SET revoked=1 WHERE id=? AND user_id=?")
        .bind(&id)
        .bind(&uid)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct UserIdReq {
    pub user_id: String,
}
pub async fn list_blocks(State(state): State<AppState>, Auth(uid): Auth) -> ApiResult<Json<Value>> {
    let ids: Vec<(String,)> = sqlx::query_as("SELECT blocked_id FROM blocks WHERE blocker_id=?")
        .bind(&uid)
        .fetch_all(&state.pool)
        .await?;
    let mut users = Vec::new();
    for (bid,) in ids {
        if let Some(u) = get_user(&state.pool, &bid).await {
            users.push(serde_json::to_value(user_dto(&state, &u, &uid).await)?);
        }
    }
    Ok(Json(json!({ "users": users })))
}
pub async fn add_block(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Json(req): Json<UserIdReq>,
) -> ApiResult<Json<Value>> {
    if req.user_id == uid {
        return Err(ApiError::BadRequest("нельзя заблокировать себя".into()));
    }
    get_user(&state.pool, &req.user_id)
        .await
        .ok_or(ApiError::NotFound)?;
    sqlx::query("INSERT OR IGNORE INTO blocks(blocker_id,blocked_id,created_at) VALUES(?,?,?)")
        .bind(&uid)
        .bind(&req.user_id)
        .bind(now())
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({ "ok": true })))
}
pub async fn remove_block(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    sqlx::query("DELETE FROM blocks WHERE blocker_id=? AND blocked_id=?")
        .bind(&uid)
        .bind(&id)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct SearchQ {
    pub q: Option<String>,
    #[serde(rename = "type")]
    pub typ: Option<String>,
}
pub async fn search(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Query(q): Query<SearchQ>,
) -> ApiResult<Json<Value>> {
    if !state.rate_ok(&format!("search:{uid}"), 120).await {
        return Err(ApiError::TooMany);
    }
    let query =
        q.q.unwrap_or_default()
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
    if query.chars().count() < 2 {
        return Ok(Json(json!({ "users": [], "chats": [] })));
    }
    let typ = q.typ.unwrap_or_else(|| "all".into());
    if !matches!(
        typ.as_str(),
        "all" | "users" | "chats" | "groups" | "channels"
    ) {
        return Err(ApiError::BadRequest(
            "type: all|users|groups|channels".into(),
        ));
    }
    // Блокировки в обе стороны исключают пользователя из выдачи.
    let block_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT blocker_id, blocked_id FROM blocks WHERE blocker_id=? OR blocked_id=?",
    )
    .bind(&uid)
    .bind(&uid)
    .fetch_all(&state.pool)
    .await?;
    let mut blocked: HashSet<String> = HashSet::new();
    for (a, b) in block_rows {
        if a == uid {
            blocked.insert(b);
        } else {
            blocked.insert(a);
        }
    }

    // Фильтрация в Rust: SQLite LIKE/lower() не умеет Unicode-регистр (кириллицу),
    // а также трактует % и _ как шаблоны. Для локального масштаба выборка ограничена.
    let mut users_out: Vec<(i64, Value)> = Vec::new();
    let mut chats_out: Vec<(i64, Value)> = Vec::new();
    if typ == "all" || typ == "users" {
        let rows: Vec<UserRow> =
            sqlx::query_as("SELECT * FROM users WHERE id!=? ORDER BY created_at DESC LIMIT 5000")
                .bind(&uid)
                .fetch_all(&state.pool)
                .await?;
        for u in rows {
            if blocked.contains(&u.id) {
                continue;
            }
            let name_l = u.display_name.to_lowercase();
            let un_l = u.username.as_deref().unwrap_or("").to_lowercase();
            if !name_l.contains(&query) && !un_l.contains(&query) {
                continue;
            }
            let score = relevance(&query, &u.display_name, u.username.as_deref());
            let dto = user_dto(&state, &u, &uid).await;
            users_out.push((score, serde_json::to_value(dto)?));
        }
    }
    if typ == "all" || typ == "chats" || typ == "groups" || typ == "channels" {
        let kind_filter = match typ.as_str() {
            "groups" => Some("group"),
            "channels" => Some("channel"),
            _ => None,
        };
        let rows: Vec<ChatRow> = sqlx::query_as(
            "SELECT * FROM chats WHERE is_public=1 AND kind!='dm' ORDER BY created_at DESC LIMIT 5000",
        )
        .fetch_all(&state.pool)
        .await?;
        for c in rows {
            if let Some(k) = kind_filter {
                if c.kind != k {
                    continue;
                }
            }
            let title_l = c.title.to_lowercase();
            let un_l = c.username.as_deref().unwrap_or("").to_lowercase();
            if !title_l.contains(&query) && !un_l.contains(&query) {
                continue;
            }
            let score = relevance(&query, &c.title, c.username.as_deref());
            let dto = chat_dto(&state, &c, &uid).await;
            chats_out.push((score, serde_json::to_value(dto)?));
        }
    }
    users_out.sort_by_key(|a| std::cmp::Reverse(a.0));
    chats_out.sort_by_key(|a| std::cmp::Reverse(a.0));
    users_out.truncate(50);
    chats_out.truncate(50);
    Ok(Json(json!({
        "users": users_out.into_iter().map(|x| x.1).collect::<Vec<_>>(),
        "chats": chats_out.into_iter().map(|x| x.1).collect::<Vec<_>>()
    })))
}

use crate::auth::Auth;
use crate::db::*;
use crate::error::{conflict_or_internal, ApiError, ApiResult};
use crate::media::*;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use vibegram_core::*;

#[derive(Deserialize)]
pub struct CreateChatReq {
    #[serde(default)]
    pub kind: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub is_public: Option<bool>,
    pub username: Option<String>,
    pub user_id: Option<String>, // для dm
    pub avatar_url: Option<String>,
}
#[derive(Deserialize)]
pub struct UpdateChatReq {
    pub title: Option<String>,
    pub description: Option<String>,
    pub username: Option<Option<String>>,
    pub is_public: Option<bool>,
    pub avatar_url: Option<Option<String>>,
}
#[derive(Deserialize, Default)]
pub struct JoinReq {
    pub invite_token: Option<String>,
}
#[derive(Deserialize)]
pub struct UsernameReq {
    pub username: String,
    pub invite_token: Option<String>,
}
#[derive(Deserialize)]
pub struct AddMemberReq {
    pub user_id: String,
}
#[derive(Deserialize)]
pub struct UpdateMemberReq {
    pub role: Option<String>,
    pub banned: Option<bool>,
    pub muted_minutes: Option<i64>,
}
#[derive(Deserialize)]
pub struct PinReq {
    pub message_id: Option<String>,
}
#[derive(Deserialize)]
pub struct MuteReq {
    pub muted: bool,
}
#[derive(Deserialize)]
pub struct CreateMessageReq {
    pub kind: Option<String>,
    pub body: Option<String>,
    pub media_url: Option<String>,
    pub media_name: Option<String>,
    pub media_mime: Option<String>,
    pub media_size: Option<i64>,
    pub duration_sec: Option<i64>,
    pub reply_to_id: Option<String>,
}
#[derive(Deserialize)]
pub struct EditMessageReq {
    pub body: String,
}
#[derive(Deserialize)]
pub struct ReactReq {
    pub emoji: String,
}
#[derive(Deserialize)]
pub struct ReadReq {
    pub message_id: String,
}
#[derive(Deserialize)]
pub struct ForwardReq {
    pub chat_id: String,
}
#[derive(Deserialize)]
pub struct ListQ {
    pub before: Option<String>,
    pub limit: Option<i64>,
    pub q: Option<String>,
    pub scope: Option<String>,
}

const DESCRIPTION_MAX: usize = 255;
const MUTE_MAX_MINUTES: i64 = 525_600; // 1 год

fn validate_description(raw: &str) -> ApiResult<String> {
    let d = raw.trim();
    if d.chars().count() > DESCRIPTION_MAX {
        return Err(ApiError::BadRequest(format!(
            "описание: максимум {DESCRIPTION_MAX} символов"
        )));
    }
    Ok(d.to_string())
}

/// Заблокирован ли собеседник в личном чате (в любую сторону).
async fn dm_blocked(state: &AppState, chat_id: &str, uid: &str) -> bool {
    let other: Option<(String,)> =
        sqlx::query_as("SELECT user_id FROM chat_members WHERE chat_id=? AND user_id!=? LIMIT 1")
            .bind(chat_id)
            .bind(uid)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
    match other {
        Some((other,)) => is_blocked(&state.pool, uid, &other).await,
        None => false,
    }
}

async fn add_member(state: &AppState, chat_id: &str, user_id: &str, role: &str) -> ApiResult<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO chat_members(chat_id,user_id,role,joined_at) VALUES(?,?,?,?)",
    )
    .bind(chat_id)
    .bind(user_id)
    .bind(role)
    .bind(now())
    .execute(&state.pool)
    .await?;
    Ok(())
}

async fn check_post_permission(
    state: &AppState,
    chat: &ChatRow,
    uid: &str,
) -> ApiResult<MemberRow> {
    let m = require_member(&state.pool, &chat.id, uid).await?;
    if m.banned != 0 || is_muted(&m).await {
        return Err(ApiError::Forbidden);
    }
    if chat.kind == "channel" {
        let r = Role::parse(&m.role).ok_or(ApiError::Forbidden)?;
        if !r.at_least(&Role::Admin) {
            return Err(ApiError::Forbidden);
        }
    }
    if chat.kind == "dm" && dm_blocked(state, &chat.id, uid).await {
        return Err(ApiError::Forbidden);
    }
    Ok(m)
}

pub async fn list_chats(State(state): State<AppState>, Auth(uid): Auth) -> ApiResult<Json<Value>> {
    let rows: Vec<ChatRow> = sqlx::query_as::<_, ChatRow>(
        "SELECT c.* FROM chats c JOIN chat_members cm ON cm.chat_id=c.id WHERE cm.user_id=? AND cm.banned=0 \
         ORDER BY COALESCE((SELECT MAX(created_at) FROM messages WHERE chat_id=c.id), c.created_at) DESC",
    )
    .bind(&uid)
    .fetch_all(&state.pool)
    .await?;
    let mut out = Vec::new();
    for c in rows {
        out.push(serde_json::to_value(chat_dto(&state, &c, &uid).await)?);
    }
    Ok(Json(json!({ "chats": out })))
}

fn dm_pair_key(a: &str, b: &str) -> String {
    if a < b {
        format!("{a}:{b}")
    } else {
        format!("{b}:{a}")
    }
}

pub async fn create_dm(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Json(req): Json<CreateChatReq>,
) -> ApiResult<Json<Value>> {
    let peer_id = req
        .user_id
        .ok_or_else(|| ApiError::BadRequest("user_id обязателен".into()))?;
    if peer_id == uid {
        return Err(ApiError::BadRequest("нельзя писать самому себе".into()));
    }
    let peer = get_user(&state.pool, &peer_id)
        .await
        .ok_or(ApiError::NotFound)?;
    // Блокировка в любую сторону запрещает открыть/продолжить личный чат.
    if is_blocked(&state.pool, &uid, &peer_id).await {
        return Err(ApiError::Forbidden);
    }
    let pair_key = dm_pair_key(&uid, &peer_id);
    // Подчистим устаревшую запись пары, если чат был удалён.
    let _ = sqlx::query(
        "DELETE FROM dm_pairs WHERE pair_key=? AND NOT EXISTS(SELECT 1 FROM chats c WHERE c.id=dm_pairs.chat_id)",
    )
    .bind(&pair_key)
    .execute(&state.pool)
    .await;

    // Ищем существующий DM: сначала по индексу пары, затем по участникам (старые БД).
    let mut existing: Option<String> = sqlx::query_as::<_, (String,)>(
        "SELECT c.id FROM dm_pairs dp JOIN chats c ON c.id=dp.chat_id WHERE dp.pair_key=?",
    )
    .bind(&pair_key)
    .fetch_optional(&state.pool)
    .await?
    .map(|x| x.0);
    if existing.is_none() {
        existing = sqlx::query_as::<_, (String,)>(
            "SELECT c.id FROM chats c WHERE c.kind='dm' \
             AND EXISTS(SELECT 1 FROM chat_members WHERE chat_id=c.id AND user_id=?) \
             AND EXISTS(SELECT 1 FROM chat_members WHERE chat_id=c.id AND user_id=?) LIMIT 1",
        )
        .bind(&uid)
        .bind(&peer_id)
        .fetch_optional(&state.pool)
        .await?
        .map(|x| x.0);
        if let Some(cid) = &existing {
            let _ = sqlx::query("INSERT OR IGNORE INTO dm_pairs(pair_key,chat_id) VALUES(?,?)")
                .bind(&pair_key)
                .bind(cid)
                .execute(&state.pool)
                .await;
        }
    }
    if let Some(cid) = existing {
        if let Some(c) = get_chat(&state.pool, &cid).await {
            return Ok(Json(serde_json::to_value(
                chat_dto(&state, &c, &uid).await,
            )?));
        }
    }

    let cid = uuid::Uuid::new_v4().to_string();
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO chats(id,kind,title,description,owner_id,is_public,created_at) VALUES(?,'dm',?,'',?,0,?)",
    )
    .bind(&cid)
    .bind(&peer.display_name)
    .bind(&uid)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    for (member_id, role) in [(&uid, "owner"), (&peer_id, "member")] {
        sqlx::query("INSERT INTO chat_members(chat_id,user_id,role,joined_at) VALUES(?,?,?,?)")
            .bind(&cid)
            .bind(member_id)
            .bind(role)
            .bind(now())
            .execute(&mut *tx)
            .await?;
    }
    // Уникальность пары защищает от гонки двух одновременных create_dm.
    let pair_res = sqlx::query("INSERT INTO dm_pairs(pair_key,chat_id) VALUES(?,?)")
        .bind(&pair_key)
        .bind(&cid)
        .execute(&mut *tx)
        .await;
    if let Err(e) = pair_res {
        let is_unique = matches!(&e, sqlx::Error::Database(db) if db.is_unique_violation());
        if is_unique {
            tx.rollback().await?;
            let raced: Option<(String,)> = sqlx::query_as(
                "SELECT c.id FROM dm_pairs dp JOIN chats c ON c.id=dp.chat_id WHERE dp.pair_key=?",
            )
            .bind(&pair_key)
            .fetch_optional(&state.pool)
            .await?;
            if let Some((cid,)) = raced {
                if let Some(c) = get_chat(&state.pool, &cid).await {
                    return Ok(Json(serde_json::to_value(
                        chat_dto(&state, &c, &uid).await,
                    )?));
                }
            }
            return Err(ApiError::Conflict(
                "не удалось открыть личный чат, попробуйте ещё раз".into(),
            ));
        }
        return Err(ApiError::from(e));
    }
    tx.commit().await?;
    // Сообщаем собеседнику (и остальным вкладкам автора), что появился новый чат.
    state.emit(WsEvent::ChatUpdated {
        chat_id: cid.clone(),
    });
    let c = get_chat(&state.pool, &cid)
        .await
        .ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::to_value(
        chat_dto(&state, &c, &uid).await,
    )?))
}

pub async fn create_chat(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Json(req): Json<CreateChatReq>,
) -> ApiResult<Json<Value>> {
    if req.kind == "dm" {
        return create_dm(State(state), Auth(uid), Json(req)).await;
    }
    if req.kind != "group" && req.kind != "channel" {
        return Err(ApiError::BadRequest("kind: group|channel".into()));
    }
    let title = validate_title(req.title.as_deref().unwrap_or("")).map_err(ApiError::from)?;
    let description = validate_description(req.description.as_deref().unwrap_or(""))?;
    let is_public = req.is_public.unwrap_or(false);
    let username_norm: Option<String> = if is_public {
        let raw = req
            .username
            .as_deref()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| ApiError::BadRequest("для публичного чата нужен username".into()))?;
        let u = normalize_username(raw).map_err(ApiError::from)?;
        check_reserved(&u).map_err(ApiError::from)?;
        Some(u)
    } else {
        if req
            .username
            .as_deref()
            .is_some_and(|u| !u.trim().is_empty())
        {
            return Err(ApiError::BadRequest(
                "username доступен только публичным чатам".into(),
            ));
        }
        None
    };
    let avatar = match req.avatar_url.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(url) => {
            if !is_safe_avatar_ref(url) {
                return Err(ApiError::BadRequest("недопустимый URL аватара".into()));
            }
            Some(url.to_string())
        }
        None => None,
    };
    let cid = uuid::Uuid::new_v4().to_string();
    let invite = if is_public {
        None
    } else {
        Some(uuid::Uuid::new_v4().simple().to_string())
    };
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO chats(id,kind,title,description,username,avatar_url,owner_id,invite_token,is_public,created_at) \
         VALUES(?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&cid)
    .bind(&req.kind)
    .bind(&title)
    .bind(&description)
    .bind(username_norm.as_deref())
    .bind(avatar.as_deref())
    .bind(&uid)
    .bind(invite.as_deref())
    .bind(if is_public { 1 } else { 0 })
    .bind(now())
    .execute(&mut *tx)
    .await
    .map_err(|e| conflict_or_internal(e, "username чата занят"))?;
    sqlx::query("INSERT INTO chat_members(chat_id,user_id,role,joined_at) VALUES(?,?,'owner',?)")
        .bind(&cid)
        .bind(&uid)
        .bind(now())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let c = get_chat(&state.pool, &cid)
        .await
        .ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::to_value(
        chat_dto(&state, &c, &uid).await,
    )?))
}

pub async fn get_chat_by_id(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    let membership = get_member(&state.pool, &id, &uid).await;
    if membership.as_ref().is_some_and(|m| m.banned != 0)
        || (membership.is_none() && c.is_public == 0)
    {
        return Err(ApiError::Forbidden);
    }
    Ok(Json(serde_json::to_value(
        chat_dto(&state, &c, &uid).await,
    )?))
}

pub async fn update_chat(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    Json(req): Json<UpdateChatReq>,
) -> ApiResult<Json<Value>> {
    let existing = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    if existing.kind == "dm" {
        return Err(ApiError::Forbidden);
    }
    let _ = require_role(&state.pool, &id, &uid, &Role::Admin).await?;

    // Сначала валидируем всё, потом пишем одним UPDATE.
    let title = match &req.title {
        Some(t) => validate_title(t).map_err(ApiError::from)?,
        None => existing.title.clone(),
    };
    let description = match &req.description {
        Some(d) => validate_description(d)?,
        None => existing.description.clone(),
    };
    let next_public = req.is_public.unwrap_or(existing.is_public != 0);
    let next_username: Option<String> = if next_public {
        match &req.username {
            Some(Some(raw)) => {
                let name = normalize_username(raw).map_err(ApiError::from)?;
                check_reserved(&name).map_err(ApiError::from)?;
                Some(name)
            }
            Some(None) => {
                return Err(ApiError::BadRequest(
                    "публичному чату необходим username".into(),
                ))
            }
            None => match existing.username.clone() {
                Some(u) => Some(u),
                None => {
                    return Err(ApiError::BadRequest(
                        "публичному чату необходим username".into(),
                    ))
                }
            },
        }
    } else {
        if let Some(Some(_)) = &req.username {
            return Err(ApiError::BadRequest(
                "username доступен только публичным чатам".into(),
            ));
        }
        None
    };
    let old_avatar = existing.avatar_url.clone();
    let avatar: Option<String> = match &req.avatar_url {
        Some(Some(url)) => {
            if !is_safe_avatar_ref(url) {
                return Err(ApiError::BadRequest("недопустимый URL аватара".into()));
            }
            Some(url.clone())
        }
        Some(None) => None,
        None => existing.avatar_url.clone(),
    };
    let invite_token: Option<String> = if next_public {
        None
    } else if existing.invite_token.is_some() {
        existing.invite_token.clone()
    } else {
        Some(uuid::Uuid::new_v4().simple().to_string())
    };
    sqlx::query(
        "UPDATE chats SET title=?, description=?, username=?, is_public=?, avatar_url=?, invite_token=? WHERE id=?",
    )
    .bind(&title)
    .bind(&description)
    .bind(next_username.as_deref())
    .bind(if next_public { 1 } else { 0 })
    .bind(avatar.as_deref())
    .bind(invite_token.as_deref())
    .bind(&id)
    .execute(&state.pool)
    .await
    .map_err(|e| conflict_or_internal(e, "username чата занят"))?;
    if old_avatar.as_deref() != avatar.as_deref() {
        if let Some(old) = old_avatar.as_deref() {
            if !media_in_use(&state.pool, old).await {
                remove_local_media(&state.cfg.upload_dir, Some(old)).await;
            }
        }
    }
    state.emit(WsEvent::ChatUpdated {
        chat_id: id.clone(),
    });
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::to_value(
        chat_dto(&state, &c, &uid).await,
    )?))
}

pub async fn join_chat(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    body: Option<Json<JoinReq>>,
) -> ApiResult<Json<Value>> {
    let token = body
        .and_then(|j| j.invite_token.clone())
        .unwrap_or_default();
    let token = token.trim();
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    if c.kind == "dm" {
        return Err(ApiError::Forbidden);
    }
    let allowed =
        c.is_public != 0 || (!token.is_empty() && c.invite_token.as_deref() == Some(token));
    if !allowed {
        return Err(ApiError::Forbidden);
    }
    let mut newly_joined = false;
    if let Some(m) = get_member(&state.pool, &id, &uid).await {
        if m.banned != 0 {
            return Err(ApiError::Forbidden);
        }
    } else {
        add_member(&state, &id, &uid, "member").await?;
        newly_joined = true;
    }
    if newly_joined {
        state.emit(WsEvent::MemberUpdated {
            chat_id: id.clone(),
            affected_user: Some(uid.clone()),
        });
    }
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::to_value(
        chat_dto(&state, &c, &uid).await,
    )?))
}

pub async fn join_by_username(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Json(req): Json<UsernameReq>,
) -> ApiResult<Json<Value>> {
    let clean = req.username.trim().trim_start_matches('@').to_lowercase();
    let c: Option<ChatRow> =
        sqlx::query_as("SELECT * FROM chats WHERE username=? AND is_public=1 AND kind!='dm'")
            .bind(&clean)
            .fetch_optional(&state.pool)
            .await?;
    let c = c.ok_or(ApiError::NotFound)?;
    // Приватные чаты по username не находятся; для публичного токен не нужен.
    let _ = req.invite_token;
    join_chat(
        State(state),
        Auth(uid),
        Path(c.id),
        Some(Json(JoinReq { invite_token: None })),
    )
    .await
}

#[derive(Deserialize)]
pub struct TokenReq {
    pub invite_token: String,
}
pub async fn join_by_token(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Json(req): Json<TokenReq>,
) -> ApiResult<Json<Value>> {
    let token = req.invite_token.trim().to_string();
    if token.is_empty() {
        return Err(ApiError::BadRequest("invite_token обязателен".into()));
    }
    let c: Option<ChatRow> =
        sqlx::query_as("SELECT * FROM chats WHERE invite_token=? AND kind!='dm'")
            .bind(&token)
            .fetch_optional(&state.pool)
            .await?;
    let c = c.ok_or(ApiError::NotFound)?;
    join_chat(
        State(state),
        Auth(uid),
        Path(c.id),
        Some(Json(JoinReq {
            invite_token: Some(token),
        })),
    )
    .await
}

pub async fn list_members(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    let membership = get_member(&state.pool, &id, &uid).await;
    if membership.as_ref().is_some_and(|m| m.banned != 0)
        || (membership.is_none() && c.is_public == 0)
    {
        return Err(ApiError::Forbidden);
    }
    let rows: Vec<MemberRow> = sqlx::query_as(
        "SELECT * FROM chat_members WHERE chat_id=? ORDER BY banned ASC, \
         CASE role WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 ELSE 2 END, joined_at ASC",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;
    let mut out = Vec::new();
    for m in rows {
        if let Some(u) = get_user(&state.pool, &m.user_id).await {
            let visible = user_dto(&state, &u, &uid).await;
            out.push(json!({
                "user_id": m.user_id,
                "display_name": visible.display_name,
                "username": visible.username,
                "avatar_url": visible.avatar_url,
                "role": m.role,
                "online": visible.online,
                "last_seen_at": visible.last_seen_at,
                "muted_until": m.muted_until,
                "banned": m.banned != 0,
                "joined_at": m.joined_at,
            }));
        }
    }
    Ok(Json(json!({ "members": out })))
}

pub async fn add_member_handler(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    Json(req): Json<AddMemberReq>,
) -> ApiResult<Json<Value>> {
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    if c.kind == "dm" {
        return Err(ApiError::Forbidden);
    }
    let actor = require_member(&state.pool, &id, &uid).await?;
    if actor.banned != 0 {
        return Err(ApiError::Forbidden);
    }
    // В канал добавляет только админ; в группу — любой участник (с учётом invite_privacy цели)
    if c.kind == "channel" {
        require_role(&state.pool, &id, &uid, &Role::Admin).await?;
    }
    let target = get_user(&state.pool, &req.user_id)
        .await
        .ok_or(ApiError::NotFound)?;
    if let Some(existing) = get_member(&state.pool, &id, &target.id).await {
        if existing.banned != 0 {
            return Err(ApiError::BadRequest(
                "пользователь забанен в этом чате — сначала снимите бан".into(),
            ));
        }
        return Ok(Json(json!({ "ok": true, "already_member": true })));
    }
    if target.id != uid {
        if is_blocked(&state.pool, &uid, &target.id).await {
            return Err(ApiError::Forbidden);
        }
        if target.invite_privacy == "nobody" {
            return Err(ApiError::Forbidden);
        }
        if target.invite_privacy == "contacts" {
            let contact: Option<(i64,)> = sqlx::query_as(
                "SELECT COUNT(*) FROM chat_members a JOIN chat_members b ON a.chat_id=b.chat_id \
                 JOIN chats dm ON dm.id=a.chat_id WHERE a.user_id=? AND b.user_id=? \
                 AND dm.kind='dm' AND a.banned=0 AND b.banned=0",
            )
            .bind(&uid)
            .bind(&target.id)
            .fetch_optional(&state.pool)
            .await?;
            if !contact.is_some_and(|count| count.0 > 0) {
                return Err(ApiError::Forbidden);
            }
        }
    }
    add_member(&state, &id, &target.id, "member").await?;
    state.emit(WsEvent::MemberUpdated {
        chat_id: id.clone(),
        affected_user: Some(target.id.clone()),
    });
    Ok(Json(json!({ "ok": true })))
}

pub async fn update_member(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path((id, target_id)): Path<(String, String)>,
    Json(req): Json<UpdateMemberReq>,
) -> ApiResult<Json<Value>> {
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    if c.kind == "dm" {
        return Err(ApiError::Forbidden);
    }
    let actor = require_role(&state.pool, &id, &uid, &Role::Admin).await?;
    let target = get_member(&state.pool, &id, &target_id)
        .await
        .ok_or(ApiError::NotFound)?;
    let actor_role = Role::parse(&actor.role).ok_or(ApiError::Forbidden)?;
    let target_role = Role::parse(&target.role).ok_or(ApiError::Forbidden)?;
    if target_role == Role::Owner {
        return Err(ApiError::Forbidden);
    }
    // Всё валидируем до записи.
    let new_role: Option<Role> = match &req.role {
        Some(role_s) => {
            if actor_role != Role::Owner {
                return Err(ApiError::Forbidden);
            }
            let r = Role::parse(role_s)
                .ok_or_else(|| ApiError::BadRequest("role: admin|member".into()))?;
            if r == Role::Owner {
                return Err(ApiError::BadRequest(
                    "owner передать нельзя через этот запрос".into(),
                ));
            }
            Some(r)
        }
        None => None,
    };
    if req.banned.is_some() && actor_role.rank() <= target_role.rank() && actor_role != Role::Owner
    {
        return Err(ApiError::Forbidden);
    }
    if req.muted_minutes.is_some()
        && actor_role.rank() <= target_role.rank()
        && actor_role != Role::Owner
    {
        return Err(ApiError::Forbidden);
    }
    let muted_until: Option<Option<String>> = match req.muted_minutes {
        Some(mins) => {
            if !(0..=MUTE_MAX_MINUTES).contains(&mins) {
                return Err(ApiError::BadRequest(format!(
                    "muted_minutes: 0..{MUTE_MAX_MINUTES} (0 — снять мут)"
                )));
            }
            Some(if mins == 0 {
                None
            } else {
                Some(now_plus_minutes(mins))
            })
        }
        None => None,
    };
    let mut tx = state.pool.begin().await?;
    if let Some(role) = new_role {
        sqlx::query("UPDATE chat_members SET role=? WHERE chat_id=? AND user_id=?")
            .bind(role.as_str())
            .bind(&id)
            .bind(&target_id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(banned) = req.banned {
        sqlx::query("UPDATE chat_members SET banned=? WHERE chat_id=? AND user_id=?")
            .bind(if banned { 1 } else { 0 })
            .bind(&id)
            .bind(&target_id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(until) = muted_until {
        sqlx::query("UPDATE chat_members SET muted_until=? WHERE chat_id=? AND user_id=?")
            .bind(until)
            .bind(&id)
            .bind(&target_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    state.emit(WsEvent::MemberUpdated {
        chat_id: id.clone(),
        affected_user: Some(target_id),
    });
    Ok(Json(json!({ "ok": true })))
}

pub async fn remove_member(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path((id, target_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    if c.kind == "dm" {
        return Err(ApiError::Forbidden);
    }
    let actor = get_member(&state.pool, &id, &uid)
        .await
        .ok_or(ApiError::Forbidden)?;
    if uid != target_id {
        if actor.banned != 0 {
            return Err(ApiError::Forbidden);
        }
        let actor_role = Role::parse(&actor.role).ok_or(ApiError::Forbidden)?;
        let target = get_member(&state.pool, &id, &target_id)
            .await
            .ok_or(ApiError::NotFound)?;
        let target_role = Role::parse(&target.role).ok_or(ApiError::Forbidden)?;
        if !actor_role.at_least(&Role::Admin) || actor_role.rank() <= target_role.rank() {
            return Err(ApiError::Forbidden);
        }
        sqlx::query("DELETE FROM chat_members WHERE chat_id=? AND user_id=?")
            .bind(&id)
            .bind(&target_id)
            .execute(&state.pool)
            .await?;
        state.emit(WsEvent::MemberUpdated {
            chat_id: id.clone(),
            affected_user: Some(target_id),
        });
        return Ok(Json(json!({ "ok": true })));
    }

    // Выход из чата самим участником.
    if c.owner_id == uid {
        let mut tx = state.pool.begin().await?;
        let next: Option<(String,)> = sqlx::query_as(
            "SELECT user_id FROM chat_members WHERE chat_id=? AND user_id!=? AND banned=0 \
             ORDER BY CASE role WHEN 'admin' THEN 0 ELSE 1 END, joined_at ASC LIMIT 1",
        )
        .bind(&id)
        .bind(&uid)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((next_id,)) = next {
            sqlx::query("UPDATE chats SET owner_id=? WHERE id=?")
                .bind(&next_id)
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE chat_members SET role='owner' WHERE chat_id=? AND user_id=?")
                .bind(&id)
                .bind(&next_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM chat_members WHERE chat_id=? AND user_id=?")
                .bind(&id)
                .bind(&uid)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            state.emit(WsEvent::MemberUpdated {
                chat_id: id.clone(),
                affected_user: Some(uid),
            });
            return Ok(Json(json!({ "ok": true })));
        }
        // Последний участник — удаляем чат и все его данные одной транзакцией.
        sqlx::query(
            "DELETE FROM reactions WHERE message_id IN (SELECT id FROM messages WHERE chat_id=?)",
        )
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM message_deletions WHERE message_id IN (SELECT id FROM messages WHERE chat_id=?)",
        )
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM messages WHERE chat_id=?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM dm_pairs WHERE chat_id=?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM chat_members WHERE chat_id=?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM chats WHERE id=?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        state.emit(WsEvent::MemberUpdated {
            chat_id: id.clone(),
            affected_user: Some(uid),
        });
        return Ok(Json(json!({ "ok": true, "chat_deleted": true })));
    }
    sqlx::query("DELETE FROM chat_members WHERE chat_id=? AND user_id=?")
        .bind(&id)
        .bind(&target_id)
        .execute(&state.pool)
        .await?;
    state.emit(WsEvent::MemberUpdated {
        chat_id: id.clone(),
        affected_user: Some(target_id),
    });
    Ok(Json(json!({ "ok": true })))
}

pub async fn set_pin(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    Json(req): Json<PinReq>,
) -> ApiResult<Json<Value>> {
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    if c.kind == "dm" {
        let _ = require_member(&state.pool, &id, &uid).await?;
    } else {
        require_role(&state.pool, &id, &uid, &Role::Admin).await?;
    }
    if let Some(mid) = &req.message_id {
        let m = get_message(&state.pool, mid)
            .await
            .ok_or(ApiError::NotFound)?;
        if m.chat_id != id {
            return Err(ApiError::BadRequest("сообщение не из этого чата".into()));
        }
        if m.deleted_for_all != 0 || message_hidden_for(&state.pool, mid, &uid).await {
            return Err(ApiError::BadRequest(
                "нельзя закрепить удалённое сообщение".into(),
            ));
        }
    }
    sqlx::query("UPDATE chats SET pinned_message_id=? WHERE id=?")
        .bind(req.message_id.as_deref())
        .bind(&id)
        .execute(&state.pool)
        .await?;
    state.emit(WsEvent::Pin {
        chat_id: id.clone(),
        message_id: req.message_id.clone(),
    });
    Ok(Json(json!({ "ok": true })))
}

// ---------------- Сообщения ----------------

pub async fn list_messages(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    Query(q): Query<ListQ>,
) -> ApiResult<Json<Value>> {
    require_member(&state.pool, &id, &uid).await?;
    let limit = q.limit.unwrap_or(100).clamp(1, 200);
    let since: Option<String> = match &q.before {
        Some(bid) => {
            let bm = get_message(&state.pool, bid)
                .await
                .ok_or_else(|| ApiError::BadRequest("before: сообщение не найдено".into()))?;
            if bm.chat_id != id {
                return Err(ApiError::BadRequest(
                    "before: сообщение из другого чата".into(),
                ));
            }
            Some(bm.created_at)
        }
        None => None,
    };
    let mut rows: Vec<MessageRow> = sqlx::query_as::<_, MessageRow>(
        "SELECT m.* FROM messages m LEFT JOIN message_deletions d ON d.message_id=m.id AND d.user_id=? \
         WHERE m.chat_id=? AND m.deleted_for_all=0 AND d.user_id IS NULL AND (? IS NULL OR m.created_at < ?) \
         ORDER BY m.created_at DESC, m.rowid DESC LIMIT ?",
    )
    .bind(&uid)
    .bind(&id)
    .bind(since.as_deref())
    .bind(since.as_deref())
    .bind(limit + 1)
    .fetch_all(&state.pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    let mut out = Vec::new();
    for m in rows.iter().rev() {
        out.push(serde_json::to_value(message_dto(&state, m, &uid).await)?);
    }
    // Закреплённое сообщение отдаём, только если оно существует и видимо этому пользователю.
    let c = get_chat(&state.pool, &id).await;
    let pinned_message_id: Option<String> =
        match c.as_ref().and_then(|x| x.pinned_message_id.clone()) {
            Some(pid) => match get_message(&state.pool, &pid).await {
                Some(pm)
                    if pm.chat_id == id
                        && pm.deleted_for_all == 0
                        && !message_hidden_for(&state.pool, &pid, &uid).await =>
                {
                    Some(pid)
                }
                _ => None,
            },
            None => None,
        };
    Ok(Json(json!({
        "messages": out,
        "pinned_message_id": pinned_message_id,
        "has_more": has_more
    })))
}

pub async fn create_message(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    Json(req): Json<CreateMessageReq>,
) -> ApiResult<Json<Value>> {
    if !state.rate_ok(&format!("msg:{uid}"), 120).await {
        return Err(ApiError::TooMany);
    }
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    check_post_permission(&state, &c, &uid).await?;
    let kind = req.kind.as_deref().unwrap_or("text").to_string();
    if !matches!(
        kind.as_str(),
        "text" | "photo" | "file" | "voice" | "video_note" | "sticker"
    ) {
        return Err(ApiError::BadRequest(
            "неподдерживаемый тип сообщения".into(),
        ));
    }
    let body = validate_message_body(req.body.as_deref().unwrap_or("")).map_err(ApiError::from)?;
    let media_url: Option<String> = req
        .media_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let is_media_kind = matches!(kind.as_str(), "photo" | "file" | "voice" | "video_note");
    if !is_media_kind {
        if media_url.is_some()
            || req.media_name.is_some()
            || req.media_mime.is_some()
            || req.media_size.is_some()
            || req.duration_sec.is_some()
        {
            return Err(ApiError::BadRequest(
                "медиа-поля допустимы только для медиа-сообщений".into(),
            ));
        }
        if body.is_empty() {
            return Err(ApiError::BadRequest(if kind == "sticker" {
                "стикер не может быть пустым".into()
            } else {
                "пустое сообщение".into()
            }));
        }
    } else {
        let url = media_url.as_deref().ok_or_else(|| {
            ApiError::BadRequest("нужен media_url (сначала POST /api/media/upload)".into())
        })?;
        if !kind_accepts_media(&kind, url) {
            return Err(ApiError::BadRequest(
                "тип медиа не соответствует сообщению или URL недопустим".into(),
            ));
        }
        if let Some(name) = local_media_name(url) {
            let path = std::path::Path::new(&state.cfg.upload_dir).join(name);
            if tokio::fs::metadata(&path).await.is_err() {
                return Err(ApiError::BadRequest(
                    "файл не найден: сначала загрузите его через /api/media/upload".into(),
                ));
            }
        }
    }
    if req
        .media_size
        .is_some_and(|size| !(0..=25 * 1024 * 1024).contains(&size))
    {
        return Err(ApiError::BadRequest(
            "размер медиа вне допустимого диапазона".into(),
        ));
    }
    if req
        .duration_sec
        .is_some_and(|duration| !(0..=3600).contains(&duration))
    {
        return Err(ApiError::BadRequest(
            "длительность медиа вне допустимого диапазона".into(),
        ));
    }
    let media_name: Option<String> = if is_media_kind {
        match req.media_name.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(raw) => Some(sanitize_original_name(raw)),
            None => media_url
                .as_deref()
                .and_then(local_media_name)
                .map(str::to_string),
        }
    } else {
        None
    };
    let media_mime: Option<String> = if is_media_kind {
        match req
            .media_mime
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(m) => {
                if !is_allowed_mime(m) {
                    return Err(ApiError::BadRequest("недопустимый media_mime".into()));
                }
                if let Some(name) = media_url.as_deref().and_then(local_media_name) {
                    let expected = mime_for_name(name).unwrap_or("");
                    if m != expected {
                        return Err(ApiError::BadRequest(
                            "media_mime не совпадает с загруженным файлом".into(),
                        ));
                    }
                }
                Some(m.to_string())
            }
            None => media_url
                .as_deref()
                .and_then(local_media_name)
                .and_then(mime_for_name)
                .map(str::to_string),
        }
    } else {
        None
    };
    if let Some(rid) = &req.reply_to_id {
        let r = get_message(&state.pool, rid)
            .await
            .ok_or(ApiError::NotFound)?;
        if r.chat_id != id {
            return Err(ApiError::BadRequest("reply не из этого чата".into()));
        }
        if r.deleted_for_all != 0 || message_hidden_for(&state.pool, rid, &uid).await {
            return Err(ApiError::BadRequest(
                "нельзя ответить на удалённое сообщение".into(),
            ));
        }
    }
    let mid = uuid::Uuid::new_v4().to_string();
    let ts = now();
    sqlx::query(
        "INSERT INTO messages(id,chat_id,sender_id,kind,body,media_url,media_name,media_mime,media_size,duration_sec,reply_to_id,created_at) \
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&mid)
    .bind(&id)
    .bind(&uid)
    .bind(&kind)
    .bind(&body)
    .bind(media_url.as_deref())
    .bind(media_name.as_deref())
    .bind(media_mime.as_deref())
    .bind(req.media_size.unwrap_or(0))
    .bind(req.duration_sec.unwrap_or(0))
    .bind(req.reply_to_id.as_deref())
    .bind(&ts)
    .execute(&state.pool)
    .await?;
    // Автор прочитал своё сообщение
    sqlx::query("UPDATE chat_members SET last_read_message_id=? WHERE chat_id=? AND user_id=?")
        .bind(&mid)
        .bind(&id)
        .bind(&uid)
        .execute(&state.pool)
        .await?;
    let m = get_message(&state.pool, &mid)
        .await
        .ok_or(ApiError::NotFound)?;
    let dto = message_dto(&state, &m, &uid).await;
    state.emit(WsEvent::NewMessage {
        chat_id: id.clone(),
        message_id: mid.clone(),
    });
    Ok(Json(serde_json::to_value(dto)?))
}

pub async fn edit_message(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(mid): Path<String>,
    Json(req): Json<EditMessageReq>,
) -> ApiResult<Json<Value>> {
    let m = get_message(&state.pool, &mid)
        .await
        .ok_or(ApiError::NotFound)?;
    let _ = require_member(&state.pool, &m.chat_id, &uid).await?;
    if m.sender_id != uid {
        return Err(ApiError::Forbidden);
    }
    if m.deleted_for_all != 0 || message_hidden_for(&state.pool, &mid, &uid).await {
        return Err(ApiError::NotFound);
    }
    if !matches!(m.kind.as_str(), "text" | "sticker") {
        return Err(ApiError::BadRequest(
            "редактировать можно только текст или стикер".into(),
        ));
    }
    let body = validate_message_body(&req.body).map_err(ApiError::from)?;
    if body.is_empty() {
        return Err(ApiError::BadRequest("пустое сообщение".into()));
    }
    sqlx::query("UPDATE messages SET body=?, edited_at=? WHERE id=?")
        .bind(&body)
        .bind(now())
        .bind(&mid)
        .execute(&state.pool)
        .await?;
    let m = get_message(&state.pool, &mid)
        .await
        .ok_or(ApiError::NotFound)?;
    let dto = message_dto(&state, &m, &uid).await;
    state.emit(WsEvent::EditMessage {
        chat_id: m.chat_id.clone(),
        message_id: mid.clone(),
    });
    Ok(Json(serde_json::to_value(dto)?))
}

pub async fn delete_message(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(mid): Path<String>,
    Query(q): Query<ListQ>,
) -> ApiResult<Json<Value>> {
    let m = get_message(&state.pool, &mid)
        .await
        .ok_or(ApiError::NotFound)?;
    let _ = require_member(&state.pool, &m.chat_id, &uid).await?;
    let scope = q.scope.as_deref().unwrap_or("me");
    let for_all = match scope {
        "me" => false,
        "all" => true,
        _ => return Err(ApiError::BadRequest("scope: me|all".into())),
    };
    if for_all {
        // В личном чате удалять «у всех» может только автор; в группах/каналах — ещё и админы.
        let moderator = if let Some(chat) = get_chat(&state.pool, &m.chat_id).await {
            if chat.kind == "dm" {
                false
            } else {
                get_member(&state.pool, &m.chat_id, &uid)
                    .await
                    .map(|x| {
                        x.banned == 0
                            && Role::parse(&x.role)
                                .map(|r| r.at_least(&Role::Admin))
                                .unwrap_or(false)
                    })
                    .unwrap_or(false)
            }
        } else {
            false
        };
        if m.sender_id != uid && !moderator {
            return Err(ApiError::Forbidden);
        }
        sqlx::query("UPDATE messages SET deleted_for_all=1 WHERE id=?")
            .bind(&mid)
            .execute(&state.pool)
            .await?;
        sqlx::query("UPDATE chats SET pinned_message_id=NULL WHERE id=? AND pinned_message_id=?")
            .bind(&m.chat_id)
            .bind(&mid)
            .execute(&state.pool)
            .await?;
    } else {
        sqlx::query("INSERT OR IGNORE INTO message_deletions(message_id,user_id) VALUES(?,?)")
            .bind(&mid)
            .bind(&uid)
            .execute(&state.pool)
            .await?;
    }
    state.emit(WsEvent::DeleteMessage {
        chat_id: m.chat_id.clone(),
        message_id: mid.clone(),
        for_all,
        for_user: if for_all { None } else { Some(uid.clone()) },
    });
    Ok(Json(json!({ "ok": true, "for_all": for_all })))
}

pub async fn react_message(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(mid): Path<String>,
    Json(req): Json<ReactReq>,
) -> ApiResult<Json<Value>> {
    if !state.rate_ok(&format!("react:{uid}"), 120).await {
        return Err(ApiError::TooMany);
    }
    let m = get_message(&state.pool, &mid)
        .await
        .ok_or(ApiError::NotFound)?;
    let _ = require_member(&state.pool, &m.chat_id, &uid).await?;
    if m.deleted_for_all != 0 || message_hidden_for(&state.pool, &mid, &uid).await {
        return Err(ApiError::NotFound);
    }
    if let Some(c) = get_chat(&state.pool, &m.chat_id).await {
        if c.kind == "dm" && dm_blocked(&state, &c.id, &uid).await {
            return Err(ApiError::Forbidden);
        }
    }
    let emoji = req.emoji.trim().to_string();
    let count = emoji.chars().count();
    if count == 0 || count > 8 || emoji.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ApiError::BadRequest(
            "emoji: от 1 до 8 символов без пробелов".into(),
        ));
    }
    let existing: Option<(String,)> =
        sqlx::query_as("SELECT emoji FROM reactions WHERE message_id=? AND user_id=? AND emoji=?")
            .bind(&mid)
            .bind(&uid)
            .bind(&emoji)
            .fetch_optional(&state.pool)
            .await?;
    if existing.is_some() {
        sqlx::query("DELETE FROM reactions WHERE message_id=? AND user_id=? AND emoji=?")
            .bind(&mid)
            .bind(&uid)
            .bind(&emoji)
            .execute(&state.pool)
            .await?;
    } else {
        sqlx::query("INSERT OR IGNORE INTO reactions(message_id,user_id,emoji) VALUES(?,?,?)")
            .bind(&mid)
            .bind(&uid)
            .bind(&emoji)
            .execute(&state.pool)
            .await?;
    }
    state.emit(WsEvent::Reaction {
        chat_id: m.chat_id.clone(),
        message_id: mid.clone(),
        actor_id: uid.clone(),
    });
    let reactions = reaction_dtos(&state, &mid, &uid).await;
    Ok(Json(json!({ "reactions": reactions })))
}

pub async fn forward_message(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(mid): Path<String>,
    Json(req): Json<ForwardReq>,
) -> ApiResult<Json<Value>> {
    if !state.rate_ok(&format!("forward:{uid}"), 60).await {
        return Err(ApiError::TooMany);
    }
    let src = get_message(&state.pool, &mid)
        .await
        .ok_or(ApiError::NotFound)?;
    if src.deleted_for_all != 0 || message_hidden_for(&state.pool, &mid, &uid).await {
        return Err(ApiError::Forbidden);
    }
    let _ = require_member(&state.pool, &src.chat_id, &uid).await?;
    let target = get_chat(&state.pool, &req.chat_id)
        .await
        .ok_or(ApiError::NotFound)?;
    check_post_permission(&state, &target, &uid).await?;
    let new_id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO messages(id,chat_id,sender_id,kind,body,media_url,media_name,media_mime,media_size,duration_sec,forwarded_from_id,created_at) \
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&new_id)
    .bind(&req.chat_id)
    .bind(&uid)
    .bind(&src.kind)
    .bind(&src.body)
    .bind(&src.media_url)
    .bind(&src.media_name)
    .bind(&src.media_mime)
    .bind(src.media_size)
    .bind(src.duration_sec)
    .bind(&src.sender_id)
    .bind(now())
    .execute(&state.pool)
    .await?;
    sqlx::query("UPDATE chat_members SET last_read_message_id=? WHERE chat_id=? AND user_id=?")
        .bind(&new_id)
        .bind(&req.chat_id)
        .bind(&uid)
        .execute(&state.pool)
        .await?;
    let m = get_message(&state.pool, &new_id)
        .await
        .ok_or(ApiError::NotFound)?;
    let dto = message_dto(&state, &m, &uid).await;
    state.emit(WsEvent::NewMessage {
        chat_id: req.chat_id.clone(),
        message_id: new_id.clone(),
    });
    Ok(Json(serde_json::to_value(dto)?))
}

pub async fn mark_read(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    Json(req): Json<ReadReq>,
) -> ApiResult<Json<Value>> {
    let _ = require_member(&state.pool, &id, &uid).await?;
    let m = get_message(&state.pool, &req.message_id)
        .await
        .ok_or(ApiError::NotFound)?;
    if m.chat_id != id {
        return Err(ApiError::BadRequest("сообщение не из этого чата".into()));
    }
    if m.deleted_for_all != 0 || message_hidden_for(&state.pool, &req.message_id, &uid).await {
        return Err(ApiError::BadRequest("сообщение удалено или скрыто".into()));
    }
    // Отметка «прочитано» только двигается вперёд.
    let res = sqlx::query(
        "UPDATE chat_members SET last_read_message_id=? \
         WHERE chat_id=? AND user_id=? AND ( \
           last_read_message_id IS NULL \
           OR COALESCE((SELECT created_at FROM messages WHERE id=chat_members.last_read_message_id), '') < ? \
         )",
    )
    .bind(&req.message_id)
    .bind(&id)
    .bind(&uid)
    .bind(&m.created_at)
    .execute(&state.pool)
    .await?;
    if res.rows_affected() > 0 {
        state.emit(WsEvent::Read {
            chat_id: id.clone(),
            user_id: uid.clone(),
            message_id: req.message_id.clone(),
        });
    }
    Ok(Json(json!({ "ok": true })))
}

pub async fn typing(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    if !state.rate_ok(&format!("typing:{uid}"), 60).await {
        return Err(ApiError::TooMany);
    }
    let c = get_chat(&state.pool, &id).await.ok_or(ApiError::NotFound)?;
    let _ = check_post_permission(&state, &c, &uid).await?;
    let u = get_user(&state.pool, &uid)
        .await
        .ok_or(ApiError::NotFound)?;
    state.emit(WsEvent::Typing {
        chat_id: id,
        user_id: uid,
        user_name: u.display_name,
    });
    Ok(Json(json!({ "ok": true })))
}

pub async fn search_in_chat(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    Query(q): Query<ListQ>,
) -> ApiResult<Json<Value>> {
    let _ = require_member(&state.pool, &id, &uid).await?;
    let query = q.q.unwrap_or_default().trim().to_string();
    if query.chars().count() < 2 {
        return Ok(Json(json!({ "messages": [] })));
    }
    // Фильтрация в Rust: SQLite LIKE/lower() не умеет Unicode-регистр (кириллицу),
    // а % и _ трактует как шаблоны. Смотрим последние 5000 видимых сообщений чата.
    let needle = query.to_lowercase();
    let rows: Vec<MessageRow> = sqlx::query_as::<_, MessageRow>(
        "SELECT m.* FROM messages m LEFT JOIN message_deletions d ON d.message_id=m.id AND d.user_id=? \
         WHERE m.chat_id=? AND m.deleted_for_all=0 AND d.user_id IS NULL \
         ORDER BY m.created_at DESC, m.rowid DESC LIMIT 5000",
    )
    .bind(&uid)
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;
    let mut matched: Vec<MessageRow> = Vec::new();
    for m in rows {
        let in_body = m.body.to_lowercase().contains(&needle);
        let in_name = m
            .media_name
            .as_deref()
            .is_some_and(|n| n.to_lowercase().contains(&needle));
        if in_body || in_name {
            matched.push(m);
            if matched.len() >= 100 {
                break;
            }
        }
    }
    matched.reverse();
    let mut out = Vec::new();
    for m in &matched {
        out.push(serde_json::to_value(message_dto(&state, m, &uid).await)?);
    }
    Ok(Json(json!({ "messages": out })))
}

pub async fn mute_chat(
    State(state): State<AppState>,
    Auth(uid): Auth,
    Path(id): Path<String>,
    Json(req): Json<MuteReq>,
) -> ApiResult<Json<Value>> {
    let _ = require_member(&state.pool, &id, &uid).await?;
    sqlx::query("UPDATE chat_members SET pin_muted=? WHERE chat_id=? AND user_id=?")
        .bind(if req.muted { 1 } else { 0 })
        .bind(&id)
        .bind(&uid)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({ "ok": true, "muted": req.muted })))
}

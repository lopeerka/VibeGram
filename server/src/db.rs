use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use sqlx::FromRow;
use vibegram_core::*;

pub const MIGRATION: &str = include_str!("../../migration/001_init.sql");

pub fn now() -> String {
    // Единый формат с nanoseconds для ВСЕХ временных меток: лексикографическое
    // сравнение строк в SQLite тогда совпадает с хронологическим.
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)
}
pub fn now_plus_days(days: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::days(days))
        .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)
}
pub fn now_plus_minutes(min: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::minutes(min))
        .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)
}

#[derive(Debug, Clone, FromRow)]
pub struct UserRow {
    pub id: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub username: Option<String>,
    pub password_hash: String,
    pub display_name: String,
    pub bio: String,
    pub avatar_url: Option<String>,
    pub last_seen_at: Option<String>,
    pub last_seen_privacy: String,
    pub photo_privacy: String,
    pub invite_privacy: String,
    pub theme: String,
    pub accent: String,
    pub font_size: i64,
    pub lang: String,
    pub notif_enabled: i64,
    pub notif_sound: i64,
    pub notif_preview: i64,
    pub created_at: String,
}
#[derive(Debug, Clone, FromRow)]
pub struct ChatRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub owner_id: String,
    pub invite_token: Option<String>,
    pub is_public: i64,
    pub pinned_message_id: Option<String>,
    pub created_at: String,
}
#[derive(Debug, Clone, FromRow)]
pub struct MemberRow {
    pub chat_id: String,
    pub user_id: String,
    pub role: String,
    pub muted_until: Option<String>,
    pub banned: i64,
    pub pin_muted: i64,
    pub last_read_message_id: Option<String>,
    pub joined_at: String,
}
#[derive(Debug, Clone, FromRow)]
pub struct MessageRow {
    pub id: String,
    pub chat_id: String,
    pub sender_id: String,
    pub kind: String,
    pub body: String,
    pub media_url: Option<String>,
    pub media_name: Option<String>,
    pub media_mime: Option<String>,
    pub media_size: i64,
    pub duration_sec: i64,
    pub reply_to_id: Option<String>,
    pub forwarded_from_id: Option<String>,
    pub edited_at: Option<String>,
    pub deleted_for_all: i64,
    pub created_at: String,
}

pub async fn init_db(pool: &sqlx::SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(MIGRATION).execute(pool).await?;
    Ok(())
}
pub async fn get_user(pool: &sqlx::SqlitePool, id: &str) -> Option<UserRow> {
    sqlx::query_as::<_, UserRow>("SELECT * FROM users WHERE id=?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}
pub async fn get_chat(pool: &sqlx::SqlitePool, id: &str) -> Option<ChatRow> {
    sqlx::query_as::<_, ChatRow>("SELECT * FROM chats WHERE id=?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}
pub async fn get_message(pool: &sqlx::SqlitePool, id: &str) -> Option<MessageRow> {
    sqlx::query_as::<_, MessageRow>("SELECT * FROM messages WHERE id=?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}
pub async fn get_member(
    pool: &sqlx::SqlitePool,
    chat_id: &str,
    user_id: &str,
) -> Option<MemberRow> {
    sqlx::query_as::<_, MemberRow>("SELECT * FROM chat_members WHERE chat_id=? AND user_id=?")
        .bind(chat_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}
pub async fn require_member(
    pool: &sqlx::SqlitePool,
    chat_id: &str,
    user_id: &str,
) -> ApiResult<MemberRow> {
    let member = get_member(pool, chat_id, user_id)
        .await
        .ok_or(ApiError::Forbidden)?;
    if member.banned != 0 {
        return Err(ApiError::Forbidden);
    }
    Ok(member)
}
pub async fn require_role(
    pool: &sqlx::SqlitePool,
    chat_id: &str,
    user_id: &str,
    min: &Role,
) -> ApiResult<MemberRow> {
    let m = require_member(pool, chat_id, user_id).await?;
    if m.banned != 0 {
        return Err(ApiError::Forbidden);
    }
    let role = Role::parse(&m.role).ok_or(ApiError::Forbidden)?;
    if !role.at_least(min) {
        return Err(ApiError::Forbidden);
    }
    Ok(m)
}
pub async fn is_blocked(pool: &sqlx::SqlitePool, a: &str, b: &str) -> bool {
    let r: Option<(i64,)> = sqlx::query_as(
        "SELECT COUNT(*) FROM blocks WHERE (blocker_id=? AND blocked_id=?) OR (blocker_id=? AND blocked_id=?)",
    )
    .bind(a).bind(b).bind(b).bind(a).fetch_optional(pool).await.ok().flatten();
    r.map(|x| x.0 > 0).unwrap_or(false)
}
pub async fn is_muted(m: &MemberRow) -> bool {
    match &m.muted_until {
        None => false,
        Some(t) => t.as_str() > now().as_str(),
    }
}

/// DTO пользователя с учётом приватности по отношению к viewer.
pub async fn user_dto(state: &AppState, row: &UserRow, viewer_id: &str) -> UserDto {
    let me = row.id == viewer_id;
    let blocked = !me && is_blocked(&state.pool, viewer_id, &row.id).await;
    let mut online = state.is_online(&row.id).await;
    let mut last_seen = row.last_seen_at.clone();
    let mut avatar = row.avatar_url.clone();
    let mut bio = row.bio.clone();
    let mut last_seen_privacy = row.last_seen_privacy.clone();
    let mut photo_privacy = row.photo_privacy.clone();
    let mut invite_privacy = row.invite_privacy.clone();
    let mut theme = row.theme.clone();
    let mut accent = row.accent.clone();
    let mut font_size = row.font_size;
    let mut lang = row.lang.clone();
    let mut notif_enabled = row.notif_enabled != 0;
    let mut notif_sound = row.notif_sound != 0;
    let mut notif_preview = row.notif_preview != 0;
    if !me {
        // Настройки интерфейса/уведомлений и приватности — личные, не раскрываем их другим.
        last_seen_privacy = "everyone".into();
        photo_privacy = "everyone".into();
        invite_privacy = "everyone".into();
        theme = "dark".into();
        accent = "#6f8da8".into();
        font_size = 16;
        lang = "ru".into();
        notif_enabled = false;
        notif_sound = false;
        notif_preview = false;
        let needs_contact = row.last_seen_privacy == "contacts"
            || row.photo_privacy == "contacts"
            || row.invite_privacy == "contacts";
        let is_contact = if needs_contact && !blocked {
            let count: Option<(i64,)> = sqlx::query_as(
                "SELECT COUNT(*) FROM chat_members a JOIN chat_members b ON a.chat_id=b.chat_id \
                 JOIN chats c ON c.id=a.chat_id WHERE a.user_id=? AND b.user_id=? \
                 AND c.kind='dm' AND a.banned=0 AND b.banned=0",
            )
            .bind(viewer_id)
            .bind(&row.id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
            count.is_some_and(|v| v.0 > 0)
        } else {
            false
        };
        if blocked
            || row.last_seen_privacy == "nobody"
            || (row.last_seen_privacy == "contacts" && !is_contact)
        {
            online = false;
            last_seen = None;
        }
        if blocked
            || row.photo_privacy == "nobody"
            || (row.photo_privacy == "contacts" && !is_contact)
        {
            avatar = None;
        }
        if blocked {
            bio.clear();
        }
    }
    UserDto {
        id: row.id.clone(),
        display_name: row.display_name.clone(),
        username: row.username.clone(),
        bio,
        avatar_url: avatar,
        email: if me { row.email.clone() } else { None },
        phone: if me { row.phone.clone() } else { None },
        online,
        last_seen_at: last_seen,
        last_seen_privacy,
        photo_privacy,
        invite_privacy,
        theme,
        accent,
        font_size,
        lang,
        notif_enabled,
        notif_sound,
        notif_preview,
        created_at: row.created_at.clone(),
    }
}

pub fn kind_label(m: &MessageRow) -> String {
    if !m.body.is_empty() {
        return m.body.clone();
    }
    match m.kind.as_str() {
        "photo" => "📷 Фото".into(),
        "voice" => "🎙 Голосовое сообщение".into(),
        "video_note" => "🎥 Видеосообщение".into(),
        "file" => m.media_name.clone().unwrap_or_else(|| "Файл".into()),
        "sticker" => "Стикер".into(),
        _ => m.body.clone(),
    }
}

/// Ссылается ли кто-то на локальный медиафайл: сообщения, аватары чатов или пользователей.
/// При ошибке БД возвращает `true` — файл считается занятым и не удаляется.
pub async fn media_in_use(pool: &sqlx::SqlitePool, url: &str) -> bool {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM messages WHERE media_url=?) \
              + (SELECT COUNT(*) FROM chats WHERE avatar_url=?) \
              + (SELECT COUNT(*) FROM users WHERE avatar_url=?)",
    )
    .bind(url)
    .bind(url)
    .bind(url)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    row.map(|x| x.0 > 0).unwrap_or(true)
}

/// Скрыто ли сообщение лично для пользователя (удаление «у себя»).
pub async fn message_hidden_for(pool: &sqlx::SqlitePool, message_id: &str, user_id: &str) -> bool {
    let row: Option<(i64,)> =
        sqlx::query_as("SELECT COUNT(*) FROM message_deletions WHERE message_id=? AND user_id=?")
            .bind(message_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
    row.is_some_and(|x| x.0 > 0)
}

/// Реакции сообщения с личным флагом `mine` для конкретного viewer.
pub async fn reaction_dtos(
    state: &AppState,
    message_id: &str,
    viewer_id: &str,
) -> Vec<ReactionDto> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT emoji, user_id FROM reactions WHERE message_id=? ORDER BY emoji")
            .bind(message_id)
            .fetch_all(&state.pool)
            .await
            .unwrap_or_default();
    let mut reactions: Vec<ReactionDto> = Vec::new();
    for (emoji, uid) in rows {
        if let Some(r) = reactions.iter_mut().find(|r| r.emoji == emoji) {
            r.count += 1;
            if uid == viewer_id {
                r.mine = true;
            }
        } else {
            reactions.push(ReactionDto {
                emoji,
                count: 1,
                mine: uid == viewer_id,
            });
        }
    }
    reactions
}

pub async fn message_dto(state: &AppState, m: &MessageRow, viewer_id: &str) -> MessageDto {
    let sender = get_user(&state.pool, &m.sender_id).await;
    let (sname, suser, savatar) = match &sender {
        Some(u) => {
            let dto = user_dto(state, u, viewer_id).await;
            (dto.display_name, dto.username, dto.avatar_url)
        }
        None => ("?".into(), None, None),
    };
    let reactions = reaction_dtos(state, &m.id, viewer_id).await;
    // Превью ответа
    let mut reply_preview = None;
    if let Some(rid) = &m.reply_to_id {
        if let Some(r) = get_message(&state.pool, rid).await {
            if r.deleted_for_all == 0 && !message_hidden_for(&state.pool, rid, viewer_id).await {
                reply_preview = Some(kind_label(&r));
            }
        }
    }
    let forwarded_from_name = match &m.forwarded_from_id {
        Some(fid) => get_user(&state.pool, fid).await.map(|u| u.display_name),
        None => None,
    };
    // Прочитано: участники, чей last_read не раньше этого сообщения, кроме автора
    let read_by_count: i64 = sqlx::query_as::<_, (i64,)>(
        "SELECT COUNT(*) FROM chat_members cm JOIN messages lm ON lm.id=cm.last_read_message_id \
         WHERE cm.chat_id=? AND cm.user_id!=? AND cm.banned=0 AND lm.created_at>=?",
    )
    .bind(&m.chat_id)
    .bind(&m.sender_id)
    .bind(&m.created_at)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
    .map(|x| x.0)
    .unwrap_or(0);

    MessageDto {
        id: m.id.clone(),
        chat_id: m.chat_id.clone(),
        sender_id: m.sender_id.clone(),
        sender_name: sname,
        sender_username: suser,
        sender_avatar: savatar,
        kind: m.kind.clone(),
        body: m.body.clone(),
        media_url: m.media_url.clone(),
        media_name: m.media_name.clone(),
        media_mime: m.media_mime.clone(),
        media_size: m.media_size,
        duration_sec: m.duration_sec,
        reply_to_id: m.reply_to_id.clone(),
        reply_preview,
        forwarded_from_id: m.forwarded_from_id.clone(),
        forwarded_from_name,
        reactions,
        read_by_count,
        edited_at: m.edited_at.clone(),
        mine: m.sender_id == viewer_id,
        created_at: m.created_at.clone(),
    }
}

pub async fn chat_dto(state: &AppState, c: &ChatRow, viewer_id: &str) -> ChatDto {
    let member_count: i64 = sqlx::query_as::<_, (i64,)>(
        "SELECT COUNT(*) FROM chat_members WHERE chat_id=? AND banned=0",
    )
    .bind(&c.id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten()
    .map(|x| x.0)
    .unwrap_or(0);
    let me = get_member(&state.pool, &c.id, viewer_id).await;
    // Последнее видимое сообщение
    let last: Option<MessageRow> = sqlx::query_as::<_, MessageRow>(
        "SELECT m.* FROM messages m LEFT JOIN message_deletions d ON d.message_id=m.id AND d.user_id=? \
         WHERE m.chat_id=? AND m.deleted_for_all=0 AND d.user_id IS NULL ORDER BY m.created_at DESC LIMIT 1",
    )
    .bind(viewer_id).bind(&c.id).fetch_optional(&state.pool).await.ok().flatten();
    let last_message = match &last {
        Some(m) => Some(Box::new(message_dto(state, m, viewer_id).await)),
        None => None,
    };
    // Непрочитанные (после last_read)
    let unread_count: i64 = if let Some(mb) = &me {
        let since = match &mb.last_read_message_id {
            Some(mid) => get_message(&state.pool, mid)
                .await
                .map(|x| x.created_at)
                .unwrap_or_default(),
            None => String::new(),
        };
        sqlx::query_as::<_, (i64,)>(
            "SELECT COUNT(*) FROM messages m LEFT JOIN message_deletions d ON d.message_id=m.id AND d.user_id=? \
             WHERE m.chat_id=? AND m.sender_id!=? AND m.deleted_for_all=0 AND d.user_id IS NULL AND m.created_at>?",
        )
        .bind(viewer_id).bind(&c.id).bind(viewer_id).bind(since)
        .fetch_optional(&state.pool).await.ok().flatten().map(|x| x.0).unwrap_or(0)
    } else {
        0
    };
    // Собеседник для DM
    let mut peer = None;
    if c.kind == "dm" {
        let other: Option<String> = sqlx::query_as::<_, (String,)>(
            "SELECT user_id FROM chat_members WHERE chat_id=? AND user_id!=? LIMIT 1",
        )
        .bind(&c.id)
        .bind(viewer_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten()
        .map(|x| x.0);
        if let Some(pid) = other {
            if let Some(u) = get_user(&state.pool, &pid).await {
                peer = Some(Box::new(user_dto(state, &u, viewer_id).await));
            }
        }
    }
    // Закреп показываем, только если сообщение ещё существует, не удалено
    // и не скрыто лично для этого пользователя.
    let pinned_message_id: Option<String> = match c.pinned_message_id.as_deref() {
        Some(pid) => match get_message(&state.pool, pid).await {
            Some(pm)
                if pm.chat_id == c.id
                    && pm.deleted_for_all == 0
                    && !message_hidden_for(&state.pool, pid, viewer_id).await =>
            {
                Some(pid.to_string())
            }
            _ => None,
        },
        None => None,
    };

    ChatDto {
        id: c.id.clone(),
        kind: c.kind.clone(),
        title: c.title.clone(),
        description: c.description.clone(),
        username: c.username.clone(),
        avatar_url: c.avatar_url.clone(),
        owner_id: c.owner_id.clone(),
        is_public: c.is_public != 0,
        invite_token: c.invite_token.clone(),
        member_count,
        my_role: me.as_ref().map(|x| x.role.clone()),
        muted: me.as_ref().map(|x| x.pin_muted != 0).unwrap_or(false),
        banned: me.as_ref().map(|x| x.banned != 0).unwrap_or(false),
        created_at: c.created_at.clone(),
        last_message,
        unread_count,
        peer,
        pinned_message_id,
    }
}

use crate::auth::{session_active, verify_access, Claims};
use crate::db::{
    get_chat, get_member, get_message, get_user, is_blocked, is_muted, message_dto,
    message_hidden_for, now, reaction_dtos,
};
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use vibegram_core::{Role, WsEvent};

async fn active_member(state: &AppState, chat_id: &str, viewer_id: &str) -> bool {
    get_member(&state.pool, chat_id, viewer_id)
        .await
        .is_some_and(|m| m.banned == 0)
}

async fn presence_visible(state: &AppState, viewer_id: &str, target_id: &str) -> bool {
    if viewer_id == target_id {
        return false;
    }
    let Some(target) = get_user(&state.pool, target_id).await else {
        return false;
    };
    if target.last_seen_privacy == "nobody" || is_blocked(&state.pool, viewer_id, target_id).await {
        return false;
    }
    if target.last_seen_privacy == "contacts" {
        let shared_dm: Option<(i64,)> = sqlx::query_as(
            "SELECT COUNT(*) FROM chat_members a JOIN chat_members b ON a.chat_id=b.chat_id \
             JOIN chats c ON c.id=a.chat_id WHERE a.user_id=? AND b.user_id=? \
             AND c.kind='dm' AND a.banned=0 AND b.banned=0",
        )
        .bind(viewer_id)
        .bind(target_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
        return shared_dm.is_some_and(|count| count.0 > 0);
    }
    true
}

/// Персонализирует событие под конкретного получателя и решает, можно ли его отправлять.
/// `None` — событие этому пользователю не положено.
pub async fn render_for_viewer(state: &AppState, viewer_id: &str, ev: &WsEvent) -> Option<Value> {
    match ev {
        WsEvent::NewMessage {
            chat_id,
            message_id,
        }
        | WsEvent::EditMessage {
            chat_id,
            message_id,
        } => {
            if !active_member(state, chat_id, viewer_id).await {
                return None;
            }
            let m = get_message(&state.pool, message_id).await?;
            if m.chat_id != *chat_id || m.deleted_for_all != 0 {
                return None;
            }
            if message_hidden_for(&state.pool, message_id, viewer_id).await {
                return None;
            }
            let dto = message_dto(state, &m, viewer_id).await;
            let typ = if matches!(ev, WsEvent::NewMessage { .. }) {
                "new_message"
            } else {
                "edit_message"
            };
            Some(json!({
                "type": typ,
                "chat_id": chat_id,
                "message": serde_json::to_value(dto).ok()?
            }))
        }
        WsEvent::DeleteMessage {
            chat_id,
            message_id,
            for_all,
            for_user,
        } => {
            if let Some(target) = for_user {
                if target != viewer_id {
                    return None;
                }
            }
            let member = active_member(state, chat_id, viewer_id).await;
            if !member && for_user.as_deref() != Some(viewer_id) {
                return None;
            }
            Some(json!({
                "type": "delete_message",
                "chat_id": chat_id,
                "message_id": message_id,
                "for_all": for_all
            }))
        }
        WsEvent::Reaction {
            chat_id,
            message_id,
            actor_id: _,
        } => {
            if !active_member(state, chat_id, viewer_id).await {
                return None;
            }
            let m = get_message(&state.pool, message_id).await?;
            if m.chat_id != *chat_id
                || m.deleted_for_all != 0
                || message_hidden_for(&state.pool, message_id, viewer_id).await
            {
                return None;
            }
            let reactions = reaction_dtos(state, message_id, viewer_id).await;
            Some(json!({
                "type": "reaction",
                "chat_id": chat_id,
                "message_id": message_id,
                "reactions": serde_json::to_value(reactions).ok()?
            }))
        }
        WsEvent::MemberUpdated {
            chat_id,
            affected_user,
        } => {
            let member = active_member(state, chat_id, viewer_id).await;
            if member || affected_user.as_deref() == Some(viewer_id) {
                serde_json::to_value(ev).ok()
            } else {
                None
            }
        }
        WsEvent::ChatUpdated { chat_id }
        | WsEvent::Typing { chat_id, .. }
        | WsEvent::Read { chat_id, .. }
        | WsEvent::Pin { chat_id, .. } => {
            if active_member(state, chat_id, viewer_id).await {
                serde_json::to_value(ev).ok()
            } else {
                None
            }
        }
        WsEvent::Presence { user_id, online: _ } => {
            if presence_visible(state, viewer_id, user_id).await {
                serde_json::to_value(ev).ok()
            } else {
                None
            }
        }
    }
}

#[derive(Deserialize)]
pub struct WsQuery {
    pub token: Option<String>,
}

async fn authorize_ws(
    state: &AppState,
    token: Option<&str>,
) -> Result<Claims, (StatusCode, String)> {
    let token = token.ok_or((StatusCode::UNAUTHORIZED, "нет токена".into()))?;
    let claims = verify_access(state, token)
        .map_err(|_| (StatusCode::UNAUTHORIZED, "неверный токен".into()))?;
    if !session_active(state, &claims.sub, &claims.sid).await {
        return Err((StatusCode::UNAUTHORIZED, "сессия завершена".into()));
    }
    Ok(claims)
}

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(q): Query<WsQuery>,
) -> Result<Response, (StatusCode, String)> {
    let claims = authorize_ws(&state, q.token.as_deref()).await?;
    let ws = ws.max_message_size(4096).max_frame_size(4096);
    Ok(ws.on_upgrade(move |socket| handle(socket, state, claims.sub, claims.sid)))
}

async fn handle_typing(state: &AppState, chat_id: &str, user_id: &str) {
    if !state.rate_ok(&format!("typing:{user_id}"), 60).await {
        return;
    }
    let Some(member) = get_member(&state.pool, chat_id, user_id).await else {
        return;
    };
    if member.banned != 0 || is_muted(&member).await {
        return;
    }
    let Some(chat) = get_chat(&state.pool, chat_id).await else {
        return;
    };
    if chat.kind == "channel" {
        let allowed = Role::parse(&member.role).is_some_and(|r| r.at_least(&Role::Admin));
        if !allowed {
            return;
        }
    }
    if chat.kind == "dm" {
        let other: Option<(String,)> = sqlx::query_as(
            "SELECT user_id FROM chat_members WHERE chat_id=? AND user_id!=? LIMIT 1",
        )
        .bind(chat_id)
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
        if let Some((other,)) = other {
            if is_blocked(&state.pool, user_id, &other).await {
                return;
            }
        }
    }
    if let Some(u) = get_user(&state.pool, user_id).await {
        state.emit(WsEvent::Typing {
            chat_id: chat_id.to_string(),
            user_id: user_id.to_string(),
            user_name: u.display_name,
        });
    }
}

async fn handle(socket: WebSocket, state: AppState, user_id: String, session_id: String) {
    let mut rx = state.tx.subscribe();
    let was_offline = !state.is_online(&user_id).await;
    state.set_online(&user_id, 1).await;
    if was_offline {
        state.emit(WsEvent::Presence {
            user_id: user_id.clone(),
            online: true,
        });
    }
    let (mut sender, mut receiver) = socket.split();
    let mut session_check = tokio::time::interval(Duration::from_secs(10));
    session_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Ok(ev) => {
                        let Some(payload) = render_for_viewer(&state, &user_id, &ev).await else {
                            continue;
                        };
                        let Ok(s) = serde_json::to_string(&payload) else {
                            tracing::warn!("не удалось сериализовать WS-событие");
                            continue;
                        };
                        if sender.send(Message::Text(s.into())).await.is_err() { break; }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = receiver.next() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        let t = t.to_string();
                        if t == "ping" {
                            let _ = sender.send(Message::Text("pong".into())).await;
                        } else if let Some(chat_id) = t.strip_prefix("typing:") {
                            let chat_id = chat_id.trim();
                            if !chat_id.is_empty() {
                                handle_typing(&state, chat_id, &user_id).await;
                            }
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
            _ = session_check.tick() => {
                // Отозванная сессия (logout/revoke/reset) закрывает и уже открытые WS.
                if !session_active(&state, &user_id, &session_id).await {
                    break;
                }
            }
        }
    }
    let _ = sqlx::query("UPDATE users SET last_seen_at=? WHERE id=?")
        .bind(now())
        .bind(&user_id)
        .execute(&state.pool)
        .await;
    if !state.set_online(&user_id, -1).await {
        state.emit(WsEvent::Presence {
            user_id,
            online: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::make_access;
    use crate::db::{init_db, now_plus_days};
    use crate::state::Config;
    use std::collections::HashMap;
    use std::sync::Arc;
    use tokio::sync::{broadcast, Mutex};

    async fn test_state() -> AppState {
        let url = "sqlite::memory:".to_string();
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .expect("test db");
        init_db(&pool).await.expect("schema");
        for id in ["member", "peer", "outsider", "target"] {
            sqlx::query(
                "INSERT INTO users(id,password_hash,display_name,created_at) VALUES(?,?,?,?)",
            )
            .bind(id)
            .bind("not-used")
            .bind(id)
            .bind(now())
            .execute(&pool)
            .await
            .expect("insert user");
        }
        sqlx::query("INSERT INTO chats(id,kind,title,owner_id,created_at) VALUES('private','group','private','member',?)")
            .bind(now()).execute(&pool).await.expect("insert chat");
        sqlx::query("INSERT INTO chat_members(chat_id,user_id,role,joined_at) VALUES('private','member','owner',?)")
            .bind(now()).execute(&pool).await.expect("insert member");
        sqlx::query("INSERT INTO chat_members(chat_id,user_id,role,joined_at) VALUES('private','peer','member',?)")
            .bind(now()).execute(&pool).await.expect("insert peer");
        let (tx, _) = broadcast::channel(8);
        AppState {
            cfg: Config {
                bind_addr: "127.0.0.1:0".into(),
                database_url: url,
                jwt_secret: "test-secret-for-unit-tests-only-1234567890".into(),
                access_ttl_secs: 900,
                refresh_ttl_days: 30,
                upload_dir: "uploads".into(),
                dev_show_codes: false,
                web_ui_dir: "/nonexistent".into(),
                smtp_host: None,
                smtp_port: 587,
                smtp_user: None,
                smtp_pass: None,
                smtp_from: None,
            },
            pool,
            tx,
            online: Arc::new(Mutex::new(HashMap::new())),
            rate: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    #[tokio::test]
    async fn websocket_events_are_limited_to_chat_members() {
        let state = test_state().await;
        let event = WsEvent::Typing {
            chat_id: "private".into(),
            user_id: "member".into(),
            user_name: "member".into(),
        };
        assert!(render_for_viewer(&state, "member", &event).await.is_some());
        assert!(render_for_viewer(&state, "outsider", &event)
            .await
            .is_none());
        sqlx::query(
            "UPDATE chat_members SET banned=1 WHERE chat_id='private' AND user_id='member'",
        )
        .execute(&state.pool)
        .await
        .expect("ban member");
        assert!(render_for_viewer(&state, "member", &event).await.is_none());
    }

    #[tokio::test]
    async fn websocket_rejects_missing_invalid_and_revoked_sessions() {
        let state = test_state().await;
        let sid = "ws-session";
        sqlx::query(
            "INSERT INTO sessions(id,user_id,refresh_hash,device,ip,user_agent,created_at,expires_at,revoked) \
             VALUES(?,?,?,?,?,?,?,?,0)",
        )
        .bind(sid)
        .bind("member")
        .bind("hash")
        .bind("Web")
        .bind("127.0.0.1")
        .bind("test")
        .bind(now())
        .bind(now_plus_days(1))
        .execute(&state.pool)
        .await
        .expect("insert session");
        let token = make_access(&state, "member", sid).expect("access token");
        assert!(
            authorize_ws(&state, Some(token.as_str())).await.is_ok(),
            "active session must be accepted"
        );
        assert!(authorize_ws(&state, None).await.is_err());
        assert!(authorize_ws(&state, Some("not-a-jwt")).await.is_err());
        sqlx::query("UPDATE sessions SET revoked=1 WHERE id=?")
            .bind(sid)
            .execute(&state.pool)
            .await
            .expect("revoke");
        assert!(
            authorize_ws(&state, Some(token.as_str())).await.is_err(),
            "revoked session must be rejected"
        );
    }

    #[tokio::test]
    async fn presence_obeys_privacy() {
        let state = test_state().await;
        let event = WsEvent::Presence {
            user_id: "target".into(),
            online: true,
        };
        assert!(render_for_viewer(&state, "outsider", &event)
            .await
            .is_some());
        sqlx::query("UPDATE users SET last_seen_privacy='nobody' WHERE id='target'")
            .execute(&state.pool)
            .await
            .expect("privacy");
        assert!(render_for_viewer(&state, "outsider", &event)
            .await
            .is_none());
    }

    #[tokio::test]
    async fn messages_and_reactions_are_personalized_per_viewer() {
        let state = test_state().await;
        sqlx::query(
            "INSERT INTO messages(id,chat_id,sender_id,kind,body,created_at) VALUES('m1','private','member','text','hi',?)",
        )
        .bind(now())
        .execute(&state.pool)
        .await
        .expect("message");
        sqlx::query("INSERT INTO reactions(message_id,user_id,emoji) VALUES('m1','member','👍')")
            .execute(&state.pool)
            .await
            .expect("reaction");
        let ev = WsEvent::NewMessage {
            chat_id: "private".into(),
            message_id: "m1".into(),
        };
        let as_member = render_for_viewer(&state, "member", &ev)
            .await
            .expect("member payload");
        assert_eq!(as_member["message"]["mine"], json!(true));
        let as_peer = render_for_viewer(&state, "peer", &ev)
            .await
            .expect("peer payload");
        assert_eq!(as_peer["message"]["mine"], json!(false));
        assert_eq!(as_peer["message"]["reactions"][0]["mine"], json!(false));
        assert!(render_for_viewer(&state, "outsider", &ev).await.is_none());

        let react_ev = WsEvent::Reaction {
            chat_id: "private".into(),
            message_id: "m1".into(),
            actor_id: "member".into(),
        };
        let r_member = render_for_viewer(&state, "member", &react_ev)
            .await
            .expect("member reaction");
        assert_eq!(r_member["reactions"][0]["mine"], json!(true));
        let r_peer = render_for_viewer(&state, "peer", &react_ev)
            .await
            .expect("peer reaction");
        assert_eq!(r_peer["reactions"][0]["mine"], json!(false));
    }

    #[tokio::test]
    async fn personal_delete_and_removed_member_events_are_targeted() {
        let state = test_state().await;
        let del = WsEvent::DeleteMessage {
            chat_id: "private".into(),
            message_id: "m1".into(),
            for_all: false,
            for_user: Some("member".into()),
        };
        assert!(render_for_viewer(&state, "member", &del).await.is_some());
        assert!(render_for_viewer(&state, "peer", &del).await.is_none());

        let removed = WsEvent::MemberUpdated {
            chat_id: "private".into(),
            affected_user: Some("outsider".into()),
        };
        assert!(render_for_viewer(&state, "outsider", &removed)
            .await
            .is_some());
        assert!(render_for_viewer(&state, "target", &removed)
            .await
            .is_none());
        assert!(render_for_viewer(&state, "member", &removed)
            .await
            .is_some());
    }
}

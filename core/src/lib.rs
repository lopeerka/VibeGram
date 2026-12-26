//! VibeGram core: общие DTO, типы и валидация (клиент + сервер).
use serde::{Deserialize, Serialize};

pub const USERNAME_MIN: usize = 5;
pub const USERNAME_MAX: usize = 32;
pub const BIO_MAX: usize = 140;
pub const PASSWORD_MIN: usize = 8;
pub const MESSAGE_MAX: usize = 4096;
pub const TITLE_MAX: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    Message(String),
}
impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message(m) => write!(f, "{m}"),
        }
    }
}
impl std::error::Error for ValidationError {}
pub type VResult<T> = Result<T, ValidationError>;
fn err<T>(m: &str) -> VResult<T> {
    Err(ValidationError::Message(m.to_string()))
}

/// @handle: 5–32 символа, a-z 0-9 _. Нормализуем в нижний регистр.
pub fn normalize_username(raw: &str) -> VResult<String> {
    let u = raw.trim().trim_start_matches('@').to_lowercase();
    if u.len() < USERNAME_MIN || u.len() > USERNAME_MAX {
        return err("username: 5–32 символа");
    }
    if !u
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return err("username: только a-z, 0-9, _");
    }
    Ok(u)
}

pub fn validate_bio(bio: &str) -> VResult<String> {
    let b = bio.trim().to_string();
    if b.chars().count() > BIO_MAX {
        return err("bio: максимум 140 символов");
    }
    Ok(b)
}
pub fn validate_password(p: &str) -> VResult<()> {
    if p.chars().count() < PASSWORD_MIN {
        return err("пароль: минимум 8 символов");
    }
    if p.chars().count() > 128 {
        return err("пароль: максимум 128 символов");
    }
    Ok(())
}
pub fn is_email(s: &str) -> bool {
    let s = s.trim();
    let parts: Vec<&str> = s.split('@').collect();
    parts.len() == 2
        && !parts[0].is_empty()
        && parts[1].contains('.')
        && parts[1].split('.').all(|p| !p.is_empty())
        && !s.contains(' ')
}
pub fn is_phone(s: &str) -> bool {
    let s = s.trim();
    if !s.chars().all(|c| {
        c.is_ascii_digit() || c.is_ascii_whitespace() || matches!(c, '+' | '-' | '(' | ')')
    }) {
        return false;
    }
    if s.matches('+').count() > 1 || (s.contains('+') && !s.starts_with('+')) {
        return false;
    }
    let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
    (10..=15).contains(&digits)
}
/// Цель входа: email или телефон. Возвращает тип и нормализованное значение.
pub fn normalize_target(raw: &str) -> VResult<(String, String)> {
    let t = raw.trim().to_lowercase();
    if is_email(&t) {
        Ok(("email".into(), t))
    } else if is_phone(&t) {
        let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        // Единый канонический вид телефона: + и только цифры.
        // Российский местный формат 8XXXXXXXXXX приводим к +7XXXXXXXXXX.
        let normalized = if digits.len() == 11 && digits.starts_with('8') {
            format!("+7{}", &digits[1..])
        } else {
            format!("+{digits}")
        };
        Ok(("phone".into(), normalized))
    } else {
        err("укажите корректный email или телефон")
    }
}
pub fn validate_title(t: &str) -> VResult<String> {
    let t = t.trim().to_string();
    if t.is_empty() || t.chars().count() > TITLE_MAX {
        return err("название: 1–128 символов");
    }
    Ok(t)
}
pub fn validate_message_body(b: &str) -> VResult<String> {
    let b = b.trim().to_string();
    if b.chars().count() > MESSAGE_MAX {
        return err("сообщение слишком длинное");
    }
    Ok(b)
}
/// Резервируемые имена нельзя занимать как username.
pub const RESERVED_USERNAMES: &[&str] = &[
    "admin", "support", "vibegram", "telegram", "help", "settings", "login", "register", "api",
    "me", "new", "search",
];
pub fn check_reserved(u: &str) -> VResult<()> {
    if RESERVED_USERNAMES.contains(&u) {
        return err("этот username занят системой");
    }
    Ok(())
}
/// Ранжирование поиска: точное вхождение в начало сильнее, @username сильнее имени.
pub fn relevance(query: &str, name: &str, username: Option<&str>) -> i64 {
    let q = query.trim().to_lowercase();
    let (n, u) = (name.to_lowercase(), username.unwrap_or("").to_lowercase());
    let mut s = 0;
    if u == q || u == format!("@{q}") {
        s += 100;
    }
    if n == q {
        s += 90;
    }
    if u.starts_with(&q) {
        s += 50;
    }
    if n.starts_with(&q) {
        s += 40;
    }
    if u.contains(&q) {
        s += 20;
    }
    if n.contains(&q) {
        s += 10;
    }
    s
}

// ---------------- DTO ----------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChatKind {
    Dm,
    Group,
    Channel,
}
impl ChatKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dm => "dm",
            Self::Group => "group",
            Self::Channel => "channel",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "dm" => Some(Self::Dm),
            "group" => Some(Self::Group),
            "channel" => Some(Self::Channel),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Member,
}
impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "owner" => Some(Self::Owner),
            "admin" => Some(Self::Admin),
            "member" => Some(Self::Member),
            _ => None,
        }
    }
    pub fn rank(&self) -> u8 {
        match self {
            Self::Owner => 3,
            Self::Admin => 2,
            Self::Member => 1,
        }
    }
    /// Может ли роль выполнять действие требующее >= min.
    pub fn at_least(&self, min: &Role) -> bool {
        self.rank() >= min.rank()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDto {
    pub id: String,
    pub display_name: String,
    pub username: Option<String>,
    pub bio: String,
    pub avatar_url: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub online: bool,
    pub last_seen_at: Option<String>,
    pub last_seen_privacy: String,
    pub photo_privacy: String,
    pub invite_privacy: String,
    pub theme: String,
    pub accent: String,
    pub font_size: i64,
    pub lang: String,
    pub notif_enabled: bool,
    pub notif_sound: bool,
    pub notif_preview: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UpdateProfileReq {
    pub display_name: Option<String>,
    pub username: Option<String>,
    pub bio: Option<String>,
    pub avatar_url: Option<Option<String>>,
    pub theme: Option<String>,
    pub accent: Option<String>,
    pub font_size: Option<i64>,
    pub lang: Option<String>,
    pub last_seen_privacy: Option<String>,
    pub photo_privacy: Option<String>,
    pub invite_privacy: Option<String>,
    pub notif_enabled: Option<bool>,
    pub notif_sound: Option<bool>,
    pub notif_preview: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub owner_id: String,
    pub is_public: bool,
    pub invite_token: Option<String>,
    pub member_count: i64,
    pub my_role: Option<String>,
    pub muted: bool,
    pub banned: bool,
    pub created_at: String,
    // для списка чатов:
    pub last_message: Option<Box<MessageDto>>,
    pub unread_count: i64,
    pub peer: Option<Box<UserDto>>, // собеседник для DM
    pub pinned_message_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDto {
    pub id: String,
    pub chat_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub sender_username: Option<String>,
    pub sender_avatar: Option<String>,
    pub kind: String, // text|photo|file|voice|video_note|sticker|system
    pub body: String,
    pub media_url: Option<String>,
    pub media_name: Option<String>,
    pub media_mime: Option<String>,
    pub media_size: i64,
    pub duration_sec: i64,
    pub reply_to_id: Option<String>,
    pub reply_preview: Option<String>,
    pub forwarded_from_id: Option<String>,
    pub forwarded_from_name: Option<String>,
    pub reactions: Vec<ReactionDto>,
    pub read_by_count: i64,
    pub edited_at: Option<String>,
    pub mine: bool,
    pub created_at: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReactionDto {
    pub emoji: String,
    pub count: i64,
    pub mine: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberDto {
    pub user_id: String,
    pub display_name: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub role: String,
    pub online: bool,
    pub last_seen_at: Option<String>,
    pub muted_until: Option<String>,
    pub banned: bool,
    pub joined_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDto {
    pub id: String,
    pub device: String,
    pub ip: String,
    pub user_agent: String,
    pub created_at: String,
    pub expires_at: String,
    pub current: bool,
}

/// События WebSocket (serde tag = type).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsEvent {
    /// Сервер персонализирует событие под каждого получателя и отдаёт клиенту
    /// полноценный MessageDto (поле message) — см. ws::render_for_viewer.
    NewMessage {
        chat_id: String,
        message_id: String,
    },
    EditMessage {
        chat_id: String,
        message_id: String,
    },
    DeleteMessage {
        chat_id: String,
        message_id: String,
        for_all: bool,
        /// Some(user_id) — событие видит только этот пользователь (удаление «у себя»).
        #[serde(default)]
        for_user: Option<String>,
    },
    Typing {
        chat_id: String,
        user_id: String,
        user_name: String,
    },
    Read {
        chat_id: String,
        user_id: String,
        message_id: String,
    },
    Reaction {
        chat_id: String,
        message_id: String,
        /// Личные флаги mine пересчитываются сервером для каждого получателя.
        #[serde(default)]
        actor_id: String,
    },
    Presence {
        user_id: String,
        online: bool,
    },
    Pin {
        chat_id: String,
        message_id: Option<String>,
    },
    ChatUpdated {
        chat_id: String,
    },
    MemberUpdated {
        chat_id: String,
        /// Пользователь, которого коснулось изменение (например, исключённый участник).
        #[serde(default)]
        affected_user: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn username_rules() {
        assert!(normalize_username("@Good_Name1").is_ok());
        assert!(normalize_username("ab").is_err());
        assert!(normalize_username("bad-name").is_err());
        assert!(normalize_username("1abcde").is_ok());
        assert_eq!(normalize_username("  @ABCDE ").unwrap(), "abcde");
    }
    #[test]
    fn bio_and_password() {
        assert!(validate_bio("привет").is_ok());
        assert!(validate_bio(&"x".repeat(141)).is_err());
        assert!(validate_password("short").is_err());
        assert!(validate_password("longenough").is_ok());
    }
    #[test]
    fn targets() {
        assert_eq!(normalize_target("User@Example.COM").unwrap().0, "email");
        assert_eq!(
            normalize_target("+7 (999) 123-45-67").unwrap(),
            ("phone".into(), "+79991234567".into())
        );
        assert_eq!(
            normalize_target("8 (999) 123-45-67").unwrap(),
            ("phone".into(), "+79991234567".into())
        );
        assert!(normalize_target("++7 999 123-45-67").is_err());
        assert!(normalize_target("abc1234567890").is_err());
        assert!(normalize_target("nope").is_err());
    }
    #[test]
    fn relevance_order() {
        assert!(relevance("anna", "Anna", None) > relevance("anna", "Xanna Y", None));
        assert!(relevance("anna", "Bob", Some("anna")) > relevance("anna", "Anna Smirnova", None));
    }
    #[test]
    fn roles_rank() {
        assert!(Role::Owner.at_least(&Role::Admin));
        assert!(!Role::Member.at_least(&Role::Admin));
    }
}

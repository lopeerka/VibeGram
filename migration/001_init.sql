-- VibeGram schema (SQLite).
CREATE TABLE IF NOT EXISTS users (
  id TEXT PRIMARY KEY,
  email TEXT UNIQUE,
  phone TEXT UNIQUE,
  username TEXT UNIQUE,
  password_hash TEXT NOT NULL,
  display_name TEXT NOT NULL,
  bio TEXT NOT NULL DEFAULT '',
  avatar_url TEXT,
  last_seen_at TEXT,
  last_seen_privacy TEXT NOT NULL DEFAULT 'everyone', -- everyone|contacts|nobody
  photo_privacy TEXT NOT NULL DEFAULT 'everyone',
  invite_privacy TEXT NOT NULL DEFAULT 'everyone',
  theme TEXT NOT NULL DEFAULT 'dark',
  accent TEXT NOT NULL DEFAULT '#5288c1',
  font_size INTEGER NOT NULL DEFAULT 16,
  lang TEXT NOT NULL DEFAULT 'ru',
  notif_enabled INTEGER NOT NULL DEFAULT 1,
  notif_sound INTEGER NOT NULL DEFAULT 1,
  notif_preview INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS auth_codes (
  id TEXT PRIMARY KEY, target TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'email',
  code_hash TEXT NOT NULL, purpose TEXT NOT NULL, -- register|reset
  expires_at TEXT NOT NULL, used INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_codes_target ON auth_codes(target, purpose);
CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id),
  refresh_hash TEXT NOT NULL UNIQUE, device TEXT NOT NULL DEFAULT '',
  ip TEXT NOT NULL DEFAULT '', user_agent TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL, expires_at TEXT NOT NULL, revoked INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS chats (
  id TEXT PRIMARY KEY, kind TEXT NOT NULL, -- dm|group|channel
  title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  username TEXT UNIQUE, avatar_url TEXT, owner_id TEXT NOT NULL,
  invite_token TEXT, is_public INTEGER NOT NULL DEFAULT 0,
  pinned_message_id TEXT, created_at TEXT NOT NULL
);
-- Один личный чат на пару пользователей: pair_key = min(id):max(id).
CREATE TABLE IF NOT EXISTS dm_pairs (
  pair_key TEXT PRIMARY KEY,
  chat_id TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS chat_members (
  chat_id TEXT NOT NULL REFERENCES chats(id), user_id TEXT NOT NULL REFERENCES users(id),
  role TEXT NOT NULL DEFAULT 'member', muted_until TEXT, banned INTEGER NOT NULL DEFAULT 0,
  pin_muted INTEGER NOT NULL DEFAULT 0, last_read_message_id TEXT,
  joined_at TEXT NOT NULL, PRIMARY KEY(chat_id, user_id)
);
CREATE TABLE IF NOT EXISTS messages (
  id TEXT PRIMARY KEY, chat_id TEXT NOT NULL REFERENCES chats(id),
  sender_id TEXT NOT NULL REFERENCES users(id), kind TEXT NOT NULL DEFAULT 'text',
  body TEXT NOT NULL DEFAULT '', media_url TEXT, media_name TEXT, media_mime TEXT,
  media_size INTEGER NOT NULL DEFAULT 0, duration_sec INTEGER NOT NULL DEFAULT 0,
  reply_to_id TEXT, forwarded_from_id TEXT, edited_at TEXT,
  deleted_for_all INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_msg_chat ON messages(chat_id, created_at);
CREATE TABLE IF NOT EXISTS message_deletions (
  message_id TEXT NOT NULL, user_id TEXT NOT NULL, PRIMARY KEY(message_id, user_id)
);
CREATE TABLE IF NOT EXISTS reactions (
  message_id TEXT NOT NULL, user_id TEXT NOT NULL, emoji TEXT NOT NULL,
  PRIMARY KEY(message_id, user_id, emoji)
);
CREATE TABLE IF NOT EXISTS blocks (
  blocker_id TEXT NOT NULL, blocked_id TEXT NOT NULL, created_at TEXT NOT NULL,
  PRIMARY KEY(blocker_id, blocked_id)
);

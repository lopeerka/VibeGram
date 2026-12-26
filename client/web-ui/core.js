/* VibeGram client core: состояние, API, авторизация, темы, i18n, WebSocket.
   UI отделён от логики: этот файл — только данные/транспорт; разметка — index.html,
   представление чатов — chats.js, медиа/настройки — media.js. */
"use strict";

const IS_TAURI = typeof window !== "undefined" && (window.__TAURI__ || window.__TAURI_INTERNALS__ || location.protocol === "file:" || location.hostname === "tauri.localhost");
const runtimeServer = (typeof window !== "undefined" && window.VIBEGRAM_SERVER_URL)
  ? String(window.VIBEGRAM_SERVER_URL).trim()
  : "";
let API_BASE = IS_TAURI
  ? (localStorage.getItem("vg_server") || runtimeServer || "http://127.0.0.1:8080")
  : (runtimeServer || location.origin);

const S = {
  me: null, access: null, refresh: null, sessionId: null,
  chats: [], chat: null, messages: [], members: [],
  replyTo: null, editingId: null, hasMore: false, inChatResults: null, pinnedMessage: null,
  ws: null, lang: localStorage.getItem("vg_lang") || "ru",
  typingTimer: null, searchTimer: null, inChatQuery: "", settingsTab: "appearance",
  voiceAudio: null, clockOffset: 0, _openSeq: 0, _wsRetry: 0,
};

const I18N = {
  ru: {
    auth_sub: "Быстрый и свободный мессенджер", sign_in: "Вход", sign_up: "Регистрация", forgot: "Сброс пароля",
    identifier: "Email, телефон или @username", password: "Пароль", email_phone: "Email или телефон (+7…)",
    email_only: "Email для подтверждения", optional_phone: "Телефон — по желанию",
    username_label: "Username (@handle, 5–32: a-z, 0-9, _)",
    get_code: "Получить код", code: "Код из письма / лога сервера (dev)", name: "Имя",
    create_account: "Создать аккаунт", new_password: "Новый пароль", reset_password: "Сменить пароль",
    search: "Поиск", search_chat: "Поиск по чату", message: "Сообщение",
    menu: "Меню", chat_info: "Информация о чате", more: "Ещё", emoji: "Эмодзи", attach: "Вложение", mic: "Микрофон",
    new_group: "Новая группа", new_channel: "Новый канал",
    my_profile: "Мой профиль", contacts: "Контакты", settings: "Настройки", night_theme: "Ночная тема",
    logout: "Выйти", select_chat: "Выберите чат, чтобы начать общение",
    or_create: "или создайте новый кнопкой ✎ слева внизу", info: "Информация",
    photo_file: "Фото или файл", video_note: "Видеосообщение-кружок", hold_record: "Удерживайте кнопку записи — уйдёт кружок как в Telegram",
    cancel: "Отмена", create: "Создать", forward_to: "Переслать в…", record: "● Запись",
    release_to_send: "Отпустите, чтобы отправить • Shift — отмена",
    online: "в сети", recently: "был(а) недавно", offline: "офлайн", typing: "печатает…",
    subscribers: "подписчиков", members: "участников", you: "Вы", message_placeholder: "Сообщение",
    code_sent: "Код отправлен", dev_code: "Dev-код", password_min: "Пароль минимум 8 символов",
    login_failed: "Неверный логин или пароль", register_failed: "Ошибка регистрации", reset_failed: "Ошибка сброса",
    reset_ok: "Пароль изменён, войдите заново", network_error: "Сеть недоступна",
    session_expired: "Сессия завершена — войдите снова", save_failed: "Не удалось сохранить настройки",
    username_len: "5–32 символа", username_chars: "только a-z, 0-9, _",
    back: "Назад", close: "Закрыть", pinned: "Закреплено", new_chat_title: "Создать чат",
  },
  en: {
    auth_sub: "Fast and free messenger", sign_in: "Sign in", sign_up: "Register", forgot: "Reset password",
    identifier: "Email, phone or @username", password: "Password", email_phone: "Email or phone (+7…)",
    email_only: "Email for verification", optional_phone: "Phone (optional)",
    username_label: "Username (@handle, 5–32: a-z, 0-9, _)",
    get_code: "Get code", code: "Code from email / server log (dev)", name: "Name",
    create_account: "Create account", new_password: "New password", reset_password: "Change password",
    search: "Search", search_chat: "Search in chat", message: "Message",
    menu: "Menu", chat_info: "Chat info", more: "More", emoji: "Emoji", attach: "Attach", mic: "Microphone",
    new_group: "New group", new_channel: "New channel",
    my_profile: "My profile", contacts: "Contacts", settings: "Settings", night_theme: "Night theme",
    logout: "Log out", select_chat: "Select a chat to start messaging",
    or_create: "or create a new one with the ✎ button", info: "Info",
    photo_file: "Photo or file", video_note: "Video note circle", hold_record: "Hold record — a circle will be sent like in Telegram",
    cancel: "Cancel", create: "Create", forward_to: "Forward to…", record: "● Record",
    release_to_send: "Release to send • Shift cancels",
    online: "online", recently: "last seen recently", offline: "offline", typing: "typing…",
    subscribers: "subscribers", members: "members", you: "You", message_placeholder: "Message",
    code_sent: "Code sent", dev_code: "Dev code", password_min: "Password must be at least 8 characters",
    login_failed: "Wrong login or password", register_failed: "Registration failed", reset_failed: "Password reset failed",
    reset_ok: "Password changed, please sign in again", network_error: "Network unavailable",
    session_expired: "Session ended — please sign in again", save_failed: "Could not save settings",
    username_len: "5–32 characters", username_chars: "only a-z, 0-9, _",
    back: "Back", close: "Close", pinned: "Pinned", new_chat_title: "Create chat",
  },
};
function t(key) { return (I18N[S.lang] && I18N[S.lang][key]) || I18N.ru[key] || key; }
function L(ru, en) { return S.lang === "ru" ? ru : en; }
function applyI18n() {
  document.querySelectorAll("[data-i18n]").forEach((el) => { el.textContent = t(el.dataset.i18n); });
  document.querySelectorAll("[data-i18n-ph]").forEach((el) => { el.placeholder = t(el.dataset.i18nPh); });
  document.querySelectorAll("[data-i18n-title]").forEach((el) => { const v = t(el.dataset.i18nTitle); el.title = v; el.setAttribute("aria-label", v); });
  document.documentElement.lang = S.lang;
}
function $(id) { return document.getElementById(id); }
function esc(s) {
  return String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}
function initials(name) {
  return (name || "?").trim().split(/\s+/).slice(0, 2).map((w) => w[0]).join("").toUpperCase() || "?";
}
function avatarHtml(userOrChat, title, extraClass) {
  const url = userOrChat && userOrChat.avatar_url;
  const name = title || (userOrChat && userOrChat.display_name) || (userOrChat && userOrChat.title) || "?";
  const cls = extraClass ? `avatar ${extraClass}` : "avatar";
  const inner = url ? `<img src="${esc(mediaUrl(url))}" alt="">` : esc(initials(name));
  const dot = userOrChat && userOrChat.online ? `<span class="online-dot"></span>` : "";
  return `<div class="${cls}">${inner}${dot}</div>`;
}
function mediaUrl(u) {
  if (!u) return "";
  if (/^https?:\/\//.test(u) || u.startsWith("blob:") || u.startsWith("data:")) return u;
  return API_BASE + (u.startsWith("/") ? u : "/" + u);
}
function fmtTime(iso) {
  const d = new Date(iso);
  return d.toLocaleTimeString(S.lang === "ru" ? "ru-RU" : "en-US", { hour: "2-digit", minute: "2-digit" });
}
function fmtSize(n) {
  if (!n) return "0 B";
  const u = ["B", "KB", "MB", "GB"]; let i = 0; let v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v.toFixed(i ? 1 : 0)} ${u[i]}`;
}
function fmtDur(sec) {
  sec = Math.round(sec || 0);
  return `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, "0")}`;
}
function fmtChatTime(iso) {
  if (!iso) return "";
  const d = new Date(iso); const now = new Date();
  const sameDay = d.toDateString() === now.toDateString();
  if (sameDay) return fmtTime(iso);
  const diffDays = (now - d) / 86400000;
  if (diffDays < 7) return d.toLocaleDateString(S.lang === "ru" ? "ru-RU" : "en-US", { weekday: "short" });
  return d.toLocaleDateString(S.lang === "ru" ? "ru-RU" : "en-US", { day: "2-digit", month: "2-digit" });
}
function fmtDayLabel(iso) {
  const d = new Date(iso); const now = new Date();
  const y = new Date(now); y.setDate(now.getDate() - 1);
  if (d.toDateString() === now.toDateString()) return S.lang === "ru" ? "Сегодня" : "Today";
  if (d.toDateString() === y.toDateString()) return S.lang === "ru" ? "Вчера" : "Yesterday";
  return d.toLocaleDateString(S.lang === "ru" ? "ru-RU" : "en-US", { day: "numeric", month: "long", year: d.getFullYear() !== now.getFullYear() ? "numeric" : undefined });
}
function statusText(user) {
  if (!user) return "";
  if (user.online) return t("online");
  if (!user.last_seen_at) return t("offline");
  const mins = (Date.now() - new Date(user.last_seen_at)) / 60000;
  if (mins < 30) return t("recently");
  const d = new Date(user.last_seen_at);
  const time = fmtTime(user.last_seen_at);
  const day = fmtDayLabel(user.last_seen_at).toLowerCase();
  return S.lang === "ru" ? `был(а) ${day} в ${time}` : `last seen ${day} at ${time}`;
}
function toast(msg) {
  const el = $("toast"); el.textContent = msg; el.classList.remove("hidden");
  clearTimeout(el._t); el._t = setTimeout(() => el.classList.add("hidden"), 2600);
}

/* ---------- Tauri bridge (refresh-токен вне localStorage страницы) ---------- */
async function tauriInvoke(cmd, args) {
  if (!IS_TAURI) return null;
  try {
    const core = window.__TAURI__ && window.__TAURI__.core;
    const invoke = (core && core.invoke) || (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke);
    if (invoke) return await invoke(cmd, args || {});
  } catch (e) { console.warn("tauri invoke", cmd, e); }
  return null;
}
async function storeRefresh(tok) {
  S.refresh = tok;
  localStorage.removeItem("vg_access");
  if (IS_TAURI) await tauriInvoke("save_refresh_token", { token: tok || "" });
  else if (tok) localStorage.setItem("vg_refresh", tok);
  else localStorage.removeItem("vg_refresh");
}
async function loadStoredRefresh() {
  if (IS_TAURI) {
    const fromTauri = await tauriInvoke("load_refresh_token", {});
    if (fromTauri) return fromTauri;
    // Одноразовый перенос старого токена из localStorage в файл оболочки.
    const legacy = localStorage.getItem("vg_refresh");
    if (legacy) {
      await tauriInvoke("save_refresh_token", { token: legacy });
      localStorage.removeItem("vg_refresh");
      return legacy;
    }
    return null;
  }
  return localStorage.getItem("vg_refresh") || null;
}
async function clearStoredRefresh() {
  S.refresh = null; S.access = null; S.sessionId = null;
  localStorage.removeItem("vg_refresh"); localStorage.removeItem("vg_access");
  await tauriInvoke("clear_refresh_token", {});
}

/* ---------- HTTP ---------- */
async function apiRaw(path, opts, token) {
  const headers = { "Content-Type": "application/json" };
  if (token) headers["Authorization"] = `Bearer ${token}`;
  let res;
  try {
    res = await fetch(API_BASE + path, { ...opts, headers: { ...headers, ...(opts.headers || {}) } });
  } catch (_) {
    throw new Error(t("network_error"));
  }
  let data = null;
  try { data = await res.json(); } catch (_) { data = {}; }
  return { status: res.status, data };
}
async function api(path, opts = {}) {
  let { status, data } = await apiRaw(path, opts, S.access);
  if (status === 401 && S.refresh && !path.includes("/auth/")) {
    const r = await tryRefresh();
    if (r) {
      const retry = await apiRaw(path, opts, S.access);
      status = retry.status; data = retry.data;
    }
  }
  if (status >= 400) {
    const msg = (data && data.error) || `HTTP ${status}`;
    const e = new Error(msg); e.status = status; throw e;
  }
  return data;
}
let _refreshPromise = null;
async function tryRefresh() {
  if (_refreshPromise) return _refreshPromise;
  _refreshPromise = (async () => {
    const rt = S.refresh || (await loadStoredRefresh());
    if (!rt) return false;
    S.refresh = rt;
    try {
      const { status, data } = await apiRaw("/api/auth/refresh", { method: "POST", body: JSON.stringify({ refresh_token: rt }) }, null);
      if (status !== 200) {
        if (status === 400 || status === 401 || status === 403) {
          await clearStoredRefresh();
          onSessionEnded();
        }
        return false;
      }
      S.access = data.access_token; S.sessionId = data.session_id;
      await storeRefresh(data.refresh_token);
      if (data.user) { S.me = data.user; applyPrefs(S.me); }
      return true;
    } catch (_) { return false; }
  })().finally(() => { _refreshPromise = null; });
  return _refreshPromise;
}

/* ---------- Темы и настройки внешнего вида ---------- */
function applyPrefs(prefs) {
  // prefs: серверный пользователь или объект {theme, accent, font_size}
  const theme = (prefs && prefs.theme) || localStorage.getItem("vg_theme") || "dark";
  document.documentElement.dataset.theme = theme;
  const accent = prefs && prefs.accent;
  if (accent) document.documentElement.style.setProperty("--accent", accent);
  else document.documentElement.style.removeProperty("--accent");
  const fs = (prefs && prefs.font_size) || localStorage.getItem("vg_font") || 16;
  document.documentElement.style.setProperty("--font-size", `${fs}px`);
}
async function savePrefs(partial) {
  const prevMe = S.me || {};
  const prevLang = S.lang;
  const prevTheme = document.documentElement.dataset.theme;
  const prevFont = localStorage.getItem("vg_font");
  if (partial.theme) localStorage.setItem("vg_theme", partial.theme);
  if (partial.font_size) localStorage.setItem("vg_font", String(partial.font_size));
  if (partial.lang) { S.lang = partial.lang; localStorage.setItem("vg_lang", partial.lang); }
  applyPrefs({ ...prevMe, ...partial });
  if (partial.lang) applyI18n();
  try {
    S.me = await api("/api/users/me", { method: "PATCH", body: JSON.stringify(partial) });
    if (S.me && S.me.lang) { S.lang = S.me.lang; localStorage.setItem("vg_lang", S.lang); }
    applyPrefs(S.me || {});
    applyI18n();
    return true;
  } catch (e) {
    console.warn("savePrefs", e);
    toast(e.message || t("save_failed"));
    S.me = prevMe;
    S.lang = prevLang;
    localStorage.setItem("vg_lang", prevLang);
    if (prevTheme) localStorage.setItem("vg_theme", prevTheme);
    if (prevFont) localStorage.setItem("vg_font", prevFont); else localStorage.removeItem("vg_font");
    applyPrefs(prevMe);
    applyI18n();
    return false;
  }
}

/* ---------- WebSocket ---------- */
let wsPingTimer = null;
function disconnectWs() {
  clearTimeout(S._wsReconnectT);
  clearInterval(wsPingTimer); wsPingTimer = null;
  const ws = S.ws;
  S.ws = null;
  if (ws) {
    ws.onopen = ws.onmessage = ws.onclose = ws.onerror = null;
    try { ws.close(); } catch (_) {}
  }
}
function wsBaseUrl() {
  if (IS_TAURI) {
    try {
      const u = new URL(API_BASE);
      return `${u.protocol === "https:" ? "wss:" : "ws:"}//${u.host}`;
    } catch (_) { return ""; }
  }
  return `${location.protocol === "https:" ? "wss" : "ws"}//${location.host}`;
}
function scheduleWsReconnect() {
  if (!S.me) return;
  clearTimeout(S._wsReconnectT);
  const attempt = S._wsRetry || 0;
  S._wsRetry = Math.min(attempt + 1, 8);
  const delay = Math.min(15000, 1200 * Math.pow(1.6, attempt));
  S._wsReconnectT = setTimeout(async () => {
    if (!S.me) return;
    if (S.refresh) await tryRefresh();
    if (!S.me) return;
    if (S.access) connectWs();
    else scheduleWsReconnect();
  }, delay);
}
function connectWs() {
  if (!S.access) return;
  disconnectWs();
  const base = wsBaseUrl();
  if (!base) { scheduleWsReconnect(); return; }
  const url = `${base}/ws?token=${encodeURIComponent(S.access)}`;
  let ws;
  try { ws = new WebSocket(url); } catch (_) { scheduleWsReconnect(); return; }
  S.ws = ws;
  S._wsPongAt = Date.now();
  ws.onopen = () => { S._wsPongAt = Date.now(); S._wsRetry = 0; };
  ws.onmessage = (ev) => {
    if (ev.data === "pong") { S._wsPongAt = Date.now(); return; }
    let msg; try { msg = JSON.parse(ev.data); } catch (_) { return; }
    onWsEvent(msg);
  };
  ws.onerror = () => {};
  ws.onclose = () => {
    if (S.ws !== ws) return;
    S.ws = null;
    clearInterval(wsPingTimer); wsPingTimer = null;
    if (S.me) scheduleWsReconnect();
  };
  clearInterval(wsPingTimer);
  wsPingTimer = setInterval(() => {
    if (S.ws !== ws || ws.readyState !== 1) return;
    if (Date.now() - (S._wsPongAt || 0) > 45000) {
      try { ws.close(); } catch (_) {}
      return;
    }
    try { ws.send("ping"); } catch (_) {}
  }, 20000);
}
function onSessionEnded() {
  disconnectWs();
  clearTimeout(S._wsReconnectT);
  S._wsRetry = 0;
  S.me = null; S.access = null; S.refresh = null; S.sessionId = null;
  S.chats = []; S.chat = null; S.messages = []; S.members = [];
  S.replyTo = null; S.editingId = null; S.inChatResults = null; S.hasMore = false; S.pinnedMessage = null;
  if (typeof window.__vgResetApp === "function") window.__vgResetApp();
  showAuth();
  authError(t("session_expired"));
}
function onWsEvent(ev) {
  // Реалтайм-события обрабатывает chats.js (глобальная функция); здесь — presence для шапки
  if (typeof window.__vgOnWsEvent === "function") window.__vgOnWsEvent(ev);
}

/* ---------- Auth UI ---------- */
function authError(msg) { $("auth-error").textContent = msg || ""; }
function showAuth() {
  $("app").classList.remove("chat-open");
  $("auth-screen").classList.remove("hidden");
  $("app").classList.add("hidden");
}
function showApp() {
  $("auth-screen").classList.add("hidden");
  $("app").classList.remove("hidden");
}
function resetAuthForms() {
  ["form-login", "form-register", "form-reset"].forEach((id) => {
    const form = $(id);
    if (form) form.reset();
  });
}
function afterLogin(data) {
  S.access = data.access_token; S.sessionId = data.session_id; S.me = data.user;
  clearTimeout(S._wsReconnectT); S._wsRetry = 0;
  void storeRefresh(data.refresh_token);
  if (S.me && S.me.lang) { S.lang = S.me.lang; localStorage.setItem("vg_lang", S.lang); }
  applyPrefs(S.me);
  applyI18n();
  resetAuthForms();
  authError("");
  wireAppOnce();
  showApp();
  connectWs();
  if (typeof window.__vgEnterApp === "function") window.__vgEnterApp();
}
async function doLogout() {
  const logoutRefresh = S.refresh;
  const logoutAccess = S.access;
  disconnectWs();
  clearTimeout(S._wsReconnectT);
  S._wsRetry = 0;
  try {
    if (logoutRefresh) await apiRaw("/api/auth/logout", { method: "POST", body: JSON.stringify({ refresh_token: logoutRefresh }) }, logoutAccess);
  } catch (_) {}
  await clearStoredRefresh();
  S.me = null; S.chats = []; S.chat = null; S.messages = []; S.members = [];
  S.replyTo = null; S.editingId = null; S.inChatResults = null; S.hasMore = false; S.pinnedMessage = null;
  if (typeof window.__vgResetApp === "function") window.__vgResetApp();
  resetAuthForms();
  showAuth();
  authError("");
}
function validateUsernameClient(u) {
  // Дублирует правила core::normalize_username для мгновенной обратной связи
  const v = (u || "").trim().replace(/^@/, "").toLowerCase();
  if (v.length < 5 || v.length > 32) return t("username_len");
  if (!/^[a-z0-9_]+$/.test(v)) return t("username_chars");
  return null;
}
function wireAuth() {
  document.querySelectorAll(".auth-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      document.querySelectorAll(".auth-tab").forEach((x) => x.classList.remove("active"));
      tab.classList.add("active");
      const name = tab.dataset.tab;
      ["login", "register", "reset"].forEach((n) => {
        const form = $("form-" + n);
        form.classList.toggle("hidden", n !== name);
        if (n !== name) form.reset();
      });
      authError("");
    });
  });
  async function requestCode(targetId, purpose) {
    authError("");
    const target = $(targetId).value.trim();
    if (!target) { authError(t("email_phone")); return; }
    try {
      const data = await apiRaw("/api/auth/request-code", { method: "POST", body: JSON.stringify({ target, purpose }) }, null);
      if (data.status >= 400) throw new Error(data.data.error || t("network_error"));
      if (data.data.dev_code) {
        toast(`${t("dev_code")}: ${data.data.dev_code}`);
        const codeInput = purpose === "reset" ? $("rs-code") : $("rg-code");
        if (codeInput && !codeInput.value) codeInput.value = data.data.dev_code;
      } else toast(t("code_sent"));
    } catch (e) { authError(e.message); }
  }
  $("rg-send-code").addEventListener("click", () => requestCode("rg-email", "register"));
  $("rs-send-code").addEventListener("click", () => requestCode("rs-target", "reset"));

  $("form-login").addEventListener("submit", async (e) => {
    e.preventDefault(); authError("");
    try {
      const { status, data } = await apiRaw("/api/auth/login", { method: "POST", body: JSON.stringify({ identifier: $("li-id").value.trim(), password: $("li-pw").value }) }, null);
      if (status >= 400) throw new Error(data.error || t("login_failed"));
      afterLogin(data);
    } catch (err) { authError(err.message); }
  });
  $("form-register").addEventListener("submit", async (e) => {
    e.preventDefault(); authError("");
    const un = $("rg-username").value.trim();
    if (un) { const bad = validateUsernameClient(un); if (bad) { authError(`username: ${bad}`); return; } }
    if ($("rg-pw").value.length < 8) { authError(t("password_min")); return; }
    try {
      const { status, data } = await apiRaw("/api/auth/register", { method: "POST", body: JSON.stringify({
        target: $("rg-email").value.trim(), phone: $("rg-phone").value.trim() || null,
        code: $("rg-code").value.trim(), password: $("rg-pw").value,
        display_name: $("rg-name").value.trim(), username: un || null,
      }) }, null);
      if (status >= 400) throw new Error(data.error || t("register_failed"));
      afterLogin(data);
    } catch (err) { authError(err.message); }
  });
  $("form-reset").addEventListener("submit", async (e) => {
    e.preventDefault(); authError("");
    if ($("rs-pw").value.length < 8) { authError(t("password_min")); return; }
    try {
      const target = $("rs-target").value.trim();
      const { status, data } = await apiRaw("/api/auth/reset-password", { method: "POST", body: JSON.stringify({
        target, code: $("rs-code").value.trim(), new_password: $("rs-pw").value,
      }) }, null);
      if (status >= 400) throw new Error(data.error || t("reset_failed"));
      toast(t("reset_ok"));
      $("form-reset").reset();
      document.querySelector('[data-tab="login"]').click();
      $("li-id").value = target; $("li-pw").value = "";
      $("li-pw").focus();
    } catch (err) { authError(err.message); }
  });
}
let _appWired = false;
function wireAppOnce() {
  if (_appWired) return; _appWired = true;
  if (typeof window.__vgWireApp === "function") window.__vgWireApp();
}
async function boot() {
  if (IS_TAURI) {
    const saved = localStorage.getItem("vg_server");
    if (saved && /^https?:\/\//i.test(saved)) {
      API_BASE = saved.replace(/\/+$/, "");
    } else {
      const configuredServer = await tauriInvoke("get_server_url", {});
      if (typeof configuredServer === "string" && /^https?:\/\//i.test(configuredServer)) {
        API_BASE = configuredServer.replace(/\/+$/, "");
      }
    }
  }
  wireAuth();
  applyPrefs(null);
  applyI18n();
  // Попытка восстановить сессию (refresh в localStorage / файле Tauri)
  const rt = await loadStoredRefresh();
  if (rt) {
    S.refresh = rt;
    if (await tryRefresh()) {
      afterLogin({ access_token: S.access, refresh_token: S.refresh, session_id: S.sessionId, user: S.me });
      return;
    }
  }
  showAuth();
}
document.addEventListener("DOMContentLoaded", boot);

/* VibeGram: список чатов, экран переписки, отправка, реакции, поиск, создание чатов. */
"use strict";

const EMOJIS = ["😀","😂","🥰","😍","😎","🤔","😢","😡","👍","👎","❤️","🔥","🎉","👏","🙏","💯","🤣","😴","🤩","🥳","😇","🫡","👀","💥","✨","⭐","🌚","🍕","☕","⚡","🎧","🚀","💡","📌","✅","❌","🤝","👋","🫶","😭"];
const STICKERS = ["🐸","🦊","🐼","🦄","🐙","🍓","🌸","🎈","🧸","🐱","🐶","🦉","🍕","🚀","💎","🌙","☀️","❄️","🔥","💖"];

function myRole(chat) { return chat && chat.my_role; }
function isAdminPlus(chat) { const r = myRole(chat); return r === "owner" || r === "admin"; }
function chatTitle(chat) {
  if (!chat) return "";
  if (chat.kind === "dm" && chat.peer) return chat.peer.display_name;
  return chat.title;
}
function chatAvatar(chat) {
  if (!chat) return { avatar_url: null, display_name: "?" };
  if (chat.kind === "dm" && chat.peer) return chat.peer;
  return chat;
}
function lastPreview(chat) {
  const m = chat.last_message; if (!m) return L("Нет сообщений", "No messages");
  const text = m.body || kindLabel(m.kind, m.media_name);
  return (m.mine ? `${t("you")}: ` : "") + text;
}
function kindLabel(kind, mediaName) {
  return {
    photo: L("📷 Фото", "📷 Photo"),
    voice: L("🎙 Голосовое", "🎙 Voice"),
    video_note: L("🎥 Кружок", "🎥 Circle"),
    file: mediaName || L("Файл", "File"),
    sticker: L("Стикер", "Sticker"),
  }[kind] || L("Сообщение", "Message");
}

function skeletonChats() {
  let h = "";
  for (let i = 0; i < 7; i++) h += `<div class="skel"><div class="sk sk-circle"></div><div style="flex:1"><div class="sk sk-line" style="width:55%"></div><div class="sk sk-line" style="width:80%"></div></div></div>`;
  $("chat-list").innerHTML = h;
}
function renderChatList() {
  const el = $("chat-list");
  if (!S.chats.length) {
    el.innerHTML = `<div style="padding:28px 18px;text-align:center;color:var(--text-2)">${S.lang === "ru" ? "Чатов пока нет.<br>Нажмите ✎, чтобы создать первый." : "No chats yet.<br>Tap ✎ to create the first one."}</div>`;
    return;
  }
  el.innerHTML = S.chats.map((c) => {
    const av = chatAvatar(c);
    const active = S.chat && S.chat.id === c.id ? " active" : "";
    const unread = c.unread_count > 0;
    return `<div class="chat-item${active}" data-chat="${c.id}">
      <div class="avatar-wrap">${avatarHtml(av, chatTitle(c), unread && !active ? "has-unread" : "")}</div>
      <div class="chat-meta">
        <div class="chat-row1"><span class="chat-title">${esc(chatTitle(c))}</span>
        <span class="chat-time${unread && !active ? " unread-time" : ""}">${c.last_message ? fmtChatTime(c.last_message.created_at) : ""}</span></div>
        <div class="chat-row2"><span class="chat-preview">${esc(lastPreview(c))}</span>
        ${unread ? `<span class="badge${c.muted ? " muted-badge" : ""}">${c.unread_count}</span>` : ""}</div>
      </div></div>`;
  }).join("");
  el.querySelectorAll(".chat-item").forEach((node) =>
    node.addEventListener("click", () => openChat(node.dataset.chat)));
}
async function reloadChats() {
  try {
    const data = await api("/api/chats");
    S.chats = data.chats || [];
    renderChatList();
    if (S.chat) {
      const fresh = S.chats.find((c) => c.id === S.chat.id);
      if (fresh) {
        if (!document.hidden) fresh.unread_count = 0;
        S.chat = { ...S.chat, ...fresh, peer: fresh.peer || S.chat.peer };
        renderHeader();
      }
    }
  } catch (e) { console.warn("reloadChats", e); }
}

/* ---------------- Заголовок чата ---------------- */
function renderHeader() {
  const c = S.chat; if (!c) return;
  const av = chatAvatar(c);
  $("head-avatar").outerHTML = avatarHtml(av, chatTitle(c)).replace('class="avatar"', 'class="avatar" id="head-avatar"');
  $("head-title").textContent = chatTitle(c);
  const st = $("head-status");
  st.classList.remove("typing");
  if (c.kind === "dm" && c.peer) st.textContent = statusText(c.peer);
  else if (c.kind === "channel") st.textContent = `${c.member_count} ${t("subscribers")}` + (c.username ? ` • @${c.username}` : "");
  else st.textContent = `${c.member_count} ${t("members")}` + (c.username ? ` • @${c.username}` : "");
  // Закреп
  const bar = $("pinned-bar");
  if (c.pinned_message_id) {
    const pm = S.messages.find((m) => m.id === c.pinned_message_id)
      || (S.pinnedMessage && S.pinnedMessage.id === c.pinned_message_id ? S.pinnedMessage : null);
    $("pinned-text").textContent = pm ? (pm.body || kindLabel(pm.kind, pm.media_name)) : L("Закреплённое сообщение", "Pinned message");
    bar.classList.remove("hidden");
  } else bar.classList.add("hidden");
}

/* ---------------- Сообщения ---------------- */
function ticksHtml(m) {
  if (!m.mine) return "";
  if (S.chat && S.chat.kind === "dm") return m.read_by_count > 0 ? "✓✓" : "✓";
  return m.read_by_count > 0 ? "✓✓" : "✓";
}
function hl(text) {
  const q = S.inChatQuery.trim();
  const e = esc(text).replace(/\n/g, "<br>");
  if (q.length < 2) return e;
  const qe = esc(q).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return e.replace(new RegExp(`(${qe})`, "gi"), '<mark class="mark-hl">$1</mark>');
}
function voiceWaveHtml(msg) {
  const n = 26; let bars = "";
  let seed = 0; for (const ch of msg.id) seed = (seed * 31 + ch.charCodeAt(0)) % 997;
  for (let i = 0; i < n; i++) {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    const h = 6 + (seed % 20);
    bars += `<i style="height:${h}px"></i>`;
  }
  return bars;
}
function messageContentHtml(m) {
  if (m.kind === "photo" && m.media_url) return `<img class="msg-photo" src="${esc(mediaUrl(m.media_url))}" alt="">`;
  if (m.kind === "video_note" && m.media_url) return `<video class="video-note" src="${esc(mediaUrl(m.media_url))}" autoplay loop muted playsinline></video>`;
  if (m.kind === "voice" && m.media_url)
    return `<div class="voice-row"><button class="voice-play" data-play="${m.id}">▶</button><div class="voice-wave" data-wave="${m.id}">${voiceWaveHtml(m)}</div><span class="voice-dur">${fmtDur(m.duration_sec)}</span><audio id="au-${m.id}" src="${esc(mediaUrl(m.media_url))}" preload="metadata"></audio></div>`;
  if (m.kind === "file" && m.media_url) {
    const ext = (m.media_name || "").split(".").pop() || "file";
    const specific = { pdf: "PDF", doc: "DOC", docx: "DOC", zip: "ZIP", mp3: "MP3", mp4: "MP4", png: "IMG", jpg: "IMG" }[ext.toLowerCase()] || ext.slice(0, 4).toUpperCase();
    return `<a class="file-card" href="${esc(mediaUrl(m.media_url))}" download="${esc(m.media_name || "")}" style="text-decoration:none;color:inherit"><span class="file-ico">${esc(specific)}</span><span><span class="file-name">${esc(m.media_name || L("Файл", "File"))}</span><br><span class="file-size">${fmtSize(m.media_size)}</span></span></a>`;
  }
  if (m.kind === "sticker") return `<div class="sticker-img">${esc(m.body)}</div>`;
  return `<span class="msg-text">${hl(m.body)}</span>`;
}
function renderMessages(keepScroll) {
  const box = $("messages");
  const oldHeight = box.scrollHeight;
  const oldTop = box.scrollTop;
  const wasNearBottom = oldHeight - oldTop - box.clientHeight < 140;
  const searchMode = S.inChatQuery.trim().length >= 2;
  const list = searchMode ? (S.inChatResults || []) : S.messages;
  let html = "";
  if (searchMode) {
    html += `<div class="search-summary">${S.inChatResults ? `${L("Найдено", "Found")}: ${list.length}` : L("Поиск…", "Searching…")}</div>`;
  } else if (S.hasMore && list.length) {
    html += `<button type="button" class="load-older" id="load-older">${L("Загрузить ещё", "Load older messages")}</button>`;
  }
  let lastDay = ""; let prev = null;
  list.forEach((m, idx) => {
    const day = new Date(m.created_at).toDateString();
    if (day !== lastDay) { html += `<div class="msg-day"><span>${esc(fmtDayLabel(m.created_at))}</span></div>`; lastDay = day; }
    const next = list[idx + 1];
    const groupEnd = !next || next.sender_id !== m.sender_id || new Date(next.created_at).toDateString() !== day;
    const groupStart = !prev || prev.sender_id !== m.sender_id || new Date(prev.created_at).toDateString() !== day;
    const mine = m.mine;
    const showAvatar = !mine && S.chat && S.chat.kind !== "dm" && groupEnd;
    const showName = !mine && S.chat && S.chat.kind !== "dm" && groupStart;
    const rt = m.reply_to_id ? S.messages.find((x) => x.id === m.reply_to_id) : null;
    const replyText = rt ? (rt.body || kindLabel(rt.kind, rt.media_name)) : (m.reply_preview || "…");
    const replyHtml = m.reply_to_id ? `<div class="reply-quote" data-reply="${m.reply_to_id}"><div class="rq-body">${esc(replyText)}</div></div>` : "";
    const fwdHtml = m.forwarded_from_id ? `<div class="forward-label">⤴ ${esc(m.forwarded_from_name || "")}</div>` : "";
    const reactions = (m.reactions || []).length
      ? `<div class="reactions">${m.reactions.map((r) => `<button class="reaction-chip${r.mine ? " mine" : ""}" data-react="${m.id}" data-emoji="${esc(r.emoji)}">${esc(r.emoji)} ${r.count}</button>`).join("")}</div>` : "";
    html += `<div class="msg-row ${mine ? "mine" : "other"}" data-mid="${m.id}">
      ${showAvatar ? `<div class="msg-avatar-mini">${avatarHtml({ avatar_url: m.sender_avatar, display_name: m.sender_name }, m.sender_name)}</div>` : ""}
      <div class="bubble ${mine ? "mine" : "other"}${groupEnd ? "" : " no-tail"}" data-bubble="${m.id}">
        ${showName ? `<div class="msg-group-sender">${esc(m.sender_name)}</div>` : ""}
        ${fwdHtml}${replyHtml}${messageContentHtml(m)}
        <span class="msg-meta">${m.edited_at ? `<span class="edited">${L("изм.", "edited")}</span>` : ""}${fmtTime(m.created_at)} <span class="ticks">${ticksHtml(m)}</span></span>
        ${reactions}
        ${groupEnd ? '<span class="tail"></span>' : ""}
      </div></div>`;
    prev = m;
  });
  if (!html) html = `<div style="text-align:center;color:var(--text-2);padding:40px 0">${searchMode ? L("Ничего не найдено", "Nothing found") : L("Сообщений пока нет", "No messages yet")}</div>`;
  box.innerHTML = html;
  wireMessageEvents(box);
  const loadOlder = $("load-older");
  if (loadOlder) loadOlder.addEventListener("click", loadOlderMessages);
  if (!keepScroll) box.scrollTop = box.scrollHeight;
  else if (S._anchorScroll) { box.scrollTop = oldTop + (box.scrollHeight - oldHeight); S._anchorScroll = false; }
  else if (wasNearBottom) box.scrollTop = box.scrollHeight;
}
async function loadOlderMessages() {
  if (!S.chat || !S.hasMore || !S.messages.length) return;
  const chatId = S.chat.id;
  const before = S.messages[0].id;
  try {
    const d = await api(`/api/chats/${chatId}/messages?limit=50&before=${encodeURIComponent(before)}`);
    if (!S.chat || S.chat.id !== chatId) return;
    const seen = new Set(S.messages.map((m) => m.id));
    S.messages = (d.messages || []).filter((m) => !seen.has(m.id)).concat(S.messages);
    S.hasMore = !!d.has_more;
    if (d.pinned_message && S.chat.pinned_message_id === d.pinned_message.id) S.pinnedMessage = d.pinned_message;
    S._anchorScroll = true;
    renderMessages(true); renderHeader();
  } catch (e) { toast(e.message); }
}
let _inChatSearchSeq = 0;
async function runInChatSearch() {
  const q = S.inChatQuery.trim();
  const seq = ++_inChatSearchSeq;
  if (!S.chat) return;
  if (q.length < 2) { S.inChatResults = null; renderMessages(true); return; }
  const chatId = S.chat.id;
  try {
    const d = await api(`/api/chats/${chatId}/messages/search?q=${encodeURIComponent(q)}`);
    if (seq !== _inChatSearchSeq || !S.chat || S.chat.id !== chatId) return;
    S.inChatResults = d.messages || [];
  } catch (_) {
    if (seq !== _inChatSearchSeq || !S.chat || S.chat.id !== chatId) return;
    S.inChatResults = [];
  }
  renderMessages(true);
}
function wireMessageEvents(box) {
  box.querySelectorAll("[data-bubble]").forEach((b) => {
    b.addEventListener("contextmenu", (e) => { e.preventDefault(); openMessageMenu(e.clientX, e.clientY, b.dataset.bubble); });
  });
  box.querySelectorAll(".msg-photo").forEach((img) => img.addEventListener("click", () => openLightbox(img.src)));
  box.querySelectorAll("[data-reply]").forEach((q) => q.addEventListener("click", () => scrollToMessage(q.dataset.reply)));
  box.querySelectorAll("[data-react]").forEach((chip) => chip.addEventListener("click", () => toggleReaction(chip.dataset.react, chip.dataset.emoji)));
  box.querySelectorAll("[data-play]").forEach((btn) => btn.addEventListener("click", () => toggleVoice(btn)));
  box.querySelectorAll("[data-wave]").forEach((w) => w.addEventListener("click", (e) => {
    const btn = box.querySelector(`[data-play="${w.dataset.wave}"]`);
    const au = $(`au-${w.dataset.wave}`);
    if (au && au.duration) {
      const rect = w.getBoundingClientRect();
      au.currentTime = ((e.clientX - rect.left) / rect.width) * au.duration;
      if (au.paused) toggleVoice(btn);
    }
  }));
}
function toggleVoice(btn) {
  const au = $(`au-${btn.dataset.play}`);
  if (!au) return;
  if (S.voiceAudio && S.voiceAudio !== au) { S.voiceAudio.pause(); }
  if (au.paused) { au.play(); btn.textContent = "⏸"; S.voiceAudio = au; au.onended = () => { btn.textContent = "▶"; }; }
  else { au.pause(); btn.textContent = "▶"; }
}
function scrollToMessage(id) {
  const row = document.querySelector(`[data-mid="${id}"]`);
  if (!row) { toast(S.lang === "ru" ? "Сообщение не загружено (листайте вверх)" : "Message not loaded (scroll up)"); return; }
  row.scrollIntoView({ behavior: "smooth", block: "center" });
  const b = row.querySelector(".bubble"); if (b) { b.classList.remove("flash"); void b.offsetWidth; b.classList.add("flash"); }
}
function openLightbox(src) {
  $("lightbox-img").src = src; $("lightbox").classList.remove("hidden");
}

function closeCurrentChat() {
  if (typeof window.__vgStopVoice === "function") window.__vgStopVoice();
  S.chat = null; S.messages = []; S.members = [];
  S.replyTo = null; S.editingId = null; S.hasMore = false; S.inChatResults = null; S.inChatQuery = ""; S.pinnedMessage = null;
  const searchInput = $("inchat-search");
  if (searchInput) { searchInput.value = ""; searchInput.classList.add("hidden"); }
  $("chat-main").classList.add("hidden");
  $("no-chat").classList.remove("hidden");
  $("pinned-bar").classList.add("hidden");
  $("typing-row").classList.add("hidden");
  $("side-panel").classList.add("hidden");
  $("emoji-panel").classList.add("hidden");
  $("attach-menu").classList.add("hidden");
  S._panelMode = null;
  $("app").classList.remove("chat-open");
  updateReplyBar();
}
window.__vgResetApp = function () {
  closeCurrentChat();
  $("drawer").classList.remove("open");
  $("drawer-scrim").classList.add("hidden");
  closeContext();
  closeModals();
  clearSearch();
  if (typeof window.__vgStopCamera === "function") window.__vgStopCamera();
  if (typeof window.__vgStopVoice === "function") window.__vgStopVoice();
  if ($("lightbox")) $("lightbox").classList.add("hidden");
};
function chatPaneVisible() {
  if (!S.chat) return false;
  if (window.matchMedia("(max-width: 640px)").matches && !$("app").classList.contains("chat-open")) return false;
  return true;
}
function markChatRead() {
  if (document.hidden || !chatPaneVisible()) return;
  const lastIncoming = [...S.messages].reverse().find((m) => !m.mine);
  if (!lastIncoming) return;
  const chatId = S.chat.id;
  api(`/api/chats/${chatId}/read`, { method: "POST", body: JSON.stringify({ message_id: lastIncoming.id }) })
    .then(() => { if (S.chat && S.chat.id === chatId) S.chat.unread_count = 0; })
    .catch(() => {});
  if (S.chat && S.chat.id === chatId) S.chat.unread_count = 0;
  setTimeout(reloadChats, 350);
}
async function openChat(id) {
  const chatId = typeof id === "string" ? id : (id && id.id);
  if (!chatId) return;
  const seq = ++S._openSeq;
  try {
    const chat = typeof id === "string" ? await api(`/api/chats/${chatId}`) : id;
    if (seq !== S._openSeq) return;
    S.chat = chat; S.replyTo = null; S.editingId = null;
    S.inChatQuery = ""; S.inChatResults = null; S.hasMore = false; S.messages = []; S.members = []; S.pinnedMessage = null;
    const searchInput = $("inchat-search");
    if (searchInput) { searchInput.value = ""; searchInput.classList.add("hidden"); }
    $("typing-row").classList.add("hidden");
    $("side-panel").classList.add("hidden"); S._panelMode = null;
    $("emoji-panel").classList.add("hidden"); $("attach-menu").classList.add("hidden");
    closeContext();
    updateReplyBar();
    $("no-chat").classList.add("hidden");
    $("chat-main").classList.remove("hidden");
    $("app").classList.add("chat-open");
    renderChatList(); renderHeader(); renderMessages(false);
    const [msgData] = await Promise.all([
      api(`/api/chats/${chat.id}/messages?limit=100`),
      api(`/api/chats/${chat.id}/members`).then((d) => { if (seq === S._openSeq) S.members = d.members || []; }).catch(() => {}),
    ]);
    if (seq !== S._openSeq || !S.chat || S.chat.id !== chat.id) return;
    S.messages = msgData.messages || [];
    S.hasMore = !!msgData.has_more;
    S.chat.pinned_message_id = msgData.pinned_message_id || null;
    S.pinnedMessage = msgData.pinned_message || null;
    renderMessages(false);
    renderHeader();
    markChatRead();
    if (window.matchMedia("(min-width: 641px)").matches) $("composer-input").focus();
  } catch (e) {
    if (seq !== S._openSeq) return;
    toast(e.message);
    if (e.status === 403 || e.status === 404) {
      if (S.chat && S.chat.id === chatId) closeCurrentChat();
      reloadChats();
    }
  }
}
async function refreshMessages() {
  if (!S.chat) return;
  const chatId = S.chat.id;
  try {
    const d = await api(`/api/chats/${chatId}/messages?limit=100`);
    if (!S.chat || S.chat.id !== chatId) return;
    S.messages = d.messages || [];
    S.hasMore = !!d.has_more;
    S.chat.pinned_message_id = d.pinned_message_id || null;
    S.pinnedMessage = d.pinned_message || null;
    renderMessages(true); renderHeader();
  } catch (_) {}
}

/* ---------------- Отправка ---------------- */
function updateComposerBtn() {
  const has = $("composer-input").value.trim().length > 0;
  const btn = $("btn-mic-send");
  btn.classList.toggle("has-text", has);
  btn.querySelector(".ico-mic").classList.toggle("hidden", has);
  btn.querySelector(".ico-send").classList.toggle("hidden", !has);
  const label = has ? L("Отправить", "Send") : L("Зажмите микрофон для голосового", "Hold mic for voice");
  btn.title = label; btn.setAttribute("aria-label", label);
}
function autogrow() {
  const ta = $("composer-input");
  ta.style.height = "auto"; ta.style.height = Math.min(ta.scrollHeight, 150) + "px";
}
function updateReplyBar() {
  const bar = $("reply-bar");
  if (!S.replyTo && !S.editingId) { bar.classList.add("hidden"); return; }
  bar.classList.remove("hidden");
  if (S.editingId) {
    $("reply-bar-title").textContent = S.lang === "ru" ? "Редактирование" : "Editing";
    $("reply-bar-body").textContent = (S.messages.find((m) => m.id === S.editingId) || {}).body || "";
  } else {
    $("reply-bar-title").textContent = S.replyTo.sender_name || "";
    $("reply-bar-body").textContent = S.replyTo.body || kindLabel(S.replyTo.kind, S.replyTo.media_name);
  }
}
async function sendPayload(payload, targetChatId) {
  const chatId = targetChatId || (S.chat ? S.chat.id : null);
  if (!chatId) return null;
  const data = await api(`/api/chats/${chatId}/messages`, { method: "POST", body: JSON.stringify(payload) });
  if (S.chat && S.chat.id === chatId) {
    if (!S.messages.some((m) => m.id === data.id)) S.messages.push(data);
    if (S.inChatQuery.trim().length < 2) renderMessages(false);
  }
  reloadChats();
  return data;
}
async function sendText() {
  const ta = $("composer-input");
  const text = ta.value;
  if (!text.trim() || !S.chat) return;
  try {
    if (S.editingId) {
      const data = await api(`/api/messages/${S.editingId}`, { method: "PATCH", body: JSON.stringify({ body: text.trim() }) });
      S.messages = S.messages.map((m) => (m.id === data.id ? data : m));
      if (S.pinnedMessage && S.pinnedMessage.id === data.id) S.pinnedMessage = data;
      if (S.inChatResults) S.inChatResults = S.inChatResults.map((m) => (m.id === data.id ? data : m));
      S.editingId = null; S.replyTo = null;
      renderMessages(true); renderHeader();
    } else {
      await sendPayload({ kind: "text", body: text.trim(), reply_to_id: S.replyTo ? S.replyTo.id : null });
      S.replyTo = null;
    }
    ta.value = ""; autogrow(); updateComposerBtn(); updateReplyBar(); ta.focus();
  } catch (e) { toast(e.message); }
}
async function toggleReaction(mid, emoji) {
  try {
    const d = await api(`/api/messages/${mid}/react`, { method: "POST", body: JSON.stringify({ emoji }) });
    S.messages = S.messages.map((m) => (m.id === mid ? { ...m, reactions: d.reactions } : m));
    if (S.inChatResults) S.inChatResults = S.inChatResults.map((m) => (m.id === mid ? { ...m, reactions: d.reactions } : m));
    if (S.pinnedMessage && S.pinnedMessage.id === mid) S.pinnedMessage = { ...S.pinnedMessage, reactions: d.reactions };
    renderMessages(true);
  } catch (e) { toast(e.message); }
}

/* ---------------- Контекстное меню сообщения ---------------- */
function closeContext() { $("context-menu").classList.add("hidden"); }
function openMessageMenu(x, y, mid) {
  let m = S.messages.find((v) => v.id === mid);
  if (!m && S.inChatResults) m = S.inChatResults.find((v) => v.id === mid);
  if (!m) return;
  const menu = $("context-menu");
  const quick = ["❤️", "🔥", "👍", "😂"];
  let items = `<div class="ctx-reactions">${quick.map((e) => `<button data-ctx-react="${e}"> ${e}</button>`).join("")}</div>`;
  items += `<button data-act="reply">↩ ${S.lang === "ru" ? "Ответить" : "Reply"}</button>`;
  items += `<button data-act="forward">⤴ ${S.lang === "ru" ? "Переслать" : "Forward"}</button>`;
  items += `<button data-act="copy">📋 ${S.lang === "ru" ? "Копировать" : "Copy"}</button>`;
  if (m.mine && m.kind === "text") items += `<button data-act="edit">✏️ ${S.lang === "ru" ? "Изменить" : "Edit"}</button>`;
  if (isAdminPlus(S.chat)) {
    const pinned = S.chat.pinned_message_id === m.id;
    items += `<button data-act="pin">📌 ${pinned ? (S.lang === "ru" ? "Открепить" : "Unpin") : (S.lang === "ru" ? "Закрепить" : "Pin")}</button>`;
  }
  items += `<button data-act="del-me">🗑 ${S.lang === "ru" ? "Удалить у себя" : "Delete for me"}</button>`;
  if (m.mine || isAdminPlus(S.chat)) items += `<button data-act="del-all" class="danger">🗑 ${S.lang === "ru" ? "Удалить у всех" : "Delete for everyone"}</button>`;
  menu.innerHTML = items;
  menu.style.left = "0px";
  menu.style.top = "0px";
  menu.classList.remove("hidden");
  const w = menu.offsetWidth || 230;
  const h = menu.offsetHeight || 300;
  const px = x || (innerWidth - w) / 2;
  const py = y || innerHeight / 3;
  menu.style.left = Math.max(8, Math.min(px, innerWidth - w - 8)) + "px";
  menu.style.top = Math.max(8, Math.min(py, innerHeight - h - 8)) + "px";
  menu.querySelectorAll("[data-act]").forEach((b) => b.addEventListener("click", async () => {
    closeContext();
    const act = b.dataset.act;
    try {
      if (act === "reply") { S.replyTo = m; updateReplyBar(); $("composer-input").focus(); }
      else if (act === "copy") { await navigator.clipboard.writeText(m.body || m.media_name || ""); toast("✓"); }
      else if (act === "edit") { S.editingId = m.id; S.replyTo = null; $("composer-input").value = m.body; autogrow(); updateComposerBtn(); updateReplyBar(); $("composer-input").focus(); }
      else if (act === "pin") {
        const next = S.chat.pinned_message_id === m.id ? null : m.id;
        await api(`/api/chats/${S.chat.id}/pin`, { method: "POST", body: JSON.stringify({ message_id: next }) });
        S.chat.pinned_message_id = next; renderHeader();
      }
      else if (act === "del-me" || act === "del-all") {
        await api(`/api/messages/${m.id}?scope=${act === "del-all" ? "all" : "me"}`, { method: "DELETE" });
        S.messages = S.messages.filter((v) => v.id !== m.id);
        if (S.inChatResults) S.inChatResults = S.inChatResults.filter((v) => v.id !== m.id);
        if (S.editingId === m.id) {
          S.editingId = null;
          $("composer-input").value = ""; autogrow(); updateComposerBtn();
        }
        if (S.replyTo && S.replyTo.id === m.id) S.replyTo = null;
        if (S.chat.pinned_message_id === m.id) { S.chat.pinned_message_id = null; S.pinnedMessage = null; }
        updateReplyBar(); renderMessages(true); renderHeader(); reloadChats();
      } else if (act === "forward") openForwardModal(m);
    } catch (e) { toast(e.message); }
  }));
  menu.querySelectorAll("[data-ctx-react]").forEach((b) => b.addEventListener("click", () => { closeContext(); toggleReaction(m.id, b.dataset.ctxReact.trim()); }));
}
let forwardMsg = null;
function openForwardModal(m) {
  forwardMsg = m;
  $("forward-modal").classList.remove("hidden"); $("modal-scrim").classList.remove("hidden");
  const destinations = S.chats.filter((c) => c.id !== S.chat.id && !(c.kind === "channel" && !isAdminPlus(c)));
  $("forward-list").innerHTML = destinations.map((c) =>
    `<button class="pick-row" data-fwd="${c.id}">${avatarHtml(chatAvatar(c), chatTitle(c))}<span>${esc(chatTitle(c))}</span></button>`).join("") ||
    `<p class="hint">${L("Нет доступных чатов", "No available chats")}</p>`;
  $("forward-list").querySelectorAll("[data-fwd]").forEach((b) => b.addEventListener("click", async () => {
    try {
      await api(`/api/messages/${m.id}/forward`, { method: "POST", body: JSON.stringify({ chat_id: b.dataset.fwd }) });
      closeModals(); toast(S.lang === "ru" ? "Переслано" : "Forwarded");
    } catch (e) { toast(e.message); }
  }));
}
function closeModals() {
  ["create-modal", "forward-modal", "camera-modal"].forEach((id) => $(id).classList.add("hidden"));
  $("modal-scrim").classList.add("hidden");
  if (window.__vgStopCamera) window.__vgStopCamera();
}

/* ---------------- Создание группы или канала ---------------- */
let createKind = "group";
function openCreate(kind) {
  if (kind !== "group" && kind !== "channel") return;
  createKind = kind;
  closeDrawer();
  $("create-modal").classList.remove("hidden");
  $("modal-scrim").classList.remove("hidden");
  const body = $("create-body");
  $("create-title").textContent = t(kind === "group" ? "new_group" : "new_channel");
  body.innerHTML = `
    <label>${S.lang === "ru" ? "Название" : "Title"}</label><input id="cr-title">
    <label>${S.lang === "ru" ? "Описание" : "Description"}</label><input id="cr-desc">
    <label class="row-between"><span>${S.lang === "ru" ? "Публичный (по @username)" : "Public (@username)"}</span><button type="button" id="cr-public" class="switch"></button></label>
    <div id="cr-username-wrap" class="hidden"><label>${L("Username (@handle, 5–32: a-z, 0-9, _)", "Username (@handle, 5–32: a-z, 0-9, _)")}</label><input id="cr-username" placeholder="vibe_group"></div>
    <label>${S.lang === "ru" ? "Аватар (необязательно)" : "Avatar (optional)"}</label><input type="file" id="cr-avatar" accept="image/jpeg,image/png,image/gif,image/webp">`;
  let pub = false;
  $("cr-public").addEventListener("click", (e) => {
    pub = !pub;
    e.currentTarget.classList.toggle("on", pub);
    $("cr-username-wrap").classList.toggle("hidden", !pub);
    e.currentTarget.dataset.pub = pub ? "1" : "0";
  });
  $("cr-public").dataset.pub = "0";
}
async function submitCreate() {
  const title = $("cr-title").value.trim();
  if (!title) { toast(S.lang === "ru" ? "Введите название" : "Enter a title"); return; }
  const pub = $("cr-public").classList.contains("on");
  const username = $("cr-username") ? $("cr-username").value.trim() : "";
  if (pub) {
    const bad = validateUsernameClient(username);
    if (bad) { toast(`username: ${bad}`); return; }
  }
  try {
    let avatar_url = null;
    const af = $("cr-avatar") && $("cr-avatar").files[0];
    if (af && window.__vgUploadFile) {
      const up = await window.__vgUploadFile(af);
      avatar_url = up.url;
    }
    const chat = await api("/api/chats", { method: "POST", body: JSON.stringify({
      kind: createKind, title, description: $("cr-desc").value.trim(),
      is_public: pub, username: pub ? username : null, avatar_url,
    }) });
    closeModals();
    await reloadChats();
    openChat(chat.id);
  } catch (e) { toast(e.message); }
}

/* ---------------- Глобальный поиск ---------------- */
async function doGlobalSearch(q) {
  const listEl = $("chat-list"), resEl = $("search-results");
  q = q.trim();
  if (q.length < 2) { S._searchSeq = (S._searchSeq || 0) + 1; resEl.classList.add("hidden"); listEl.classList.remove("hidden"); return; }
  const seq = (S._searchSeq = (S._searchSeq || 0) + 1);
  listEl.classList.add("hidden"); resEl.classList.remove("hidden");
  resEl.innerHTML = `<div style="padding:24px;text-align:center;color:var(--text-2)">${L("Поиск…", "Searching…")}</div>`;
  try {
    const d = await api(`/api/search?q=${encodeURIComponent(q)}`);
    if (seq !== S._searchSeq) return;
    let html = "";
    if ((d.chats || []).length) {
      html += `<div class="section-label">${S.lang === "ru" ? "Каналы и группы" : "Channels & groups"}</div>`;
      html += d.chats.map((c) => `<div class="chat-item" data-join="${c.id}">${avatarHtml(chatAvatar(c), chatTitle(c))}<div class="chat-meta"><div class="chat-title">${esc(chatTitle(c))}</div><div class="chat-preview">@${esc(c.username || "")} • ${c.member_count} ${c.kind === "channel" ? t("subscribers") : t("members")}</div></div></div>`).join("");
    }
    if ((d.users || []).length) {
      html += `<div class="section-label">${S.lang === "ru" ? "Пользователи" : "Users"}</div>`;
      html += d.users.map((u) => `<div class="chat-item" data-dm="${u.id}">${avatarHtml(u, u.display_name)}<div class="chat-meta"><div class="chat-title">${esc(u.display_name)}</div><div class="chat-preview">@${esc(u.username || "")} • ${esc(statusText(u))}</div></div></div>`).join("");
    }
    resEl.innerHTML = html || `<div style="padding:24px;text-align:center;color:var(--text-2)">${S.lang === "ru" ? "Ничего не найдено" : "Nothing found"}</div>`;
    resEl.querySelectorAll("[data-join]").forEach((n) => n.addEventListener("click", async () => {
      try {
        const chat = await api(`/api/chats/${n.dataset.join}/join`, { method: "POST", body: JSON.stringify({}) });
        clearSearch(); await reloadChats(); openChat(chat.id);
      } catch (e) { toast(e.message); }
    }));
    resEl.querySelectorAll("[data-dm]").forEach((n) => n.addEventListener("click", async () => {
      try {
        const chat = await api("/api/chats/dm", { method: "POST", body: JSON.stringify({ kind: "dm", user_id: n.dataset.dm }) });
        clearSearch(); await reloadChats(); openChat(chat.id);
      } catch (e) { toast(e.message); }
    }));
  } catch (e) {
    if (seq !== S._searchSeq) return;
    resEl.innerHTML = `<div style="padding:24px;text-align:center;color:var(--text-2)">${esc(e.message)}</div>`;
  }
}
function clearSearch() {
  S._searchSeq = (S._searchSeq || 0) + 1;
  $("global-search").value = "";
  $("search-results").classList.add("hidden");
  $("chat-list").classList.remove("hidden");
}

/* ---------------- Drawer / FAB ---------------- */
function openDrawer() {
  if (S.me) {
    $("drawer-avatar").outerHTML = avatarHtml(S.me, S.me.display_name, "lg").replace('class="avatar lg"', 'class="avatar lg" id="drawer-avatar"');
    $("drawer-name").textContent = S.me.display_name;
    $("drawer-username").textContent = S.me.username ? "@" + S.me.username : "";
  }
  $("drawer").classList.add("open"); $("drawer-scrim").classList.remove("hidden");
}
function closeDrawer() { $("drawer").classList.remove("open"); $("drawer-scrim").classList.add("hidden"); }

/* ---------------- WebSocket события ---------------- */
function maybeNotify(m) {
  if (!S.me || !S.me.notif_enabled || m.mine) return;
  const chatOpen = S.chat && S.chat.id === m.chat_id;
  if (chatOpen && !document.hidden) return;
  if (S.me.notif_sound) {
    try {
      const ctx = new (window.AudioContext || window.webkitAudioContext)();
      const o = ctx.createOscillator(); const g = ctx.createGain();
      o.frequency.value = 880; g.gain.value = 0.06;
      o.connect(g); g.connect(ctx.destination); o.start(); o.stop(ctx.currentTime + 0.18);
    } catch (_) {}
  }
  if (S.me.notif_preview && "Notification" in window && Notification.permission === "granted" && document.hidden) {
    new Notification(m.sender_name || "VibeGram", { body: m.body || kindLabel(m.kind, m.media_name) });
  }
}
window.__vgOnWsEvent = function (ev) {
  if (!ev || !ev.type) return;
  const inThis = !!(S.chat && ev.chat_id === S.chat.id);
  switch (ev.type) {
    case "new_message": {
      const msg = ev.message;
      if (!msg) break;
      if (inThis) {
        if (!S.messages.some((m) => m.id === msg.id)) S.messages.push(msg);
        if (S.inChatQuery.trim().length < 2) renderMessages(false);
        if (!msg.mine && !document.hidden && chatPaneVisible()) markChatRead();
      }
      maybeNotify(msg);
      reloadChats();
      break;
    }
    case "edit_message":
      if (inThis && ev.message) {
        S.messages = S.messages.map((m) => (m.id === ev.message.id ? ev.message : m));
        if (S.inChatResults) S.inChatResults = S.inChatResults.map((m) => (m.id === ev.message.id ? ev.message : m));
        if (S.pinnedMessage && S.pinnedMessage.id === ev.message.id) S.pinnedMessage = ev.message;
        renderMessages(true);
        if (S.chat.pinned_message_id === ev.message.id) renderHeader();
      }
      break;
    case "delete_message":
      if (inThis) {
        S.messages = S.messages.filter((m) => m.id !== ev.message_id);
        if (S.editingId === ev.message_id) {
          S.editingId = null;
          $("composer-input").value = ""; autogrow(); updateComposerBtn();
        }
        if (S.replyTo && S.replyTo.id === ev.message_id) S.replyTo = null;
        if (S.chat.pinned_message_id === ev.message_id) { S.chat.pinned_message_id = null; S.pinnedMessage = null; }
        updateReplyBar();
        if (S.inChatResults) S.inChatResults = S.inChatResults.filter((m) => m.id !== ev.message_id);
        renderMessages(true); renderHeader();
      }
      reloadChats();
      break;
    case "typing":
      if (inThis && ev.user_id !== (S.me && S.me.id)) {
        $("typing-row").classList.remove("hidden");
        $("typing-label").textContent = `${ev.user_name} ${t("typing")}`;
        const st = $("head-status"); st.textContent = t("typing"); st.classList.add("typing");
        clearTimeout(S.typingTimer);
        S.typingTimer = setTimeout(() => { $("typing-row").classList.add("hidden"); if (S.chat && S.chat.id === ev.chat_id) renderHeader(); }, 2600);
      }
      break;
    case "read":
      if (inThis && ev.user_id !== (S.me && S.me.id)) {
        const target = S.messages.find((m) => m.id === ev.message_id);
        if (target) {
          S.messages = S.messages.map((m) => (m.mine && m.created_at <= target.created_at
            ? { ...m, read_by_count: Math.max(1, m.read_by_count || 0) } : m));
          renderMessages(true);
        }
      }
      break;
    case "reaction":
      if (inThis) {
        S.messages = S.messages.map((m) => (m.id === ev.message_id ? { ...m, reactions: ev.reactions } : m));
        if (S.inChatResults) S.inChatResults = S.inChatResults.map((m) => (m.id === ev.message_id ? { ...m, reactions: ev.reactions } : m));
        renderMessages(true);
      }
      break;
    case "pin":
      if (inThis) {
        S.chat.pinned_message_id = ev.message_id || null;
        if (!ev.message_id) { S.pinnedMessage = null; renderHeader(); }
        else {
          S.pinnedMessage = S.messages.find((m) => m.id === ev.message_id)
            || (S.pinnedMessage && S.pinnedMessage.id === ev.message_id ? S.pinnedMessage : null);
          if (S.pinnedMessage) renderHeader();
          else refreshMessages();
        }
      }
      break;
    case "chat_updated":
      reloadChats();
      if (inThis) openChatRefreshHeader();
      break;
    case "member_updated":
      reloadChats();
      if (inThis) {
        const wasMe = !!(ev.affected_user && S.me && ev.affected_user === S.me.id);
        openChatRefreshHeader().then((ok) => {
          if (!ok && wasMe) toast(L("Вы больше не участник этого чата", "You are no longer a member of this chat"));
        });
      }
      break;
    case "presence":
      S.chats.forEach((c) => {
        if (c.kind === "dm" && c.peer && c.peer.id === ev.user_id) {
          c.peer.online = ev.online;
          if (!ev.online) c.peer.last_seen_at = new Date().toISOString();
        }
      });
      renderChatList();
      if (S.chat && S.chat.kind === "dm" && S.chat.peer && S.chat.peer.id === ev.user_id) {
        S.chat.peer.online = ev.online;
        if (!ev.online) S.chat.peer.last_seen_at = new Date().toISOString();
        renderHeader();
      }
      break;
  }
};
async function openChatRefreshHeader() {
  if (!S.chat) return true;
  const id = S.chat.id;
  try {
    const [fresh, members] = await Promise.all([
      api(`/api/chats/${id}`),
      api(`/api/chats/${id}/members`).catch(() => null),
    ]);
    if (!S.chat || S.chat.id !== id) return true;
    S.chat = { ...S.chat, ...fresh, peer: fresh.peer || S.chat.peer };
    if (!S.chat.pinned_message_id) S.pinnedMessage = null;
    else if (S.pinnedMessage?.id !== S.chat.pinned_message_id) {
      const pid = S.chat.pinned_message_id;
      S.pinnedMessage = S.messages.find((m) => m.id === pid)
        || (S.inChatResults || []).find((m) => m.id === pid)
        || null;
    }
    if (members) S.members = members.members || [];
    renderHeader();
    return true;
  } catch (e) {
    if (e.status === 403 || e.status === 404) {
      if (S.chat && S.chat.id === id) closeCurrentChat();
      return false;
    }
    return true;
  }
}

/* ---------------- Emoji / стикеры ---------------- */
let emojiTab = "emoji";
function renderEmojiPanel() {
  const p = $("emoji-panel");
  p.innerHTML = `<div class="emoji-tabs">
      <button data-etab="emoji" class="${emojiTab === "emoji" ? "active" : ""}">😀 ${S.lang === "ru" ? "Эмодзи" : "Emoji"}</button>
      <button data-etab="stickers" class="${emojiTab === "stickers" ? "active" : ""}">🐸 ${S.lang === "ru" ? "Стикеры" : "Stickers"}</button></div>
    <div class="${emojiTab === "emoji" ? "emoji-grid" : "sticker-grid"}">
      ${(emojiTab === "emoji" ? EMOJIS : STICKERS).map((e) => `<button data-emoji-pick="${e}">${e}</button>`).join("")}</div>`;
  p.querySelectorAll("[data-etab]").forEach((b) => b.addEventListener("click", () => { emojiTab = b.dataset.etab; renderEmojiPanel(); }));
  p.querySelectorAll("[data-emoji-pick]").forEach((b) => b.addEventListener("click", async () => {
    const e = b.dataset.emojiPick;
    if (emojiTab === "emoji") {
      const ta = $("composer-input");
      const s = ta.selectionStart || ta.value.length;
      ta.value = ta.value.slice(0, s) + e + ta.value.slice(ta.selectionEnd || s);
      autogrow(); updateComposerBtn(); ta.focus();
      ta.selectionStart = ta.selectionEnd = s + e.length;
    } else {
      try { await sendPayload({ kind: "sticker", body: e, reply_to_id: S.replyTo ? S.replyTo.id : null }); S.replyTo = null; updateReplyBar(); }
      catch (err) { toast(err.message); }
    }
  }));
}

/* ---------------- Ripple ---------------- */
document.addEventListener("click", (e) => {
  const btn = e.target.closest(".ripple");
  if (!btn) return;
  const rect = btn.getBoundingClientRect();
  const ink = document.createElement("span");
  ink.className = "ripple-ink";
  const size = Math.max(rect.width, rect.height);
  ink.style.width = ink.style.height = size + "px";
  ink.style.left = (e.clientX - rect.left - size / 2) + "px";
  ink.style.top = (e.clientY - rect.top - size / 2) + "px";
  btn.appendChild(ink);
  setTimeout(() => ink.remove(), 550);
});

/* ---------------- Подключение приложения ---------------- */
function wireApp() {
  // Гамбургер / drawer
  $("btn-menu").addEventListener("click", openDrawer);
  $("drawer-scrim").addEventListener("click", closeDrawer);
  $("drawer-logout").addEventListener("click", () => { closeDrawer(); doLogout(); });
  $("theme-toggle").addEventListener("click", async () => {
    const next = document.documentElement.dataset.theme === "dark" ? "light" : "dark";
    await savePrefs({ theme: next });
    if (window.__vgRerenderSidePanel) window.__vgRerenderSidePanel();
  });
  $("drawer-profile").addEventListener("click", () => { closeDrawer(); if (window.__vgOpenMyProfile) window.__vgOpenMyProfile(); });
  $("drawer-profile-btn").addEventListener("click", () => { closeDrawer(); if (window.__vgOpenMyProfile) window.__vgOpenMyProfile(); });
  $("drawer-settings").addEventListener("click", () => { closeDrawer(); if (window.__vgOpenSettings) window.__vgOpenSettings(); });
  $("drawer-new-group").addEventListener("click", () => openCreate("group"));
  $("drawer-new-channel").addEventListener("click", () => openCreate("channel"));
  $("drawer-contacts").addEventListener("click", () => { closeDrawer(); $("global-search").focus(); toast(S.lang === "ru" ? "Поиск контактов и публичных чатов — в строке сверху" : "Search contacts & public chats above"); });

  // FAB карандаш
  $("fab").addEventListener("click", (e) => { e.stopPropagation(); $("fab-menu").classList.toggle("hidden"); });
  document.querySelectorAll("#fab-menu button").forEach((b) => b.addEventListener("click", () => {
    $("fab-menu").classList.add("hidden"); openCreate(b.dataset.create);
  }));
  document.addEventListener("click", (e) => {
    if (!$("fab-menu").contains(e.target) && e.target.id !== "fab") $("fab-menu").classList.add("hidden");
    if (!$("attach-menu").contains(e.target) && !$("btn-attach").contains(e.target)) $("attach-menu").classList.add("hidden");
    if (!$("emoji-panel").contains(e.target) && !$("btn-emoji").contains(e.target)) $("emoji-panel").classList.add("hidden");
    if (!$("context-menu").contains(e.target)) closeContext();
  });
  $("create-cancel").addEventListener("click", closeModals);
  $("create-ok").addEventListener("click", submitCreate);
  $("forward-cancel").addEventListener("click", closeModals);
  $("modal-scrim").addEventListener("click", closeModals);

  // Поиск
  let deb;
  $("global-search").addEventListener("input", (e) => {
    clearTimeout(deb); deb = setTimeout(() => doGlobalSearch(e.target.value), 280);
  });

  // Шапка чата
  $("btn-back").addEventListener("click", () => { $("app").classList.remove("chat-open"); });
  $("chat-head-info").addEventListener("click", () => { if (window.__vgOpenChatInfo) window.__vgOpenChatInfo(); });
  $("btn-head-info").addEventListener("click", () => { if (window.__vgOpenChatInfo) window.__vgOpenChatInfo(); });
  $("btn-inchat-search").addEventListener("click", () => {
    const inp = $("inchat-search");
    const opening = inp.classList.contains("hidden");
    inp.classList.toggle("hidden");
    if (opening) { inp.focus(); inp.select(); }
    else {
      clearTimeout(S._inChatDeb); _inChatSearchSeq++;
      S.inChatQuery = ""; S.inChatResults = null; inp.value = "";
      renderMessages(true);
    }
  });
  $("inchat-search").addEventListener("keydown", async (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    const q = e.target.value;
    clearTimeout(S._inChatDeb); _inChatSearchSeq++;
    S.inChatQuery = q; S.inChatResults = null;
    await runInChatSearch();
    if (S.inChatResults && S.inChatResults.length) scrollToMessage(S.inChatResults[0].id);
  });
  $("inchat-search").addEventListener("input", (e) => {
    S.inChatQuery = e.target.value;
    clearTimeout(S._inChatDeb);
    if (S.inChatQuery.trim().length < 2) {
      _inChatSearchSeq++; S.inChatResults = null; renderMessages(true); return;
    }
    S.inChatResults = null; renderMessages(true);
    S._inChatDeb = setTimeout(runInChatSearch, 260);
  });
  document.addEventListener("visibilitychange", () => { if (!document.hidden && S.chat) markChatRead(); });
  $("pinned-close").addEventListener("click", async (e) => {
    e.stopPropagation();
    if (!S.chat) return;
    try {
      await api(`/api/chats/${S.chat.id}/pin`, { method: "POST", body: JSON.stringify({ message_id: null }) });
      S.chat.pinned_message_id = null; renderHeader();
    } catch (err) { toast(err.message); }
  });
  $("pinned-bar").addEventListener("click", () => { if (S.chat && S.chat.pinned_message_id) scrollToMessage(S.chat.pinned_message_id); });
  $("btn-head-more").addEventListener("click", (e) => {
    const r = e.currentTarget.getBoundingClientRect();
    if (window.__vgOpenChatMenu) window.__vgOpenChatMenu(r.right - 4, r.bottom + 2);
  });

  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (!$("lightbox").classList.contains("hidden")) { $("lightbox").classList.add("hidden"); return; }
    if (!$("camera-modal").classList.contains("hidden") || !$("create-modal").classList.contains("hidden") || !$("forward-modal").classList.contains("hidden")) { closeModals(); return; }
    if ($("drawer").classList.contains("open")) { closeDrawer(); return; }
    if (!$("side-panel").classList.contains("hidden")) { $("side-panel").classList.add("hidden"); S._panelMode = null; return; }
    if (!$("context-menu").classList.contains("hidden")) { closeContext(); return; }
    $("emoji-panel").classList.add("hidden"); $("attach-menu").classList.add("hidden"); $("fab-menu").classList.add("hidden");
  });

  // Композер
  const ta = $("composer-input");
  ta.addEventListener("input", () => {
    autogrow(); updateComposerBtn();
    clearTimeout(S._typingDeb);
    S._typingDeb = setTimeout(() => {
      if (S.chat) {
        if (S.ws && S.ws.readyState === 1) S.ws.send(`typing:${S.chat.id}`);
        else api(`/api/chats/${S.chat.id}/typing`, { method: "POST", body: JSON.stringify({}) }).catch(() => {});
      }
    }, 600);
  });
  ta.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); sendText(); }
    if (e.key === "Escape") { S.replyTo = null; S.editingId = null; updateReplyBar(); }
  });
  $("btn-mic-send").addEventListener("click", () => {
    if (ta.value.trim()) sendText();
  });
  $("side-panel-close").addEventListener("click", () => { $("side-panel").classList.add("hidden"); S._panelMode = null; });
  $("btn-emoji").addEventListener("click", () => {
    const p = $("emoji-panel");
    if (p.classList.contains("hidden")) renderEmojiPanel();
    p.classList.toggle("hidden");
  });
  $("btn-attach").addEventListener("click", (e) => {
    e.stopPropagation(); $("attach-menu").classList.toggle("hidden"); $("emoji-panel").classList.add("hidden");
  });
  $("attach-photo-file").addEventListener("click", () => { $("attach-menu").classList.add("hidden"); $("file-input").click(); });
  $("attach-video-note").addEventListener("click", () => { $("attach-menu").classList.add("hidden"); if (window.__vgOpenCamera) window.__vgOpenCamera(); });
  $("reply-cancel").addEventListener("click", () => { S.replyTo = null; S.editingId = null; $("composer-input").value = ""; updateComposerBtn(); updateReplyBar(); });
  $("lightbox").addEventListener("click", () => $("lightbox").classList.add("hidden"));
  $("lightbox-close").addEventListener("click", () => $("lightbox").classList.add("hidden"));

  updateComposerBtn();
}
window.__vgWireApp = wireApp;
window.__vgEnterApp = async function () {
  skeletonChats();
  await reloadChats();
  updateComposerBtn();
  if ("Notification" in window && Notification.permission === "default") {
    Notification.requestPermission().catch(() => {});
  }
};
window.VG = { openChat, reloadChats, renderMessages, sendPayload, chatTitle, chatAvatar, isAdminPlus };

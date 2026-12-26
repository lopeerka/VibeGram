/* VibeGram: медиа (фото/файлы/голосовые/кружки), правая панель, профиль. */
"use strict";

/* ---------- Загрузка файлов (XHR — нужен прогресс) ---------- */
function uploadTo(path, file, onProgress) {
  return new Promise((resolve, reject) => {
    const attempt = (retried) => {
      const xhr = new XMLHttpRequest();
      xhr.open("POST", API_BASE + path);
      if (S.access) xhr.setRequestHeader("Authorization", `Bearer ${S.access}`);
      xhr.upload.onprogress = (e) => { if (e.lengthComputable && onProgress) onProgress(e.loaded / e.total); };
      xhr.onload = async () => {
        let data = {}; try { data = JSON.parse(xhr.responseText); } catch (_) {}
        if (xhr.status === 401 && !retried && (await tryRefresh())) return attempt(true);
        if (xhr.status >= 200 && xhr.status < 300) resolve(data);
        else reject(new Error(data.error || `HTTP ${xhr.status}`));
      };
      xhr.onerror = () => reject(new Error(L("Сеть недоступна", "Network unavailable")));
      const fd = new FormData(); fd.append("file", file, file.name || "blob");
      xhr.send(fd);
    };
    attempt(false);
  });
}
window.__vgUploadFile = function (file, onProgress) {
  return uploadTo("/api/media/upload", file, onProgress);
};
function showUpload(p, label) {
  const wrap = $("upload-progress");
  if (p === null) { wrap.classList.add("hidden"); return; }
  wrap.classList.remove("hidden");
  $("up-fill").style.width = `${Math.round(p * 100)}%`;
  $("up-label").textContent = label || "";
}
async function handlePickedFiles(files) {
  if (!S.chat || !files.length) return;
  const chatId = S.chat.id;
  for (const file of files) {
    const replyToId = S.replyTo ? S.replyTo.id : null;
    try {
      const up = await window.__vgUploadFile(file, (p) => showUpload(p, `${file.name} • ${Math.round(p * 100)}%`));
      const kind = (up.mime || file.type || "").startsWith("image/") ? "photo" : "file";
      await window.VG.sendPayload({
        kind, body: "", media_url: up.url, media_name: up.name,
        media_mime: up.mime, media_size: up.size,
        reply_to_id: replyToId,
      }, chatId);
      if (S.chat && S.chat.id === chatId && S.replyTo && S.replyTo.id === replyToId) {
        S.replyTo = null; updateReplyBar();
      }
    } catch (e) { toast(e.message); }
  }
  showUpload(null);
}

/* ---------- Голосовые: запись с зажатой кнопкой микрофона ---------- */
let rec = null;
let voiceAbort = false;
let voiceStartSeq = 0;
async function startVoice() {
  if (rec || !S.chat) return;
  const ta = $("composer-input");
  if (ta.value.trim()) return; // есть текст — кнопка работает как «Отправить»
  voiceAbort = false;
  const seq = ++voiceStartSeq;
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    // Начало могло быть отменено (pointerup/pointercancel) до получения доступа.
    if (seq !== voiceStartSeq || voiceAbort) {
      stream.getTracks().forEach((t) => t.stop());
      return;
    }
    const mr = new MediaRecorder(stream);
    const chunks = [];
    mr.ondataavailable = (e) => { if (e.data.size) chunks.push(e.data); };
    rec = { mr, stream, chunks, started: Date.now(), cancelled: false, waveTimer: null, tickTimer: null, chatId: S.chat ? S.chat.id : null };
    mr.start(200);
    $("rec-bar").classList.remove("hidden");
    $("rec-wave").innerHTML = "";
    rec.tickTimer = setInterval(() => {
      $("rec-time").textContent = fmtDur((Date.now() - rec.started) / 1000);
    }, 200);
    rec.waveTimer = setInterval(() => {
      const w = $("rec-wave");
      const bar = document.createElement("i");
      bar.style.height = (6 + Math.random() * 20) + "px";
      w.appendChild(bar);
      while (w.children.length > 60) w.removeChild(w.firstChild);
    }, 90);
  } catch (e) {
    toast(S.lang === "ru" ? "Нет доступа к микрофону" : "Microphone access denied");
  }
}
async function stopVoice(send) {
  if (!rec) return;
  const cur = rec; rec = null;
  clearInterval(cur.waveTimer); clearInterval(cur.tickTimer);
  $("rec-bar").classList.add("hidden");
  const dur = Math.max(1, Math.round((Date.now() - cur.started) / 1000));
  try { cur.mr.stop(); } catch (_) {}
  cur.stream.getTracks().forEach((tr) => tr.stop());
  if (!send) return;
  await new Promise((r) => setTimeout(r, 120));
  const blob = new Blob(cur.chunks, { type: cur.mr.mimeType || "audio/webm" });
  try {
    const chatId = cur.chatId || (S.chat ? S.chat.id : null);
    const replyToId = S.replyTo ? S.replyTo.id : null;
    const file = new File([blob], "voice.webm", { type: blob.type });
    const up = await window.__vgUploadFile(file, (p) => showUpload(p, "🎙…"));
    showUpload(null);
    await window.VG.sendPayload({ kind: "voice", body: "", media_url: up.url, media_name: "voice.webm", media_mime: up.mime, media_size: up.size, duration_sec: dur, reply_to_id: replyToId }, chatId);
    if (S.chat && S.chat.id === chatId && S.replyTo && S.replyTo.id === replyToId) {
      S.replyTo = null; updateReplyBar();
    }
  } catch (e) { toast(e.message); showUpload(null); }
}
window.__vgStopVoice = function () { if (rec) stopVoice(false); };


/* ---------- Видеосообщения-кружки ---------- */
let cam = null;
window.__vgStopCamera = function () {
  if (cam && cam.stream) cam.stream.getTracks().forEach((t) => t.stop());
  if (cam && cam.mr && cam.mr.state === "recording") { try { cam.mr.stop(); } catch (_) {} }
  cam = null;
};
let camAttemptSeq = 0;
window.__vgOpenCamera = async function () {
  if (!S.chat) { toast(S.lang === "ru" ? "Откройте чат" : "Open a chat first"); return; }
  const seq = ++camAttemptSeq;
  $("camera-modal").classList.remove("hidden"); $("modal-scrim").classList.remove("hidden");
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "user" }, audio: true });
    // Модалка могла закрыться до получения доступа — поток не оставляем активным.
    if (seq !== camAttemptSeq) { stream.getTracks().forEach((t) => t.stop()); return; }
    const v = $("cam-video"); v.srcObject = stream; await v.play().catch(() => {});
    cam = { stream, mr: null, chunks: [], started: 0 };
  } catch (e) { toast(S.lang === "ru" ? "Камера/микрофон недоступны" : "Camera/mic unavailable"); closeModalsSafe(); }
};
function closeModalsSafe() { camAttemptSeq++; if (typeof closeModals === "function") closeModals(); $("camera-modal").classList.add("hidden"); }

/* ---------- Кроп аватарки в квадрат ---------- */
async function cropToSquare(file) {
  return new Promise((resolve) => {
    const url = URL.createObjectURL(file);
    const img = new Image();
    img.onload = () => {
      const side = Math.min(img.naturalWidth, img.naturalHeight, 640);
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = side;
      const ctx = canvas.getContext("2d");
      ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, side, side);
      URL.revokeObjectURL(url);
      canvas.toBlob((b) => resolve(b ? new File([b], "avatar.jpg", { type: "image/jpeg" }) : file), "image/jpeg", 0.88);
    };
    img.onerror = () => resolve(file);
    img.src = url;
  });
}
async function uploadAvatarFile(file) {
  const cropped = await cropToSquare(file);
  const user = await uploadTo("/api/users/me/avatar", cropped);
  S.me = user;
  return user;
}

/* ---------- Правая панель ---------- */
function openPanel(title, renderBody) {
  S._panelMode = title;
  const panelBody = $("side-panel-body");
  panelBody.classList.toggle("settings-body", title === "settings");
  panelBody.scrollTop = 0;
  $("side-panel-title").textContent = title;
  panelBody.innerHTML = "";
  $("side-panel").classList.remove("hidden");
  renderBody(panelBody);
}
window.__vgRerenderSidePanel = function () {
  if ($("side-panel").classList.contains("hidden")) return;
  if (S._panelMode === "settings") window.__vgOpenSettings();
  else if (S._panelMode === "myprofile") window.__vgOpenMyProfile();
  else if (S.chat) window.__vgOpenChatInfo();
};

async function loadBlocks() {
  try { const d = await api("/api/blocks"); return (d.users || []).map((u) => u.id); }
  catch (_) { return []; }
}

window.__vgOpenChatInfo = async function () {
  const c = S.chat; if (!c) return;
  openPanel(c.kind === "dm" ? (c.peer ? c.peer.display_name : "") : t("info"), async (body) => {
    if (c.kind === "dm" && c.peer) {
      const blocks = await loadBlocks();
      const blocked = blocks.includes(c.peer.id);
      body.innerHTML = `
        <div class="profile-center">
          ${avatarHtml(c.peer, c.peer.display_name, "xl")}
          <div style="font-weight:700;font-size:1.15em">${esc(c.peer.display_name)}</div>
          <div class="profile-status">${esc(statusText(c.peer))}</div>
        </div>
        <div class="info-row"><div class="label">${L("Имя пользователя", "Username")}</div><div class="value">@${esc(c.peer.username || "—")}</div></div>
        ${c.peer.bio ? `<div class="info-row"><div class="label">${L("О себе", "About")}</div><div class="value">${esc(c.peer.bio)}</div></div>` : ""}
        <div class="info-row"><button class="link-btn ${blocked ? "" : "danger"}" id="pi-block">${blocked ? (S.lang === "ru" ? "Разблокировать" : "Unblock") : (S.lang === "ru" ? "Заблокировать" : "Block")}</button></div>`;
      $("pi-block").addEventListener("click", async () => {
        try {
          if (blocked) await api(`/api/blocks/${c.peer.id}`, { method: "DELETE" });
          else await api("/api/blocks", { method: "POST", body: JSON.stringify({ user_id: c.peer.id }) });
          toast("✓"); window.__vgOpenChatInfo();
        } catch (e) { toast(e.message); }
      });
      return;
    }
    // Группа / канал
    try {
      const d = await api(`/api/chats/${c.id}/members`);
      S.members = d.members || [];
    } catch (_) {}
    const serverBase = API_BASE.replace(/\/+$/, "");
    const inv = c.invite_token ? `${serverBase}/#join/${c.username || ""}?t=${c.invite_token}` : (c.username ? `${serverBase}/#join/${c.username}` : "");
    body.innerHTML = `
      <div class="profile-center">
        ${avatarHtml(c, c.title, "xl")}
        <div style="font-weight:700;font-size:1.15em">${esc(c.title)}</div>
        <div class="profile-status">${c.member_count} ${c.kind === "channel" ? t("subscribers") : t("members")}${c.username ? ` • @${esc(c.username)}` : ""}</div>
      </div>
      ${c.description ? `<div class="info-row"><div class="value">${esc(c.description)}</div></div>` : ""}
      ${inv ? `<div class="info-row"><div class="label">${S.lang === "ru" ? "Ссылка" : "Invite link"}</div><div class="value"><button class="link-btn" id="pi-copy">${esc(inv)}</button></div></div>` : ""}
      ${isAdminPlus(c) ? `<div class="info-row"><button class="link-btn" id="pi-edit">✎ ${L("Редактировать", "Edit")}</button><div id="pi-edit-box"></div></div>` : ""}
      ${isAdminPlus(c) ? `<div class="info-row"><button class="btn-ghost" id="pi-add">${S.lang === "ru" ? "+ Добавить участника" : "+ Add member"}</button><div id="pi-add-box"></div></div>` : ""}
      <div class="set-section">${t("members")}</div>
      <div id="pi-members">${renderMembers(c)}</div>
      <div class="info-row"><button class="link-btn danger" id="pi-leave">${S.lang === "ru" ? "Покинуть" : "Leave"}</button></div>`;
    wireMembers(c);
    const copyBtn = $("pi-copy");
    if (copyBtn) copyBtn.addEventListener("click", async () => { await navigator.clipboard.writeText(copyBtn.textContent.trim()).catch(() => {}); toast("✓"); });
    $("pi-leave").addEventListener("click", async () => {
      if (!confirm(S.lang === "ru" ? "Покинуть чат?" : "Leave this chat?")) return;
      try {
        await api(`/api/chats/${c.id}/members/${S.me.id}`, { method: "DELETE" });
        closeCurrentChat();
        await window.VG.reloadChats();
      } catch (e) { toast(e.message); }
    });
    const editBtn = $("pi-edit");
    if (editBtn) editBtn.addEventListener("click", () => {
      const box = $("pi-edit-box");
      if (box.innerHTML) { box.innerHTML = ""; return; }
      const isPub = !!c.is_public;
      box.innerHTML = `
        <label class="pi-label">${L("Название", "Title")}</label><input id="pi-edit-title" value="${esc(c.title)}">
        <label class="pi-label">${L("Описание", "Description")}</label><textarea id="pi-edit-desc" rows="2" maxlength="255">${esc(c.description || "")}</textarea>
        <div class="row-between pi-check"><span>${L("Публичный", "Public")} (@username)</span><button type="button" id="pi-edit-public" class="switch ${isPub ? "on" : ""}"></button></div>
        <div id="pi-edit-user-wrap" class="${isPub ? "" : "hidden"}"><label class="pi-label">${L("Имя пользователя", "Username")}</label><input id="pi-edit-username" placeholder="vibe_group" value="${esc(c.username || "")}"></div>
        <label class="pi-label">${L("Новый аватар (необязательно)", "New avatar (optional)")}</label><input type="file" id="pi-edit-avatar" accept="image/jpeg,image/png,image/gif,image/webp">
        ${c.avatar_url ? `<button type="button" class="link-btn danger" id="pi-edit-remove-avatar">${L("Удалить аватар", "Remove avatar")}</button>` : ""}
        <div class="row" style="margin-top:10px;gap:8px"><button type="button" class="btn-primary small" id="pi-edit-save">${L("Сохранить", "Save")}</button></div>`;
      let pub = isPub;
      let removeAvatar = false;
      $("pi-edit-public").addEventListener("click", (ev) => {
        pub = !pub;
        ev.currentTarget.classList.toggle("on", pub);
        $("pi-edit-user-wrap").classList.toggle("hidden", !pub);
      });
      const remBtn = $("pi-edit-remove-avatar");
      if (remBtn) remBtn.addEventListener("click", () => { removeAvatar = true; remBtn.classList.add("hidden"); });
      $("pi-edit-save").addEventListener("click", async () => {
        const title = $("pi-edit-title").value.trim();
        if (!title) { toast(L("Введите название", "Enter a title")); return; }
        const username = $("pi-edit-username").value.trim();
        if (pub) { const bad = validateUsernameClient(username); if (bad) { toast(`username: ${bad}`); return; } }
        try {
          let avatar_url;
          if (removeAvatar) avatar_url = null;
          const af = $("pi-edit-avatar").files[0];
          if (af) {
            if (!window.__vgUploadFile) throw new Error(L("Загрузка недоступна", "Upload unavailable"));
            const up = await window.__vgUploadFile(af);
            avatar_url = up.url;
          }
          const payload = { title, description: $("pi-edit-desc").value.trim(), is_public: pub };
          if (pub) payload.username = username;
          if (avatar_url !== undefined) payload.avatar_url = avatar_url;
          const updated = await api(`/api/chats/${c.id}`, { method: "PATCH", body: JSON.stringify(payload) });
          if (S.chat && S.chat.id === updated.id) {
            S.chat = { ...S.chat, ...updated, peer: S.chat.peer };
            renderHeader();
          }
          toast("✓");
          await window.VG.reloadChats();
          window.__vgOpenChatInfo();
        } catch (err) { toast(err.message); }
      });
    });
    const addBtn = $("pi-add");
    if (addBtn) addBtn.addEventListener("click", () => {
      $("pi-add-box").innerHTML = `<input id="pi-add-q" placeholder="${L("@username или имя", "@username or name")}"><div id="pi-add-res"></div>`;
      let deb;
      $("pi-add-q").addEventListener("input", (e) => {
        clearTimeout(deb);
        deb = setTimeout(async () => {
          const q = e.target.value.trim().replace(/^@/, "");
          if (q.length < 2) return;
          const d = await api(`/api/search?q=${encodeURIComponent(q)}&type=users`).catch(() => ({ users: [] }));
          $("pi-add-res").innerHTML = (d.users || []).map((u) =>
            `<button class="pick-row" data-add="${u.id}">${avatarHtml(u, u.display_name)}<span>${esc(u.display_name)}</span></button>`).join("");
          $("pi-add-res").querySelectorAll("[data-add]").forEach((b) => b.addEventListener("click", async () => {
            try {
              await api(`/api/chats/${c.id}/members`, { method: "POST", body: JSON.stringify({ user_id: b.dataset.add }) });
              toast("✓"); window.__vgOpenChatInfo(); window.VG.reloadChats();
            } catch (er) { toast(er.message); }
          }));
        }, 250);
      });
    });
  });
};
function isMutedUntil(until) {
  if (!until) return false;
  const t = new Date(until).getTime();
  return Number.isFinite(t) && t > Date.now();
}
function renderMembers(c) {
  const roleLabel = (r) => r === "owner" ? `👑 ${L("владелец", "owner")}` : r === "admin" ? `⭐ ${L("админ", "admin")}` : "";
  const admin = isAdminPlus(c);
  const myRole = c.my_role;
  const rank = (r) => r === "owner" ? 3 : r === "admin" ? 2 : 1;
  return (S.members || []).map((mm) => {
    const canAct = admin && mm.user_id !== S.me.id && mm.role !== "owner" && (myRole === "owner" || rank(myRole) > rank(mm.role));
    const muted = isMutedUntil(mm.muted_until);
    const presence = mm.banned ? "🚫" : esc(mm.online ? t("online") : statusText(mm));
    return `<div class="member-row">
      ${avatarHtml(mm, mm.display_name)}
      <div class="member-main"><div class="member-name">${esc(mm.display_name)} ${mm.user_id === S.me.id ? `(${t("you")})` : ""}</div>
      <div class="member-sub">${esc(roleLabel(mm.role))} ${presence}${muted ? ` · ${L("заглушён", "muted")}` : ""}</div></div>
      ${canAct ? `<div class="member-actions">
        ${myRole === "owner" ? `<button class="icon-btn small" data-act="role" data-u="${mm.user_id}" title="${L("Сделать админом / участником", "Toggle admin")}">⭐</button>` : ""}
        <button class="icon-btn small" data-act="mute" data-u="${mm.user_id}" title="${L("Заглушить на 1 час / снять", "Mute 1h / unmute")}">🔇</button>
        <button class="icon-btn small" data-act="ban" data-u="${mm.user_id}" title="${L("Забанить / разбанить", "Ban / unban")}">${mm.banned ? "✅" : "🚫"}</button>
        <button class="icon-btn small" data-act="kick" data-u="${mm.user_id}" title="${L("Исключить", "Remove")}">✕</button>
      </div>` : ""}
    </div>`;
  }).join("");
}
function wireMembers(c) {
  document.querySelectorAll("#pi-members [data-act]").forEach((b) => b.addEventListener("click", async () => {
    const uid = b.dataset.u; const act = b.dataset.act;
    try {
      if (act === "role") {
        const cur = S.members.find((m) => m.user_id === uid);
        const next = cur && cur.role === "admin" ? "member" : "admin";
        await api(`/api/chats/${c.id}/members/${uid}`, { method: "PATCH", body: JSON.stringify({ role: next }) });
      } else if (act === "mute") {
        const cur = S.members.find((m) => m.user_id === uid);
        const mins = isMutedUntil(cur && cur.muted_until) ? 0 : 60;
        await api(`/api/chats/${c.id}/members/${uid}`, { method: "PATCH", body: JSON.stringify({ muted_minutes: mins }) });
      } else if (act === "ban") {
        const cur = S.members.find((m) => m.user_id === uid);
        await api(`/api/chats/${c.id}/members/${uid}`, { method: "PATCH", body: JSON.stringify({ banned: !(cur && cur.banned) }) });
      } else if (act === "kick") {
        await api(`/api/chats/${c.id}/members/${uid}`, { method: "DELETE" });
      }
      toast("✓");
      const d = await api(`/api/chats/${c.id}/members`).catch(() => null);
      if (d) { S.members = d.members || []; $("pi-members").innerHTML = renderMembers(c); wireMembers(c); }
      window.VG.reloadChats();
    } catch (e) { toast(e.message); }
  }));
}

window.__vgOpenChatMenu = function (x, y) {
  const c = S.chat; if (!c) return;
  const menu = $("context-menu");
  let h = `<button data-cm="mute">${c.muted ? "🔔" : "🔕"} ${c.muted ? (S.lang === "ru" ? "Включить уведомления" : "Unmute") : (S.lang === "ru" ? "Отключить уведомления" : "Mute")}</button>`;
  if (c.kind === "dm" && c.peer) h += `<button data-cm="block">🚫 ${S.lang === "ru" ? "Заблокировать / разблокировать" : "Block / unblock"}</button>`;
  if (c.username || c.invite_token) h += `<button data-cm="invite">🔗 ${S.lang === "ru" ? "Скопировать ссылку" : "Copy invite link"}</button>`;
  if (c.kind !== "dm") h += `<button data-cm="leave" class="danger">🚪 ${S.lang === "ru" ? "Покинуть" : "Leave"}</button>`;
  menu.innerHTML = h;
  menu.style.left = "0px";
  menu.style.top = "0px";
  menu.classList.remove("hidden");
  const w = menu.offsetWidth || 240;
  const hgt = menu.offsetHeight || 200;
  menu.style.left = Math.max(8, Math.min(x, innerWidth - w - 8)) + "px";
  menu.style.top = Math.max(8, Math.min(y + 8, innerHeight - hgt - 8)) + "px";
  menu.querySelectorAll("[data-cm]").forEach((b) => b.addEventListener("click", async () => {
    $("context-menu").classList.add("hidden");
    try {
      if (b.dataset.cm === "mute") {
        const next = !c.muted;
        await api(`/api/chats/${c.id}/mute`, { method: "POST", body: JSON.stringify({ muted: next }) });
        c.muted = next;
        const listed = S.chats.find((x) => x.id === c.id);
        if (listed) listed.muted = next;
        renderChatList();
        await window.VG.reloadChats();
      } else if (b.dataset.cm === "block") window.__vgOpenChatInfo();
      else if (b.dataset.cm === "invite") {
        const serverBase = API_BASE.replace(/\/+$/, "");
        const link = c.username ? `${serverBase}/#join/${c.username}` : `${serverBase}/#join/?t=${c.invite_token}`;
        await navigator.clipboard.writeText(link).catch(() => {});
        toast(link);
      } else if (b.dataset.cm === "leave") {
        if (!confirm(S.lang === "ru" ? "Покинуть чат?" : "Leave chat?")) return;
        await api(`/api/chats/${c.id}/members/${S.me.id}`, { method: "DELETE" });
        closeCurrentChat();
        window.VG.reloadChats();
      }
    } catch (e) { toast(e.message); }
  }));
};

/* ---------- Мой профиль ---------- */
window.__vgOpenMyProfile = function () {
  openPanel("myprofile", (body) => {
    const me = S.me; if (!me) return;
    body.innerHTML = `
      <div class="profile-center">
        <div id="my-avatar" style="cursor:pointer" title="${L("Сменить аватар", "Change avatar")}">${avatarHtml(me, me.display_name, "xl")}</div>
        <div class="hint">${L("Нажмите на аватар, чтобы сменить (авто-кроп в квадрат)", "Click avatar to change (auto square crop)")}</div>
      </div>
      <div class="info-row"><div class="label">${L("Имя", "Name")}</div><input id="pf-name" value="${esc(me.display_name)}"></div>
      <div class="info-row"><div class="label">${L("Имя пользователя", "Username")}</div><input id="pf-username" value="${esc(me.username || "")}" placeholder="@handle"><div class="hint" id="pf-username-hint">5–32, a-z 0-9 _</div></div>
      <div class="info-row"><div class="label">${L("О себе", "About")}</div><textarea id="pf-bio" rows="2" maxlength="140">${esc(me.bio || "")}</textarea><div class="hint" id="pf-bio-count">${(me.bio || "").length}/140</div></div>
      <div class="info-row"><div class="label">${L("Email / телефон", "Email / phone")}</div><div class="value">${esc(me.email || me.phone || "—")}${me.email && me.phone ? ` · ${esc(me.phone)}` : ""}</div></div>
      <div class="info-row" style="display:flex;gap:8px">
        <button class="btn-primary small" id="pf-save" style="flex:1">${S.lang === "ru" ? "Сохранить" : "Save"}</button>
        <button class="btn-ghost" id="pf-del-avatar">${S.lang === "ru" ? "Удалить аватар" : "Delete avatar"}</button>
      </div>`;
    $("my-avatar").addEventListener("click", () => $("avatar-input").click());
    $("pf-bio").addEventListener("input", (e) => { $("pf-bio-count").textContent = `${e.target.value.length}/140`; });
    $("pf-username").addEventListener("input", (e) => {
      const bad = e.target.value ? validateUsernameClient(e.target.value) : null;
      $("pf-username-hint").textContent = bad ? `⚠ ${bad}` : `✓ ${L("5–32, a-z 0-9 _", "5–32, a-z 0-9 _")}`;
      $("pf-username-hint").style.color = bad ? "var(--danger)" : "";
    });
    $("pf-save").addEventListener("click", async () => {
      const un = $("pf-username").value.trim();
      if (un) { const bad = validateUsernameClient(un); if (bad) { toast(`username: ${bad}`); return; } }
      try {
        S.me = await api("/api/users/me", { method: "PATCH", body: JSON.stringify({
          display_name: $("pf-name").value.trim(), username: un || "", bio: $("pf-bio").value,
        }) });
        toast("✓");
        window.__vgOpenMyProfile(); window.VG.reloadChats(); renderChatList();
      } catch (e) { toast(e.message); }
    });
    $("pf-del-avatar").addEventListener("click", async () => {
      try { S.me = await api("/api/users/me/avatar", { method: "DELETE" }); window.__vgOpenMyProfile(); renderChatList(); }
      catch (e) { toast(e.message); }
    });
  });
  $("side-panel-title").textContent = t("my_profile");
};

/* ---------- Привязка медиа-обработчиков ---------- */
function bindMedia() {
  const micBtn = $("btn-mic-send");
  micBtn.style.touchAction = "none";
  micBtn.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    if ($("composer-input").value.trim()) return;
    e.preventDefault();
    micBtn.setPointerCapture(e.pointerId);
    startVoice();
  });
  micBtn.addEventListener("pointerup", (e) => {
    if ($("composer-input").value.trim()) return;
    if (!rec) voiceAbort = true;
    stopVoice(!e.shiftKey);
  });
  micBtn.addEventListener("pointercancel", () => { if (!rec) voiceAbort = true; stopVoice(false); });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape" && rec) stopVoice(false); });

  $("file-input").addEventListener("change", async (e) => {
    await handlePickedFiles([...e.target.files]);
    e.target.value = "";
  });
  $("avatar-input").addEventListener("change", async (e) => {
    const f = e.target.files[0]; e.target.value = "";
    if (!f) return;
    try {
      await uploadAvatarFile(f); toast("✓");
      if (S._panelMode === "myprofile") window.__vgOpenMyProfile();
      renderChatList();
      if (window.VG && window.VG.reloadChats) window.VG.reloadChats();
    }
    catch (err) { toast(err.message); }
  });

  // Кружки: удерживать кнопку записи
  const recBtn = $("cam-record");
  recBtn.style.touchAction = "none";
  recBtn.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    if (!cam || !cam.stream) return;
    try {
      cam.chunks = []; cam.started = Date.now();
      cam.mr = new MediaRecorder(cam.stream);
      cam.mr.ondataavailable = (ev) => { if (ev.data.size) cam.chunks.push(ev.data); };
      cam.mr.start(200);
      recBtn.classList.add("recording"); recBtn.textContent = "● REC…";
    } catch (err) { toast(err.message); }
  });
  const finishCircle = async () => {
    if (!cam || !cam.mr || cam.mr.state !== "recording") return;
    recBtn.classList.remove("recording"); recBtn.textContent = t("record");
    const dur = Math.max(1, Math.round((Date.now() - cam.started) / 1000));
    const mr = cam.mr;
    await new Promise((r) => { mr.onstop = r; try { mr.stop(); } catch (_) { r(); } });
    const blob = new Blob(cam.chunks, { type: mr.mimeType || "video/webm" });
    const chunks = cam.chunks; cam.chunks = [];
    void chunks;
    const chatId = S.chat ? S.chat.id : null;
    const replyToId = S.replyTo ? S.replyTo.id : null;
    window.__vgStopCamera(); closeModalsSafe();
    try {
      const file = new File([blob], "circle.webm", { type: blob.type });
      const up = await window.__vgUploadFile(file, (p) => showUpload(p, "🎥…"));
      showUpload(null);
      await window.VG.sendPayload({ kind: "video_note", body: "", media_url: up.url, media_name: "circle.webm", media_mime: up.mime, media_size: up.size, duration_sec: dur, reply_to_id: replyToId }, chatId);
      if (S.chat && S.chat.id === chatId && S.replyTo && S.replyTo.id === replyToId) {
        S.replyTo = null; updateReplyBar();
      }
    } catch (err) { toast(err.message); showUpload(null); }
  };
  recBtn.addEventListener("pointerup", finishCircle);
  recBtn.addEventListener("pointerleave", finishCircle);
  recBtn.addEventListener("pointercancel", () => {
    try { if (cam && cam.mr && cam.mr.state === "recording") cam.mr.stop(); } catch (_) {}
    window.__vgStopCamera();
  });
  $("cam-cancel").addEventListener("click", () => { window.__vgStopCamera(); closeModalsSafe(); });

  // Инвайт-ссылки #join/<username>?t=<token>
  let joinBusy = false;
  const tryJoinFromHash = async () => {
    if (!S.me || joinBusy) return;
    const m = location.hash.match(/^#join\/([a-z0-9_]*)(?:\?t=([a-z0-9_-]+))?/i);
    if (!m) return;
    const username = m[1]; const token = m[2] || "";
    if (!username && !token) return;
    joinBusy = true;
    try {
      let chat = null;
      const looksLikeToken = /^[0-9a-f]{32}$/.test(username);
      if (username && !(looksLikeToken && !token)) {
        chat = await api("/api/chats/join-by-username", { method: "POST", body: JSON.stringify({ username, invite_token: token || null }) });
      } else if (token || looksLikeToken) {
        chat = await api("/api/chats/join-by-token", { method: "POST", body: JSON.stringify({ invite_token: token || username }) });
      }
      if (chat) { history.replaceState(null, "", location.pathname + location.search); await window.VG.reloadChats(); window.VG.openChat(chat.id); }
    } catch (e) {
      console.warn("join by link", e);
      toast(e.message || L("Не удалось перейти по ссылке-приглашению", "Could not open the invite link"));
      if (e.status === 403 || e.status === 404) history.replaceState(null, "", location.pathname + location.search);
    } finally { joinBusy = false; }
  };
  window.__vgTryJoinFromHash = tryJoinFromHash;
  window.addEventListener("hashchange", tryJoinFromHash);
  const origEnter = window.__vgEnterApp;
  window.__vgEnterApp = async function () { if (origEnter) await origEnter(); tryJoinFromHash(); };
}
document.addEventListener("DOMContentLoaded", bindMedia);

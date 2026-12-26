/* Настройки VibeGram: компактные вкладки, без длинной прокручиваемой простыни. */
"use strict";

const SETTING_TABS = [
  ["appearance", "◐", "Внешний вид", "Appearance"],
  ["privacy", "◉", "Конфиденциальность", "Privacy"],
  ["notifications", "⌁", "Уведомления", "Notifications"],
  ["sessions", "▣", "Устройства", "Devices"],
  ["blocked", "⊘", "Заблокированные", "Blocked"],
];
const SETTING_ACCENTS = ["#6f8da8", "#3e78a5", "#8b6f9c", "#aa6c70", "#b28555", "#578579", "#7c85a3"];
const settingLabel = (ru, en) => S.lang === "ru" ? ru : en;
const escapeAttr = (s) => esc(s);

window.__vgOpenSettings = function () {
  openPanel("settings", async (body) => {
    let sessions = [];
    let blocks = [];
    try { sessions = (await api("/api/sessions")).sessions || []; } catch (_) {}
    try { blocks = (await api("/api/blocks")).users || []; } catch (_) {}

    $("side-panel-title").textContent = settingLabel("Настройки", "Settings");

    function setSwitch(el, on) {
      el.classList.toggle("on", !!on);
      el.setAttribute("aria-checked", String(!!on));
    }

    function heading(title, description = "") {
      return `<div class="settings-heading"><h3>${title}</h3>${description ? `<p>${description}</p>` : ""}</div>`;
    }
    function preference(title, description, control) {
      return `<div class="setting-item"><div class="setting-copy"><div class="setting-title">${title}</div>${description ? `<div class="setting-description">${description}</div>` : ""}</div>${control}</div>`;
    }
    function choice(id, value, options) {
      return `<select id="${id}" class="settings-select">${options.map(([v, label]) => `<option value="${v}" ${value === v ? "selected" : ""}>${label}</option>`).join("")}</select>`;
    }
    function toggle(id, enabled) {
      return `<button id="${id}" type="button" role="switch" aria-checked="${!!enabled}" class="switch ${enabled ? "on" : ""}"><span></span></button>`;
    }
    function bindToggle(id, field) {
      const el = $(id);
      el.addEventListener("click", async () => {
        const value = !el.classList.contains("on");
        setSwitch(el, value);
        const ok = await savePrefs({ [field]: value });
        if (!ok) setSwitch(el, !value);
      });
    }
    function bindSelect(id, field, onChange) {
      const el = $(id);
      let previous = el.value;
      el.addEventListener("change", async () => {
        const value = el.value;
        const ok = await savePrefs({ [field]: value });
        if (!ok) {
          // savePrefs уже откатил S.me и тему; возвращаем само поле выбора.
          if (el.isConnected) el.value = previous;
          return;
        }
        if (onChange) onChange(value);
        previous = value;
      });
    }

    function renderAppearance() {
      const me = S.me || {};
      const theme = document.documentElement.dataset.theme || "dark";
      view.innerHTML = `${heading(settingLabel("Внешний вид", "Appearance"), settingLabel("Настройте интерфейс под себя.", "Make the interface yours."))}
        <div class="settings-card">
          ${preference(settingLabel("Тёмная тема", "Dark theme"), settingLabel("Переключение применяется сразу", "Changes apply instantly"), toggle("set-theme", theme === "dark"))}
          <div class="setting-item setting-colour"><div class="setting-copy"><div class="setting-title">${settingLabel("Акцентный цвет", "Accent colour")}</div><div class="setting-description">${settingLabel("Спокойные оттенки, без градиентов", "Muted colours, no gradients")}</div></div>
            <div class="accent-dots">${SETTING_ACCENTS.map((a) => `<button type="button" aria-label="${a}" class="accent-dot ${(me.accent || "").toLowerCase() === a ? "sel" : ""}" data-accent="${a}" style="--swatch:${a}"></button>`).join("")}<label class="accent-custom" title="${settingLabel("Свой цвет", "Custom colour")}"><input type="color" id="set-custom-accent" value="${escapeAttr(me.accent || "#6f8da8")}" aria-label="${settingLabel("Свой цвет", "Custom colour")}"><span>＋</span></label></div>
          </div>
          <div class="setting-item"><div class="setting-copy"><div class="setting-title">${settingLabel("Размер текста", "Text size")} <span id="set-font-value" class="settings-value">${me.font_size || 16}px</span></div><div class="setting-description">${settingLabel("В сообщениях и списке чатов", "Messages and chat list")}</div></div><input type="range" id="set-font" min="13" max="22" value="${me.font_size || 16}" aria-label="${settingLabel("Размер текста", "Text size")}"></div>
          ${preference(settingLabel("Язык интерфейса", "Interface language"), "", choice("set-language", S.lang, [["ru", "Русский"], ["en", "English"]]))}
        </div>`;

      $("set-theme").addEventListener("click", async (e) => {
        const el = e.currentTarget;
        const next = (document.documentElement.dataset.theme === "dark") ? "light" : "dark";
        setSwitch(el, next === "dark");
        const ok = await savePrefs({ theme: next });
        if (!ok) setSwitch(el, document.documentElement.dataset.theme === "dark");
      });
      view.querySelectorAll("[data-accent]").forEach((b) => b.addEventListener("click", async () => {
        const ok = await savePrefs({ accent: b.dataset.accent });
        if (ok) renderAppearance();
      }));
      $("set-custom-accent").addEventListener("input", (e) => document.documentElement.style.setProperty("--accent", e.target.value));
      $("set-custom-accent").addEventListener("change", async (e) => {
        await savePrefs({ accent: e.target.value });
        renderAppearance();
      });
      $("set-font").addEventListener("input", (e) => {
        $("set-font-value").textContent = `${e.target.value}px`;
        document.documentElement.style.setProperty("--font-size", `${e.target.value}px`);
      });
      $("set-font").addEventListener("change", async (e) => {
        const ok = await savePrefs({ font_size: Number(e.target.value) });
        if (!ok) renderAppearance();
      });
      bindSelect("set-language", "lang", () => {
        renderShell();
        renderChatList();
        renderHeader();
        updateComposerBtn();
        if (typeof renderMessages === "function") renderMessages(true);
      });
    }

    function renderPrivacy() {
      const me = S.me || {};
      const options = [
        ["everyone", settingLabel("Все", "Everybody")],
        ["contacts", settingLabel("Контакты", "Contacts")],
        ["nobody", settingLabel("Никто", "Nobody")],
      ];
      view.innerHTML = `${heading(settingLabel("Конфиденциальность", "Privacy"), settingLabel("Выберите, чем делиться и с кем.", "Choose what you share and with whom."))}
        <div class="settings-card">
          ${preference(settingLabel("Последняя активность и статус «в сети»", "Last seen & online status"), settingLabel("Для режима «Контакты» учитываются личные чаты.", "Contacts are people you have a private chat with."), choice("privacy-lastseen", me.last_seen_privacy || "everyone", options))}
          ${preference(settingLabel("Фото профиля", "Profile photo"), settingLabel("Ограничьте просмотр фото профиля.", "Control who can see your profile photo."), choice("privacy-photo", me.photo_privacy || "everyone", options))}
          ${preference(settingLabel("Приглашения в группы", "Group invitations"), settingLabel("Никто не сможет добавить вас в группу без вашего согласия — в том числе владелец группы.", "Nobody can add you to a group without your consent — not even the group owner."), choice("privacy-invite", me.invite_privacy || "everyone", options))}
          <div class="privacy-note"><span>i</span><p>${settingLabel("Заблокированные пользователи не смогут писать вам в общих личных чатах и видеть закрытую информацию профиля.", "Blocked users cannot message you in shared private chats or see private profile details.")}</p><button type="button" class="link-btn" data-go-blocked>${settingLabel("Список блокировки", "Manage blocked users")} →</button></div>
        </div>`;
      bindSelect("privacy-lastseen", "last_seen_privacy");
      bindSelect("privacy-photo", "photo_privacy");
      bindSelect("privacy-invite", "invite_privacy");
      view.querySelector("[data-go-blocked]").addEventListener("click", () => showTab("blocked"));
    }

    function renderNotifications() {
      const me = S.me || {};
      view.innerHTML = `${heading(settingLabel("Уведомления", "Notifications"), settingLabel("Настройки применяются ко всем чатам. Отдельные чаты можно заглушить через меню чата.", "Applies to all chats. Mute individual chats from their menu."))}
        <div class="settings-card">
          ${preference(settingLabel("Уведомления", "Notifications"), settingLabel("Показывать уведомления о новых сообщениях", "Show alerts for new messages"), toggle("notify-enabled", !!me.notif_enabled))}
          ${preference(settingLabel("Звук", "Sound"), settingLabel("Короткий звуковой сигнал", "Play a short alert sound"), toggle("notify-sound", !!me.notif_sound))}
          ${preference(settingLabel("Предпросмотр", "Message preview"), settingLabel("Показывать текст сообщения в системном уведомлении", "Include message text in system notifications"), toggle("notify-preview", !!me.notif_preview))}
          ${preference(settingLabel("Разрешение браузера", "Browser permission"), settingLabel("Для системных уведомлений требуется разрешение браузера", "System alerts require browser permission"), `<button id="notify-permission" class="settings-action">${settingLabel("Проверить", "Check")}</button>`)}
        </div>`;
      bindToggle("notify-enabled", "notif_enabled");
      bindToggle("notify-sound", "notif_sound");
      bindToggle("notify-preview", "notif_preview");
      $("notify-permission").addEventListener("click", async () => {
        if (!("Notification" in window)) return toast(settingLabel("Уведомления недоступны", "Notifications unavailable"));
        const permission = await Notification.requestPermission();
        toast(permission === "granted" ? settingLabel("Разрешение выдано", "Permission granted") : settingLabel("Разрешение не выдано", "Permission not granted"));
      });
    }

    function renderSessions() {
      view.innerHTML = `${heading(settingLabel("Ваши устройства", "Your devices"), settingLabel("Завершайте сеансы, которыми больше не пользуетесь.", "End sessions you no longer use."))}
        <div class="settings-card">
          ${sessions.map((s) => `<div class="device-item"><div class="device-icon">${s.device === "Android" || s.device === "iOS" ? "▯" : "▣"}</div><div class="device-copy"><div class="setting-title">${esc(s.device || "Web")} ${s.current ? `<span class="current-device">${settingLabel("Это устройство", "This device")}</span>` : ""}</div><div class="setting-description">${esc(s.ip || "")} · ${esc(fmtDayLabel(s.created_at))}</div></div>${s.current ? "" : `<button class="settings-action danger" data-revoke="${esc(s.id)}">${settingLabel("Завершить", "End")}</button>`}</div>`).join("") || `<div class="settings-empty">${settingLabel("Активных сеансов нет", "No active sessions")}</div>`}
        </div>
        ${sessions.some((s) => !s.current) ? `<button id="end-other-sessions" class="settings-danger-wide">${settingLabel("Завершить все остальные сеансы", "End all other sessions")}</button>` : ""}`;
      view.querySelectorAll("[data-revoke]").forEach((b) => b.addEventListener("click", async () => {
        try { await api(`/api/sessions/${b.dataset.revoke}`, { method: "DELETE" }); toast("✓"); window.__vgOpenSettings(); }
        catch (error) { toast(error.message); }
      }));
      const endAll = $("end-other-sessions");
      if (endAll) endAll.addEventListener("click", async () => {
        for (const session of sessions.filter((s) => !s.current)) {
          try { await api(`/api/sessions/${session.id}`, { method: "DELETE" }); } catch (_) {}
        }
        toast(settingLabel("Остальные сеансы завершены", "Other sessions ended"));
        window.__vgOpenSettings();
      });
    }

    function renderBlocked() {
      view.innerHTML = `${heading(settingLabel("Заблокированные пользователи", "Blocked users"), settingLabel("Они не смогут начать с вами личный чат.", "They cannot start a private chat with you."))}
        <div class="settings-card">${blocks.map((u) => `<div class="device-item blocked-item">${avatarHtml(u, u.display_name)}<div class="device-copy"><div class="setting-title">${esc(u.display_name)}</div><div class="setting-description">${u.username ? `@${esc(u.username)}` : ""}</div></div><button class="settings-action" data-unblock="${esc(u.id)}">${settingLabel("Разблокировать", "Unblock")}</button></div>`).join("") || `<div class="settings-empty">${settingLabel("Список пока пуст", "No blocked users")}</div>`}</div>`;
      view.querySelectorAll("[data-unblock]").forEach((b) => b.addEventListener("click", async () => {
        try {
          await api(`/api/blocks/${b.dataset.unblock}`, { method: "DELETE" });
          blocks = blocks.filter((u) => u.id !== b.dataset.unblock);
          renderBlocked();
        } catch (error) { toast(error.message); }
      }));
    }

    let view = null;
    function showTab(tab) {
      S.settingsTab = tab;
      body.querySelectorAll("[data-settings-tab]").forEach((b) => {
        const active = b.dataset.settingsTab === tab;
        b.classList.toggle("active", active);
        b.setAttribute("aria-current", active ? "page" : "false");
      });
      if (tab === "appearance") renderAppearance();
      else if (tab === "privacy") renderPrivacy();
      else if (tab === "notifications") renderNotifications();
      else if (tab === "sessions") renderSessions();
      else if (tab === "blocked") renderBlocked();
    }

    function renderShell() {
      const tab = SETTING_TABS.some(([id]) => id === S.settingsTab) ? S.settingsTab : "appearance";
      $("side-panel-title").textContent = settingLabel("Настройки", "Settings");
      body.scrollTop = 0;
      body.innerHTML = `
        <div class="settings-shell">
          <nav class="settings-tabs" aria-label="${settingLabel("Настройки", "Settings")}">
            ${SETTING_TABS.map(([id, icon, ru, en]) => `
              <button type="button" class="settings-tab" data-settings-tab="${id}">
                <span class="settings-tab-icon" aria-hidden="true">${icon}</span><span>${settingLabel(ru, en)}</span><span class="settings-tab-chevron" aria-hidden="true">›</span>
              </button>`).join("")}
          </nav>
          <section id="settings-view" class="settings-view" aria-live="polite"></section>
        </div>`;
      view = $("settings-view");
      body.querySelectorAll("[data-settings-tab]").forEach((b) => b.addEventListener("click", () => showTab(b.dataset.settingsTab)));
      showTab(tab);
    }

    renderShell();
  });
};

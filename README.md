# VibeGram

Открытый мессенджер с веб-клиентом и тонкой десктоп-оболочкой Tauri 2:
личные чаты, группы, каналы, медиа (фото, файлы, голосовые, видеокружки),
реакции, ответы, пересылка, поиск, настройки и светлая/тёмная темы.

> **Стек:** Rust + Tauri 2 (оболочка) • Rust/Axum + WebSocket + SQLx/SQLite (сервер) •
> JWT (access + refresh) + Argon2 • общий крейт `core/` с DTO и валидацией.

## Деплой (бесплатный хостинг)

Сервер — Rust + Axum + SQLite и раздаёт веб-клиент из `client/web-ui`.
Готовые конфиги для Docker-хостингов:

- `Dockerfile` — образ с бинарником сервера и клиентом.
- `render.yaml` — конфиг для Render (план free, healthcheck `/api/health`).
- `railway.toml` — конфигурация для Railway.

GitHub Pages (`.github/workflows/pages.yml`) публикует лендинг из `docs/`.
Для работы мессенджера используйте отдельный хостинг API (Render, Railway или подобный) — статическая страница на Pages сама по себе не содержит backend.

## Структура

```
core/                 vibegram-core: DTO, валидация, ранжирование поиска, WS-события
server/               vibegram-server: Axum REST + WebSocket, SQLx/SQLite, JWT/Argon2, медиа
server/src/media.rs   проверка типов/сигнатур файлов, безопасная раздача, очистка аватаров
client/src-tauri/     Tauri 2-оболочка: окно, адрес сервера, файл refresh-токена
client/web-ui/        index.html, style.css, minimal.css, core.js, chats.js, media.js, settings.js
client/icons/         исходная иконка 512×512 для лендинга
migration/001_init.sql схема SQLite (применяется сервером при старте)
docs/                 статический лендинг для GitHub Pages
.github/workflows/    ci.yml, pages.yml, release.yml
uploads/              каталог локальных медиа (создаётся сервером)
```

UI отделён от логики: разметка и стили — в `client/web-ui`, транспорт и
состояние — в `core.js`, экраны чатов и медиа — в `chats.js` и `media.js`,
вкладки настроек — в `settings.js`. Tauri-оболочка не содержит логики
интерфейса.

## База данных и медиа

- **Только SQLite.** Схема — `migration/001_init.sql`, применяется при старте
  (`CREATE TABLE IF NOT EXISTS`). PostgreSQL, Neon и Supabase не поддерживаются:
  `Config::validate` и `create_pool` отклоняют не-SQLite `DATABASE_URL`.
- **Только локальный диск.** Файлы пишутся в `UPLOAD_DIR` (до 25 МБ, аватары —
  до 5 МБ), проверяются по расширению и magic-байтам и отдаются через
  `/media/<имя>`. S3, Cloudflare R2 и presigned URL не реализованы.

## API (кратко)

Авторизация: `POST /api/auth/{request-code,register,login,refresh,logout,reset-password}`,
`GET /api/auth/me`; профиль `PATCH /api/users/me`, аватар
`POST/DELETE /api/users/me/avatar`; сессии `GET /api/sessions`,
`DELETE /api/sessions/{id}`; блокировки `GET/POST /api/blocks`,
`DELETE /api/blocks/{id}`; поиск `GET /api/search?q=&type=all|users|groups|channels`.

Чаты: `GET/POST /api/chats`, `POST /api/chats/dm`, `POST /api/chats/join-by-username`,
`POST /api/chats/join-by-token`, `GET/PATCH /api/chats/{id}`,
`POST /api/chats/{id}/join`, участники `/api/chats/{id}/members[...]`,
закреп `POST /api/chats/{id}/pin`, мьют `POST /api/chats/{id}/mute`,
сообщения `/api/chats/{id}/messages` (+ `/search`, `/read`, `/typing`),
`PATCH/DELETE /api/messages/{id}?scope=me|all`, `POST /api/messages/{id}/react`,
`POST /api/messages/{id}/forward`.

Realtime: `ws://host/ws?token=<access>` (события `new_message`, `edit_message`,
`delete_message`, `typing`, `read`, `reaction`, `pin`, `presence`,
`chat_updated`, `member_updated`; типы — в `vibegram_core::WsEvent`).
Каждое соединение персонализирует события под зрителя и проверяет членство,
блокировки и приватность. Инвайт-ссылки вида `https://хост/#join/<username>`
или `…/#join/?t=<invite_token>` открывают чат и вступают в него.

Рейт-лимиты (in-memory, на один процесс): код подтверждения и регистрация
5/мин на цель, логин 10/мин, отправка сообщений 120/мин, загрузка файлов
30/мин и аватаров 10/мин на пользователя.

## Возможности

- **Аккаунт:** регистрация по email (телефон по желанию), вход, сброс пароля
  по коду, сессии с отзывом, привязка access-токена к сессии (`sid`).
- **Профиль:** имя, `@username` (5–32, `a-z0-9_`, уникальность и резервные
  имена), bio ≤ 140, аватар с кропом и удалением, статус «в сети / недавно /
  офлайн» с учётом приватности.
- **Группы и каналы:** публичные по `@username`, приватные по инвайт-ссылке;
  роли владелец / админ / участник; права на закреп, бан, мут, приглашение и
  назначение админов; публикация в канале только админам; выход владельца
  передаёт владение.
- **Поиск:** глобальный по пользователям, группам и каналам (ранжирование в
  `core`) и поиск по текущему чату с подсветкой.
- **Сообщения:** текст и эмодзи, фото (превью и лайтбокс), файлы, голосовые
  (удержание микрофона, волна, перемотка), видеокружки, ответы, пересылка,
  редактирование, удаление у себя или у всех, реакции, «печатает…»,
  прочитано, непрочитанные счётчики.
- **Настройки:** тёмная/светлая тема, акцентный цвет, размер текста,
  приватность (активность, фото, приглашения), чёрный список, уведомления,
  язык RU/EN, список сессий.
- **Дизайн:** плоские поверхности без градиентов, графитовая тёмная и
  нейтральная светлая темы, сдержанные переходы, адаптивная раскладка для
  узких экранов, настройки разбиты на вкладки.

## Честные ограничения

- **Только SQLite и локальный диск.** Нет PostgreSQL/Neon/Supabase, S3/R2 и
  presigned URL; соответствующего кода и схемы в проекте нет.
- **Нет доставки email/SMS.** Коды подтверждения доступны в логе сервера.
- **Нет сквозного шифрования.** Сообщения хранятся на сервере в SQLite в
  открытом виде; транспорт нужно защищать HTTPS-прокси при публичном доступе.
- **CORS открыт для любых origin** (`CorsLayer::allow_origin(Any)`) — для
  публичного развёртывания это стоит ограничить.
- **Состояние в памяти.** Рейт-лимиты, presence и WebSocket-рассылка живут в
  одном процессе; для нескольких инстансов нужен общий брокер/хранилище.
- **Refresh-токен в Tauri** — обычный файл в каталоге данных приложения
  (`0600` на Unix), не системный keyring.
- **Tauri-сборка** требует системных библиотек WebKitGTK; в окружении без них
  проверяйте `cargo test`/`clippy` для `core` и `server`, а клиент — в CI или
  через веб-версию.

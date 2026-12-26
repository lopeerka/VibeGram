# VibeGram

Открытый мессенджер с веб-клиентом и тонкой десктоп-оболочкой Tauri 2:
личные чаты, группы, каналы, медиа (фото, файлы, голосовые, видеокружки),
реакции, ответы, пересылка, поиск, настройки и светлая/тёмная темы.

> **Стек:** Rust + Tauri 2 (оболочка) • Rust/Axum + WebSocket + SQLx/SQLite (сервер) •
> JWT (access + refresh) + Argon2 • общий крейт `core/` с DTO и валидацией.

## Локальный запуск (веб-версия)

Нужен стабильный Rust (edition 2021).

```bash
cp .env.example .env
# JWT_SECRET замените случайным: openssl rand -hex 32
cargo run -p vibegram-server
```

Сервер поднимает API и раздаёт веб-клиент из `client/web-ui` на
`http://127.0.0.1:8080`. Это тот же UI, который открывает Tauri-оболочка.

### Как работает подтверждение email

Встроенной отправки писем или SMS в проекте **нет**. Код подтверждения всегда
пишется в лог сервера (`[VibeGram] код подтверждения…`), а в ответе API
возвращается как `dev_code` только при `DEV_SHOW_CODES=true`. По умолчанию
`DEV_SHOW_CODES=false`. Для настоящего продакшена нужно добавить отправку
(email/SMS-провайдера) в `handlers::request_code`; без этого пользователь не
получит код вне доступа к логу сервера.

## Десктоп-клиент (Tauri 2)

Оболочка находится в `client/src-tauri`, интерфейс — в `client/web-ui`.
Сначала запустите сервер, затем:

```bash
# Linux: нужны системные библиотеки WebKitGTK:
#   Debian/Ubuntu: libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev
#   Arch: webkit2gtk-4.1 gtk3 libsoup3
cargo install tauri-cli --version "^2"
cargo tauri dev          # окно + UI; devUrl смотрит на http://127.0.0.1:8080
cargo tauri build        # сборка установщика под вашу ОС
```

Адрес сервера оболочка берёт из переменной окружения `VIBEGRAM_SERVER_URL`
(по умолчанию `http://127.0.0.1:8080`), а в веб-версии UI работает от
`location.origin`. Refresh-токен в Tauri хранится в файле
`refresh_token.txt` в каталоге данных приложения: на Unix файл создаётся с
правами `0600`. Это **не** системный keyring и не зашифрованное хранилище; в
обычном браузере refresh-токен лежит в `localStorage`.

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
uploads/              локальные медиафайлы (в .gitignore)
```

UI отделён от логики: разметка и стили — в `client/web-ui`, транспорт и
состояние — в `core.js`, экраны чатов и медиа — в `chats.js` и `media.js`,
вкладки настроек — в `settings.js`. Tauri-оболочка не содержит логики
интерфейса.

## Конфигурация (`.env`)

| Переменная | Назначение |
|---|---|
| `BIND_ADDR` | адрес и порт сервера, по умолчанию `127.0.0.1:8080` |
| `DATABASE_URL` | только SQLite, по умолчанию `sqlite://vibegram.db?mode=rwc` |
| `JWT_SECRET` | секрет подписи JWT, минимум 32 символа; сгенерируйте `openssl rand -hex 32` |
| `ACCESS_TTL_SECS` | время жизни access-токена, 60–86400 (по умолчанию 900) |
| `REFRESH_TTL_DAYS` | время жизни refresh-сессии, 1–365 (по умолчанию 30) |
| `UPLOAD_DIR` | каталог локальных медиа и аватаров (по умолчанию `uploads`) |
| `DEV_SHOW_CODES` | `true` — возвращать `dev_code` в API (только для локальной разработки) |
| `WEB_UI_DIR` | каталог статики веб-клиента (по умолчанию `client/web-ui`) |
| `RUST_LOG` | фильтр логов `tracing` |
| `VIBEGRAM_SERVER_URL` | адрес API для Tauri-оболочки |

`.env` не коммитится (см. `.gitignore`). В `.env.example` секрет оставлен
пустым — для любого реального развёртывания замените его на
`openssl rand -hex 32`.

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

## Тесты и проверка

```bash
cargo test -p vibegram-core -p vibegram-server
cargo clippy -p vibegram-core -p vibegram-server --all-targets -- -D warnings
cargo fmt --all -- --check
node client/web-ui/smoke.js
```

Покрыты: валидация `core`, WS-персонализация и приватность, интеграционный
флоу API (регистрация → refresh rotation → DM → сообщения → прочитано →
реакции → группы → закреп), приватность приглашений, блокировки, личное
удаление, отзыв сессий, очистка аватаров, проверки медиафайлов.

## GitHub: репозиторий, Pages, Releases

Workflow запускаются на push в `main` или `master`; для нового репозитория
удобнее переименовать локальную ветку в `main`.

1. Создайте пустой репозиторий на GitHub (без README) и отправьте проект:
   ```bash
   git init
   git add .
   git commit -m "VibeGram 0.1"
   git branch -M main
   git remote add origin <url>
   git push -u origin main
   ```
2. **Settings → Pages → Source: GitHub Actions** — лендинг из `docs/`
   опубликуется автоматически (workflow `pages.yml`).
3. Релиз: `git tag v0.1.0 && git push origin v0.1.0`. Workflow `release.yml`
   соберёт установщики Tauri для Windows/Linux/macOS и приложит бинарники
   сервера в GitHub Releases. Серверный бинарник в релизе не содержит
   веб-клиент: запускайте его из checkout репозитория или укажите `WEB_UI_DIR`
   на копию `client/web-ui`.
4. Секреты — только в `.env` локально и в GitHub Secrets для CI; `.env`
   исключён из репозитория.

## Честные ограничения

- **Только SQLite и локальный диск.** Нет PostgreSQL/Neon/Supabase, S3/R2 и
  presigned URL; соответствующего кода и схемы в проекте нет.
- **Нет доставки email/SMS.** Коды подтверждения доступны в логе сервера, а с
  `DEV_SHOW_CODES=true` — ещё и в ответе API. Это режим разработки.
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

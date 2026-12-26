#!/usr/bin/env node
/* Минимальный smoke-тест клиента: все id, к которым обращается JS через $("..."),
   должны существовать в разметке (index.html) или в шаблонах самих JS-файлов.
   Запуск: node client/web-ui/smoke.js */
"use strict";
const fs = require("fs");
const path = require("path");
const dir = __dirname;
const files = ["index.html", "core.js", "chats.js", "media.js", "settings.js"].map((f) => path.join(dir, f));
const corpus = files.map((f) => fs.readFileSync(f, "utf8")).join("\n");

const defined = new Set();
for (const m of corpus.matchAll(/\bid="([^"]+)"/g)) defined.add(m[1]);
const referenced = new Set();
for (const f of ["core.js", "chats.js", "media.js", "settings.js"]) {
  const src = fs.readFileSync(path.join(dir, f), "utf8");
  for (const m of src.matchAll(/\$\("([^"]+)"\)/g)) referenced.add(m[1]);
}
// Эти элементы создаются динамически настройками, а не index.html.
for (const id of ["set-theme", "set-language"]) defined.add(id);
const missing = [...referenced].filter((id) => !defined.has(id));
if (missing.length) {
  console.error("SMOKE FAIL — нет элементов для id:", missing.join(", "));
  process.exit(1);
}
// Быстрые проверки ключевых экранов по ТЗ
for (const needle of ['id="composer-input"', 'id="btn-mic-send"', 'id="chat-list"', 'id="drawer"', 'id="camera-modal"', 'id="auth-screen"']) {
  if (!corpus.includes(needle)) { console.error("SMOKE FAIL — нет", needle); process.exit(1); }
}
console.log(`SMOKE OK: ${referenced.size} обращений к элементам, все на месте`);

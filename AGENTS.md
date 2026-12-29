# AGENTS.md

## О проекте

pi-dev-sandbox — десктопное приложение на Rust + Rune: раннер Docker-песочницы для Pi coding
agent (контейнеры `pi`, `pi-web`, `proxy`). Интерфейс и тексты — на русском. UI сделан по
образцу приложения Neutrino (`/Users/paul/DEV/AI/Neutrino`), ядро песочницы скопировано из
`/Users/paul/DEV/AI/pi.dev`.

- `src/` — исходники: `main.rs` (окно, жизненный цикл, тесты), `scenes.rs` (демо-сцены для
  `--snap`/`--scene`), `test_support.rs` (общие тестовые фикстуры), `ui/` (интерфейс:
  `mod.rs` — окно и шапка, `components.rs` — общие компоненты, `dashboard.rs` — главный экран,
  `settings.rs` — настройки и браузеры, `llm.rs` — раздел LLM, `proxy.rs` — раздел nginx),
  `nginx/` (разбор и запись `nginx-proxy.conf`), `proxy/` (форма и сохранение nginx), `llm/` (`pi-agent/models.json`:
  `transport.rs` — запрос `/models`, `form.rs` — формы провайдеров и моделей, `page.rs` —
  загрузка/сохранение и синхронизация `settings.json`), `state.rs` (состояние и действия),
  `backend.rs` (воркер: `docker compose`, статус, браузеры), `core.rs` (встроенное ядро и
  генерация compose), `browsers.rs` (поиск браузеров и запуск URL), `config.rs`, `paths.rs`,
  `protocol.rs`, `http.rs`, `theme.rs`.
- `core/` — копия ядра из `pi.dev`: `Dockerfile.pi`, `docker-compose.yaml`, `nginx-proxy.conf`,
  `pi-agent/models.json`, `pi-agent/settings.json`. Встраивается в бинарник через `include_str!`;
  при старте раскладывается в `<данные>/core`. Runtime-состояние pi.dev сюда не копируется.
- `assets/icon.png` — иконка (рисуется `scripts/make-icon.swift`); `docs/` — скриншоты для README;
  `dist/` — готовый DMG; `scripts/make-dmg.sh` — сборка DMG с ярлыком Applications.
- Данные приложения: `~/Library/Application Support/pi-dev-sandbox` (переопределяется
  `PI_DEV_SANDBOX_DATA_DIR`).

## Команды

- `cargo run --release` — запуск приложения.
- `cargo test` — модульные и headless UI-тесты (в том числе воркер с фейковым `docker`).
- `cargo clippy --all-targets` — линтер (держим без предупреждений).
- `rune bundle --format app` — собрать `target/bundle/pi-dev-sandbox.app`.
- `scripts/make-dmg.sh` — собрать `dist/pi-dev-sandbox-<версия>-macos-aarch64.dmg` из готового
  `.app`; `scripts/make-dmg.sh --rebuild` — сначала пересобрать бинарник и `.app`.
- `./target/debug/pi-dev-sandbox --scene running --snap out.png --scale 2` — headless-снимок
  сцены (сцены: `stopped`, `stopped-light`, `running`, `running-light`, `starting`, `restarting`,
  `stopping`, `failed`, `docker-down`, `web-starting`, `partial`, `pending-workdir`,
  `browser-missing`, `settings`, `settings-light`, `settings-llm`, `settings-llm-menu`,
  `settings-proxy`, `settings-proxy-raw`, `settings-data`).

## Важные детали

- `core/docker-compose.yaml` — источник правды для compose. Рабочий каталог передаётся как в
  `opencode-sandbox`: `WORKSPACE=...` пишется в `<данные>/.env` рядом с compose-файлом, а compose
  монтирует `${WORKSPACE:?...}:/workspace` в `pi` и `pi-web`. `core::render_compose` заменяет
  только `context: .`, `./pi-agent:/root/.pi/agent` и `./nginx-proxy.conf:/etc/nginx/nginx.conf:ro`;
  если шаблон изменится и этих строк/маркеров не станет, тесты `core::tests` и запуск вернут
  ошибку. Volume-строки заключаются в кавычки целиком, а `$` экранируется как `$$`.
  `docker compose` запускается с `--project-directory <данные>`, чтобы `.env` читался оттуда.
- Pi Web открывается сразу в `/workspace`: ссылка приложения и редирект nginx для голого `/`
  добавляют `?cwd=/workspace` (Pi Web валидирует каталог и создаёт там новые сессии).
- `pi-agent/` монтируется в `/root/.pi/agent` целиком (Pi Web сохраняет настройки атомарным
  `rename()`); начальные `models.json` и `settings.json` кладутся только если их нет.
- Перезапуск — это `up -d --force-recreate --remove-orphans`, чтобы применялся новый рабочий
  каталог; `docker compose restart` не пересоздаёт контейнеры и не меняет монтирование.
- При выходе из приложения контейнеры не останавливаются (воркер просто завершается).
- `Service::Failed` (ошибка операции) держится до следующей операции или полного восстановления
  (`all_running`); `Service::Unavailable` следует за снимком Docker и снимается сам, когда
  Docker снова доступен.
- Браузеры на macOS ищутся по `.app` в `/Applications`, `~/Applications`, `/System/Applications`:
  нужны схемы `http`/`https` в `CFBundleURLTypes` и либо роль просмотрщика HTML, либо известный
  браузер (иначе VLC и Electron-приложения попадают в список).
- Нативный диалог выбора папки требует feature `native-file-dialog` у зависимости `rune`.

## Обязательные требования после выполнения задачи

1. **Поднять версию приложения.** В `Cargo.toml` (`[package] version`) увеличить версию:
   патч-инкремент для обычных правок и исправлений, минорный — для заметных новых возможностей.
   Версия показывается в шапке и футере (`env!("CARGO_PKG_VERSION")`) и попадает в `.app`/DMG;
   после изменения версии пересобрать release и дистрибутив (`rune bundle --format app &&
   scripts/make-dmg.sh`), при необходимости обновить `dist/*.bundle.json` и упоминания версии
   в `README.md`. `target/` в git не коммитится.
2. **Добавить изменения в git.** Все изменения задачи (`git add -A`), включая исходники,
   документацию и обновлённые артефакты.
3. **Создать коммит.** Осмысленное сообщение в стиле `feat: …`, `fix: …`, `docs: …`, `chore: …`
   (по-русски, коротко о сути изменения).

Задача считается выполненной только после того, как версия поднята, изменения добавлены в git и
создан коммит.

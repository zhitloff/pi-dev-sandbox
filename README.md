# pi-dev-sandbox

Десктопное приложение на **Rust + [Rune](https://github.com/anomalyco/rune)** — раннер
Docker-песочницы для **Pi coding agent** (`pi` CLI и веб-интерфейс **Pi Web**).
Ядро песочницы (образ `pi-sandbox`, compose, nginx-прокси и настройки Pi) скопировано
из `/Users/paul/DEV/AI/pi.dev/` в каталог [`core/`](core) и встроено в бинарник.

![Интерфейс pi-dev-sandbox](docs/screenshot.png)

Настройки — окно разделено на две части: слева меню разделов («Браузер», «LLM»,
«Прокси (nginx)» и «Данные и ядро»), справа настройки выбранного раздела:

![Настройки](docs/settings.png)

![Настройки LLM](docs/llm.png)

![Настройки прокси (nginx)](docs/proxy.png)

## Что умеет

- **Запуск / перезапуск / остановка песочницы.**
  - «Запустить» — `docker compose up -d --build --remove-orphans` (собирает образ
    `pi-sandbox` при необходимости) и поднимает контейнеры `pi`, `pi-web`, `proxy`.
  - «Перезапустить» — `docker compose up -d --force-recreate --remove-orphans`:
    пересоздаёт контейнеры и **применяет выбранный рабочий каталог**.
  - «Остановить» — `docker compose down --remove-orphans` (файлы проекта и состояние Pi
    сохраняются). Во время запуска/перезапуска кнопка «Отменить» прерывает операцию
    и останавливает контейнеры.
- **Статус работы.** Плитки `pi`, `pi-web`, `proxy` (работает / остановлен / нет контейнера /
  перезапускается / …) и доступность Pi Web по `http://127.0.0.1:30141/`; состояние
  опрашивается каждые 1,5 с, в том числе если контейнеры подняли или остановили из терминала.
  Если Docker не запущен, показывается понятная ошибка и кнопка «Запустить Docker»
  (Docker Desktop из `/Applications`).
- **Кнопка «Открыть Pi Web»** — открывает `http://127.0.0.1:30141/?cwd=/workspace` в выбранном
  браузере: Pi Web сразу работает в смонтированном рабочем каталоге, без ручного выбора папки
  (запрос на голый `/` прокси также перенаправляет на `/?cwd=/workspace`).
  Список браузеров берётся из установленных в системе приложений (на macOS — `.app`,
  объявляющие схемы `http`/`https`; `VLC` и прочие deep-link приложения отфильтрованы).
  Выбор запоминается в `config.txt`; изменить его можно в **Настройках** (кнопка
  «Настройки» в шапке или «Изменить» в карточке браузера). Есть вариант
  «Системный браузер» (по умолчанию). Если сохранённый браузер удалён, приложение
  предупредит и откроет Pi Web в системном.
- **Кнопка «Открыть терминал»** — открывает окно терминала (на macOS — Terminal.app),
  подключается к контейнеру `pi` через `docker compose exec pi pi` и запускает Pi CLI
  в рабочем каталоге `/workspace`. Кнопка активна, когда контейнер `pi` запущен.
- **Выбор рабочего каталога.** Кнопка «Выбрать папку…» открывает нативный диалог выбора
  папки (Rune `Tx::open_folder`), путь можно также вписать или поправить вручную.
  Каталог монтируется в `/workspace` контейнеров `pi` и `pi-web`; путь проверяется и
  сохраняется автоматически. Если поменять каталог у работающей песочницы, подсказка
  предложит нажать «Перезапустить» — новый каталог применится при пересоздании контейнеров.
  Кнопка «Открыть в Finder» открывает каталог в файловом менеджере.
- **LLM-провайдеры (Настройки → LLM).** Редактор `pi-agent/models.json`: добавление,
  редактирование и удаление провайдеров (удаление — с подтверждением в диалоге), выбор типа
  API в выпадающем списке (`openai-completions`, `openai-responses`, `anthropic-messages`,
  `google-generative-ai`), ключ и Base URL, список моделей с ID, именем, контекстом и
  максимумом токенов. Кнопка «Получить модели по /models» запрашивает
  `Base URL + /models`: сначала изнутри `proxy`-контейнера (`docker compose exec … wget`),
  затем с хоста (`curl` или встроенный HTTP-клиент; `proxy` и `host.docker.internal`
  заменяются на `127.0.0.1`). Полученные модели добавляются по одной или все сразу; выбор
  типа, правки и модели сохраняются кнопкой «Сохранить» и применяются после перезапуска
  контейнеров. Неизвестные ключи провайдеров и моделей из `models.json` сохраняются.
  При сохранении `settings.json` синхронизируется с `models.json`: если провайдер по
  умолчанию переименован или удалён, `defaultProvider`/`defaultModel` переключаются на
  доступного провайдера и его модель. Если настройки LLM или рабочий каталог изменены у
  запущенной песочницы, на главном экране появляется красное уведомление о необходимости
  нажать «Перезапустить» — после перезапуска оно исчезает.
- **Прокси (nginx) (Настройки → Прокси (nginx)).** Редактор `core/nginx-proxy.conf`:
  добавление, редактирование и удаление блоков `server` и `location` (порт `listen`,
  `server_name`, путь, `proxy_pass`, заголовок `Host`, HTTP/1.1, отключение буферизации,
  дополнительные директивы), а также правка файла целиком во вкладке «nginx.conf».
  Блок публикации Pi Web на порту 30141 закреплён и в форме не редактируется, а
  комментарии и неизвестные директивы сохраняются при сохранении. Изменения пишутся
  в `<данные>/core/nginx-proxy.conf`, не перезаписываются при обновлении ядра и
  применяются к работающей песочнице после «Перезапустить» (на главном экране
  появляется уведомление). При сохранении проверяется синтаксис конфигурации.
- **Журнал** — вывод `docker compose` и служебные сообщения (сворачиваемый).
- Тёмная и светлая темы (по системной теме или кнопкой в шапке).

## Ядро из pi.dev

В [`core/`](core) лежат копии файлов из `/Users/paul/DEV/AI/pi.dev/`:

| Файл | Назначение |
|---|---|
| `core/Dockerfile.pi` | образ `pi-sandbox` (`node:24-bookworm-slim` + `@earendil-works/pi-coding-agent`) |
| `core/docker-compose.yaml` | исходный compose из pi.dev; используется как шаблон |
| `core/nginx-proxy.conf` | проксирование локальной LLM (`proxy:8003`, `proxy:8008`) и публикация Pi Web |
| `core/pi-agent/models.json`, `settings.json` | начальные настройки Pi (модель `local-llm` / `neutrino-2`) |

При старте приложение раскладывает встроенную копию в `<данные>/core/`: `Dockerfile.pi` и
`docker-compose.yaml` обновляются, если отличаются от встроенных, `nginx-proxy.conf`
создаётся только при отсутствии (правки из раздела «Прокси» сохраняются), а `pi-agent/`
получает начальные `models.json` и `settings.json` без перезаписи существующих файлов.
Затем генерируется
`<данные>/docker-compose.yaml` из `core/docker-compose.yaml`: в шаблоне заменяются только
`context: .`, `./pi-agent:/root/.pi/agent` и `./nginx-proxy.conf:/etc/nginx/nginx.conf:ro`
на абсолютные пути. Рабочий каталог передаётся как в `opencode-sandbox`: он записывается
в `<данные>/.env` (`WORKSPACE=...`), а compose монтирует `${WORKSPACE}:/workspace` в `pi` и
`pi-web`. Всё остальное (сервисы, сети, `isolated_network`, порт `127.0.0.1:30141`) остаётся
как в pi.dev. Контейнеры запускаются под project name `pi-dev-sandbox`
(`docker compose -f <данные>/docker-compose.yaml --project-directory <данные> -p pi-dev-sandbox …`).

Что не копируется из pi.dev: `.git`, `.idea`, runtime-состояние `pi-agent/` (сессии, креды,
индексы) и примеры файлов из `pi.dev/workspace/`. Рабочий каталог по умолчанию —
`<данные>/workspace/` (создаётся пустым), свой каталог выбирается в интерфейсе.

## Требования

- macOS 26+ (Apple Silicon) и Docker Desktop (запущенный).
- Для сборки: Rust 1.85+ (edition 2024), Xcode Command Line Tools, `rune` CLI.

## Сборка и запуск

```sh
cargo run --release              # обычный запуск приложения
cargo test                       # модульные + headless UI-тесты
cargo clippy --all-targets       # линтер (держим без предупреждений)
```

При первом запуске в интерфейсе нажмите «Запустить»: Docker Compose при необходимости
соберёт образ `pi-sandbox` (нужен интернет для `node:24-bookworm-slim` и npm) и скачает
`ghcr.io/agegr/pi-web:latest`. Дальше Pi Web откроется по кнопке «Открыть Pi Web».

### Дистрибутив macOS (DMG)

Готовый образ лежит в `dist/pi-dev-sandbox-0.5.0-macos-aarch64.dmg` (Apple Silicon, macOS 26+).
Внутри — `pi-dev-sandbox.app` и ярлык папки **Applications**: откройте DMG и перетащите
приложение на ярлык. Подпись ad-hoc, поэтому на другом Mac при первом запуске может
понадобиться правый клик → «Открыть» (либо
`xattr -dr com.apple.quarantine /Applications/pi-dev-sandbox.app`).

Пересобрать `.app` и DMG:

```sh
rune bundle --format app        # → target/bundle/pi-dev-sandbox.app
scripts/make-dmg.sh             # → dist/pi-dev-sandbox-<версия>-macos-aarch64.dmg
scripts/make-dmg.sh --rebuild   # то же, но сначала пересобрать бинарник и .app
```

Иконка перерисовывается скриптом `swift scripts/make-icon.swift assets/icon.png`.

### Где хранятся данные

`~/Library/Application Support/pi-dev-sandbox` (macOS), `~/.local/share/pi-dev-sandbox` (Linux).
Каталог переопределяется переменной `PI_DEV_SANDBOX_DATA_DIR`.

```
pi-dev-sandbox/
├── core/                  # ядро из pi.dev (Dockerfile.pi, docker-compose.yaml,
│                          #   nginx-proxy.conf, pi-agent/{models.json,settings.json})
├── pi-agent/              # состояние Pi и Pi Web → /root/.pi/agent (сессии, models.json, настройки)
├── workspace/             # рабочий каталог по умолчанию → /workspace
├── .env                   # WORKSPACE=... (путь, монтируемый в /workspace)
├── docker-compose.yaml    # сгенерированный compose с абсолютными путями
└── config.txt             # workdir=... и browser=...
```

`config.txt`:

```
workdir=/Users/paul/DEV/my-project     # пусто → <данные>/workspace
browser=/Applications/Google Chrome.app  # пусто → системный браузер; для Linux — id .desktop
```

Переменные окружения: `PI_DEV_SANDBOX_DATA_DIR` — каталог данных,
`PI_DEV_SANDBOX_DOCKER` — явный путь к `docker` (используется тестами и переносимыми
установками; по умолчанию `docker` ищется в `PATH`, `/usr/local/bin`, `/opt/homebrew/bin`,
`~/.docker/bin`, `/Applications/Docker.app/Contents/Resources/bin`).

## Скриншоты без окна (headless)

Отладочная сборка умеет снимать сцены без открытия окна:

```sh
# сцены: stopped, stopped-light, running, running-light, starting, restarting, stopping,
#        failed, docker-down, web-starting, partial, pending-workdir, restart-required,
#        browser-missing, settings, settings-light, settings-llm, settings-llm-menu,
#        settings-proxy, settings-proxy-raw, settings-data
PI_DEV_SANDBOX_DATA_DIR=/tmp/pi-dev-sandbox-demo ./target/debug/pi-dev-sandbox \
    --scene running --snap running.png --scale 2
./target/debug/pi-dev-sandbox --list-scenes
```

## Как это устроено

- `src/main.rs` — окно Rune, жизненный цикл (`on_ready` → `Bootstrap`,
  `on_quit_request` → остановка воркера; контейнеры продолжают работать в фоне), тесты;
  `src/scenes.rs` — демо-сцены для `--snap`/`--scene`, `src/test_support.rs` — общие
  тестовые фикстуры.
- `src/ui/` — интерфейс: `mod.rs` (окно и шапка), `components.rs` (кнопки, карточки, пилюли),
  `dashboard.rs` (hero со статусом и кнопками, карточка рабочего каталога, карточка браузера,
  «О песочнице», журнал), `settings.rs` (навигация настроек, браузеры, данные), `llm.rs`
  (провайдеры и модели) и `proxy.rs` (прокси nginx: серверы, location, сырой конфиг).
- `src/nginx/` — разбор, запись и представление `nginx-proxy.conf` (дерево директив с
  комментариями, `ServerVm`, `LocationVm`, `NginxDocument`).
- `src/proxy/` — форма настроек nginx: загрузка/сохранение `core/nginx-proxy.conf`,
  переключение формы и сырого текста, валидация.
- `src/llm/` — `pi-agent/models.json`: `transport.rs` (запрос `/models`: docker → curl →
  встроенный HTTP-клиент, преобразование адресов и разбор ответа), `form.rs` (формы
  провайдеров и моделей) и `page.rs` (загрузка, проверка, сохранение с неизвестными полями и
  синхронизация `settings.json`).
- `src/theme.rs` — палитра и типографика тёмной/светлой темы (в стиле Neutrino).
- `src/state.rs` — состояние экрана, действия (`request_start`, `request_restart`,
  `request_stop`, `set_workdir`, `select_browser`, `save_llm_settings`,
  `fetch_llm_models`, `open_pi_web`, `open_pi_terminal`, …), применение событий воркера, вывод `Service` из
  снимка контейнеров.
- `src/backend.rs` — фоновый воркер: подготовка ядра и compose, запуск `docker compose`
  с потоковым выводом, отмена операции, опрос `compose ps -a --format json` раз в 1,5 с,
  HTTP-проба Pi Web, поиск браузеров и запрос списка LLM-моделей в отдельных потоках,
  запуск Docker Desktop.
- `src/core.rs` — встроенные файлы `core/`, материализация ядра, генерация compose.
- `src/terminal.rs` — скрипт входа в контейнер `pi` и открытие его в терминале.
- `src/browsers.rs` — поиск установленных браузеров (macOS `.app` через `Info.plist` +
  `plutil`; Linux `.desktop`) и запуск URL в выбранном браузере (`open -a`, `xdg-open`).
- `src/config.rs` — `config.txt`; `src/paths.rs` — пути и поиск `docker`;
  `src/http.rs` — проба `127.0.0.1:30141`; `src/protocol.rs` — команды/события UI ↔ воркер,
  разбор JSON от `compose ps`.

Воркер запускается один раз и общается с UI через каналы; UI просыпается по `Waker`
и перерисовывается только при изменениях. Периодический опрос статуса идёт в воркере и
шлёт событие только когда снимок изменился.

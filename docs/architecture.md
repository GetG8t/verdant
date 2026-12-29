# Архитектура Verdant Launcher

## Обзор

```text
crates/
  core/         ошибки, конфиг путей (VERDANT_HOME), SQLite-воркер, реестр задач,
                Http-клиент с ETag-кэшем, Downloader (семафоры, Range, retry),
                CAS (SHA-512, hardlink), безопасная распаковка zip/tar.gz, path guard
  providers/    Modrinth (поиск, проекты, версии, резолвер зависимостей),
                CurseForge (поиск, файлы, download-url / manual download),
                mojang (version manifest, rules, maven-пути), loaders (Fabric/Quilt),
                java (Adoptium + обнаружение установленных JRE), auth (Microsoft device
                code + Xbox Live + Minecraft services, офлайн UUID), mrpack (manifest
                v1), skins (валидация PNG, локальная библиотека, API скинов/плащей)
  instances/    хранилище инстансов/контента/аккаунтов, сервис: подготовка (libraries,
                natives, assets, client jar), repair (полная перепроверка хешей),
                запуск JVM, лог-хаб, краш-репорты, завершение/сверка play-сессий,
                установка .mrpack и CurseForge-паков, переключение версий,
                обновление, включение/отключение, клон/экспорт/импорт
  ui/           Tauri v2 оболочка: команды + события (job://progress, log://line)
  cli/          verdant CLI (headless), JSON-RPC мост, bench, fixture server
ui/             SolidJS + TypeScript + Vite; собственный WebGL2-рендерер скинов
docs/           этот файл, modrinth-app-ideas.md, self-check.md
```

## Рантайм и потоки

- **Tauri main thread** не выполняет I/O. Команды — это тонкие адаптеры:
  валидируют аргументы, вызывают `LauncherService` или запускают фоновую задачу.
- **Тяжёлые операции** (установка, подготовка файлов, запуск игры, обновление контента)
  выполняются через `jobs::spawn_job`, который возвращает `JobSnapshot` сразу и
  шлёт `job://progress`/`job://result`. Отмена — через `JobRegistry::cancel` и
  `CancellationToken`.
- Результат публикуется до терминального состояния задачи: UI может прочитать
  его сразу из обработчика события или при опросе реестра. `clear_finished_jobs`
  удаляет терминальные записи и их результаты. Панель открывается автоматически
  только при переходе от нуля активных задач к первой.
- **SQLite** — один выделенный поток (`Db`), все запросы идут через oneshot-канал.
  Никакие блокирующие вызовы SQLite не попадают в tokio/UI-потоки.
- **Хеширование и распаковка** — только в `spawn_blocking`.
- **Сеть** — один `reqwest::Client` с пулом соединений (HTTP/2, gzip, brotli).
  Публичные GET-ответы кэшируются в SQLite (`http_cache`) по ETag/Last-Modified
  с учётом `Cache-Control`. Запросы с `Authorization` не кэшируются.

## Хранилище и файлы

```text
<VERDANT_HOME>/
  verdant.db               # SQLite (WAL)
  cas/<ab>/<cd>/<sha512>.blob  # content-addressed, read-only
  instances/<id>/.minecraft/   # game dir; файлы из CAS — hardlink (fallback — copy)
    versions/<ver>/<ver>.json|.jar
    libraries/...
    natives/<profile>/...
    mods/ resourcepacks/ shaderpacks/ datapacks/
    logs/verdant-launch.log
    crash-reports/
    .verdant/ready.json        # маркер готовности (fingerprint версии/загрузчика/платформы)
  assets/indexes/, assets/objects/<ab>/<sha1>   # ресурсы Minecraft (общие между инстансами)
  runtimes/temurin-<major>/                       # управляемые JRE
  skins/<sha256>.png                              # локальная библиотека скинов
  tmp/                                             # staging, автоудаление
```

### Дедупликация

`ContentStore` принимает файл, считает SHA-512, при необходимости сверяет с
ожидаемым и кладёт в `cas/`. Инстанс получает файл через `hard_link`; при
невозможности (другая ФС) — копированием. CAS-блобы помечаются read-only, чтобы
hardlink нельзя было изменить через инстанс. Файлы, которые редактирует игрок
(конфиги, сохранения, overrides), в CAS не попадают.

Перед повторным использованием уже существующего блоба `insert_file_blocking`
пересчитывает его SHA-512. Если блоб повреждён (например, read-only сняли и
испортили файл инстанса, а hardlink разделяет данные с CAS), блоб заменяется
новым содержимым, а не раздаётся дальше. `repair_instance` перепроверяет все
файлы инстанса по хешам (SHA-1 для библиотек/ассетов/клиента, SHA-512 для CAS)
и докачивает отсутствующие/повреждённые; обычный `prepare`/`install` — быстрый
путь по маркеру `ready.json` и существованию файлов.

## Установка контента

### Версии и установка модпаков из каталога

`list_minecraft_versions` читает официальный манифест Mojang, а
`list_loader_versions` — Fabric/Quilt Meta или Maven-метаданные Forge/NeoForge.
Смена Minecraft или загрузчика обновляет список совместимых версий; стабильные
версии Forge/NeoForge показываются перед предварительными.

При установке из **Browse → Modpacks** провайдер возвращает архив выбранной
версии или последнего релиза. `Downloader` проверяет размер и доступный хеш;
из манифеста архива создаётся отдельный инстанс, после чего используется тот же
установщик, что и для локальных архивов. Совпадение имён приводит к добавлению
суффикса, поскольку импорт пака может заменить управляемый контент инстанса.
Результат фоновой задачи содержит ID созданного инстанса и список ручных загрузок.

### Прямая установка проекта Modrinth

`ModrinthClient::plan_project`/`plan_version` обходит граф зависимостей (BFS,
до 128 версий, защита от циклов), выбирает основную версию под MC и загрузчик
инстанса, фиксирует конфликты (`incompatible`, отсутствующие обязательные
зависимости) и возвращает `InstallPlan`. `apply_plan_item` скачивает через
`ensure_blob` (переиспользует уже проверенный файл на диске, иначе качает в
staging), верифицирует хеши, кладёт в CAS и делает hardlink в `mods/` (или
другую папку по типу контента). Старое содержимое проекта при переключении
версии удаляется после успешной установки новой.

### .mrpack

1. Читается `modrinth.index.json`, валидируется (`formatVersion=1`, `game=minecraft`,
   безопасные пути всех файлов).
2. Файлы без прямого URL, но с хешем, резолвятся пакетным `POST /v2/version_files`.
3. Overrides (`overrides/`, `client-overrides/`) потоково извлекаются в staging
   и накатываются на инстанс (более поздний префикс перезаписывает ранний).
4. Каждый файл: URL или Modrinth CDN, проверка sha1/sha512, CAS, hardlink.
   Файл с неверным хешем **никогда** не попадает в инстанс; он показывается в
   `outcome.manual` с URL.
5. Повторный запуск идемпотентен: валидные файлы переиспользуются, записи
   `installed_content` уникальны по `(instance_id, filename)`.

Файлы с `env.client = "unsupported"` (только сервер) пропускаются.

### CurseForge

`plan_curseforge_pack` получает для каждого `(projectID, fileID)` метаданные
файла и пытается получить `downloadUrl`. Если автор запретил стороннюю
распространение (`downloadUrl == null` и `/download-url` возвращает `data: null`),
возвращается `ManualDownload::AuthorDisallowed { web_url, message }`. Внешние
хосты — `ManualDownload::External { url }`. UI показывает список ручных загрузок
после завершения джобы. Прямая установка мода
(`install_curseforge_file`) обходит `RequiredDependency` (relationType=3), беря
самый свежий совместимый файл зависимости.

## Запуск игры

1. `prepare_instance`: version JSON ваниллы (Mojang), для Fabric/Quilt — профиль
   из meta API, для Forge/NeoForge — официальный installer с `--installClient`
   в изолированный game dir под воркером (Java major берётся из `javaVersion`
   ванильного профиля; `.sha1` установщика проверяется, если он опубликован).
   Цепочка `inheritsFrom` → библиотеки с правилами ОС (включая выбор варианта
   LWJGL natives по архитектуре). Современные `:natives-*` classifier-артефакты
   остаются в classpath (LWJGL 3.3+ сам извлекает нативные библиотеки), плоской
   распаковке в `natives/<profile>` подвергаются только legacy
   `downloads.classifiers`. Плейсхолдер `${version_name}` для Forge/NeoForge
   подставляется из корневого (ванильного) профиля цепочки — иначе NeoForge
   падает с `ResolutionException: Module minecraft contains package
   net.minecraft.client.main`. Client jar, asset index и objects скачиваются в
   CAS. Если маркер готовности совпадает с fingerprint и все файлы существуют —
   fast path без сети и без перехеширования; `repair_instance` этот путь
   игнорирует и проверяет хеши.
2. `launch_instance`: JRE выбирается из: явный путь в инстансе → управляемый
   `runtimes/temurin-<N>` → системный Java нужной версии → Adoptium download
   (SHA-256 проверяется, распаковка безопасная). Аккаунт: офлайн получает
   UUIDv3 (`OfflinePlayer:<name>`) и токен-заглушку; Microsoft освежает токен
   через refresh → XBL → XSTS → MC login.
3. Командная строка: vanilla JVM args → loader JVM args → `-Xms/-Xmx` →
   пользовательские JVM args → `-cp` → main class → game args (vanilla затем
   loader). Плейсхолдеры подставляются из `base_placeholders`.
4. Процесс запускается без окна (Windows `CREATE_NO_WINDOW`), stdout/stderr
   стримятся в кольцевой буфер (5000 строк) и `logs/verdant-launch.log`.
   Ожидание выхода ограничено: если внучатый процесс держит пайпы открытыми,
   читатели прерываются через 5 секунд после выхода самого процесса, чтобы
   `exit_code` всё равно был зафиксирован.
5. После выхода: `finish_play_session` закрывает сессию **только если она ещё
   открыта** (`WHERE id=?1 AND ended_at IS NULL`), обновляет `total_play_ms` и
   `last_played_at`; при ненулевом коде ищутся свежие краш-репорты и в лог
   пишется `Crash report saved: …`. Ненулевой код возвращается UI как
   ошибка job'а (`Game exited with code -1 (11.0s)`), а не как успех; время в
   игре при этом засчитывается. UI-вкладка **Crash reports** показывает файлы
   из `crash-reports/`, открывает текст и даёт скопировать его.
6. При старте `LauncherService::new` вызывает
   `reconcile_orphaned_sessions_blocking()`: сессии, оставшиеся открытыми после
   убийства лаунчера, закрываются временем mtime лога запуска, зажатым в
   `[started_at, now]`, с `exit_code = NULL`; playtime начисляется один раз за
   интервал `[started_at, ended]` (повторное закрытие из watcher'а невозможно
   из-за условия `ended_at IS NULL`).

## Аккаунты и секреты

- **Microsoft**: Authorization Code + PKCE S256 в системном браузере или Device Code Flow, scope
  `XboxLive.signin offline_access`. Client ID берётся из `VERDANT_MS_CLIENT_ID`
  (приоритет) или из `settings.microsoft_client_id` (публичный GUID, задаётся
  в **Settings → Integrations**). Для браузера регистрируется `http://localhost`
  под Mobile and desktop applications; временный listener привязан к `127.0.0.1`,
  сверяет `state` и закрывается при callback, отмене или тайм-ауте. Для Device Code
  включается Allow public client flows. Client secret не используется. Refresh-токен хранится в
  **ОС keyring** (Windows Credential Manager / macOS Keychain / Secret Service)
  по ключу аккаунта; в SQLite и логах его нет. Опрос device code учитывает
  RFC 8628 `slow_down` (+5 с, максимум 60 с) и маппит `authorization_pending`,
  `expired_token`, `invalid_grant`, `invalid_client` и ошибки XSTS (детский
  аккаунт, нет Xbox-профиля) в понятные сообщения.
- **Nintendo Switch test ID**: `00000000441cc96b` включается явной настройкой,
  только для разработки. Device Code и refresh используют legacy Live Connect;
  scope `service::user.auth.xboxlive.com::MBI_SSL`, Xbox RPS принимает токен без `d=`.
- **CurseForge**: ключ берётся из `CURSEFORGE_API_KEY` / `CF_API_KEY`
  (приоритет) или из ОС keyring (сервис `dev.verdant.launcher`, запись
  `integration.curseforge_api_key`). В **Settings → Integrations** ключ можно
  сохранить, проверить (`test_curseforge`, реальный запрос к API) и удалить;
  без ключа поиск/файлы возвращают понятный отказ, а сборки с запретом
  сторонней загрузки всё равно устанавливаются с ручной загрузкой.
- **Клиенты провайдеров пересобираются на лету**: `LauncherService::curseforge()`
  и `auth()` возвращают снимок клиента под `RwLock`; после сохранения/очистки
  ключа UI применяет новый конфиг (`ws.applyConfig`) без перезапуска, а
  результаты проверки сбрасываются при смене отпечатка ключа.
- **Хранение**: `ServiceConfig::from_env()` — единственное место, где читаются
  сохранённые креды (для тестов keyring-сервис подменяется на одноразовое имя);
  универсальный `set_setting` отклоняет `integration.*` и
  `microsoft_client_id`.
- **Офлайн**: явный `kind = offline` в DTO и бейдж в UI; такие профили не могут
  менять скины/плащи и не должны заходить на online-mode серверы.

## Скины

- Валидация PNG до записи: подпись PNG, 64×64 или 64×32, полное декодирование,
  лимит 1 MiB. Файлы в библиотеке называются по SHA-256, имена пользователя
  никогда не становятся путями.
- API скинов/плащей (Mojang Services):
  - загрузка скина — `POST /minecraft/profile/skins` (multipart `variant` +
    `file`); `PUT` на этот путь Mojang отклоняет с 405 и не используется;
  - список и активный плащ берутся из `GET /minecraft/profile` (отдельного
    `GET /minecraft/profile/capes` не существует);
  - смена/скрытие плаща — `PUT/DELETE /minecraft/profile/capes/active`
    (JSON `{"capeId": "..."}` / без тела);
  - ответ каждой мутации — профиль; активный скин должен иметь запрошенный
    `variant`, активный плащ — запрошенный `capeId` (или отсутствовать при
    скрытии). Если профиль не подтверждает изменение, операция возвращает
    ошибку, а не успех;
  - 401/403/429 маппятся в понятные действия пользователя.
- Применение скина и плаща выполняется фоновым job'ом (`JobRegistry`): UI
  регистрирует снимок job'а, держит кнопку неактивной до завершения и
  показывает успех/ошибку только после подтверждения от backend'а. Кнопка
  **Apply to account** не зависит от готовности WebGL-превью — при сбое
  рендерера загрузка на аккаунт продолжает работать.
- UI: WebGL2-рендерер без Three.js; лениво грузится, ставится на паузу при
  скрытой вкладке, освобождает контекст при размонтировании.

## Ошибки и надёжность

- Единый `Error` с машинными кодами (`invalid_input`, `unsafe_path`, `integrity`,
  `cancelled`, `unsupported`, …), которые UI превращает в сообщения.
- Path guard: `normalize_relative` + `safe_join` для всех архивных и удалённых
  имён; запрет `..`, абсолютных путей, дисков, ADS, `CON/NUL`, хвостовых точек.
- Zip: лимиты по числу записей, размеру записи/архива и коэффициенту сжатия,
  запрет симлинков, коллизии без учёта регистра. Tar.gz для runtime: без ссылок.
- Export/import: собственный формат `verdant-instance.json` + `files/`, импорт
  создаёт новый id и проходит через правильный zip-extraction.

## Безопасность IPC

- Команды не принимают произвольные пути записи: экспорт требует явный путь от
  диалога ОС; импорт и установка паков — только чтение указанного файла.
- CSP в `crates/ui/tauri.conf.json`: `default-src 'self'`, `script-src 'self'`
  (без inline/удалённых скриптов), `img-src` дополнительно разрешает CDN
  Modrinth, CurseForge/ForgeCDN и Mojang (`cdn.modrinth.com`,
  `cdn-raw.modrinth.com`, `api.modrinth.com`, `media.forgecdn.net`,
  `media-raw.forgecdn.net`, `*.forgecdn.net`, `piston-meta.mojang.com`,
  `textures.minecraft.net`), `style-src 'self' 'unsafe-inline'` для инлайн-стилей
  Solid.
- `dragDropEnabled: false` в окне Tauri: встроенный file-drop Tauri перехватывает
  HTML5 drag-and-drop, поэтому отключён — скины и плащи перетаскиваются в
  страницу Wardrobe как обычные файлы (проверено в реальном WebView2).
- Секреты в логах: `redact_secrets` вырезает `--accessToken`, `Bearer`,
  JSON-поля `accessToken`/`refresh_token` перед отдачей логов и краш-бандлов.

## Производительность WebView2

`tune_webview2_background_cost()` (Windows, до создания окна) добавляет к
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` флаги
`--disable-background-networking --disable-component-update --disable-sync
--no-first-run --disable-domain-reliability
--disable-client-side-phishing-detection --disk-cache-size=1
--media-cache-size=1`. Переменная не перезаписывается: внешние аргументы
(например, `--remote-debugging-port=9222` для CDP-скриптов) сохраняются.
Замеры до/после и честный вывод — в `docs/self-check.md`.

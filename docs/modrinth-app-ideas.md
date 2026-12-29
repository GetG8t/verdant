# Идеи и паттерны из Modrinth App

Источник анализа: репозиторий [`modrinth/code`](https://github.com/modrinth/code),
ветка `main`, коммит [`40db6f53103793ff08b8b725e09094a7091bba91`](https://github.com/modrinth/code/commit/40db6f53103793ff08b8b725e09094a7091bba91)
(21.12.2026), документация [Contributing to Modrinth App](https://docs.modrinth.com/contributing/theseus/)
(страница «Modrinth App», кодовое имя Theseus).

Modrinth App — это Tauri-приложение: `apps/app` (Rust-оболочка Tauri),
`packages/app-lib` (библиотека `theseus` со всей логикой) и
`apps/app-frontend` (Vue 3 + TypeScript). Код приложения распространяется под
GPL-3.0, поэтому **исходники и ассеты Modrinth не копировались**: заимствованы
продуктовые и архитектурные идеи, реализация написана с нуля.

## Что именно изучено в Modrinth App

| Область | Файлы в `modrinth/code` | Наблюдение |
|---|---|---|
| Разделение слоёв | `apps/app/src`, `packages/app-lib/src/{api,event,install,launcher,state,util}` | Вся логика — в отдельной библиотеке `theseus`; Tauri-слой только пробрасывает команды и события |
| Установка как управляемая задача | `install/{control,runner,events,model,recovery,diagnostics}.rs` | Установка имеет план (model), исполнение с отменой и событиями прогресса (runner/events/control), восстановление после сбоя (recovery), диагностику (diagnostics) |
| Общее хранилище | `install/shared_instance.rs`, `state/content_store`, `state/cache.rs` | Контент и файлы хранятся с дедупликацией; есть отдельные кэши метаданных и runtime |
| Инстансы | `state/instances/*`, `launcher/{args,profile,quick_play_version,library}.rs` | Профиль запуска, аргументы, quick play; запуск — через слой `launcher` с подготовкой файлов и Java |
| Блокировки | `state/instance_locks.rs`, `state/runtime_cache.rs` | Инстанс нельзя одновременно изменять/запускать дважды; слева состояния ОС остаются управляемые локи |
| Процессы и логи | `state/process.rs` | Процессы игры отслеживаются централизованно, логи стримятся событиями |
| Java | `state/java_globals.rs`, `launcher/{profile,args,download}.rs` | Автовыбор JVM под версию, скачивание runtime и привязка JVM-аргументов к профилю |
| Аккаунты | `state/minecraft_auth.rs`, `mr_auth.rs` | Отдельные типы аккаунтов и сессий; токены хранятся вне БД |
| Скины | `state/minecraft_skins/*`, `apps/app-frontend/src/pages/Skins.vue`, `components/ui/skin/*` | «Гардероб»: превью слева, библиотека справа, поиск, drag-and-drop импорт, предпросмотр до применения, предупреждение о rate limit 429, блок «sign in to apply skins» |
| Маршруты и ленивость | `apps/app-frontend/src/routes.js` | Каждая страница — динамический `import()`; есть отдельные маршруты для `browse/:type`, `skins`, `instance/:id/{logs,files}`, `project/:id/{versions,version}` |
| UI-зависимости | `apps/app-frontend/package.json` | `three` (3D-скин), `motion-v` (анимации), `vue-virtual-scroller` (виртуализация), `@tanstack/vue-query`, `vue-i18n` |

## Что перенесено в Verdant

| # | Паттерн Modrinth App | Реализация в Verdant | Где в коде |
|---|---|---|---|
| 1 | Библиотека — библиотека логики отдельно от UI | Workspace: `crates/core`, `providers`, `instances`, `ui` (Tauri только адаптеры), `cli` (headless) | `Cargo.toml`, `crates/instances/src/service/mod.rs` |
| 2 | SQLite для состояния приложения | `rusqlite` (bundled) через один выделенный DB-поток; таблицы `instances`, `installed_content`, `accounts`, `skins`, `settings`, `http_cache`, `jobs`, `play_sessions` | `crates/core/src/db.rs` |
| 3 | Конфиг данных через переменную окружения (`THESEUS_CONFIG_DIR`) | `VERDANT_HOME` и `Paths::discover()` | `crates/core/src/config.rs` |
| 4 | Установка = план → исполнение → отмена → события → диагностика | `InstallPlan` + резолвер зависимостей; `CancellationToken`; `InstallOutcome{warnings, conflicts, manual}`; staging-каталог, сквозной детерминированный retry | `crates/providers/src/modrinth.rs` (`plan_project`), `crates/instances/src/service/content.rs` |
| 5 | Дедупликация файлов | Content-addressed store по SHA-512 (`cas/<ab>/<cd>/<hash>.blob`), hardlink в инстанс, fallback на копирование; файлы CAS только для неизменяемых артефактов | `crates/core/src/cas.rs` |
| 6 | Кэш метаданных | `HttpClient::get_cached`: ETag/Last-Modified → `If-None-Match`/`If-Modified-Since`, 304 без тела, учёт `Cache-Control: max-age`, `Authorization`-запросы не кэшируются | `crates/core/src/net.rs` |
| 7 | Очередь загрузок с ретраями и возобновлением | Глобальный семафор (6) + на хост (4), `.part` + `Range`, ретраи с backoff, обязательная проверка sha1/sha512/size, атомарное переименование | `crates/core/src/cas.rs` (`Downloader`) |
| 8 | Блокировка инстанса | `setup_lock` на инстанс (tokio Mutex) + флаг «игра запущена» (LogHub); нельзя удалять/клонировать/чинить работающий инстанс | `crates/instances/src/service/mod.rs`, `mod.rs::is_running` |
| 9 | Стриминг логов и крашей | Кольцевой буфер (5000 строк на инстанс, ~единицы КБ), broadcast-канал, файл `logs/verdant-launch.log`, фильтрация/уровни в UI; краш-репорты читаются с валидацией имени, секреты в логах редактируются перед показом/шарингом | `crates/instances/src/process.rs` |
| 10 | Java под версию | `javaVersion.majorVersion` из version JSON → fallback-таблица `java_major_for_mc` → Temurin JRE через Adoptium API с проверкой SHA-256, безопасная распаковка, `probe_java` | `crates/providers/src/java.rs`, `crates/instances/src/service/prepare.rs` |
| 11 | JVM-аргументы и лимит памяти на инстанс | `memory_args` + `build_launch_spec`: порядок vanilla jvm → loader jvm → `-Xms/-Xmx` → пользовательские args → `-cp`, плейсхолдеры `${auth_player_name}` и т.д. | `crates/instances/src/launch.rs` |
| 12 | Quick play / быстрый запуск | Кнопка Play на карточке инстанса сразу ставит задачу `launch`; подготовка файлов идёт фоном с прогрессом задания | `crates/ui/src/commands.rs::launch_instance`, `ui/src/features/library` |
| 13 | Гардероб скинов | Библиотека + превью слева, drag-and-drop импорт, поиск, применение выбранного скина и плащей, явная ошибка 429/401, запрет для офлайн-профилей | `ui/src/features/skins/*`, `crates/providers/src/skins.rs` |
| 14 | Ленивые маршруты | Разделение по feature-модулям в `ui/src/features/*`, тяжёлый WebGL-рендерер грузится только на экране Skins и освобождает контекст при уходе | `ui/src/features/skins/renderer.ts` |
| 15 | Единый каталог Modrinth/CurseForge | Общий DTO-слой и переключатель источника, фильтры тип/версия/загрузчик, ручные загрузки CurseForge | `crates/providers/src/{modrinth,curseforge}.rs`, `ui/src/features/browse` |

## Что упрощено или улучшено ради памяти и простоты

| Modrinth App | Verdant | Почему |
|---|---|---|
| Vue 3 + Pinia-сторы + `@tanstack/vue-query` + vue-virtual-scroller + motion-v | SolidJS (мелкогранулярная реактивность, нет virtual DOM) + собственные лёгкие примитивы (тосты, модалки, контекстные меню, виртуализация) | Меньше JS-рантайма и аллокаций в WebView; поведение ближе к нативному |
| `three` (~600 КБ и полноценный рендер-движок) для превью скина | Собственный WebGL2-рендерер (~10 КБ кода): кубоиды персонажа, UV-развёртка, слои, плащ, поворот и анимации | Не тянем Three.js ради одной сцены; рендерер грузится лениво и освобождает GL-контекст |
| `sqlx` с макросами и пулом | `rusqlite` через один поток-актор | Меньше зависимостей и кода на сборку; один писатель устраняет блокировки |
| `notify` (слежение за файлами), синхронизация, rich presence, аналитика, friends, hosting/server | Не входят в вертикальный срез | Прямая экономия фоновых задач и памяти; архитектура допускает добавление позже |
| Загрузки напрямую в инстанс | Staging + CAS + атомарный hardlink | Возможен безопасный rollback и дедупликация между инстансами |
| Логи в памяти без явного лимита | Кольцевой буфер 5000 строк на инстанс | Ограничение памяти на долгих сессиях (например, модпаки пишут десятки тысяч строк) |
| Полный Forge/NeoForge installer flow в Rust | Официальный headless-installer как изолированный воркер | Надёжнее, чем переписывать сотни Forge-процессоров; отмена убивает процесс, staging очищается |
| OAuth через loopback-редирект в браузер | Device Code Flow (код + ссылка) | Не требует собственного HTTP-listener и секрета клиента; тот же OAuth 2.0 + refresh в OS keyring |
| Другие провайдеры (Adoptium/Java, CurseForge, Microsoft) | Те же источники, но все конфигурируемы через переменные окружения | Тесты полностью детерминированы на `wiremock`, реальные ключи не попадают в код |

## Осознанные ограничения вертикального среза

- **Forge/NeoForge**: поддержаны через установщик (для современных версий). Старые версии Forge, требующие особых установщиков, вернут явную ошибку, а не тихую поломку.
- **CurseForge**: файлы без разрешения автора на автоматическую загрузку не качаются молча — возвращается `ManualDownload{web_url, message}` и показывается в UI.
- **Microsoft вход**: требует собственного Azure Application Client ID (`VERDANT_MS_CLIENT_ID`); без него UI показывает состояние «не настроено», офлайн-профиль работает всегда.
- **Скины**: реальная смена скина/плаща требует авторизованного Microsoft-аккаунта с Minecraft; без него тестируется на мок-API и на локальной библиотеке.
- **Тёмная/светлая темы и `prefers-reduced-motion`**: реализованы в CSS-токенах; см. `ui/src/styles`.
- **Что НЕ реализовано**: синхронизация, Discord Rich Presence, friends, хостинг серверов, аналитика, CAPE-редактор как в Modrinth (только выбор существующего плаща), quick play в мир/сервер, автообновление приложения.

## Как читать документ дальше

Документ обновляется перед каждым крупным модулем: если вы добавляете модуль (например, «Модификация .mrpack-зависимостей с выбором конфликтов»), сначала допишите строку в таблицу «Что изучено», затем реализуйте и добавьте ссылку на код.

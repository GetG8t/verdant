# Отчёт о самопроверке

Дата: 28.12.2026. Окружение: Windows 11 (10.0.26300), Node 26.15 / npm 11.21,
Rust 1.101 GNU (`x86_64-pc-windows-gnu`) + портативный MinGW-w64 (winlibs 16.2,
binutils 2.47), JDK 25 (Temurin, `--release 21`), Python 3.15. Сборка Tauri —
release, Tauri 2.13 / wry 0.58, `custom-protocol`. Административных прав не
было: MSVC Build Tools не устанавливались, поэтому использован GNU-тулчейн
(Tauri его официально не тестирует, но сборка, линковка и запуск прошли; см.
«Ограничения»).

Проверки разделены на три уровня: **fixture** (детерминированный локальный
сервер, без сети), **live** (настоящие Mojang, Modrinth, Adoptium, Fabric,
Quilt, Forge, NeoForge и настоящий клиент Minecraft) и **mock-сервер** (только
для OAuth, где нужен личный аккаунт). Ниже — что именно проверялось, чем и что
пришлось исправить.

## 1. Статика и сборка

| Что проверял | Команда / способ | Результат | Что исправлял |
|---|---|---|---|
| Форматирование Rust | `cargo fmt --all -- --check` | PASS | Прогонял `cargo fmt --all` после каждого этапа |
| Сборка всех целей | `cargo check --workspace --all-targets` | PASS | Убрал `cdylib/staticlib` у UI-крейта: GNU `ld` падал с `export ordinal too large`; удалён устаревший крейт `crates/smoke` |
| Clippy, warnings = errors | `cargo clippy --workspace --all-targets -- -D warnings` | PASS | Убраны неиспользуемые импорты/переменные, `too_many_arguments`, лишние `Ok(?)`, `format!` без аргументов, «голые» выражения в `createEffect` |
| Release-сборка Rust | `cargo build --release -p verdant-ui -p verdant-cli` | PASS | Включил `tauri/custom-protocol`; добавил недостающие Tauri-команды; убрал dev-зонд событий после проверки |
| UI typecheck | `tsc -p tsconfig.json --noEmit` | PASS (0 ошибок) | Исправил типы `SearchHit`, ref'ы file input, вызовы сеттеров, `possibly undefined` в тестах |
| UI production build | `npm run build` (через `scripts/ui-build.mjs`) | PASS: main JS 63.8 КБ (23.6 КБ gzip); mock-мост и страницы грузятся отдельными чанками | Обёртка staging из-за `;` в пути |
| UI lint | `eslint .` | PASS (0 ошибок) | `void` для реактивных зависимостей, удалён неиспользуемый код, `splitProps` в Button/IconButton/TextInput |

## 2. Тесты (fixture, сеть не нужна)

| Что проверял | Команда / способ | Результат | Что исправлял |
|---|---|---|---|
| Rust unit/integration | `cargo test --workspace --all-targets` | PASS — 147 тестов: core 32, providers 62, instances 52, CLI RPC smoke 1 | См. строки ниже |
| Ядро: ETag/304, max-age, Authorization bypass, 404, retry 500 | `crates/core/src/net.rs` (wiremock) | PASS | — |
| Downloader: Range-возобновление, замена битого `.part`, hash mismatch, отмена, семафор | `crates/core/src/cas.rs` | PASS | — |
| CAS: дедупликация, hardlink, повторная материализация read-only файла, **проверка SHA-512 существующего блоба и замена повреждённого** | `crates/core/src/cas.rs` | PASS | `insert_file_blocking` доверял существующему блобу; теперь сверяет SHA-512 и перезаписывает испорченный (hardlink делит данные с файлом инстанса) |
| Path guard / zip: traversal, абсолютные пути, ADS, `CON`, symlink-записи, регистронезависимые дубли, лимит распаковки | `crates/core/src/{path_guard,archive}.rs` | PASS | Symlink-тест через `ZipWriter::add_symlink`; правило Mojang «нет правил = allow, иначе старт с deny» |
| Провайдеры: Modrinth search/plan/конфликты/циклы; CurseForge ключ, поиск, файлы, manual/external, строковый `data` download-url | `crates/providers/src/{modrinth,curseforge,mrpack}.rs` | PASS | Имена полей (`allowModDistribution`, `latestFilesIndexes`, `fileSize`, `formatVersion` как int или строка); `CfResponse<T>` без `T: Default` |
| Пакеты: `.mrpack` (direct URL, hash lookup, overrides, client-overrides, server-only skip, tampered-файл, идемпотентность), CurseForge zip (auto + manual), single CF mod с required dependency | `crates/instances/src/service/content_tests.rs` | PASS | `install_modrinth_project` не складывал запись в `outcome.installed`; `sanitize_basename` отделён от строгой валидации путей; ручные загрузки возвращают URL и причину |
| Инстансы: clone/export/import, playtime, health, конфликты версий, **repair после порчи файла на месте**, **сверка осиротевших play-сессий при старте без двойного начисления** | `crates/instances/src/service/{instances,prepare}_tests.rs`, `store.rs` | PASS | `finish_play_session` начисляет время только открытой сессии (`WHERE id=?1 AND ended_at IS NULL`); `reconcile_orphaned_sessions_blocking()` закрывает сессии, оставшиеся после убийства лаунчера, по mtime лога в `[started_at, now]` с `exit_code=NULL`, начисляя playtime один раз (в тесте ~5 с по времени записи лога); `repair_instance` игнорирует быстрый путь по маркеру и перепроверяет SHA-1/SHA-512 |
| Подготовка: Fabric (библиотеки, natives, asset index/object, CAS, fast path без сети), legacy `downloads.classifiers` + современные `:natives-*` classifier-артефакты, `${version_name}` для Forge/NeoForge | `prepare_tests.rs`, `launch.rs` | PASS | Современные `:natives-*` остаются в classpath (самоизвлечение), плоская распаковка только для legacy-классификаторов; `${version_name}` берётся из корневого (ванильного) профиля цепочки — иначе NeoForge падал с `ResolutionException: Module minecraft contains package net.minecraft.client.main` |
| Аккаунты: offline UUID/флаг, запрет скинов для offline, device-code flow (pending/completed/`slow_down`/`expired_token`/`invalid_grant`/`invalid_client`), XSTS XErr (детский аккаунт) | `crates/providers/src/auth.rs`, `service/mod.rs` | PASS | Вложенный `Result` в `xsts_token`; опрос учитывает RFC 8628 `slow_down` (+5 с, максимум 60 с) и мапит ошибки в понятные сообщения |
| Креды интеграций: приоритет env над сохранённым, keyring (одноразовый сервис в тестах), `set_setting` отклоняет `integration.*` и `microsoft_client_id`, пересборка клиентов на лету | `service/mod.rs`, `helpers.rs`, UI-тесты | PASS | `ServiceConfig::from_env()` — единственное место чтения сохранённых кредов; `curseforge()`/`auth()` возвращают снимок под `RwLock` |
| Скины: 64×64/64×32, сигнатура/обрезка/лимит, безопасные имена, дедупликация, повреждение на диске, multipart **POST** `/minecraft/profile/skins` (и явный запрет PUT/405), проверка профиля в ответе (вариант/активный скин, ошибки при отсутствии или несовпадении), 401/429, плащи из `GET /minecraft/profile` и `PUT/DELETE /minecraft/profile/capes/active` с проверкой активного плаща | `crates/providers/src/skins.rs` | PASS | `next_frame` API png 0.17, MIME-ошибка без `to_string`; PUT → 405 и неверный путь списка плащей исправлены; мутация без подтверждения в профиле теперь ошибка |
| Сквозной сценарий аккаунта: device-code вход → XBL/XSTS → MC login → refresh-токен в keyring → `apply_skin` и смена/скрытие плаща по HTTP с проверкой тела multipart и профиля | `crates/instances/src/service/integration_tests.rs::signed_in_account_can_upload_skin_and_switch_capes_over_http` (wiremock) | PASS | Добавлен тест на весь путь; проверяются `POST` (PUT отклоняется 405), `variant`, имя файла, `Accept: application/json`, ответы профиля для плащей |
| Логи/краши: парсинг Log4j, кольцевой буфер, broadcast, редакция токенов, пути крашей, запуск процесса, **выход при внучатом процессе, держащем пайпы** | `crates/instances/src/process.rs` | PASS | Лишний `:` после `[main/WARN]`; ожидание курсора в тесте; чтение stdout/stderr прерывается через 5 с после выхода процесса, чтобы `exit_code` фиксировался, даже если пайпы держит внук |
| CLI RPC сквозной (fixture-сервер): create → offline → install mod → prepare → skins.import → ошибка неизвестного метода | `crates/cli/tests/rpc_smoke.rs` | PASS | — |
| UI (Vitest + jsdom): форматтеры, mock-мост, оба OAuth-сценария, тестовый Switch ID, WebGL-геометрия, App shell, Settings, **job-статус применения скина/плаща и активность Apply без WebGL** | `node scripts\ui-test.mjs` | PASS — 4 файла, 41 тест | Покрыты выбор OAuth-потока, повторное открытие браузера, проверка URL, «Uploading…». Кнопка Apply активна при сбое рендерера, блокируется до завершения job'а и разблокируется после него; Save cape ждёт завершения |

## 3. Живые проверки (реальные сервисы и настоящий клиент Minecraft)

| Что проверял | Команда / способ | Результат | Что исправлял |
|---|---|---|---|
| Живая матрица запусков: Vanilla 1.21.1, Vanilla 26.4.1, Fabric, Quilt, Forge, NeoForge — реальные Mojang manifest/version JSON/client jar/libraries/assets/natives, проверка хешей, JRE Adoptium, титульный экран, корректное закрытие | `powershell -File scripts\live-smoke.ps1 -NoBuild -SkipInstall` (`artifacts/live/live-summary.json`) | PASS, все 6: Vanilla 1.21.1 (Java 21, classpath 55, exit 0, playtime +29.8 с), Vanilla 26.4.1 (Java 25, classpath 66, exit 0, +33.1 с, титульный экран с кнопкой Continue), Fabric Loader 0.20.1 (classpath 63, +38.2 с), Quilt Loader 0.20.0-beta.9 (69, +30.7 с), Forge 52.1.22 (92, +43.4 с), NeoForge 21.1.268 (91, +41.1 с); у всех `Sound engine started`, окно `Minecraft* 1.21.1` (скриншоты `*-start.png`/`*.png`), закрытие WM_CLOSE → `exit_code=0` | Современные `:natives-*` classifier'ы оставлены в classpath (раньше ломали запуск); `${version_name}` из корневого профиля (NeoForge `ResolutionException`); Java major для Forge/NeoForge installer из `javaVersion` ванильного профиля; `.sha1` установщика; правило Mojang rules |
| Живой Modrinth: поиск, сборка `.mrpack` из реальной версии, скачивание с CDN с проверкой SHA-1, установка | `scripts\live-e2e.ps1` (CLI) | PASS: 20 результатов, Sodium (AANobbMI, 270 377 950 загрузок); `sodium-fabric-0.8.15+mc1.21.1.jar` (1 578 370 байт, sha1 `b3010f80fdc0…`) установлен как `sodium fabric 0.8.15+mc1.21.1 [mod]`, manual=0; запись видна в инстансе (`provider modrinth`) | — |
| Живой запуск из реального Tauri UI: Play → Logs → титульный экран → WM_CLOSE → проверка сессии | `scripts\live-e2e.ps1 -CdpPort 9226` (UI + CDP) | PASS: окно `Minecraft* 1.21.1`, 21 строка лога на маршруте Logs (`running=true`), playtime +17.9 с и `exit_code=0` | Порт CDP настраивается параметром; скрипт проверяет маршрут Logs и ждёт титульный экран перед WM_CLOSE |
| UI: CurseForge без ключа | `scripts\live-e2e.ps1` → `test_curseforge` | PASS: «Add a CurseForge API key first. Keys are issued at console.curseforge.com.»; вкладка Browse → CurseForge показывает «Key missing» | — |
| CurseForge с реальным ключом | CLI `browse search --provider curseforge` и `instance add-content --project 238222 --provider curseforge --kind mod` | PASS: найден и установлен JEI для Fabric 1.21.1, вместе с `mezz_config` и `fabric-api` | Учтены числовой `modLoader` и массив хешей `[{value, algo}]` в живом API |
| Microsoft PKCE и тестовый Switch ID | Wiremock, реальный TCP callback на `127.0.0.1`, запросы к Live Connect | PKCE: обмен кода, проверка `state`, отказ, отмена и тайм-аут. Live Connect: реальный код выдан, опрос вернул `authorization_pending`; обмен и refresh покрыты моками | Выбор метода в Accounts, системный браузер, legacy Device Code и raw RPS ticket для Switch |
| Окно Accounts (WebView2, release) | CDP: выбор метода, запуск PKCE, HTTP-запрос к listener и Cancel sign-in; отдельный запуск с тестовым Switch ID | PASS: диалог PKCE открыт, посторонний запрос получил 404, после отмены порт закрыт; Switch сразу показывает реально выданный код | Проверен переход UI → Tauri → сервис для обоих методов |
| UI: Microsoft без client id | `scripts\live-e2e.ps1` → `test_microsoft_client_id` | PASS: «Add your Azure application (client) ID first.»; Accounts показывает инструкцию | — |
| Settings → Integrations: сохранить/проверить/очистить ключ CurseForge и Azure client id, хранение в keyring/SQLite, пересборка клиента без перезапуска, приоритет env | CDP + скриншоты (`ui-settings-integrations.png`, `ui-settings-cf-rejected.png`, `ui-settings-ms-accepted-mock.png`), wiremock + keyring-проба | PASS: неверный ключ → понятная ошибка валидации API; mock-сервер принимает device code для сохранённого client id; ключ в Windows Credential Manager как `integration.curseforge_api_key.dev.verdant.launcher`, после Clear удалён; `microsoft_client_id` в `settings`; env перекрывает сохранённое | Добавил runtime-пересборку клиентов, `applyConfig` в UI, сброс результата теста при смене отпечатка, запрет `set_setting` на credential-ключи |
| Microsoft-вход (device code → XBL → XSTS → MC login) + **реальное применение скина и плаща из UI** | mock-сервер OAuth (`artifacts/live/mock-ms/server.py`, stateful-профиль как у Mojang: POST `/profile/skins`, 405 на PUT, GET `/profile`, PUT/DELETE `/capes/active`) + release `verdant-ui.exe` (WebView2 + CDP) | PASS: вход по коду в UI → `Add Ember to wardrobe` → `Apply to account` → статус «Skin applied to MockPlayer — restart Minecraft to see it in game.», кнопка снова активна; `Cherry Blossom` → `Save cape selection` → «Cape is up to date»; профиль на сервере после этого: `skins=[skin-uploaded SLIM]`, `cape-cherry ACTIVE`. До исправления строгий mock и живая проба отклоняли PUT с 405. **Успешная загрузка в настоящий Mojang с личным аккаунтом — не выполнялась здесь** (см. §7) | PUT → POST; список плащей из `GET /minecraft/profile`; проверка активного скина/плаща в ответе; job-статус в UI вместо оптимистичного тоста; Apply не блокируется сбоем WebGL |
| Диагностика «скин не меняется»: строгий mock, повторяющий контракт Mojang (POST `/profile/skins` → профиль, PUT → 405, GET `/profile`) + CLI `skin apply` | временный mock-сервер (порт 9411, удалён после проверки) + `verdant.exe --home <temp>` | FAIL до исправления: `error: http error: apply skin failed with HTTP 405: {"error": "Method Not Allowed", ...}` — CLI отправлял `PUT /minecraft/profile/skins`; после исправления тот же сценарий на обновлённом mock-сервере проходит (`POST`, профиль подтверждает `SLIM`, плащи меняются/скрываются) | Найден корень: Mojang принимает только POST; список плащей запрашивался с несуществующего `/profile/capes` |
| Настоящий краш-мод (Fabric): падение при инициализации → отчёт, код выхода, playtime, UI | Собран `verdant-crash-test.jar` (`CrashTest` бросает `RuntimeException`), CLI-запуск, затем UI Play → вкладка Crash reports + CDP | PASS: CLI — `exit.code=-1`, `success=false`, «Game process exited with -1 after 15.3s», «Crash report saved: crash-reports/crash-2026-12-27_15.08.04-client.txt»; playtime засчитан; отчёт 12 555 байт. UI — вкладка Crash reports перечисляет 2 отчёта, открывает 11 920 символов («Could not execute entrypoint stage 'client' … verdant-crash-test»), кнопки копирования активны; Play с краш-модом → job `failed`: «Game exited with code -1 (11.0s)» и новый отчёт | Ненулевой код выхода возвращался как успешный job (зелёный тост) → теперь `JobOutcome` → ошибка job'а, а подсказка о краш-репорте пишется в лог; скриншоты `ui-crash-report.png`, `ui-crash-after-play.png` |
| Ремонт из UI: удалить client jar → баннер → «Repair files» → восстановление | CDP на `verdant-live`: удалил `versions/1.21.1/1.21.1.jar`, проверил `check_instance_health`, клик «Repair files» в баннере/кнопке | PASS: health `ok=false`, «Missing client jar: … 1 classpath file(s) are missing. Click Repair files.», баннер «Installation needs attention», кнопка Repair; job `repair` → `completed`, «Installation verified and repaired (63 libraries, Java 21)» за ~10 с; jar восстановлен (26 836 906 байт), health `ok=true`, баннер исчез; скриншоты `ui-repair-banner.png`, `ui-repair-done.png` | Раньше «Repair» на деле шёл быстрым путём и не перехешировал файлы → добавлены `repair_instance` (Tauri), `instance repair` (CLI), кнопка/баннер в UI; текст «Click Repair files.», а не расплывчатое «Try repair» |
| Ремонт из CLI в чистом доме после живого запуска: удалить jar → `instance repair` | `scripts\live-e2e.ps1` → `verdant instance repair <id>` | PASS: `client jar removed=True, restored=True (file 1.21.1), classpath=63` | — |
| 3D-скины: реальные PNG (classic, slim, HD, плащи), UV, оверлеи, альфа, анимация плаща, камера, drag-and-drop | CDP + скриншоты (`ui-skins-deadmau5.png`, `ui-skin-deadmau5-front.png`, `ui-skins-draga…`, `ui-skins-cape-drop-target.png`, `ui-now.png`) | PASS: классический и slim скины, HD-плащ, оверлеи и полупрозрачность отрисованы корректно; drag-and-drop файла в окно работает (при `dragDropEnabled: false`); `dispose()` освобождает WebGL2-ресурсы | Исправлены `mat4Scale`, пивоты, orbit-камера, V-координаты UV; CSP разрешил `img-src` CDN; отключён встроенный file-drop Tauri, перехватывавший HTML5 DnD |
| Скриншоты для документации | `scripts\cdp_shot.py`, `shot_window.py` | `docs/screenshots/`: `wardrobe.png`, `logs.png`, `browse.png`, `settings.png`, `crash-reports.png`, `repair.png`, `library.png` — из реального окна WebView2 | — |

## 4. Память, CPU, утечки

| Что проверял | Команда / способ | Результат | Что исправлял |
|---|---|---|---|
| CLI: RSS до/после 3 раундов распаковки zip (16 МБ, 8 файлов/раунд) + SHA-512 | `scripts\perf.ps1` (release CLI) | RSS 13.45 → 13.83 МБ (**+0.38 МБ**), 48 МБ обработано, 68–89 мс/раунд (~180–235 МБ/с) | — |
| GUI в простое **до** оптимизации (дерево `verdant-ui.exe` + WebView2, 8 с после старта, 1280×820) | `scripts\perf.ps1 -Gui -UiExe L:\target\release\verdant-ui.exe` | 7 процессов; private **140–169 МБ**, working set **352–413 МБ**, launcher WS 28–32 МБ, idle CPU 0–0.05%. Один прогон с отладочным зондом и CDP дал 311.6 / 500.5 МБ и 0.95% CPU — выброс из-за отладки/прогрева WebView2 | Зонд событий и CDP-флаги не входят в релиз; добавлены флаги WebView2 `tune_webview2_background_cost()` (отключены background-networking, component-update, sync, domain-reliability, phishing-detection, no-first-run, disk/media-кэши = 1), внешние `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` сохраняются |
| GUI в простое **после** оптимизации, 3 прогона подряд | `scripts\perf.ps1 -Gui -UiExe L:\target\release\verdant-ui.exe` | 7 процессов; WS **393.5 / 393.8 / 394.2 МБ**, private **165.4 / 163.6 / 164.2 МБ**, launcher WS 27.7 / 27.7 / 27.9 МБ, idle CPU **0.05 / 0.02 / 0.00%** | Честный итог: флаги дали ~0–6 МБ private (0–4%) и 0–12 МБ WS в A/B-прогонах (base 168.9/401.6 → flags 167.5/399.2; base 169.8/430.8 → flags 164.0/418.3), но разброс между прогонами WebView2 сопоставим с эффектом. Основной потребитель — WebView2 (browser/renderer/GPU/utility), а не Rust |
| Отсутствие зависших фоновых задач | `JobRegistry` cancel/finish, `LogHub` ограничен, `TempDir` автоудаление; после задач staging/tmp пуст | PASS (по тестам и осмотру `tmp/`) | — |
| Утечки в рендерере | `dispose()` снимает rAF/ResizeObserver/pointer-listeners/context listeners; SkinsPage вызывает dispose в `onCleanup` | Проверено кодом и ревью; отдельный GPU-профилировщик не запускался | — |

**Вывод по бюджету.** Rust-ядро укладывается в цель с запасом (CLI ~12–18 МБ RSS,
GUI-процесс ~28 МБ WS). Суммарное дерево с WebView2 в простое: private ≈ 164 МБ,
working set ≈ 394 МБ, idle CPU ≈ 0–0.05% (7 процессов). Изначальная цель
«≤ 110–120 МБ суммарно» **не достигнута**; флаги WebView2 уменьшают вклад
браузерных сервисов, но не число процессов Chromium. Это осознанный компромисс
варианта A; при приоритете < 50–70 МБ суммарно нужен нативный UI (Slint/Iced) —
см. `docs/architecture.md`.

## 5. Найденные и исправленные дефекты (сводно)

1. `tauri/custom-protocol` не был включён → release-бинарь открывал dev URL.
2. Tauri-команды по умолчанию ждут camelCase-аргументы, а фронтенд отправлял snake_case → `rename_all = "snake_case"`.
3. `installJob() !== null` при `undefined` → вечная карточка «Installing…».
4. 3D-рендерер скинов: неверный `mat4Scale` (не column-major), пивоты в воксельных единицах, камера с целью `y=-13.8` и неверный порядок orbit-матрицы → `mat4OrbitView`, юнит-тесты; позже проверено на реальных PNG (classic/slim/HD/плащ).
5. Отсутствовали команды `get_job_result`, `check_instance_health`, `detect_conflicts`, `install_curseforge_file`, `repair_instance`; `set_setting` не принимал bool → добавлены; `set_setting` теперь отклоняет credential-ключи.
6. `install_modrinth_project` не возвращал установленные записи; `sanitize_basename` молча срезал пути → исправлено.
7. Mojang rules: неверный default allow при наличии правил; `formatVersion` в `.mrpack` числом; имена полей CurseForge → исправлено.
8. Vite/Vitest ломались на пути с `;` → обёртки staging + `subst`.
9. GNU `ld`: `cdylib/staticlib` у UI-крейта → оставлен `rlib`.
10. PowerShell 5.1 + stderr нативных команд в smoke → `$ErrorActionPreference='Continue'`.
11. NeoForge `ResolutionException: Module minecraft contains package net.minecraft.client.main` → `${version_name}` из корневого профиля цепочки; Forge/NeoForge installer получал не ту Java → major из `javaVersion` ванильного профиля; `.sha1` установщика.
12. Современные LWJGL `:natives-*` classifier-артефакты распаковывались/терялись → остаются в classpath; legacy `downloads.classifiers` по-прежнему распаковываются плоско.
13. `live-e2e.ps1` закрывал игру до появления окна и убивал UI → ожидание окна `Minecraft` и маркера `gui.png-atlas`, WM_CLOSE, проверка playtime/`exit_code`; `window_ctl.py close` для корректного закрытия.
14. Открытые play-сессии могли начислить время дважды или остаться навсегда после убийства лаунчера → guard в `finish_play_session` (начисление только открытой сессии) + `reconcile_orphaned_sessions_blocking()` при старте: закрывает по mtime лога запуска с `exit_code=NULL` и однократно начисляет время до этой точки.
15. `repair` фактически шёл быстрым путём → отдельный `repair_instance`/`instance repair`, кнопка в UI; понятный текст «Click Repair files.».
16. CAS доверял существующему блобу → пересчёт SHA-512 и замена повреждённого блоба; тест на порчу файла инстанса на месте.
17. Процесс мог «висеть» после выхода, если внучатый процесс держит пайпы → ограниченный 5-секундный дренаж пайпов + тест.
18. Краш-мод завершал job как успешный → ненулевой `exit_code` теперь ошибка job'а; подсказка о краш-репорте в логе; UI Crash reports.
19. CSP блокировал обложки с CDN Modrinth/CurseForge/Mojang → расширен `img-src` (скрипты по-прежнему только `'self'`); Tauri перехватывал HTML5 drag-and-drop → `dragDropEnabled: false`.
20. Settings → Integrations: ключи можно сохранять/проверять/очищать; клиенты пересобираются без перезапуска; env имеет приоритет; keyring для CurseForge, SQLite для публичного client id.
21. Убран отладочный зонд событий (`dev_events_ok`/`report_events_probe`) после того, как он подтвердил доставку `job://progress`; добавлены флаги WebView2 для снижения фоновой активности.
22. **Скин не менялся после входа в Microsoft-аккаунт.** Загрузка скина шла `PUT /minecraft/profile/skins`, а Mojang принимает только `POST` (multipart `variant` + `file`) и отвечает 405; список плащей запрашивался с несуществующего `GET /minecraft/profile/capes` вместо `GET /minecraft/profile`. Теперь: `POST` + `Accept: application/json`, список плащей и активный плащ из профиля, проверка активного скина/плаща в профиле из ответа каждой мутации (несовпадение → ошибка), UI отслеживает job и показывает «Uploading…» / «Applying…» / «Saving cape…» до реального завершения, убрана блокировка Apply при сбое WebGL-превью. Подтверждено wiremock-тестом, сквозным mock-сервером и реальным окном WebView2.

## 6. Итоговая сводка

| Что проверял | Команда / способ | Результат | Что исправил |
|---|---|---|---|
| Rust: формат, сборка, clippy, тесты | `cargo fmt --all -- --check`; `cargo check --workspace --all-targets`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace --all-targets` | PASS | См. §1–2 и §5 |
| Frontend: типы, линт, сборка, Vitest | `tsc --noEmit`; `eslint .`; `npm run build`; `node scripts\ui-test.mjs` | PASS (41 тест в 4 файлах) | `splitProps`, типы, обёртки пути |
| Скины/плащи: загрузка на аккаунт из UI и CLI | wiremock, строгий mock и stateful mock-сервер OAuth + release `verdant-ui.exe` (CDP) | PASS на mock-сервере: POST-загрузка, подтверждение профиля, смена/скрытие плаща, job-статус в UI; с личным аккаунтом Microsoft — см. §7 | PUT → POST, `GET /minecraft/profile` для плащей, проверка ответа, job-трекинг в UI |
| Fixture smoke: CLI + реальный JVM на fixture-клиенте, prepare, launch, скины, clone/export/import, bench | `powershell -File scripts\smoke.ps1` | PASS | PowerShell stderr, fallback логов |
| Live: 6 конфигураций Vanilla/Fabric/Quilt/Forge/NeoForge | `powershell -File scripts\live-smoke.ps1 -NoBuild -SkipInstall` | PASS, 6/6, exit 0, playtime записан | См. §3 и §5 |
| Live: Modrinth поиск/`.mrpack`, реальный UI Play + логи + WM_CLOSE + playtime/exit code, отказы без ключей, repair | `powershell -File scripts\live-e2e.ps1 -HomeDir <тестовый дом> -CdpPort 9226` | PASS, 11/11 | См. §3 и §5 |
| Live: краш-мод, Crash reports в UI, «Repair files» в UI | CDP + `verdant-live` дом + скриншоты | PASS | Ошибка job'а при ненулевом коде, repair-команда |
| Память/CPU GUI до и после | `scripts\perf.ps1 -Gui` (3 прогона) | private ~164 МБ, WS ~394 МБ, idle CPU 0–0.05% (7 процессов); цель ≤120 МБ не достигнута — доминирует WebView2 | Флаги WebView2, удаление dev-зонда |
| Секреты: env vs keyring/DB, маскирование, `set_setting` | wiremock, keyring-проба, UI-тесты | PASS | См. §3 |

## 7. Что осталось непроверенным (заблокировано личными данными)

- **Успешная загрузка скина/плаща в настоящий Mojang с личным аккаунтом
  Microsoft** — в окружении самопроверки нет доступа к личному аккаунту
  Microsoft с Java Edition. Исправление подтверждено: строгим mock-сервером,
  повторяющим контракт Mojang (до исправления — 405 на `PUT`, после — успешный
  `POST` с проверкой профиля), wiremock-тестом всего пути device-code →
  XBL/XSTS → MC login → skin/cape, и реальным окном WebView2 (release) с
  stateful mock-сервером (вход по коду → Apply → успешный статус → смена
  плаща → профиль на сервере обновился). Также проверены PKCE с реальным
  loopback, Device Code, `slow_down`, маппинг ошибок, сохранение/проверка/
  очистка client id в Settings, локальная библиотека скинов и 3D-рендерер на
  реальных PNG. Для подтверждения на своём аккаунте перезапустите лаунчер
  (сборка `L:\target\release\verdant-ui.exe`), войдите заново при необходимости,
  примените скин в Wardrobe и перезапустите Minecraft. Инструкция по
  регистрации приложения — в `README.md`.

Ограничения окружения (не связаны с личными данными):

- **Linux/macOS** — код кроссплатформенный (path guard, tar.gz для runtime,
  keyring features, `#[cfg(windows)]` для флагов WebView2), но собирался и
  запускался только Windows; память WebView2 на других ОС не измерялась.
- **MSVC toolchain** — недоступен без прав администратора; использован GNU
  тулчейн.
- **GPU-профилировщик WebGL** — не запускался; освобождение ресурсов проверено
  кодом (`dispose()`) и переключением вкладок без утечек контекста.

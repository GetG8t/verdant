<div align="center">
  <img src="docs/assets/icon.png" width="92" alt="Verdant Launcher" />
  <h1>Verdant Launcher</h1>
  <p><strong>Лёгкий лаунчер Minecraft: Rust-ядро, Tauri v2 и SolidJS — без Electron.</strong></p>

  <p>
    <a href="https://github.com/GetG8t/verdant/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/GetG8t/verdant?style=for-the-badge&color=63e28a&labelColor=0d1a13"></a>
    <img alt="License" src="https://img.shields.io/badge/license-MIT-63e28a?style=for-the-badge&labelColor=0d1a13">
    <img alt="Rust" src="https://img.shields.io/badge/Rust-1.85%2B-ea6b3c?style=for-the-badge&logo=rust&logoColor=white">
    <img alt="Tauri" src="https://img.shields.io/badge/Tauri-2-24c8db?style=for-the-badge&logo=tauri&logoColor=white">
    <img alt="SolidJS" src="https://img.shields.io/badge/SolidJS-1.9-446c9a?style=for-the-badge&logo=solid&logoColor=white">
  </p>
</div>

<p align="center"><a href="README.md">English version</a></p>

---

Verdant — быстрый и аккуратный лаунчер Minecraft с установкой модов, модпаков,
ресурспаков и шейдеров из Modrinth и CurseForge, запуском игры, собственным
гардеробом скинов и проверкой целостности файлов. Ядро и интерфейс работают
через Rust + Tauri, поэтому в простое Verdant занимает **≈102 МБ private memory**
и **≈0.1% одного ядра CPU**.

## Скачать

Готовые сборки для Windows x64 — в разделе [Releases](https://github.com/GetG8t/verdant/releases/latest):

| Файл | Для чего |
|---|---|
| `Verdant_0.3.0_x64-setup.exe` | Установщик (NSIS, русский и английский). Рекомендуется |
| `Verdant_0.3.0_x64_portable.zip` | Портативная сборка: распаковать и запустить `verdant-ui.exe` |

> **Microsoft-вход работает сразу после установки**: в сборку встроен публичный
> Nintendo Switch client ID (`00000000441cc96b`). На экране Accounts нажмите
> «Sign in with Microsoft» и пройдите Device Code. Microsoft покажет
> «Minecraft for Nintendo Switch» — это ожидаемо. Для браузерного входа можно
> указать собственный Azure Client ID в Settings → Integrations.

Требуется Windows 10/11 x64 с установленным WebView2 Runtime (в Windows 11 он уже есть).

## Производительность

Замер в простое на одной машине (Windows 11, 12 логических ядер, официальные
релизы, чистые профили, среднее за 15 секунд после 45 секунд прогрева):

![Verdant vs Modrinth App](docs/assets/performance.svg)

| Метрика | Verdant 0.1.0 | Modrinth App 0.25.1 | Разница |
|---|---:|---:|---:|
| Private memory | **102,1 МБ** | 833,2 МБ | **≈ 8,2× меньше** |
| Working set | **348,4 МБ** | 1601,8 МБ | **≈ 4,6× меньше** |
| Idle CPU | **0,10%** одного ядра | 16,28% | **≈ 160× меньше** |
| Процессов в дереве | **7** | 22 | **≈ 3,1× меньше** |

Подробная методика и сырые числа — в [docs/benchmarks.md](docs/benchmarks.md).

## Возможности

- **Библиотека инстансов**: Vanilla, Fabric, Quilt, Forge, NeoForge; выбор версии
  Minecraft и загрузчика, установка, repair, клонирование, импорт/экспорт, аватары.
- **Локальный контент и папка сборки**: моды, ресурспаки и шейдеры, добавленные
  вручную, видны в списке содержимого; кнопка Open folder открывает папку инстанса.
- **Смена версий**: переключение версий Modrinth и CurseForge прямо из списка
  установленного контента.
- **Каталог контента**: поиск и установка модов, модпаков, ресурспаков и шейдеров
  из Modrinth и CurseForge, зависимости, выбор версий, проверка конфликтов.
- **Запуск игры**: автоматическая загрузка Java (Adoptium), сборка classpath,
  вход Microsoft/Xbox, офлайн-профили, live-логи, краш-репорты, playtime.
- **Гардероб**: импорт скинов, 3D-превью на WebGL2, Classic/Slim, плащи, применение
  к аккаунту, цветные теги и поиск по ним, сортировка карточек перетаскиванием.
  PNG-файл скина можно просто перетащить в окно лаунчера.
- **Новогодние эффекты**: снег, гирлянды и ёлки с 31 декабря по 3 января, одноразовый
  салют с поздравлением в Новый год (запоминается по году) и переключатель в
  Settings, чтобы отключить оформление.
- **Скриншоты**: общая галерея и галерея инстанса, подписи с именем и временем,
  удаление файлов и миниатюр.
- **Обмен сборками**: экспорт инстанса в один `.zip` (настройки, моды, конфиги и
  мир) и импорт на другом компьютере — с нативными диалогами выбора файла.
- **Поиск по установленному**: фильтр модов, ресурспаков и шейдеров внутри
  инстанса по названию, файлу и версии.
- **Discord Rich Presence**: отображение запущенной сборки, версии Minecraft и
  загрузчика в Discord. Включено по умолчанию; Application ID можно заменить
  или отключить в Settings.
- **Автообновление**: проверка новых релизов GitHub при запуске и установка
  обновления из **Settings → Updates** с перезапуском лаунчера.
- **Импорт из других лаунчеров**: поиск сборок и скинов в Modrinth App, Prism Launcher,
  MultiMC, CurseForge, GDLauncher и официальном лаунчере Minecraft из разделов
  **Library** и **Skins**; исходные лаунчеры не изменяются.
- **Темы**: встроенные Forest, Ocean, Ember и Orchid, а также пользовательские темы
  из ZIP-архивов. Формат и пример описаны в [docs/THEMES.md](docs/THEMES.md).
- **Языки**: английский, русский, испанский и китайский (упрощённый) с автоматическим
  определением системного языка в **Settings → Language**.
- **Сообщить об ошибке**: форма в **Settings → Report a bug** с возможностью приложить
  последний лог (секреты скрываются).
- **Производительность**: фоновые новогодние эффекты оптимизированы, чтобы лаунчер
  оставался почти без нагрузки на CPU в простое без визуальных потерь.
- **Комфорт**: светлая/тёмная тема, Command Palette (`Ctrl+K`), фоновые задачи,
  drag-and-drop `.mrpack`, четыре языка интерфейса.

## Скриншоты

| Library | Browse |
|---|---|
| ![Library](docs/screenshots/library.png) | ![Browse](docs/screenshots/browse.png) |
| **Screenshots** | **Skins** |
| ![Screenshots](docs/screenshots/screenshots.png) | ![Skins](docs/screenshots/skins.png) |

---

## Структура

```text
Cargo.toml                 # Rust workspace
crates/
  core/                    # ошибки, пути, SQLite-воркер, задачи, HTTP+ETag, Downloader, CAS, архивы, path guard
  providers/               # Modrinth, CurseForge, Mojang, Fabric/Quilt meta, Adoptium/Java, Microsoft auth, skins, .mrpack
  instances/               # хранилище, сервис: prepare/launch/process/logs, установка контента, pack'и, импорт/экспорт
  ui/                      # Tauri v2: команды и события (job://progress, log://line, ...)
  cli/                     # `verdant` CLI, JSON-RPC мост, bench, fixture server
ui/                        # SolidJS + TypeScript + Vite; src/features/{library,browse,skins,accounts,settings,instance}
docs/                      # architecture.md, THEMES.md, modrinth-app-ideas.md, self-check.md
```

Подробнее: [docs/architecture.md](docs/architecture.md) и
[docs/modrinth-app-ideas.md](docs/modrinth-app-ideas.md).

## Требования

- Rust **stable ≥ 1.85** (использован 1.101).
- Node.js **≥ 20** и npm (Vite 7/Solid 1.9).
- Windows: WebView2 Runtime, C++ toolchain или GNU toolchain (см. ниже).
- Linux: `webkit2gtk-4.1`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf` (для Tauri v2).
- macOS: Xcode Command Line Tools.
- Java устанавливается автоматически (Adoptium) для запуска игры.

### Windows без Visual Studio

Tauri v2 официально поддерживает MSVC, но проект проверен и собирается с
**GNU toolchain**: `rustup default stable-x86_64-pc-windows-gnu` + MinGW-w64
(например, [winlibs](https://winlibs.com/)) в `PATH`. `WebView2Loader.dll` не
требуется: грузится системный WebView2. Если MSVC уже есть —
`rustup default stable-msvc` тоже работает.

> Если путь к проекту содержит `;` (как на машине, где он разрабатывался),
> npm предупреждает о недоступности `node_modules/.bin`, а Vite/Vitest падают
> на реальном пути к `index.html`; кроме того, `dlltool`/`windres` не любят
> такой путь в `TMP`. Поэтому `npm run build` и `npm test` в `ui/package.json`
> используют обёртки `scripts/ui-build.mjs` и `scripts/ui-test.mjs`: они
> копируют исходники во временный каталог без `;`, подключают `node_modules`
> junction-ссылкой и пишут результат обратно в `ui/dist`. Скрипты
> `scripts/check.ps1`, `smoke.ps1` и `perf.ps1` дополнительно создают
> `subst`-диск и чистый `TEMP`. На «нормальном» пути всё это безвредно.

## Сборка и запуск

```bash
# 1. Фронтенд
cd ui
npm install
npm run build        # typecheck + production build в ui/dist

# 2. Rust (из корня; target можно направить в короткий путь через CARGO_TARGET_DIR)
cargo build --release -p verdant-ui -p verdant-cli

# 3. Запуск
./target/release/verdant-ui[.exe]       # десктопное приложение
./target/release/verdant[.exe] --help   # headless CLI/RPC
```

Для разработки: `cd ui && npm run dev` (Vite на :1420), затем
`cargo run -p verdant-ui` с `devUrl` из `crates/ui/tauri.conf.json`. Установщик
не собирается (`bundle.active=false`): используется portable-бинарник.

### Быстрые действия в лаунчере

- **Library → New instance**: выберите Minecraft и совместимую версию Fabric,
  Quilt, Forge или NeoForge из списков с поиском. Для предварительных сборок
  Minecraft включите **Show snapshots**. **Create & install** сразу запускает загрузку.
- **Browse → Modpacks → Install**: Verdant скачает сборку из Modrinth или CurseForge
  и создаст отдельный инстанс с Minecraft и загрузчиком из манифеста пакета.
  Для конкретной версии откройте **Details**. По окончании нажмите **Open instance**.
  CurseForge требует API-ключ; если автор запретил автоматическую загрузку, Verdant покажет ссылку и инструкцию.
- **Browse → Preview**: клик по строке мода, модпака, ресурспака или шейдера
  открывает карточку проекта с кратким описанием, галереей изображений и выбором версии.
- **Background jobs**: стрелка сворачивает панель и во время установки.
  **Clear finished** убирает завершённые записи, не прерывая активные задачи.

### Сборка релиза на Windows с GNU

Tauri включает dev-режим (`devUrl`) до тех пор, пока у крейта `tauri` нет
feature `custom-protocol`. В `crates/ui/Cargo.toml` она включена, поэтому
обычный `cargo build --release -p verdant-ui` встраивает `ui/dist` и не требует
Vite dev-сервера. Для Tauri CLI используйте `pnpm tauri build` как обычно.

```powershell
$env:CARGO_TARGET_DIR = 'C:\v-target'
$env:TEMP = 'C:\v-tmp'; $env:TMP = $env:TEMP
cargo build --release -p verdant-ui -p verdant-cli
```

### Скрипты самопроверки

```powershell
powershell -File scripts\check.ps1                 # fmt, check, clippy, тесты, UI typecheck/build/test/lint
powershell -File scripts\check.ps1 -WithSmoke      # + сквозной fixture smoke (нужен JDK 21+)
powershell -File scripts\smoke.ps1                 # только вертикальный срез на fixture-сервере
powershell -File scripts\perf.ps1                  # CLI bench: RSS и пропускная способность
powershell -File scripts\perf.ps1 -Gui             # + RSS/CPU дерева процессов GUI в простое
powershell -File scripts\live-e2e.ps1 -HomeDir <dir>  # живые Modrinth/CurseForge/UI + реальный запуск Fabric и repair
powershell -File scripts\live-smoke.ps1 -NoBuild      # живая матрица запусков Vanilla/Fabric/Quilt/Forge/NeoForge
```

`live-e2e.ps1` работает с настоящими сервисами (Modrinth API, CDN, Mojang) и
реальным окном `verdant-ui.exe`: поиск и установка `.mrpack`, отказ CurseForge
без ключа, сообщения проверки ключей, Play → ожидание окна Minecraft с
титульным экраном → корректное закрытие (WM_CLOSE) → проверка playtime и
`exit_code=0`, затем удаление client jar → `instance repair` → восстановление.
Если порт отладки WebView2 `9222` недоступен, задайте `-CdpPort 9226`.
Если в окружении (или в Settings) есть ключ CurseForge или Microsoft Client ID,
скрипт проверяет соответствующую настройку через Tauri. Реальный поиск и установка
JEI с зависимостями из CurseForge отдельно проверены через CLI.
`live-smoke.ps1` прогоняет 6 живых конфигураций (Vanilla 1.21.1 и 26.4.1,
Fabric, Quilt, Forge, NeoForge) и сохраняет скриншоты и `artifacts/live/live-summary.json`.

Для отладки реального WebView можно запустить `verdant-ui.exe` с
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` и
использовать `scripts/cdp_eval.py`, `cdp_console.py`, `cdp_shot.py` (нужен
`pip install websocket-client`).

## Настройка

Все настройки — переменные окружения или `VERDANT_HOME`; секретов в коде нет.
Ключи интеграций можно задать и в UI: **Settings → Integrations** — сохранить,
проверить соединение и очистить. Приоритет у переменной окружения: если она
задана, сохранённое в UI значение игнорируется (поле показывает источник).
В логах ключи и токены не появляются.

| Переменная | Назначение |
|---|---|
| `VERDANT_HOME` | Каталог данных лаунчера (по умолчанию `%LOCALAPPDATA%\Verdant\Verdant Launcher` / `~/.local/share/verdant-launcher` / `~/Library/Application Support/dev.Verdant.Verdant Launcher`) |
| `CURSEFORGE_API_KEY` (или `CF_API_KEY`) | Ключ CurseForge API (переменная важнее сохранённого в UI). Без ключа каталог CurseForge показывает «Key missing», остальное работает; для сборок с запретом сторонней загрузки UI всё равно предлагает ручную загрузку |
| `CURSEFORGE_BASE_URL` | Альтернативный прокси/база CurseForge API (по умолчанию `https://api.curseforge.com/v1`) |
| `VERDANT_MS_CLIENT_ID` | Свой Client ID публичного Azure-приложения для входа Microsoft/Xbox (переменная важнее сохранённого в UI и встроенного Nintendo Switch ID) |
| `VERDANT_MODRINTH_BASE_URL`, `VERDANT_MOJANG_MANIFEST_URL`, `VERDANT_FABRIC_META_URL`, `VERDANT_QUILT_META_URL`, `VERDANT_RESOURCES_BASE_URL`, `VERDANT_ADOPTIUM_BASE_URL`, `VERDANT_SKIN_API_BASE_URL` | Переопределения базовых URL (используются в тестах и корпоративных прокси) |
| `RUST_LOG` | Уровень логов Rust (по умолчанию `warn`) |

### CurseForge API key

1. Откройте <https://console.curseforge.com> → **API Keys** → создайте ключ.
2. **Settings → Integrations → CurseForge API key** → вставьте ключ → **Save key**.
   Кнопка **Test connection** проверяет ключ (поле можно оставить пустым, чтобы
   проверить уже сохранённый ключ), **Clear** удаляет его.
3. Ключ хранится не в SQLite, а в ОС keyring: сервис `dev.verdant.launcher`,
   запись `integration.curseforge_api_key` (в Windows Credential Manager —
   target `integration.curseforge_api_key.dev.verdant.launcher`).

Альтернатива — переменная `CURSEFORGE_API_KEY` / `CF_API_KEY` (она имеет
приоритет и в keyring не копируется).

### Microsoft / Xbox (Azure App Registration)

В релизной сборке Verdant уже активен встроенный публичный Nintendo Switch client ID (`00000000441cc96b`), поэтому вход Microsoft работает сразу после установки через Device Code. Microsoft показывает «Minecraft for Nintendo Switch» — это нормально. Для браузерного входа (Authorization Code + PKCE) зарегистрируйте собственное публичное приложение Entra ID; client secret не нужен.

1. <https://portal.azure.com> → **Microsoft Entra ID** → **App registrations**
   → **New registration**. Supported account types:
   «Accounts in any organizational directory and personal Microsoft accounts».
2. **Authentication** → **Add a platform** → **Mobile and desktop applications** → добавьте `http://localhost` для браузерного входа. Verdant слушает только `127.0.0.1` на свободном порту. Для входа по коду включите **Allow public client flows** = **Yes**.
3. Скопируйте **Application (client) ID** (публичный GUID).
4. **Settings → Integrations → Azure application (client) ID** → вставьте →
   **Save client id** → **Test with Microsoft** (запрашивает device code и
   проверяет, что приложение принимает поток; вход не выполняется).
5. **Accounts → Sign in with Microsoft → Continue in your browser** открывает системный браузер (Authorization Code + PKCE S256). **Use a one-time code** показывает код для страницы Microsoft; redirect URI в этом режиме не нужен. В обоих случаях войдите аккаунтом с Minecraft: Java Edition.

Встроенный Nintendo Switch Client ID поддерживает только Device Code через legacy Live Connect со scope `service::user.auth.xboxlive.com::MBI_SSL`. Его можно переопределить собственным Entra Client ID в Settings или переменной `VERDANT_MS_CLIENT_ID`; после очистки сохранённого ID лаунчер возвращается к встроенному варианту.

После входа скин и плащ меняются в **Wardrobe**: **Apply to account** загружает PNG через `POST /minecraft/profile/skins` (multipart `variant` + `file`) и показывает результат только после подтверждения от Mojang (активный скин должен появиться в профиле из ответа). Список плащей берётся из `GET /minecraft/profile`, сохранение — `PUT/DELETE /minecraft/profile/capes/active`. Уже запущенную игру нужно перезапустить, чтобы увидеть новый скин.

В гардеробе скины можно переименовывать, у каждой карточки есть превью головы, а переключатель **Classic/Slim** сохраняет выбранную модель для скина. Кнопка **Run** включает анимацию бега в 3D-превью; автоповорот отключён.

Client ID — публичный идентификатор, он хранится в таблице `settings` SQLite
(ключ `microsoft_client_id`). Refresh-токен Microsoft, access-токены и ключ
CurseForge в SQLite не попадают: refresh-токен — только в ОС keyring (Windows
Credential Manager / macOS Keychain / Secret Service). Универсальная команда
`set_setting` отклоняет запись credential-ключей (`integration.*`,
`microsoft_client_id`).

## CLI (headless)

Интерфейс для сценариев и самопроверки — те же `LauncherService`, что у UI.

```text
verdant info                              # путь данных, версия, статус провайдеров
verdant instance create --name "My pack" --mc-version 1.21.1 --loader fabric --loader-version 0.16.10
verdant instance list | show <id>
verdant account add-offline --username Steve
verdant instance add-content <id> --project sodium --kind mod
verdant instance add-content <id> --pack C:\path\to\pack.mrpack
verdant instance add-content <id> --project 238222 --file-id 5555555 --provider curseforge
verdant prepare <id>                      # скачать/проверить библиотеки и ассеты без запуска
verdant instance install <id>             # то же, что prepare, для готового инстанса
verdant instance repair <id>              # принудительная перепроверка хешей всех файлов и докачка/починка
verdant instance launch <id>              # запуск с потоком логов; --cancel-after <сек>
verdant instance logs <id> --tail 200
verdant instance list-content <id> | set-content-enabled <cid> --enabled false | remove-content <cid>
verdant instance switch-content <cid> <version-id> | update-content <cid>
verdant instance clone <id> | export <id> --out backup.zip | import --zip backup.zip | delete <id>
verdant skin list | import --path skin.png --name "My skin" [--variant slim] | export <id> | apply <id>
verdant skin capes list | set <cape-id> | hide
verdant browse search --provider modrinth --query sodium --mc-version 1.21.1 --loader fabric
verdant content search --provider curseforge --query jei
verdant account microsoft-login [--method auto|browser|device] [--no-browser] [--wait]
verdant bench --rounds 3 --size-mb 16     # RSS до/после + пропускная способность распаковки/хеширования
verdant rpc                                # JSON-lines RPC на stdin/stdout
```

`verdant dev fixture-server --port 18765` поднимает локальный сервер с
детерминированным «фейковым Minecraft 1.21.1 + Fabric» — для офлайн-демо без
реальных сервисов. Переменные для подключения: `VERDANT_MOJANG_MANIFEST_URL`,
`VERDANT_FABRIC_META_URL`, `VERDANT_RESOURCES_BASE_URL`,
`VERDANT_MODRINTH_BASE_URL`. Если указать `VERDANT_FIXTURE_CLIENT_JAR` на jar,
собранный из `crates/cli/fixtures/Main.java`, лаунчер запустит настоящий процесс
`java` с реальной командной строкой.

## Архитектурные компромиссы

- **Tauri + WebView, а не нативный GUI.** Основную память в простое потребляет
  WebView2 (Chromium), а не Rust. Это цена плавного UI и точной эстетики; Rust
  держится в ~15–30 МБ RSS, а всё дерево WebView2 — ~164 МБ private / ~394 МБ
  working set (см. `docs/self-check.md`). Фоновые сервисы WebView2 отключены
  флагами (`--disable-background-networking`, `--disable-component-update`,
  `--disable-sync`, `--disable-domain-reliability`,
  `--disable-client-side-phishing-detection`, `--no-first-run`, урезанные
  disk/media-кэши) с сохранением `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`
  (через него передаётся `--remote-debugging-port`). Вариант B (Slint/Iced) дал
  бы меньше памяти, но резко увеличил бы стоимость 3D-превью, анимаций и
  доступности.
- **Ремонт вместо «переустановить с нуля».** Маркер готовности (`ready.json`) и
  существование файлов дают быстрый путь без сети; кнопка **Repair files**
  (`instance repair` / `repair_instance`) игнорирует маркер и перепроверяет
  SHA-1/SHA-512 каждого файла, докачивая отсутствующие и перезаписывая
  повреждённые. CAS-блоб перед повторным использованием проверяется по
  SHA-512: если файл инстанса был повреждён на месте (hardlink), блоб
  заменяется, а не раздаётся дальше.
- **Надёжное завершение сессии.** `play_sessions` закрывается только если
  сессия ещё открыта (время начисляется ровно один раз). При старте лаунчер
  закрывает «осиротевшие» сессии (лаунчер убили), беря mtime лога запуска в
  пределах `[started_at, now]`, с `exit_code = NULL`, и засчитывает время до
  этой точки. Вывод процесса засчитывается, даже если внучатый процесс держит
  stdout/stderr-пайпы (ожидание ограничено 5 секундами).
- **Solid без тяжёлых библиотек.** Нет virtual DOM, UI-китов, анимационных
  библиотек и Three.js; виртуализация, тосты, модалки, контекстные меню — свои.
- **SQLite через один поток.** Проще и предсказуемее пула; все операции быстрые.
- **CAS + hardlink для неизменяемых артефактов.** Файлы, которые может менять
  игрок (конфиги, сохранения), остаются обычными файлами инстанса.
- **Forge/NeoForge через официальный headless installer.** Надёжнее ручной
  реализации сотен процессоров установки; installer запускается в изолированной
  папке инстанса под воркером, отмена убивает процесс.
- **CurseForge manual downloads — первоклассный сценарий.** Файлы с запретом
  сторонней загрузки не скачиваются в обход правил; UI показывает ссылку и
  инструкцию, остальная сборка ставится.
- **Microsoft OAuth.** Браузерный вход использует PKCE и временный loopback; CLI ждёт его завершения. `--method device --wait` выполняет вход по коду, без `--wait` команда только запрашивает код.
- **Скины и плащи — только подтверждённые операции.** Загрузка скина идёт `POST /minecraft/profile/skins` (Mojang отклоняет `PUT` с 405), активный скин и плащ проверяются в профиле из ответа. Применение выполняется фоновым job'ом: кнопка в UI ждёт реального ответа сервиса, ошибка не маскируется оптимистичным тостом, а сбой WebGL-превью не блокирует загрузку на аккаунт.
- **Кольцевой буфер логов 5000 строк** на инстанс вместо неограниченного роста.

## Скриншоты

Сняты из реального Tauri-окна (WebView2) с живым бэкендом через
`scripts/cdp_shot.py`:

| Library | Wardrobe (WebGL2, реальный PNG-скин) |
|---|---|
| ![Library](docs/screenshots/library.png) | ![Wardrobe](docs/screenshots/wardrobe.png) |

| Logs: запущенный Fabric 1.21.1 | Browse: живой поиск Modrinth |
|---|---|
| ![Logs](docs/screenshots/logs.png) | ![Browse](docs/screenshots/browse.png) |

| Settings → Integrations | Crash reports |
|---|---|
| ![Settings](docs/screenshots/settings.png) | ![Crash reports](docs/screenshots/crash-reports.png) |

| Health banner → Repair files |
|---|
| ![Repair](docs/screenshots/repair.png) |

## Самопроверка

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cd ui && npm run typecheck && npm run build && npm test && npm run lint
```

Результаты, замеры и известные ограничения — в [docs/self-check.md](docs/self-check.md).

## Лицензия

MIT. См. [LICENSE](LICENSE).

<div align="center">
  <img src="docs/assets/icon.png" width="92" alt="Verdant Launcher" />
  <h1>Verdant Launcher</h1>
  <p><strong>A lightweight Minecraft launcher with a Rust core, Tauri v2, and SolidJS — no Electron.</strong></p>

  <p>
    <a href="https://github.com/GetG8t/verdant/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/GetG8t/verdant?style=for-the-badge&color=63e28a&labelColor=0d1a13"></a>
    <img alt="License" src="https://img.shields.io/badge/license-MIT-63e28a?style=for-the-badge&labelColor=0d1a13">
    <img alt="Rust" src="https://img.shields.io/badge/Rust-1.85%2B-ea6b3c?style=for-the-badge&logo=rust&logoColor=white">
    <img alt="Tauri" src="https://img.shields.io/badge/Tauri-2-24c8db?style=for-the-badge&logo=tauri&logoColor=white">
    <img alt="SolidJS" src="https://img.shields.io/badge/SolidJS-1.9-446c9a?style=for-the-badge&logo=solid&logoColor=white">
  </p>
</div>

<p align="center"><a href="README.ru.md">Русская версия</a></p>

---

Verdant is a fast, carefully crafted Minecraft launcher for installing mods, modpacks,
resource packs, and shaders from Modrinth and CurseForge, launching the game, managing a
local skin wardrobe, and verifying file integrity. Its core and interface run on Rust +
Tauri, so at idle Verdant uses **≈102 MB private memory** and **≈0.1% of one CPU core**.

## Download

Windows x64 builds are available in [Releases](https://github.com/GetG8t/verdant/releases/latest):

| File | Description |
|---|---|
| `Verdant_0.3.0_x64-setup.exe` | Installer (NSIS, English and Russian). Recommended |
| `Verdant_0.3.0_x64_portable.zip` | Portable build: extract and run `verdant-ui.exe` |

> **Microsoft sign-in works right after installation**: the build includes a public
> Nintendo Switch client ID (`00000000441cc96b`). On the Accounts screen, click
> "Sign in with Microsoft" and complete Device Code sign-in. Microsoft will show
> "Minecraft for Nintendo Switch" — this is expected. For browser sign-in, you can
> provide your own Azure Client ID in Settings → Integrations.

Requires Windows 10/11 x64 with WebView2 Runtime (included in Windows 11).

## Performance

Idle measurement on one machine (Windows 11, 12 logical cores, official releases,
clean profiles, 15-second average after a 45-second warm-up):

![Verdant vs Modrinth App](docs/assets/performance.svg)

| Metric | Verdant 0.1.0 | Modrinth App 0.25.1 | Difference |
|---|---:|---:|---:|
| Private memory | **102.1 MB** | 833.2 MB | **≈ 8.2× less** |
| Working set | **348.4 MB** | 1601.8 MB | **≈ 4.6× less** |
| Idle CPU | **0.10%** of one core | 16.28% | **≈ 160× less** |
| Processes in tree | **7** | 22 | **≈ 3.1× less** |

Methodology and raw numbers: [docs/benchmarks.md](docs/benchmarks.md).

## Features

- **Instance library**: Vanilla, Fabric, Quilt, Forge, and NeoForge; choose a
  Minecraft version and loader, install, repair, clone, import/export, and set avatars.
- **Local content and instance folder**: mods, resource packs, and shaders added
  manually are shown in the content list; the Open folder button opens the instance folder.
- **Version switching**: switch Modrinth and CurseForge content versions directly from
  the installed content list.
- **Content catalog**: search and install mods, modpacks, resource packs, and shaders
  from Modrinth and CurseForge, with dependencies, version selection, and conflict checks.
- **Game launching**: automatic Java download (Adoptium), classpath construction,
  Microsoft/Xbox sign-in, offline profiles, live logs, crash reports, and playtime.
- **Wardrobe**: skin import, WebGL2 3D preview, Classic/Slim models, capes, applying to
  an account, colored tags with tag search, and drag-to-reorder cards. You can also drop
  a skin `.png` directly into the launcher window.
- **Screenshots**: a shared gallery and per-instance galleries, captions with name and
  timestamp, and file/thumbnail deletion.
- **Instance sharing**: export an instance as a single `.zip` (settings, mods, configs,
  and worlds) and import it on another computer using native file dialogs.
- **Installed-content search**: filter mods, resource packs, and shaders inside an
  instance by name, filename, and version.
- **Discord Rich Presence**: show the running instance, Minecraft version, and loader in
  Discord. Enabled by default; the Application ID can be replaced or disabled in Settings.
- **Automatic updates**: check GitHub Releases for a new launcher version at startup and
  install updates from **Settings → Updates**, which restarts the launcher.
- **New Year effects**: snow, garlands, and trees from December 31 through January 3, a
  once-per-year fireworks greeting synced to a soundtrack, and a Settings toggle to
  disable seasonal effects.
- **Import from other launchers**: scan Modrinth App, Prism Launcher, MultiMC,
  CurseForge, GDLauncher, and the official Minecraft Launcher from **Library** and
  **Skins**, then import selected instances or skins without touching the original launcher.
- **Themes**: built-in Forest, Ocean, Ember, and Orchid palettes plus installable custom
  ZIP themes. See [docs/THEMES.md](docs/THEMES.md) for the theme format and an example.
- **Languages**: English, Russian, Spanish, and Simplified Chinese, with automatic system
  language detection in **Settings → Language**.
- **Report a bug**: send a problem description from **Settings → Report a bug**, optionally
  attaching the latest launcher or instance log with secrets redacted.
- **Performance**: ambient New Year effects and idle work were optimized so the launcher
  stays near 0% CPU at rest without changing how the seasonal scene looks.
- **Quality of life**: light/dark themes, Command Palette (`Ctrl+K`), background jobs,
  `.mrpack` drag-and-drop, and four interface languages.

## Screenshots

| Library | Browse |
|---|---|
| ![Library](docs/screenshots/library.png) | ![Browse](docs/screenshots/browse.png) |
| **Screenshots** | **Skins** |
| ![Screenshots](docs/screenshots/screenshots.png) | ![Skins](docs/screenshots/skins.png) |

---

## Project layout

```text
Cargo.toml                 # Rust workspace
crates/
  core/                    # errors, paths, SQLite worker, jobs, HTTP+ETag, Downloader, CAS, archives, path guard
  providers/               # Modrinth, CurseForge, Mojang, Fabric/Quilt meta, Adoptium/Java, Microsoft auth, skins, .mrpack
  instances/               # storage, service: prepare/launch/process/logs, content install, packs, import/export
  ui/                      # Tauri v2: commands and events (job://progress, log://line, ...)
  cli/                     # `verdant` CLI, JSON-RPC bridge, bench, fixture server
ui/                        # SolidJS + TypeScript + Vite; src/features/{library,browse,skins,accounts,settings,instance}
docs/                      # architecture.md, THEMES.md, modrinth-app-ideas.md, self-check.md
```

More details: [docs/architecture.md](docs/architecture.md) and
[docs/modrinth-app-ideas.md](docs/modrinth-app-ideas.md).

## Requirements

- Rust **stable ≥ 1.85** (built with 1.101).
- Node.js **≥ 20** and npm (Vite 7 / Solid 1.9).
- Windows: WebView2 Runtime and a C++ or GNU toolchain (see below).
- Linux: `webkit2gtk-4.1`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf` (for Tauri v2).
- macOS: Xcode Command Line Tools.
- Java is installed automatically (Adoptium) when launching the game.

### Windows without Visual Studio

Tauri v2 officially supports MSVC, but this project has been tested and builds with the
**GNU toolchain**: `rustup default stable-x86_64-pc-windows-gnu` plus MinGW-w64
(for example, [winlibs](https://winlibs.com/)) on `PATH`. `WebView2Loader.dll` is not
required because the system WebView2 is loaded. If MSVC is already installed,
`rustup default stable-msvc` works too.

> If the project path contains `;` (as on the machine it was developed on),
> npm warns that `node_modules/.bin` is unavailable, Vite/Vitest fail on the real
> `index.html` path, and `dlltool`/`windres` dislike such paths in `TMP`. That is why
> `npm run build` and `npm test` in `ui/package.json` use wrappers
> `scripts/ui-build.mjs` and `scripts/ui-test.mjs`: they copy sources into a temporary
> directory without `;`, link `node_modules` with a junction, and write the result back
> to `ui/dist`. `scripts/check.ps1`, `smoke.ps1`, and `perf.ps1` additionally create a
> `subst` drive and a clean `TEMP`. Everything is harmless on a "normal" path.

## Build and run

```bash
# 1. Frontend
cd ui
npm install
npm run build        # typecheck + production build into ui/dist

# 2. Rust (from the repository root; target can be redirected with CARGO_TARGET_DIR)
cargo build --release -p verdant-ui -p verdant-cli

# 3. Run
./target/release/verdant-ui[.exe]       # desktop app
./target/release/verdant[.exe] --help   # headless CLI/RPC
```

For development: `cd ui && npm run dev` (Vite on :1420), then
`cargo run -p verdant-ui` with `devUrl` from `crates/ui/tauri.conf.json`. The current
configuration does not produce an installer build by default; use the portable binary.

### Quick actions in the launcher

- **Library → New instance**: pick Minecraft and a compatible Fabric, Quilt, Forge, or
  NeoForge version from searchable lists. Enable **Show snapshots** for Minecraft
  preview builds. **Create & install** starts downloading immediately.
- **Browse → Modpacks → Install**: Verdant downloads the pack from Modrinth or
  CurseForge and creates a separate instance with the Minecraft version and loader from
  the pack manifest. Open **Details** for a specific version. When finished, click
  **Open instance**. CurseForge requires an API key; if the author disallows automatic
  downloads, Verdant shows a link and instructions.
- **Browse → Preview**: clicking a mod, modpack, resource pack, or shader row opens a
  project card with a short description, image gallery, and version selection.
- **Background jobs**: the arrow collapses the panel even during installation.
  **Clear finished** removes completed jobs without interrupting active tasks.

### Windows release build with GNU

Tauri stays in dev mode (`devUrl`) until the `tauri` crate has the `custom-protocol`
feature. It is enabled in `crates/ui/Cargo.toml`, so a regular
`cargo build --release -p verdant-ui` embeds `ui/dist` and does not need a Vite dev
server. For the Tauri CLI, use `pnpm tauri build` as usual.

```powershell
$env:CARGO_TARGET_DIR = 'C:\v-target'
$env:TEMP = 'C:\v-tmp'; $env:TMP = $env:TEMP
cargo build --release -p verdant-ui -p verdant-cli
```

### Self-check scripts

```powershell
powershell -File scripts\check.ps1                 # fmt, check, clippy, tests, UI typecheck/build/test/lint
powershell -File scripts\check.ps1 -WithSmoke      # + end-to-end fixture smoke (requires JDK 21+)
powershell -File scripts\smoke.ps1                 # fixture-server vertical slice only
powershell -File scripts\perf.ps1                  # CLI bench: RSS and throughput
powershell -File scripts\perf.ps1 -Gui             # + idle GUI process-tree RSS/CPU
powershell -File scripts\live-e2e.ps1 -HomeDir <dir>  # live Modrinth/CurseForge/UI + real Fabric launch and repair
powershell -File scripts\live-smoke.ps1 -NoBuild      # live launch matrix for Vanilla/Fabric/Quilt/Forge/NeoForge
```

`live-e2e.ps1` exercises real services (Modrinth API, CDN, Mojang) and a real
`verdant-ui.exe` window: search and install `.mrpack`, CurseForge denial without a key,
key-check messages, Play → wait for the Minecraft window with the title screen → clean
close (WM_CLOSE) → verify playtime and `exit_code=0`, then delete the client jar →
`instance repair` → recovery. If WebView2 debugging port `9222` is unavailable, pass
`-CdpPort 9226`. If the environment (or Settings) contains a CurseForge key or Microsoft
Client ID, the script checks the corresponding setting through Tauri. Real search and
installation of JEI with dependencies from CurseForge has also been verified separately
through the CLI. `live-smoke.ps1` runs six live configurations (Vanilla 1.21.1 and
26.4.1, Fabric, Quilt, Forge, NeoForge) and saves screenshots plus
`artifacts/live/live-summary.json`.

To debug the real WebView, start `verdant-ui.exe` with
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` and use
`scripts/cdp_eval.py`, `cdp_console.py`, and `cdp_shot.py` (requires
`pip install websocket-client`).

## Configuration

All configuration is via environment variables or `VERDANT_HOME`; there are no secrets in
the code. Integration credentials can also be managed in the UI: **Settings →
Integrations** stores, tests, and clears them. Environment variables take precedence: if
one is set, the value saved in the UI is ignored (the field shows its source). Keys and
tokens never appear in logs.

| Variable | Purpose |
|---|---|
| `VERDANT_HOME` | Launcher data directory (default: `%LOCALAPPDATA%\Verdant\Verdant Launcher` / `~/.local/share/verdant-launcher` / `~/Library/Application Support/dev.Verdant.Verdant Launcher`) |
| `CURSEFORGE_API_KEY` (or `CF_API_KEY`) | CurseForge API key (environment takes precedence over the UI). Without a key, the CurseForge catalog shows "Key missing"; everything else still works. For packs that disallow third-party downloads, the UI still offers manual download |
| `CURSEFORGE_BASE_URL` | Alternative CurseForge API proxy/base URL (default `https://api.curseforge.com/v1`) |
| `VERDANT_MS_CLIENT_ID` | Custom public Azure application Client ID for Microsoft/Xbox sign-in (takes precedence over the UI value and the built-in Nintendo Switch ID) |
| `VERDANT_MODRINTH_BASE_URL`, `VERDANT_MOJANG_MANIFEST_URL`, `VERDANT_FABRIC_META_URL`, `VERDANT_QUILT_META_URL`, `VERDANT_RESOURCES_BASE_URL`, `VERDANT_ADOPTIUM_BASE_URL`, `VERDANT_SKIN_API_BASE_URL` | Base URL overrides (used by tests and corporate proxies) |
| `RUST_LOG` | Rust log level (default `warn`) |

### CurseForge API key

1. Open <https://console.curseforge.com> → **API Keys** → create a key.
2. **Settings → Integrations → CurseForge API key** → paste the key → **Save key**.
   The **Test connection** button validates the key (leave the field empty to test the
   already saved key); **Clear** removes it.
3. The key is stored in the OS keyring rather than SQLite: service
   `dev.verdant.launcher`, entry `integration.curseforge_api_key` (in Windows Credential
   Manager the target is `integration.curseforge_api_key.dev.verdant.launcher`).

Alternatively, use `CURSEFORGE_API_KEY` / `CF_API_KEY` (it takes precedence and is not
copied to the keyring).

### Microsoft / Xbox (Azure App Registration)

The release build already has a public Nintendo Switch client ID enabled
(`00000000441cc96b`), so Microsoft sign-in works right after installation through Device
Code. Microsoft displays "Minecraft for Nintendo Switch" — this is normal. For browser
sign-in (Authorization Code + PKCE), register your own Entra ID public application; no
client secret is needed.

1. <https://portal.azure.com> → **Microsoft Entra ID** → **App registrations** →
   **New registration**. Supported account types: "Accounts in any organizational
   directory and personal Microsoft accounts".
2. **Authentication** → **Add a platform** → **Mobile and desktop applications** → add
   `http://localhost` for browser sign-in. Verdant listens only on `127.0.0.1` using a
   free port. For device-code sign-in, set **Allow public client flows** = **Yes**.
3. Copy the **Application (client) ID** (a public GUID).
4. **Settings → Integrations → Azure application (client) ID** → paste it →
   **Save client id** → **Test with Microsoft** (requests a device code and verifies
   that the application accepts the flow; it does not sign in).
5. **Accounts → Sign in with Microsoft → Continue in your browser** opens the system
   browser (Authorization Code + PKCE S256). **Use a one-time code** shows a code for
   the Microsoft page; this mode does not need a redirect URI. In either case, sign in
   with an account that owns Minecraft: Java Edition.

The built-in Nintendo Switch Client ID supports only Device Code through legacy Live
Connect with the `service::user.auth.xboxlive.com::MBI_SSL` scope. You can override it
with your own Entra Client ID in Settings or via `VERDANT_MS_CLIENT_ID`; clearing the
saved ID returns the launcher to the built-in option.

After signing in, change your skin and cape in **Wardrobe**: **Apply to account** uploads
the PNG via `POST /minecraft/profile/skins` (multipart `variant` + `file`) and reports
success only after Mojang confirms it (the active skin must appear in the response
profile). The cape list comes from `GET /minecraft/profile`, and saving uses
`PUT/DELETE /minecraft/profile/capes/active`. Restart an already running game to see the
new skin.

In the wardrobe, skins can be renamed, each card has a head preview, and the
**Classic/Slim** switch saves the selected model for that skin. The **Run** button plays
a walking animation in the 3D preview; auto-rotation is disabled.

The Client ID is a public identifier stored in the SQLite `settings` table (key
`microsoft_client_id`). Microsoft refresh tokens, access tokens, and the CurseForge key
never go into SQLite: the refresh token is stored only in the OS keyring (Windows
Credential Manager / macOS Keychain / Secret Service). The generic `set_setting` command
rejects credential keys (`integration.*`, `microsoft_client_id`).

## CLI (headless)

The scripting and self-check interface uses the same `LauncherService` as the UI.

```text
verdant info                              # data path, version, provider status
verdant instance create --name "My pack" --mc-version 1.21.1 --loader fabric --loader-version 0.16.10
verdant instance list | show <id>
verdant account add-offline --username Steve
verdant instance add-content <id> --project sodium --kind mod
verdant instance add-content <id> --pack C:\path\to\pack.mrpack
verdant instance add-content <id> --project 238222 --file-id 5555555 --provider curseforge
verdant prepare <id>                      # download/verify libraries and assets without launching
verdant instance install <id>             # same as prepare for an existing instance
verdant instance repair <id>              # force re-check all file hashes and re-download/repair
verdant instance launch <id>              # launch with log streaming; --cancel-after <sec>
verdant instance logs <id> --tail 200
verdant instance list-content <id> | set-content-enabled <cid> --enabled false | remove-content <cid>
verdant instance switch-content <cid> <version-id> | update-content <cid>
verdant instance clone <id> | export <id> --out backup.zip | import --zip backup.zip | delete <id>
verdant skin list | import --path skin.png --name "My skin" [--variant slim] | export <id> | apply <id>
verdant skin capes list | set <cape-id> | hide
verdant browse search --provider modrinth --query sodium --mc-version 1.21.1 --loader fabric
verdant content search --provider curseforge --query jei
verdant account microsoft-login [--method auto|browser|device] [--no-browser] [--wait]
verdant bench --rounds 3 --size-mb 16     # RSS before/after and unpack/hash throughput
verdant rpc                                # JSON-lines RPC over stdin/stdout
```

`verdant dev fixture-server --port 18765` starts a local server with a deterministic
"fake Minecraft 1.21.1 + Fabric" setup for offline demos without real services.
Connection variables: `VERDANT_MOJANG_MANIFEST_URL`, `VERDANT_FABRIC_META_URL`,
`VERDANT_RESOURCES_BASE_URL`, and `VERDANT_MODRINTH_BASE_URL`. If
`VERDANT_FIXTURE_CLIENT_JAR` points to a jar built from
`crates/cli/fixtures/Main.java`, the launcher starts a real `java` process with a real
command line.

## Architecture trade-offs

- **Tauri + WebView rather than a native GUI.** Most idle memory is used by WebView2
  (Chromium), not Rust. That is the cost of a smooth UI and precise visuals; Rust stays
  around ~15–30 MB RSS, while the entire WebView2 tree is ~164 MB private / ~394 MB
  working set (see `docs/self-check.md`). Background WebView2 services are disabled with
  flags (`--disable-background-networking`, `--disable-component-update`, `--disable-sync`,
  `--disable-domain-reliability`, `--disable-client-side-phishing-detection`,
  `--no-first-run`, reduced disk/media caches) while preserving
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` (used to pass `--remote-debugging-port`).
  Option B (Slint/Iced) would use less memory but make 3D previews, animations, and
  accessibility much harder.
- **Repair instead of reinstall from scratch.** A readiness marker (`ready.json`) and
  existing files provide a fast path without network; the **Repair files** button
  (`instance repair` / `repair_instance`) ignores the marker and rechecks SHA-1/SHA-512
  for every file, downloading missing ones and overwriting corrupt ones. A CAS blob is
  checked by SHA-512 before reuse: if the instance file was corrupted in place
  (hardlink), the blob is replaced rather than shared further.
- **Reliable session finalization.** `play_sessions` is closed only when the session is
  still open (time is counted exactly once). At startup, the launcher closes orphaned
  sessions (if the launcher was killed) using the launch log's mtime within
  `[started_at, now]`, with `exit_code = NULL`, and credits time up to that point.
  Process output is still collected even if a grandchild keeps stdout/stderr pipes open
  (waiting is capped at 5 seconds).
- **Solid without heavy libraries.** No virtual DOM, UI kits, animation libraries, or
  Three.js; virtualization, toasts, modals, and context menus are built in-house.
- **SQLite through a single thread.** Simpler and more predictable than a pool; all
  operations are fast.
- **CAS + hardlink for immutable artifacts.** Files the player can modify (configs,
  saves) remain regular instance files.
- **Forge/NeoForge through the official headless installer.** More reliable than manually
  implementing hundreds of installer processors; the installer runs in an isolated
  instance folder under a worker, and cancellation kills the process.
- **CurseForge manual downloads are a first-class flow.** Files that disallow
  third-party downloads are never downloaded around the rules; the UI shows a link and
  instructions while the rest of the pack installs.
- **Microsoft OAuth.** Browser sign-in uses PKCE and a temporary loopback server; the CLI
  waits for it to finish. `--method device --wait` completes code sign-in; without
  `--wait` the command only requests the code.
- **Skins and capes are confirmed operations only.** Skin upload uses
  `POST /minecraft/profile/skins` (Mojang rejects `PUT` with 405); the active skin and
  cape are verified in the response profile. Applying runs as a background job: the UI
  button waits for the real service response, errors are not masked by an optimistic
  toast, and a WebGL preview failure does not block uploading to the account.
- **A 5000-line log ring buffer** per instance instead of unbounded growth.

## Screenshots

Captured from the real Tauri window (WebView2) with the live backend via
`scripts/cdp_shot.py`:

| Library | Wardrobe (WebGL2, real PNG skin) |
|---|---|
| ![Library](docs/screenshots/library.png) | ![Wardrobe](docs/screenshots/wardrobe.png) |

| Logs: running Fabric 1.21.1 | Browse: live Modrinth search |
|---|---|
| ![Logs](docs/screenshots/logs.png) | ![Browse](docs/screenshots/browse.png) |

| Settings → Integrations | Crash reports |
|---|---|
| ![Settings](docs/screenshots/settings.png) | ![Crash reports](docs/screenshots/crash-reports.png) |

| Health banner → Repair files |
|---|
| ![Repair](docs/screenshots/repair.png) |

## Self-check

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cd ui && npm run typecheck && npm run build && npm test && npm run lint
```

Results, measurements, and known limitations: [docs/self-check.md](docs/self-check.md).

## License

MIT. See [LICENSE](LICENSE).

# Changelog

## 0.3.1 — 2027-01-02

### Instance Content tab

- The Content tab now separates installed mods, resource packs and shaders into category tabs with live counts.
- Each category has its own Download button, search placeholder, empty state and local drop hint.
- Dragging files onto a specific instance's Content tab now installs them into that instance. Drops accept `.jar` mods, `.zip` resource/shader packs and `.mrpack` archives; dropping a mod outside the Content tab explains where to drop it instead.
- Local content installation is backed by a new `install_local_content` command that validates the file, detects its kind, rejects mods on Vanilla and registers local content records.

### Translations

- Renamed the Discord integration to **Discord RPC** in the UI and updated tests.
- Added curated Russian translation overrides so cape, skin, account, theme and common interface labels read naturally instead of literally.
- Fixed cape terminology to use **Плащ / Плащи** everywhere.
- In the Russian locale only, the Orchid theme is now called **«Зубик»**.

### Imports

- Importer now reads custom skins directly from the Modrinth App SQLite database.
- Expanded launcher discovery paths for CurseForge, GDLauncher, MultiMC, Modrinth App and Prism Launcher across Windows, macOS and Linux.
- External launcher skins can now be imported from in-memory data, not only files on disk.

### Integrations

- Release installers now include a bundled CurseForge API key, so catalog search, version lists, mods and modpacks work without setup. The key is supplied at build time and is never stored in the repository.
- Removed the editable CurseForge and Microsoft credential controls from Settings → Integrations; the card is now a read-only status panel with built-in credentials.
- Restored the built-in public Nintendo Switch client ID as the default Microsoft sign-in method (Device Code) until the custom Azure application is approved. A custom app can still be selected with `VERDANT_MS_CLIENT_ID`.

### Fixes

- Fixed the cape picker thumbnail crop so it shows the outside face of the cape, matching the 3D preview orientation.
- Fixed the instance Screenshots tab causing the launcher view to jump.
- The theme button in the top bar now opens a menu of all installed themes (System, Dark, Light, Forest, Ocean, Ember, Orchid and custom themes) instead of only toggling light/dark.
- Account cards and the sidebar avatar now support custom avatar uploads. When no custom avatar is set, the account avatar falls back to the last skin applied to that account (or the newest skin in the wardrobe).
- The language picker now uses the launcher's own dropdown design instead of the native OS select popup.
- Reduced WebView memory use by unloading off-screen screenshot thumbnails and trimming the renderer cache.
- Fixed CurseForge project details and file/version loading when the UI sends string project IDs.
- Fixed CurseForge mod and modpack installation with the embedded API key, including version selection and dependency downloads.
- Fixed the screenshots tab causing the launcher view to jump when switching tabs.

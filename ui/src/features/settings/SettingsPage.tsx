import { For, Show, createEffect, createSignal, onMount, type Component } from 'solid-js';
import Icon from '../../components/Icon';
import PickerSelect from '../../components/PickerSelect';
import { Badge, Button, Checkbox, Field, Segmented, TextArea, Toggle } from '../../components/ui';
import { useApp } from '../../lib/app';
import { errorMessage } from '../../lib/bridge';
import { toast } from '../../lib/toast';
import { useWorkspace } from '../../lib/workspace';
import { checkForUpdates, installAvailableUpdate, updateChecking, updateError, updateInfo, updateInstalling } from '../../lib/updates';
import type { CustomTheme, LatestLogInfo, Theme } from '../../lib/types';
import { LOCALE_OPTIONS, detectSystemLocale, useI18n } from '../../lib/i18n';

/**
 * Error text for the credential fields. The backend prefixes validation errors
 * with "invalid input:" and errorMessage appends "(invalid_input)"; the field
 * already says what it expects, so both decorations are dropped here.
 */
function friendlyError(err: unknown): string {
  return errorMessage(err)
    .replace(/^invalid input:\s*/i, '')
    .replace(/\s*\(invalid_input\)\s*$/i, '');
}


const SettingsPage: Component = () => {
  const app = useApp();
  const ws = useWorkspace();
  const { t } = useI18n();
  const [busyKey, setBusyKey] = createSignal<string | null>(null);

  const BUILTIN_THEME_CARDS: { id: Theme; nameKey: string; colors: [string, string, string] }[] = [
    { id: 'forest', nameKey: 'theme.forest', colors: ['#0f1712', '#18231c', '#45d483'] },
    { id: 'ocean', nameKey: 'theme.ocean', colors: ['#0d1520', '#162234', '#4ea7f5'] },
    { id: 'ember', nameKey: 'theme.ember', colors: ['#1a120d', '#281b13', '#ff9b52'] },
    { id: 'orchid', nameKey: 'theme.orchid', colors: ['#17111f', '#23192f', '#c987ff'] },
  ];

  const [customThemes, setCustomThemes] = createSignal<CustomTheme[]>([]);
  const [themeBusy, setThemeBusy] = createSignal<string | null>(null);
  const [languageBusy, setLanguageBusy] = createSignal(false);

  const [bugDescription, setBugDescription] = createSignal('');
  const [attachLog, setAttachLog] = createSignal(true);
  const [includeSystem, setIncludeSystem] = createSignal(true);
  const [latestLog, setLatestLog] = createSignal<LatestLogInfo | null>(null);
  const [bugBusy, setBugBusy] = createSignal(false);
  const [bugError, setBugError] = createSignal<string | null>(null);
  const [bugStatus, setBugStatus] = createSignal<string | null>(null);

  // ── Discord Rich Presence ─────────────────────────────────────
  const [discordEnabled, setDiscordEnabled] = createSignal(false);
  const [discordBusy, setDiscordBusy] = createSignal(false);
  const DISCORD_CLIENT_ID = '1587560655253274698';

  createEffect(() => {
    setDiscordEnabled(!!ws.settings().discord_rpc_enabled);
  });

  onMount(() => {
    if (!updateInfo() && !updateChecking()) void checkForUpdates(app.bridge);
    void refreshThemes();
    void app.bridge.latest_log_info().then(setLatestLog).catch(() => undefined);
  });

  async function refreshThemes() {
    try {
      setCustomThemes(await app.bridge.list_custom_themes());
    } catch {
      /* custom themes are optional */
    }
  }

  async function changeLanguage(value: string) {
    setLanguageBusy(true);
    try {
      await app.bridge.set_setting('language', value);
      await ws.reload();
      toast.success(t('settings.language.title'), t('settings.language.label'));
    } catch (err) {
      toast.error(t('settings.language.title'), friendlyError(err));
    } finally {
      setLanguageBusy(false);
    }
  }

  async function installTheme() {
    setThemeBusy('install');
    try {
      const theme = await app.bridge.pick_and_import_theme_zip();
      if (!theme) return;
      await refreshThemes();
      await app.bridge.set_setting('theme', `custom:${theme.id}`);
      await ws.reload();
      toast.success(t('settings.themeLibrary.imported'), theme.name);
    } catch (err) {
      toast.error(t('settings.themeLibrary.error'), friendlyError(err));
    } finally {
      setThemeBusy(null);
    }
  }

  async function removeTheme(theme: CustomTheme) {
    setThemeBusy(theme.id);
    try {
      await app.bridge.delete_custom_theme(theme.id);
      await refreshThemes();
      await ws.reload();
      toast.success(t('settings.themeLibrary.deleted'), theme.name);
    } catch (err) {
      toast.error(t('settings.themeLibrary.error'), friendlyError(err));
    } finally {
      setThemeBusy(null);
    }
  }

  async function submitBugReport() {
    const description = bugDescription().trim();
    if (!description) {
      setBugError(t('settings.bug.needDescription'));
      return;
    }
    setBugBusy(true);
    setBugError(null);
    setBugStatus(null);
    try {
      const result = await app.bridge.report_bug({
        description,
        attach_log: attachLog(),
        include_system: includeSystem(),
        language: ws.settings().language ?? undefined,
        app_version: app.version,
      });
      const status = result.channel === 'mailto' ? t('settings.bug.mailto') : (result.message || t('settings.bug.sent'));
      setBugStatus(status);
      setBugDescription('');
      toast.success(status);
    } catch (err) {
      setBugError(friendlyError(err));
      toast.error(t('settings.bug.error'), friendlyError(err));
    } finally {
      setBugBusy(false);
    }
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  async function changeTheme(theme: Theme) {
    setBusyKey('theme');
    try {
      await app.bridge.set_setting('theme', theme);
      await ws.reload();
    } catch (err) {
      toast.error('Could not save theme', friendlyError(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function toggleReducedMotion(next: boolean) {
    setBusyKey('reduced_motion');
    try {
      await app.bridge.set_setting('reduced_motion', next);
      await ws.reload();
    } catch (err) {
      toast.error('Could not save motion preference', friendlyError(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast.success('Copied to clipboard');
    } catch {
      toast.warning('Clipboard is not available', text);
    }
  }

  async function applyUpdate() {
    try {
      await installAvailableUpdate(app.bridge);
    } catch (err) {
      toast.error('Could not install update', friendlyError(err));
    }
  }

  async function setDiscordRpc(enabled: boolean) {
    setDiscordEnabled(enabled);
    setDiscordBusy(true);
    try {
      await app.bridge.set_discord_rpc(enabled, DISCORD_CLIENT_ID);
      await ws.reload();
    } catch (err) {
      setDiscordEnabled(!enabled);
      toast.error('Could not update Discord RPC', friendlyError(err));
    } finally {
      setDiscordBusy(false);
    }
  }

  const SETTINGS_GROUPS = [
    { id: 'settings-interface', key: 'settings.group.interface', icon: 'sun' as const },
    { id: 'settings-connections', key: 'settings.group.connections', icon: 'gamepad' as const },
    { id: 'settings-support', key: 'settings.group.support', icon: 'bug' as const },
    { id: 'settings-system', key: 'settings.group.system', icon: 'terminal' as const },
  ];

  function scrollToGroup(id: string) {
    document.getElementById(id)?.scrollIntoView({ behavior: ws.settings().reduced_motion ? 'auto' : 'smooth', block: 'start' });
  }

  return (
    <div class="page settings-page">
      <nav class="settings-toc" aria-label={t('settings.groups')}>
        <For each={SETTINGS_GROUPS}>
          {(group) => (
            <button type="button" class="settings-toc-btn" onClick={() => scrollToGroup(group.id)}>
              <Icon name={group.icon} size={14} /> {t(group.key)}
            </button>
          )}
        </For>
      </nav>
      <div class="settings-sections">
      <section class="settings-group" id="settings-interface">
        <h2 class="settings-group-title"><Icon name="sun" size={14} /> {t('settings.group.interface')}</h2>
        <div class="settings-group-body">
        <section class="panel settings-card" aria-label={t('settings.language.title')}>
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="globe" size={18} /></span>
            <div>
              <h2>{t('settings.language.title')}</h2>
              <p>{t('settings.language.desc')}</p>
            </div>
          </div>
          <div class="setting-row">
            <div class="setting-text">
              <strong>{t('settings.language.label')}</strong>
              <span>{t('settings.language.detect', { language: LOCALE_OPTIONS.find((o) => o.value === detectSystemLocale())?.label ?? detectSystemLocale() })}</span>
            </div>
            <PickerSelect
              ariaLabel={t('settings.language.label')}
              class="language-select"
              value={ws.settings().language || 'system'}
              disabled={languageBusy()}
              onChange={(value) => void changeLanguage(value)}
              options={LOCALE_OPTIONS.map((option) => ({
                value: option.value,
                label: `${option.flag} ${option.value === 'system' ? t('settings.language.system') : t(`settings.language.${option.value}`)}`,
              }))}
            />
          </div>
        </section>

        <section class="panel settings-card" aria-label={t('settings.themeLibrary.title')}>
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="sparkles" size={18} /></span>
            <div>
              <h2>{t('settings.themeLibrary.title')}</h2>
              <p>{t('settings.themeLibrary.desc')}</p>
            </div>
          </div>
          <div class="setting-row">
            <div class="setting-text">
              <strong>{t('settings.theme')}</strong>
              <span>{t('settings.theme.desc')}</span>
            </div>
            <Segmented
              ariaLabel={t('settings.theme')}
              value={ws.settings().theme}
              onChange={(v) => void changeTheme(v as Theme)}
              options={[
                { value: 'dark', label: t('theme.dark'), icon: 'moon' },
                { value: 'light', label: t('theme.light'), icon: 'sun' },
                { value: 'system', label: t('theme.system'), icon: 'monitor' },
              ]}
            />
          </div>
          <div class="theme-grid">
            <For each={BUILTIN_THEME_CARDS}>
              {(card) => (
                <button
                  type="button"
                  class={`theme-card ${ws.settings().theme === card.id ? 'is-active' : ''}`}
                  disabled={busyKey() === 'theme'}
                  onClick={() => void changeTheme(card.id)}
                >
                  <span class="theme-swatches" aria-hidden="true">
                    <i style={{ background: card.colors[0] }} />
                    <i style={{ background: card.colors[1] }} />
                    <i style={{ background: card.colors[2] }} />
                  </span>
                  <span class="theme-card-body">
                    <strong>{t(card.nameKey)}</strong>
                    <small>{ws.settings().theme === card.id ? t('common.active') : t('common.apply')}</small>
                  </span>
                </button>
              )}
            </For>
            <For each={customThemes()}>
              {(theme) => (
                <div class={`theme-card is-custom ${ws.settings().theme === `custom:${theme.id}` ? 'is-active' : ''}`}>
                  <button
                    type="button"
                    class="theme-card-main"
                    disabled={busyKey() === 'theme'}
                    onClick={() => void changeTheme(`custom:${theme.id}`)}
                  >
                    <span class="theme-swatches" aria-hidden="true">
                      <i style={{ background: theme.colors['--bg'] || '#121314' }} />
                      <i style={{ background: theme.colors['--surface'] || '#1b1e21' }} />
                      <i style={{ background: theme.colors['--accent'] || '#1bd96a' }} />
                    </span>
                    <span class="theme-card-body">
                      <strong>{theme.name}</strong>
                      <small>{theme.author || t('settings.themeLibrary.custom')} · {ws.settings().theme === `custom:${theme.id}` ? t('common.active') : t('common.apply')}</small>
                    </span>
                  </button>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon="trash"
                    loading={themeBusy() === theme.id}
                    aria-label={`${t('common.remove')} ${theme.name}`}
                    onClick={() => void removeTheme(theme)}
                  />
                </div>
              )}
            </For>
          </div>
          <Show when={customThemes().length === 0}>
            <p class="panel-foot">{t('settings.themeLibrary.empty')}</p>
          </Show>
          <div class="credential-actions">
            <Button icon="upload" loading={themeBusy() === 'install'} onClick={() => void installTheme()}>
              {t('common.installTheme')}
            </Button>
          </div>
          <p class="panel-foot">{t('settings.themeLibrary.installHint')}</p>
          <div class="setting-row">
            <div class="setting-text">
              <strong>{t('settings.reduceMotion')}</strong>
              <span>{t('settings.reduceMotion.desc')}</span>
            </div>
            <Toggle checked={ws.settings().reduced_motion} onChange={(v) => void toggleReducedMotion(v)} label={t('settings.reduceMotion')} />
          </div>
          <Show when={busyKey()}>
            <p class="panel-foot"><span class="spinner" style={{ width: '12px', height: '12px' }} /> {t('settings.saving')}</p>
          </Show>
        </section>

        </div>
      </section>

      <section class="settings-group" id="settings-connections">
        <h2 class="settings-group-title"><Icon name="gamepad" size={14} /> {t('settings.group.connections')}</h2>
        <div class="settings-group-body">
        <section class="panel settings-card" aria-label="Discord RPC">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="gamepad" size={18} /></span>
            <div>
              <h2>Discord RPC</h2>
              <p>Show friends which instance you are playing. Requires the Discord desktop app; the launcher connects locally and never shares your account or messages.</p>
            </div>
          </div>
          <div class="setting-row">
            <div class="setting-text">
              <strong>Show activity in Discord</strong>
              <span>Displays the instance name, Minecraft version and loader while the game is running.</span>
            </div>
            <Toggle checked={discordEnabled()} disabled={discordBusy()} onChange={(v) => void setDiscordRpc(v)} label="Show activity in Discord" />
          </div>
          <p class="panel-foot">The launcher uses its built-in Discord application and shows the launcher icon with the running instance details.</p>
          <Show when={discordBusy()}>
            <p class="panel-foot"><span class="spinner" style={{ width: '12px', height: '12px' }} /> Updating Discord activity…</p>
          </Show>
        </section>

        <section class="panel settings-card" aria-label="Updates">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="download" size={18} /></span>
            <div>
              <h2>Updates</h2>
              <p>Check GitHub Releases for a new launcher version and install it from here.</p>
            </div>
          </div>
          <div class="update-status">
            <div class="update-version">
              <span class="meta-dim">Current version</span>
              <strong>v{app.version}</strong>
            </div>
            <Show when={updateInfo()}>
              {(info) => (
                <Show when={info().available} fallback={<Badge tone="green">Up to date</Badge>}>
                  <Badge tone="amber">Update available</Badge>
                </Show>
              )}
            </Show>
          </div>
          <Show when={updateInfo()?.available && updateInfo()}>
            <div class="update-available">
              <strong>Verdant {updateInfo()!.latest_version}</strong>
              <p>The launcher will download the update from GitHub, install it and restart automatically.</p>
              <div class="credential-actions">
                <Button variant="primary" icon="download" loading={updateInstalling()} onClick={() => void applyUpdate()}>
                  {updateInstalling() ? 'Installing update…' : `Update to ${updateInfo()!.latest_version}`}
                </Button>
                <Button variant="ghost" icon="refresh" loading={updateChecking()} onClick={() => void checkForUpdates(app.bridge, true)}>
                  Check again
                </Button>
              </div>
            </div>
          </Show>
          <Show when={updateError()}>
            <p class="form-error" role="alert">{updateError()}</p>
          </Show>
          <Show when={!updateInfo() || !updateInfo()!.available}>
            <div class="credential-actions">
              <Button variant="secondary" icon="refresh" loading={updateChecking()} onClick={() => void checkForUpdates(app.bridge, true)}>
                Check for updates
              </Button>
            </div>
          </Show>
        </section>

        <section class="panel settings-card integrations-card" aria-label="Integrations">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="key" size={18} /></span>
            <div>
              <h2>Integrations</h2>
              <p>CurseForge access and Microsoft sign-in are built into Verdant and work out of the box. Their credentials are managed by the launcher and cannot be changed here.</p>
            </div>
          </div>

          <div class="integration-row">
            <div class="integration-logo integration-modrinth"><Icon name="sparkles" size={20} /></div>
            <div class="integration-text">
              <strong>Modrinth</strong>
              <span>Public API v2 — search, projects, versions, .mrpack installs. No key required.</span>
            </div>
            <Badge tone="green" icon="check">Ready</Badge>
          </div>

          <div class="integration-row">
            <div class="integration-logo integration-curseforge"><Icon name="sword" size={20} /></div>
            <div class="integration-text">
              <strong>CurseForge</strong>
              <span>
                Search, files and downloads use the built-in CurseForge API access. No setup required.
                <Show when={ws.config().curseforge_base_url}> Base URL: <code>{ws.config().curseforge_base_url}</code>.</Show>
              </span>
            </div>
            <Badge
              tone={ws.config().curseforge_configured ? 'green' : 'amber'}
              icon={ws.config().curseforge_configured ? 'check' : 'warn'}
            >
              {ws.config().curseforge_configured ? t('settings.configured') : t('settings.keyMissing')}
            </Badge>
          </div>

          <div class="integration-row">
            <div class="integration-logo integration-microsoft"><Icon name="shield" size={20} /></div>
            <div class="integration-text">
              <strong>Microsoft / Xbox</strong>
              <span>
                Browser sign-in (Authorization Code + PKCE) and device code work with Verdant's built-in app registration. No setup required.
                <Show when={ws.config().microsoft_client_id}>
                  {' '}Client id: <code>{ws.config().microsoft_client_id}</code>.
                </Show>
              </span>
            </div>
            <Badge
              tone={ws.config().microsoft_client_configured ? 'green' : 'amber'}
              icon={ws.config().microsoft_client_configured ? 'check' : 'warn'}
            >
              {ws.config().microsoft_client_configured ? t('settings.configured') : t('settings.clientIdMissing')}
            </Badge>
          </div>

          <div class="integration-row">
            <div class="integration-logo integration-java"><Icon name="cube" size={20} /></div>
            <div class="integration-text">
              <strong>Java runtimes</strong>
              <span>Temurin JREs are downloaded from Adoptium on demand, checked against SHA-256 and verified before first use. System Java is used when the major version matches.</span>
            </div>
            <Badge tone="neutral">Automatic</Badge>
          </div>
        </section>

        </div>
      </section>

      <section class="settings-group" id="settings-system">
        <h2 class="settings-group-title"><Icon name="terminal" size={14} /> {t('settings.group.system')}</h2>
        <div class="settings-group-body">
        <section class="panel settings-card" aria-label="Data directory">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="folder" size={18} /></span>
            <div>
              <h2>Data &amp; storage</h2>
              <p>Everything Verdant owns lives under one directory, so backups and portable setups are simple.</p>
            </div>
          </div>
          <div class="path-box">
            <div>
              <span class="path-label">Launcher home (<code>VERDANT_HOME</code>)</span>
              <code class="path-value">{ws.paths().data_dir || 'unknown'}</code>
            </div>
            <Button size="sm" icon="copy" onClick={() => void copy(ws.paths().data_dir)}>Copy</Button>
          </div>
          <ul class="plain-list">
            <li><code>cas/</code> — content-addressed files (SHA-512), read-only and shared through hardlinks between instances.</li>
            <li><code>instances/&lt;id&gt;/</code> — per-instance game directory, content and readiness marker; exportable as a zip backup.</li>
            <li><code>assets/</code> — Minecraft asset indexes and objects, shared by every instance.</li>
            <li><code>runtimes/</code> — managed Temurin JREs; <code>skins/</code> — validated PNG skins named by hash.</li>
            <li><code>verdant.db</code> — SQLite in WAL mode: instances, installed content, accounts (no tokens), skins, settings, HTTP cache, play sessions.</li>
            <li>OS keyring — Microsoft refresh tokens and the optional CurseForge API key, under the service <code>dev.verdant.launcher</code>.</li>
          </ul>
        </section>

        <section class="panel settings-card" aria-label="Performance">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="rocket" size={18} /></span>
            <div>
              <h2>Performance model</h2>
              <p>What Verdant does to stay light, and where the remaining memory goes.</p>
            </div>
          </div>
          <ul class="plain-list">
            <li><strong>Rust core</strong> — bounded downloads (6 total / 4 per host), two CPU workers for hashing/extraction, one dedicated SQLite thread. Logs live in a 5000-line ring buffer per instance.</li>
            <li><strong>Frontend</strong> — SolidJS without a virtual DOM, no UI kit, no Three.js; the custom WebGL2 skin renderer is loaded only on this tab and disposes its GPU context on leave.</li>
            <li><strong>WebView</strong> — the main memory cost on desktop is the system WebView (WebView2 on Windows). If you compare RSS, measure the whole process tree, not just <code>verdant-ui.exe</code>.</li>
            <li><strong>Benchmark</strong> — run <code>verdant bench --rounds 5 --size-mb 32</code> for CLI RSS and extract/hash throughput, or <code>scripts\\perf.ps1 -Gui</code> for idle process-tree measurements.</li>
          </ul>
          <div class="perf-badges">
            <Badge tone="green">Bounded queues</Badge>
            <Badge tone="green">Cancellable jobs</Badge>
            <Badge tone="green">CAS hardlinks</Badge>
            <Badge tone="green">ETag revalidation</Badge>
            <Badge tone="green">Reduced motion</Badge>
          </div>
        </section>

        </div>
      </section>

      <section class="settings-group" id="settings-support">
        <h2 class="settings-group-title"><Icon name="bug" size={14} /> {t('settings.group.support')}</h2>
        <div class="settings-group-body">
        <section class="panel settings-card" aria-label={t('settings.bug.title')}>
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="bug" size={18} /></span>
            <div>
              <h2>{t('settings.bug.title')}</h2>
              <p>{t('settings.bug.desc')}</p>
            </div>
          </div>
          <div class="bug-form">
            <Field label={t('settings.bug.descriptionLabel')} forId="settings-bug-description">
              <TextArea
                id="settings-bug-description"
                rows={5}
                placeholder={t('settings.bug.placeholder')}
                value={bugDescription()}
                onInput={(e) => setBugDescription(e.currentTarget.value)}
                aria-label={t('settings.bug.descriptionLabel')}
              />
            </Field>
            <div class="setting-row">
              <div class="setting-text">
                <strong>{t('settings.bug.attachLog')}</strong>
                <span>
                  {t('settings.bug.attachLogDesc')}{' '}
                  {latestLog() ? t('settings.bug.latestLog', { name: latestLog()!.name, size: formatBytes(latestLog()!.bytes) }) : t('settings.bug.noLog')}
                </span>
              </div>
              <Checkbox checked={attachLog()} onChange={setAttachLog} label={t('settings.bug.attachLog')} />
            </div>
            <div class="setting-row">
              <div class="setting-text">
                <strong>{t('settings.bug.includeSystem')}</strong>
                <span>OS, app version, WebView and launcher data directory.</span>
              </div>
              <Checkbox checked={includeSystem()} onChange={setIncludeSystem} label={t('settings.bug.includeSystem')} />
            </div>
            <Show when={bugError()}>
              <p class="form-error" role="alert">{bugError()}</p>
            </Show>
            <Show when={bugStatus()}>
              <p class="integration-result is-ok" role="status"><Icon name="check" size={14} /> {bugStatus()}</p>
            </Show>
            <div class="credential-actions">
              <Button variant="primary" icon="bug" loading={bugBusy()} disabled={!bugDescription().trim()} onClick={() => void submitBugReport()}>
                {bugBusy() ? t('settings.bug.sending') : t('settings.bug.submit')}
              </Button>
            </div>
          </div>
        </section>

        <section class="panel settings-card" aria-label="About">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="sparkles" size={18} /></span>
            <div>
              <h2>About Verdant</h2>
              <p>Version 0.3.1 · MIT licensed · Rust workspace + Tauri v2 + SolidJS</p>
            </div>
          </div>
          <p class="about-copy">
            Verdant’s product ideas and architectural patterns are inspired by <strong>Modrinth App</strong> (Theseus). No Modrinth source code or assets are included; the implementation is original and the brand is independent. Minecraft is a trademark of Mojang Studios; Verdant is not affiliated with Mojang or Microsoft.
          </p>
          <div class="about-links">
            <Button icon="folder" onClick={() => app.navigate('/')}>Back to library</Button>
            <Button variant="ghost" icon="terminal" onClick={() => void copy('cargo test --workspace --all-targets')}>Copy test command</Button>
          </div>
        </section>
        </div>
      </section>
      </div>
    </div>
  );
};

export default SettingsPage;

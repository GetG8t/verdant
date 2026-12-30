import { Show, createEffect, createSignal, onMount, type Component } from 'solid-js';
import Icon from '../../components/Icon';
import { Badge, Button, Field, Segmented, TextInput, Toggle } from '../../components/ui';
import { useApp } from '../../lib/app';
import { errorMessage } from '../../lib/bridge';
import { toast } from '../../lib/toast';
import { useWorkspace } from '../../lib/workspace';
import { checkForUpdates, installAvailableUpdate, updateChecking, updateError, updateInfo, updateInstalling } from '../../lib/updates';
import type { CredentialSource, IntegrationTestResult, Theme } from '../../lib/types';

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

const SOURCE_LABEL: Record<CredentialSource, string> = {
  environment: 'environment',
  keyring: 'keyring',
  settings: 'settings',
  bundled: 'built in',
};

const SettingsPage: Component = () => {
  const app = useApp();
  const ws = useWorkspace();
  const [busyKey, setBusyKey] = createSignal<string | null>(null);

  // ── CurseForge key (OS keyring) ─────────────────────────────
  const [cfKey, setCfKey] = createSignal('');
  const [cfBusy, setCfBusy] = createSignal<'save' | 'test' | 'clear' | null>(null);
  const [cfError, setCfError] = createSignal<string | null>(null);
  const [cfTest, setCfTest] = createSignal<IntegrationTestResult | null>(null);

  // ── Microsoft client id (public GUID, settings table) ───────
  const [msId, setMsId] = createSignal('');
  const [msBusy, setMsBusy] = createSignal<'save' | 'test' | 'clear' | null>(null);
  const [msError, setMsError] = createSignal<string | null>(null);
  const [msTest, setMsTest] = createSignal<IntegrationTestResult | null>(null);

  // ── Discord Rich Presence ─────────────────────────────────────
  const [discordEnabled, setDiscordEnabled] = createSignal(false);
  const [discordBusy, setDiscordBusy] = createSignal(false);
  const DISCORD_CLIENT_ID = '1587560655253274698';

  // A test result describes the credential it was run against; clear it as
  // soon as that credential changes so a stale "accepted" never lingers.
  let lastCfFingerprint: string | null = null;
  let lastMsFingerprint: string | null = null;
  createEffect(() => {
    const cfg = ws.config();
    const cf = cfg.curseforge_configured ? `${cfg.curseforge_source ?? ''}|${cfg.curseforge_base_url ?? ''}` : null;
    if (cf !== lastCfFingerprint) {
      lastCfFingerprint = cf;
      setCfTest(null);
    }
    const ms = cfg.microsoft_client_configured ? cfg.microsoft_client_id ?? '' : null;
    if (ms !== lastMsFingerprint) {
      lastMsFingerprint = ms;
      setMsTest(null);
    }
  });
  createEffect(() => {
    setDiscordEnabled(!!ws.settings().discord_rpc_enabled);
  });

  onMount(() => {
    if (!updateInfo() && !updateChecking()) void checkForUpdates(app.bridge);
  });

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

  async function toggleNewYearEffects(next: boolean) {
    setBusyKey('new_year_effects_enabled');
    try {
      await app.bridge.set_setting('new_year_effects_enabled', next);
      await ws.reload();
    } catch (err) {
      toast.error('Could not save New Year preference', friendlyError(err));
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

  const cfSource = () => ws.config().curseforge_source;
  const msSource = () => ws.config().microsoft_client_source;

  async function saveCurseforge() {
    const key = cfKey().trim();
    if (!key) {
      setCfError('Paste your CurseForge API key first.');
      return;
    }
    setCfBusy('save');
    setCfError(null);
    setCfTest(null);
    try {
      // Apply the returned config directly: no full workspace reload, so a
      // test result or an in-progress form elsewhere is never clobbered.
      ws.applyConfig(await app.bridge.set_curseforge_key(key));
      setCfKey('');
      toast.success('CurseForge key saved', 'Stored in the OS keyring — never in the launcher database.');
    } catch (err) {
      const message = friendlyError(err);
      setCfError(message);
      toast.error('Could not save the CurseForge key', message);
    } finally {
      setCfBusy(null);
    }
  }

  async function testCurseforge() {
    setCfBusy('test');
    setCfError(null);
    try {
      const result = await app.bridge.test_curseforge();
      setCfTest(result);
    } catch (err) {
      const message = friendlyError(err);
      setCfError(message);
      toast.error('CurseForge check failed', message);
    } finally {
      setCfBusy(null);
    }
  }

  async function clearCurseforge() {
    setCfBusy('clear');
    setCfError(null);
    setCfTest(null);
    try {
      ws.applyConfig(await app.bridge.clear_curseforge_key());
      toast.success('Saved CurseForge key removed');
    } catch (err) {
      const message = friendlyError(err);
      setCfError(message);
      toast.error('Could not remove the CurseForge key', message);
    } finally {
      setCfBusy(null);
    }
  }

  async function saveMicrosoft() {
    const id = msId().trim();
    if (!id) {
      setMsError('Paste your Azure application (client) ID first.');
      return;
    }
    setMsBusy('save');
    setMsError(null);
    setMsTest(null);
    try {
      ws.applyConfig(await app.bridge.set_microsoft_client_id(id));
      setMsId('');
      toast.success('Microsoft client id saved', 'Use “Test with Microsoft” to confirm it is accepted.');
    } catch (err) {
      const message = friendlyError(err);
      setMsError(message);
      toast.error('Could not save the client id', message);
    } finally {
      setMsBusy(null);
    }
  }

  async function testMicrosoft() {
    setMsBusy('test');
    setMsError(null);
    try {
      const result = await app.bridge.test_microsoft_client_id();
      setMsTest(result);
    } catch (err) {
      const message = friendlyError(err);
      setMsError(message);
      toast.error('Microsoft check failed', message);
    } finally {
      setMsBusy(null);
    }
  }

  async function clearMicrosoft() {
    setMsBusy('clear');
    setMsError(null);
    setMsTest(null);
    try {
      ws.applyConfig(await app.bridge.clear_microsoft_client_id());
      toast.success('Saved Microsoft client id removed');
    } catch (err) {
      const message = friendlyError(err);
      setMsError(message);
      toast.error('Could not remove the client id', message);
    } finally {
      setMsBusy(null);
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
      toast.error('Could not update Discord Rich Presence', friendlyError(err));
    } finally {
      setDiscordBusy(false);
    }
  }

  return (
    <div class="page settings-page">
      <div class="settings-grid">
        <section class="panel settings-card" aria-label="Appearance">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="sun" size={18} /></span>
            <div>
              <h2>Appearance</h2>
              <p>Theme and motion preferences apply instantly and are stored in the launcher database plus a local cache to avoid flashes on startup.</p>
            </div>
          </div>
          <div class="setting-row">
            <div class="setting-text">
              <strong>Theme</strong>
              <span>Follow your system, or pin a theme. The accent green stays the same in both.</span>
            </div>
            <Segmented
              ariaLabel="Theme"
              value={ws.settings().theme}
              onChange={(v) => void changeTheme(v as Theme)}
              options={[
                { value: 'dark', label: 'Dark', icon: 'moon' },
                { value: 'light', label: 'Light', icon: 'sun' },
                { value: 'system', label: 'System', icon: 'monitor' },
              ]}
            />
          </div>
          <div class="setting-row">
            <div class="setting-text">
              <strong>Reduce motion</strong>
              <span>Disable hover lifts, skeleton shimmer and smooth scrolling. The 3D preview also stops auto-rotating.</span>
            </div>
            <Toggle checked={ws.settings().reduced_motion} onChange={(v) => void toggleReducedMotion(v)} label="Reduce motion" />
          </div>
          <Show when={busyKey()}>
            <p class="panel-foot"><span class="spinner" style={{ width: '12px', height: '12px' }} /> Saving…</p>
          </Show>
        </section>

        <section class="panel settings-card" aria-label="New Year effects">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="sparkles" size={18} /></span>
            <div>
              <h2>New Year effects</h2>
              <p>Snow, garlands and trees decorate Verdant on December 31 and January 1, with a one-time fireworks greeting when the new year begins.</p>
            </div>
          </div>
          <div class="setting-row">
            <div class="setting-text">
              <strong>Show New Year effects</strong>
              <span>Turn this off to hide all seasonal decorations and the New Year greeting. The greeting is shown once per year and remembered across restarts.</span>
            </div>
            <Toggle
              checked={ws.settings().new_year_effects_enabled !== false}
              disabled={busyKey() === 'new_year_effects_enabled'}
              onChange={(v) => void toggleNewYearEffects(v)}
              label="Show New Year effects"
            />
          </div>
        </section>

        <section class="panel settings-card" aria-label="Discord Rich Presence">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="gamepad" size={18} /></span>
            <div>
              <h2>Discord Rich Presence</h2>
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
              <p>Add your own credentials below or provide them through environment variables. Environment variables always take precedence; keys saved here go to the OS keyring (CurseForge) or the settings table (public Azure client id), never to logs.</p>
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

          <div class="integration-row integration-row-block">
            <div class="integration-row-head">
              <div class="integration-logo integration-curseforge"><Icon name="sword" size={20} /></div>
              <div class="integration-text">
                <strong>CurseForge</strong>
                <span>
                  Search, files and downloads go through the official API with your own key.
                  <Show when={ws.config().curseforge_base_url}> Base URL: <code>{ws.config().curseforge_base_url}</code>.</Show>
                </span>
              </div>
              <Badge
                tone={ws.config().curseforge_configured ? 'green' : 'amber'}
                icon={ws.config().curseforge_configured ? 'check' : 'warn'}
              >
                {ws.config().curseforge_configured
                  ? `Configured · ${cfSource() ? SOURCE_LABEL[cfSource() as CredentialSource] : 'saved'}`
                  : 'Key missing'}
              </Badge>
            </div>
            <Show when={cfSource() === 'environment'}>
              <p class="integration-note">
                <Icon name="info" size={14} /> Using <code>CURSEFORGE_API_KEY</code> from the environment. It overrides any key saved here; remove the variable to use a saved key instead.
              </p>
            </Show>
            <Show when={cfSource() === 'keyring'}>
              <p class="integration-note">
                <Icon name="check" size={14} /> A key is saved in the OS keyring. It is never shown again and never written to the database.
              </p>
            </Show>
            <div class="credential-form">
              {/* A real form so password managers/autofill behave predictably. */}
              <form
                class="credential-fields"
                autocomplete="off"
                onSubmit={(e) => {
                  e.preventDefault();
                  void saveCurseforge();
                }}
              >
                <Field
                  label="CurseForge API key"
                  forId="settings-cf-key"
                  error={cfError()}
                  hint="Stored in the OS keyring (service dev.verdant.launcher). Leave empty to keep the current key and just test it."
                >
                  <TextInput
                    id="settings-cf-key"
                    name="curseforge-api-key"
                    type="password"
                    autocomplete="new-password"
                    spellcheck={false}
                    placeholder="Paste your API key from console.curseforge.com"
                    value={cfKey()}
                    onInput={(e) => setCfKey(e.currentTarget.value)}
                    aria-label="CurseForge API key"
                  />
                </Field>
              </form>
              <div class="credential-actions">
                <Button variant="primary" icon="key" loading={cfBusy() === 'save'} disabled={cfBusy() !== null || !cfKey().trim()} onClick={() => void saveCurseforge()}>
                  Save key
                </Button>
                <Button icon="shield" loading={cfBusy() === 'test'} disabled={cfBusy() !== null || !ws.config().curseforge_configured} onClick={() => void testCurseforge()}>
                  Test connection
                </Button>
                <Show when={cfSource() === 'keyring'}>
                  <Button variant="ghost" icon="trash" loading={cfBusy() === 'clear'} disabled={cfBusy() !== null} onClick={() => void clearCurseforge()}>
                    Remove saved key
                  </Button>
                </Show>
              </div>
              <Show when={cfTest()}>
                {(result) => (
                  <p class={`integration-result ${result().ok ? 'is-ok' : 'is-fail'}`} role="status">
                    <Icon name={result().ok ? 'check' : 'warn'} size={14} /> {result().message}
                  </p>
                )}
              </Show>
              <details class="help-details">
                <summary><Icon name="info" size={14} /> How to get a CurseForge API key</summary>
                <ol>
                  <li>Open <a href="https://console.curseforge.com/" target="_blank" rel="noreferrer">console.curseforge.com</a> and sign in with your CurseForge account. If you have never used the API, request access there first — CurseForge approves keys manually.</li>
                  <li>Open <strong>API Keys</strong> in the console and create a key (or copy an existing one). Treat it like a password: anyone with the key can use your quota.</li>
                  <li>Paste it into the field above, press <strong>Save key</strong>, then <strong>Test connection</strong>. Verdant sends one small uncached search request to verify the key and reports exactly what CurseForge answered.</li>
                  <li>Prefer environment variables on shared machines: set <code>CURSEFORGE_API_KEY</code> (or <code>CF_API_KEY</code>) before starting Verdant. You can also point development builds at a mock server with <code>CURSEFORGE_BASE_URL</code>.</li>
                </ol>
                <p>
                  Without a key, CurseForge search stays disabled and CurseForge packs fall back to an explicit manual-download list for files whose authors allow third-party downloads. Modrinth never needs a key.
                </p>
              </details>
            </div>
          </div>

          <div class="integration-row integration-row-block">
            <div class="integration-row-head">
              <div class="integration-logo integration-microsoft"><Icon name="shield" size={20} /></div>
              <div class="integration-text">
                <strong>Microsoft / Xbox</strong>
                <span>
                  OAuth 2.0 browser sign-in (Authorization Code + PKCE) and device code flow, no client secret. Uses your own free Azure app registration.
                  <Show when={ws.config().microsoft_client_id}>
                    {' '}Client id: <code>{ws.config().microsoft_client_id}</code>.
                  </Show>
                </span>
              </div>
              <Badge
                tone={ws.config().microsoft_client_configured ? 'green' : 'amber'}
                icon={ws.config().microsoft_client_configured ? 'check' : 'warn'}
              >
                {ws.config().microsoft_client_configured
                  ? `Configured · ${msSource() ? SOURCE_LABEL[msSource() as CredentialSource] : 'saved'}`
                  : 'Client id missing'}
              </Badge>
            </div>
            <Show when={msSource() === 'environment'}>
              <p class="integration-note">
                <Icon name="info" size={14} /> Using <code>VERDANT_MS_CLIENT_ID</code> from the environment. It overrides any client id saved here.
              </p>
            </Show>
            <Show when={msSource() === 'settings'}>
              <p class="integration-note">
                <Icon name="check" size={14} /> Saved in the launcher settings table (a public identifier, not a secret). Refresh tokens live in the OS keyring.
              </p>
            </Show>
            <Show when={msSource() === 'bundled'}>
              <p class="integration-note">
                <Icon name="info" size={14} /> Using the bundled Nintendo Switch public client id so Microsoft sign-in works immediately after install. Save your own Azure application ID below to switch to browser sign-in; clearing it returns to this built-in ID.
              </p>
            </Show>
            <Show when={ws.config().microsoft_client_configured && !ws.config().microsoft_browser_supported}>
              <p class="integration-note is-warn">
                <Icon name="info" size={14} /> This is the public <strong>Nintendo Switch test client id</strong>. Microsoft shows “Minecraft for Nintendo Switch” on the sign-in page. Only Device Code sign-in is available with it (legacy Live Connect endpoints); add your own Azure app registration below to use browser sign-in.
              </p>
            </Show>
            <div class="credential-form">
              <form
                class="credential-fields"
                autocomplete="off"
                onSubmit={(e) => {
                  e.preventDefault();
                  void saveMicrosoft();
                }}
              >
                <Field
                  label="Azure application (client) ID"
                  forId="settings-ms-client-id"
                  error={msError()}
                  hint="A public GUID from your own Azure app registration, e.g. 00000000-0000-0000-0000-000000000000. Not a client secret. The Switch test id 00000000441cc96b is also accepted (device code only)."
                >
                  <TextInput
                    id="settings-ms-client-id"
                    name="azure-client-id"
                    type="text"
                    autocomplete="off"
                    spellcheck={false}
                    placeholder="00000000-0000-0000-0000-000000000000"
                    value={msId()}
                    onInput={(e) => setMsId(e.currentTarget.value)}
                    aria-label="Azure application (client) ID"
                  />
                </Field>
              </form>
              <div class="credential-actions">
                <Button variant="primary" icon="key" loading={msBusy() === 'save'} disabled={msBusy() !== null || !msId().trim()} onClick={() => void saveMicrosoft()}>
                  Save client id
                </Button>
                <Button icon="shield" loading={msBusy() === 'test'} disabled={msBusy() !== null || !ws.config().microsoft_client_configured} onClick={() => void testMicrosoft()}>
                  Test with Microsoft
                </Button>
                <Button
                  variant="ghost"
                  icon="gamepad"
                  disabled={msBusy() !== null || msId().trim() === '00000000441cc96b'}
                  title="Fill in the public Nintendo Switch test client id (device code sign-in only, for development and testing)"
                  onClick={() => {
                    setMsId('00000000441cc96b');
                    setMsError(null);
                    setMsTest(null);
                    toast.info('Switch test id filled in', 'Press “Save client id”. Device Code sign-in only — for development and testing, not for public releases.');
                  }}
                >
                  Use Switch test id
                </Button>
                <Show when={msSource() === 'settings'}>
                  <Button variant="ghost" icon="trash" loading={msBusy() === 'clear'} disabled={msBusy() !== null} onClick={() => void clearMicrosoft()}>
                    Remove saved client id
                  </Button>
                </Show>
              </div>
              <Show when={msTest()}>
                {(result) => (
                  <p class={`integration-result ${result().ok ? 'is-ok' : 'is-fail'}`} role="status">
                    <Icon name={result().ok ? 'check' : 'warn'} size={14} /> {result().message}
                  </p>
                )}
              </Show>
              <details class="help-details">
                <summary><Icon name="info" size={14} /> How to register your Azure app (free, about 2 minutes)</summary>
                <ol>
                  <li>Sign in at <a href="https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade" target="_blank" rel="noreferrer">portal.azure.com</a> → <strong>Microsoft Entra ID</strong> → <strong>App registrations</strong> → <strong>New registration</strong>. A personal Microsoft account works; no Azure subscription is needed.</li>
                  <li>Enter a name such as <em>Verdant Launcher</em>. Under <strong>Supported account types</strong> pick <strong>Personal Microsoft accounts only</strong> (or “Accounts in any organizational directory and personal Microsoft accounts”).</li>
                  <li>Under <strong>Redirect URI</strong> choose platform <strong>Mobile and desktop applications</strong> and add <code>http://localhost</code> (Microsoft ignores the port for loopback URIs, so Verdant can pick a free port for its temporary <code>127.0.0.1</code> listener). Press <strong>Register</strong>. Browser sign-in needs this redirect URI; device code works without it.</li>
                  <li>On the app overview copy <strong>Application (client) ID</strong> (a GUID). This is the value to paste above.</li>
                  <li>Open <strong>Authentication</strong> → <strong>Advanced settings</strong> → set <strong>Allow public client flows</strong> to <strong>Yes</strong> → <strong>Save</strong>. Without this, Microsoft rejects device code requests.</li>
                  <li>Paste the id above → <strong>Save client id</strong> → <strong>Test with Microsoft</strong>. The test asks Microsoft for a device code and reports whether the id and public-client setting are accepted (it does not sign anyone in).</li>
                  <li>Go to <strong>Accounts</strong> → <strong>Sign in with Microsoft</strong>. <strong>Continue in your browser</strong> (recommended) opens the system browser and returns to a one-time local page; <strong>Use a one-time code</strong> signs in at <code>microsoft.com/link</code> from any device. The Microsoft account must own Minecraft: Java Edition.</li>
                </ol>
                <p>
                  <strong>No client secret is stored:</strong> Verdant is a public client (browser flow uses PKCE S256, never a secret). Refresh tokens are kept per account in the OS keyring and removed together with the account. You can also set <code>VERDANT_MS_CLIENT_ID</code> (or <code>MICROSOFT_CLIENT_ID</code>) before starting Verdant.
                </p>
                <p>
                  <strong>Nintendo Switch test client id:</strong> the public id <code>00000000441cc96b</code> is accepted for development and testing only and must not be used in a public release (users see “Minecraft for Nintendo Switch” on Microsoft's page). Microsoft requires the legacy Live Connect endpoints and scope <code>service::user.auth.xboxlive.com::MBI_SSL</code> for it, so it supports <strong>Device Code sign-in only</strong> — browser redirect does not work with it. Switch to your own Azure client id for normal use.
                </p>
              </details>
            </div>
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

        <section class="panel settings-card" aria-label="About">
          <div class="settings-card-head">
            <span class="settings-icon"><Icon name="sparkles" size={18} /></span>
            <div>
              <h2>About Verdant</h2>
              <p>Version 0.2.4 · MIT licensed · Rust workspace + Tauri v2 + SolidJS</p>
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
    </div>
  );
};

export default SettingsPage;

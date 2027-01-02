import { For, Show, createMemo, createSignal, onCleanup, onMount, type Component } from 'solid-js';
import Icon from '../../components/Icon';
import AccountAvatar from '../../components/AccountAvatar';
import { Badge, Banner, Button, EmptyState, Field, Modal, TextInput } from '../../components/ui';
import { useApp } from '../../lib/app';
import { avatarRevision, clearCustomAvatar, fileToAvatarDataUrl, getCustomAvatar, setCustomAvatar } from '../../lib/accountAvatars';
import { errorMessage, unwrapJobEvent } from '../../lib/bridge';
import { formatDateTime, isJobActive } from '../../lib/format';
import { toast } from '../../lib/toast';
import { useWorkspace } from '../../lib/workspace';
import type { JobSnapshot, MicrosoftLoginMethod, MicrosoftLoginStart } from '../../lib/types';

const SWITCH_CLIENT_ID = '00000000441cc96b';

const AccountsPage: Component = () => {
  const app = useApp();
  const ws = useWorkspace();

  const [chooserOpen, setChooserOpen] = createSignal(false);
  const [login, setLogin] = createSignal<MicrosoftLoginStart | null>(null);
  const [loginBusy, setLoginBusy] = createSignal(false);
  const [loginError, setLoginError] = createSignal<string | null>(null);
  const [loginJob, setLoginJob] = createSignal<JobSnapshot | null>(null);
  const [reopening, setReopening] = createSignal(false);

  const [offlineOpen, setOfflineOpen] = createSignal(false);
  const [username, setUsername] = createSignal('');
  const [usernameError, setUsernameError] = createSignal<string | null>(null);
  const [addingOffline, setAddingOffline] = createSignal(false);
  const [removingId, setRemovingId] = createSignal<string | null>(null);
  const [avatarTarget, setAvatarTarget] = createSignal<string | null>(null);
  let avatarInputRef: HTMLInputElement | undefined;

  function pickAvatar(accountId: string) {
    setAvatarTarget(accountId);
    if (avatarInputRef) {
      avatarInputRef.value = '';
      avatarInputRef.click();
    }
  }

  async function handleAvatarFile(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    const accountId = avatarTarget();
    if (!file || !accountId) return;
    try {
      const dataUrl = await fileToAvatarDataUrl(file);
      setCustomAvatar(accountId, dataUrl);
      toast.success('Avatar updated');
    } catch (err) {
      toast.error('Could not update avatar', errorMessage(err));
    } finally {
      setAvatarTarget(null);
      input.value = '';
    }
  }

  function hasCustomAvatar(accountId: string) {
    avatarRevision();
    return !!getCustomAvatar(accountId);
  }

  const accounts = createMemo(() => ws.accounts());
  const activeAccount = createMemo(() => accounts().find((a) => a.active) ?? null);
  const isSwitchClient = createMemo(
    () => (ws.config().microsoft_client_id ?? '').toLowerCase() === SWITCH_CLIENT_ID,
  );

  onMount(() => {
    const offAuth = app.bridge.on('auth://changed', () => {
      setLogin(null);
      setLoginJob(null);
      setLoginError(null);
    });
    const offJob = app.bridge.on('job://progress', (payload) => {
      const { job } = unwrapJobEvent(payload);
      if (!job || job.id !== login()?.job.id) return;
      setLoginJob(job);
      if (!isJobActive(job)) {
        if (job.state === 'completed') {
          setLogin(null);
        } else {
          if (job.state === 'failed') setLoginError(job.message ?? 'Sign-in failed.');
          if (job.state === 'cancelled') setLogin(null);
          setLogin(null);
        }
        setLoginJob(null);
      }
    });
    onCleanup(() => {
      offAuth();
      offJob();
    });
  });

  /**
   * Entry point for the “Sign in with Microsoft” buttons. A modern Entra app
   * registration can use either browser (PKCE) or device code sign-in, so a
   * small chooser is shown; the Switch test client id only has device code.
   */
  function chooseMicrosoftLogin() {
    if (!ws.config().microsoft_client_configured) {
      toast.warning(
        'Microsoft sign-in is not configured',
        'Add your Azure client id in Settings → Integrations (or set VERDANT_MS_CLIENT_ID) and restart Verdant. Offline profiles still work.',
      );
      return;
    }
    setLoginError(null);
    if (!ws.config().microsoft_browser_supported) {
      void startMicrosoftLogin('device');
      return;
    }
    setChooserOpen(true);
  }

  async function startMicrosoftLogin(method: MicrosoftLoginMethod) {
    setLoginBusy(true);
    setLoginError(null);
    try {
      const info = await app.bridge.start_microsoft_login(method);
      setChooserOpen(false);
      setLoginJob(info.job ?? null);
      setLogin(info);
    } catch (err) {
      const message = errorMessage(err);
      setLoginError(message);
      toast.error('Could not start Microsoft sign-in', message);
    } finally {
      setLoginBusy(false);
    }
  }

  async function cancelLogin() {
    const current = login();
    if (current) {
      try {
        await app.bridge.cancel_microsoft_login(current.flow_id);
      } catch (err) {
        toast.warning('Could not cancel cleanly', errorMessage(err));
      }
    }
    setLogin(null);
    setLoginJob(null);
  }

  async function reopenBrowser(flowId: string) {
    setReopening(true);
    try {
      const opened = await app.bridge.reopen_microsoft_login(flowId);
      if (!opened) {
        toast.warning('Could not open the browser', 'Copy the sign-in link and paste it into your browser.');
      }
    } catch (err) {
      toast.warning('Could not re-open the browser', errorMessage(err));
    } finally {
      setReopening(false);
    }
  }

  async function openExternal(url: string) {
    try {
      const opened = await app.bridge.open_external_url(url);
      if (!opened) {
        toast.warning('Could not open the browser', url);
      }
    } catch (err) {
      toast.warning('Could not open the browser', errorMessage(err));
    }
  }

  async function copyText(text: string, success: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(success);
    } catch {
      toast.warning('Clipboard unavailable', text);
    }
  }

  function openOffline() {
    setUsername('');
    setUsernameError(null);
    setOfflineOpen(true);
  }

  async function addOffline() {
    const value = username().trim();
    if (!/^[A-Za-z0-9_]{3,16}$/.test(value)) {
      setUsernameError('Use 3–16 characters: letters, digits or underscore.');
      return;
    }
    setAddingOffline(true);
    setUsernameError(null);
    try {
      const rec = await app.bridge.add_offline_account(value);
      await ws.reload();
      setOfflineOpen(false);
      toast.success('Offline profile added', `${rec.username} is marked as offline in the launcher.`);
    } catch (err) {
      setUsernameError(errorMessage(err));
    } finally {
      setAddingOffline(false);
    }
  }

  async function makeActive(id: string) {
    try {
      await app.bridge.set_active_account(id);
      await ws.reload();
      toast.success('Active account changed');
    } catch (err) {
      toast.error('Could not switch account', errorMessage(err));
    }
  }

  async function removeAccount(id: string, name: string) {
    if (!window.confirm(`Remove account “${name}”? Local instances and skins stay untouched.`)) return;
    setRemovingId(id);
    try {
      await app.bridge.remove_account(id);
      await ws.reload();
      toast.success('Account removed', name);
    } catch (err) {
      toast.error('Could not remove account', errorMessage(err));
    } finally {
      setRemovingId(null);
    }
  }

  return (
    <div class="page accounts-page">
      <input
        ref={avatarInputRef}
        type="file"
        accept="image/*"
        class="visually-hidden"
        aria-label="Choose an avatar image"
        onChange={(event) => void handleAvatarFile(event)}
      />
      <Show when={!ws.config().microsoft_client_configured}>
        <Banner
          tone="warn"
          icon="key"
          action={<Button size="sm" icon="settings" onClick={() => app.navigate('/settings')}>Open Integrations</Button>}
        >
          <strong>Microsoft sign-in needs an Azure client id.</strong> Add your Azure application (client) id in <strong>Settings → Integrations</strong> (or set <code>VERDANT_MS_CLIENT_ID</code> before starting Verdant). No client secret is required — Verdant signs in through your system browser (Authorization Code + PKCE) or with a one-time device code, and the step-by-step Azure setup is in Settings.
        </Banner>
      </Show>

      <Show when={ws.config().microsoft_client_configured && !ws.config().microsoft_browser_supported}>
        <Banner tone="info" icon="info">
          <strong>Microsoft sign-in is ready.</strong> The launcher uses the built-in public Nintendo Switch client ID (<code>00000000441cc96b</code>), so you can sign in right away with a Device Code. Microsoft shows “Minecraft for Nintendo Switch” on the sign-in page. For browser sign-in, add your own free Azure app registration in <strong>Settings → Integrations</strong>.
        </Banner>
      </Show>
      <Show when={loginError() && !chooserOpen() && !login()}>
        <Banner tone="error" icon="error">{loginError()}</Banner>
      </Show>

      <section class="accounts-toolbar">
        <div class="accounts-toolbar-text">
          <h2>{accounts().length} account{accounts().length === 1 ? '' : 's'}</h2>
          <p>Microsoft accounts can play on any server and manage skins. Offline profiles are flagged everywhere and cannot join online-mode servers.</p>
        </div>
        <div class="accounts-toolbar-actions">
          <Button icon="user" onClick={openOffline}>
            Add offline profile
          </Button>
          <Button variant="primary" icon="key" loading={loginBusy()} disabled={!ws.config().microsoft_client_configured} onClick={chooseMicrosoftLogin}>
            Sign in with Microsoft
          </Button>
        </div>
      </section>

      <Show when={accounts().length === 0}>
        <EmptyState
          icon="user"
          title="No accounts yet"
          description="Sign in with Microsoft to play online and use skins, or create an explicitly offline profile for local testing."
          action={
            <div class="empty-actions">
              <Button variant="primary" icon="key" disabled={!ws.config().microsoft_client_configured} loading={loginBusy()} onClick={chooseMicrosoftLogin}>
                Sign in with Microsoft
              </Button>
              <Button icon="user" onClick={openOffline}>
                Add offline profile
              </Button>
            </div>
          }
        />
      </Show>

      <div class="account-grid" role="list" aria-label="Accounts">
        <For each={accounts()}>
          {(acct) => (
            <article class={`account-card ${acct.active ? 'is-active' : ''}`} role="listitem">
              <div class="account-card-head">
                <div class="account-avatar-wrap">
                  <AccountAvatar account={acct} size={48} />
                  <button
                    type="button"
                    class="account-avatar-edit"
                    title="Choose an avatar image"
                    aria-label={`Change avatar for ${acct.username}`}
                    onClick={() => pickAvatar(acct.id)}
                  >
                    <Icon name="upload" size={12} />
                  </button>
                </div>
                <div class="account-card-id">
                  <div class="account-name-row">
                    <strong>{acct.username}</strong>
                    <Show when={acct.active}>
                      <Badge tone="green" icon="check">Active</Badge>
                    </Show>
                  </div>
                  <div class="account-badges">
                    <Badge tone={acct.kind === 'microsoft' ? 'green' : 'amber'} icon={acct.kind === 'microsoft' ? 'shield' : 'warn'}>
                      {acct.kind === 'microsoft' ? 'Microsoft account' : 'Offline profile'}
                    </Badge>
                    <Show when={acct.kind === 'offline'}>
                      <span class="meta-dim">Cannot join online-mode servers or change skins</span>
                    </Show>
                  </div>
                </div>
              </div>
              <dl class="account-facts">
                <div>
                  <dt>UUID</dt>
                  <dd class="mono" title={acct.uuid}>{acct.uuid}</dd>
                </div>
                <div>
                  <dt>Added</dt>
                  <dd>{formatDateTime(acct.created_at)}</dd>
                </div>
              </dl>
              <div class="account-actions">
                <Button variant={acct.active ? 'secondary' : 'primary'} icon={acct.active ? 'check' : 'user'} disabled={acct.active || removingId() !== null} onClick={() => void makeActive(acct.id)}>
                  {acct.active ? 'In use' : 'Set active'}
                </Button>
                <Button variant="ghost" icon="upload" disabled={removingId() !== null} onClick={() => pickAvatar(acct.id)}>
                  Change avatar
                </Button>
                <Show when={hasCustomAvatar(acct.id)}>
                  <Button
                    variant="ghost"
                    icon="close"
                    disabled={removingId() !== null}
                    onClick={() => {
                      clearCustomAvatar(acct.id);
                      toast.success('Avatar removed');
                    }}
                  >
                    Remove avatar
                  </Button>
                </Show>
                <Button variant="ghost" icon="trash" loading={removingId() === acct.id} disabled={removingId() !== null} onClick={() => void removeAccount(acct.id, acct.username)}>
                  Remove
                </Button>
              </div>
            </article>
          )}
        </For>
      </div>

      <Show when={activeAccount()}>
        {(acct) => (
          <Banner tone={acct().kind === 'microsoft' ? 'info' : 'warn'} icon={acct().kind === 'microsoft' ? 'shield' : 'warn'}>
            <Show when={acct().kind === 'microsoft'} fallback={<><strong>Offline profile active.</strong> The game will start with the offline UUID derived from “{acct().username}”. Never use it on servers that require a genuine Minecraft account.</>}>
              <strong>{acct().username} is active.</strong> The Microsoft refresh token lives in your operating system keyring, never in the launcher database. The game receives a short-lived Minecraft session token at launch.
            </Show>
          </Banner>
        )}
      </Show>

      {/* Sign-in method chooser (modern Entra client ids only) */}
      <Modal
        open={chooserOpen()}
        title="Sign in with Microsoft"
        size="md"
        dismissable={!loginBusy()}
        onClose={() => !loginBusy() && setChooserOpen(false)}
        footer={
          <Button variant="ghost" onClick={() => setChooserOpen(false)} disabled={loginBusy()}>
            Cancel
          </Button>
        }
      >
        <div class="login-chooser">
          <p class="modal-lead">Choose how to sign in. Both methods use Microsoft's official OAuth 2.0 endpoints and never ask for your password inside Verdant.</p>
          <button type="button" class="login-option is-recommended" disabled={loginBusy()} onClick={() => void startMicrosoftLogin('browser')}>
            <span class="login-option-icon"><Icon name="external" size={20} /></span>
            <span class="login-option-text">
              <strong>Continue in your browser <span class="login-option-tag">Recommended</span></strong>
              <span>Opens the system browser and finishes on a local <code>127.0.0.1</code> page. Uses Authorization Code flow with PKCE (S256).</span>
            </span>
            <Show when={loginBusy()}>
              <span class="spinner" style={{ width: '16px', height: '16px' }} />
            </Show>
          </button>
          <button type="button" class="login-option" disabled={loginBusy()} onClick={() => void startMicrosoftLogin('device')}>
            <span class="login-option-icon"><Icon name="key" size={20} /></span>
            <span class="login-option-text">
              <strong>Use a one-time code</strong>
              <span>Shows a short code to enter at <code>microsoft.com/link</code> on any device. Works everywhere, including the Nintendo Switch test client id.</span>
            </span>
          </button>
          <Show when={loginError()}>
            <Banner tone="error" icon="error">{loginError()}</Banner>
          </Show>
          <p class="panel-foot">
            Browser sign-in needs <code>http://localhost</code> registered as a redirect URI under <strong>Mobile and desktop applications</strong> in your Azure app registration — see Settings → Integrations.
          </p>
        </div>
      </Modal>

      {/* Microsoft sign-in dialog: waiting for the browser redirect, or device code */}
      <Modal
        open={login() !== null}
        title={login()?.method === 'browser' ? 'Sign in with Microsoft in your browser' : 'Sign in with Microsoft'}
        size="md"
        dismissable={false}
        onClose={() => void cancelLogin()}
        footer={
          <Button variant="ghost" onClick={() => void cancelLogin()}>
            Cancel sign-in
          </Button>
        }
      >
        <Show when={login()}>
          {(info) => (
            <Show
              when={info().method === 'browser'}
              fallback={
                <div class="device-login">
                  <p class="modal-lead">{info().message || 'Open the Microsoft page and enter this one-time code.'}</p>
                  <div class="device-code" aria-label={`One-time code ${info().user_code}`}>
                    {info().user_code}
                  </div>
                  <div class="device-actions">
                    <Button variant="primary" icon="external" onClick={() => void openExternal(info().verification_uri)}>
                      Open {info().verification_uri.replace(/^https?:\/\//, '')}
                    </Button>
                    <Button icon="copy" onClick={() => void copyText(info().user_code, 'Code copied')}>
                      Copy code
                    </Button>
                    <Button icon="copy" onClick={() => void copyText(info().verification_uri, 'Link copied')}>
                      Copy link
                    </Button>
                  </div>
                  <div class="device-wait" role="status">
                    <span class="spinner" style={{ width: '16px', height: '16px' }} />
                    <span>{loginJob()?.message ?? 'Waiting for you to finish signing in…'}</span>
                  </div>
                  <Show when={loginError()}>
                    <Banner tone="error" icon="error">{loginError()}</Banner>
                  </Show>
                  <Show when={isSwitchClient()}>
                    <p class="integration-note">
                      <Icon name="info" size={14} /> Nintendo Switch test client id: development/testing only — Microsoft shows “Minecraft for Nintendo Switch” on the sign-in page.
                    </p>
                  </Show>
                  <p class="panel-foot">
                    The code expires in about {Math.round(info().expires_in / 60)} minutes. Verdant polls Microsoft in the background using the legacy Live Connect flow for the Switch test id, or Entra ID otherwise, then exchanges the Xbox Live and Minecraft services tokens. No password ever reaches the launcher.
                  </p>
                </div>
              }
            >
              <div class="device-login browser-login">
                <p class="modal-lead">{info().message || 'Finish signing in in your browser.'}</p>
                <div class="browser-login-card">
                  <span class="browser-login-icon"><Icon name="external" size={20} /></span>
                  <div>
                    <strong>{info().opened ? 'Your system browser is opening Microsoft’s sign-in page.' : 'Open the sign-in link in your browser.'}</strong>
                    <span>Sign in with the Microsoft account that owns Minecraft: Java Edition. When the page says “Sign-in response received”, return here to see the result.</span>
                  </div>
                </div>
                <div class="device-actions">
                  <Button variant="primary" icon="external" loading={reopening()} onClick={() => void reopenBrowser(info().flow_id)}>
                    Open browser again
                  </Button>
                  <Button icon="copy" onClick={() => void copyText(info().authorize_url ?? info().verification_uri, 'Sign-in link copied')}>
                    Copy sign-in link
                  </Button>
                </div>
                <div class="device-wait" role="status">
                  <span class="spinner" style={{ width: '16px', height: '16px' }} />
                  <span>{loginJob()?.message ?? 'Waiting for you to finish signing in your browser…'}</span>
                </div>
                <Show when={loginError()}>
                  <Banner tone="error" icon="error">{loginError()}</Banner>
                </Show>
                <p class="panel-foot">
                  Authorization Code flow with PKCE (S256). Microsoft redirects only to <code>{info().redirect_uri ?? 'http://localhost'}</code> — Verdant's temporary listener on <code>127.0.0.1</code> receives the one-time code, exchanges it for tokens, and closes. The request expires in about {Math.round(info().expires_in / 60)} minutes. If no browser opened, use “Open browser again”.
                </p>
              </div>
            </Show>
          )}
        </Show>
      </Modal>

      {/* Offline profile dialog */}
      <Modal
        open={offlineOpen()}
        title="Add offline profile"
        size="sm"
        onClose={() => !addingOffline() && setOfflineOpen(false)}
        dismissable={!addingOffline()}
        footer={
          <>
            <Button variant="ghost" onClick={() => setOfflineOpen(false)} disabled={addingOffline()}>
              Cancel
            </Button>
            <Button variant="primary" icon="plus" loading={addingOffline()} onClick={() => void addOffline()}>
              Create offline profile
            </Button>
          </>
        }
      >
        <div class="form-grid">
          <Field label="Username" forId="offline-username" error={usernameError()} hint="3–16 characters: letters, digits or underscore. Used for the offline UUID (UUIDv3 of “OfflinePlayer:name”).">
            <TextInput
              id="offline-username"
              data-autofocus
              value={username()}
              maxlength={16}
              placeholder="e.g. LocalAlex"
              onInput={(e) => setUsername(e.currentTarget.value)}
              onKeyDown={(e) => e.key === 'Enter' && void addOffline()}
            />
          </Field>
          <div class="warning-box" role="note">
            <div class="warning-box-icon"><Icon name="warn" size={18} /></div>
            <div>
              <strong>Offline profiles are not real Minecraft accounts.</strong>
              <ul>
                <li>They are labelled <em>Offline</em> in the launcher and cannot change skins or capes.</li>
                <li>They use a deterministic offline UUID: <code>UUIDv3("OfflinePlayer:&lt;name&gt;")</code>.</li>
                <li>Minecraft servers with <code>online-mode=true</code> will reject them. Only use offline profiles on servers you own that allow it, or in single-player.</li>
              </ul>
            </div>
          </div>
        </div>
      </Modal>
    </div>
  );
};

export default AccountsPage;

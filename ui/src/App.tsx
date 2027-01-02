import { For, Match, Show, Suspense, Switch, createEffect, createMemo, createSignal, lazy, onCleanup, onMount, type Component } from 'solid-js';
import Icon, { type IconName } from './components/Icon';
import AccountAvatar from './components/AccountAvatar';
import { Badge, Button, EmptyState, IconButton, Modal, ProgressBar, Spinner, closeAllMenus } from './components/ui';
import { errorMessage, getBridge, isTauriRuntime, unwrapJobEvent, type Bridge } from './lib/bridge';
import { AppContext, createHashRouter, parseRoute, type AppApi } from './lib/app';
import { dismissToast, toast, toasts } from './lib/toast';
import { WorkspaceContext, type Workspace } from './lib/workspace';
import { isJobActive } from './lib/format';
import { checkForUpdates, updateInfo } from './lib/updates';
import type { AccountRecord, AppSettings, Bootstrap, CustomTheme, InstanceRecord, IntegrationsConfig, JobSnapshot, ManualDownloadItem, PackResult, SkinRecord } from './lib/types';
import { createTranslator } from './lib/i18n';
import { createDomTranslator } from './lib/autoTranslate';
import './styles.css';

const LibraryPage = lazy(() => import('./features/library/LibraryPage'));
const InstancePage = lazy(() => import('./features/instance/InstancePage'));
const BrowsePage = lazy(() => import('./features/browse/BrowsePage'));
const ScreenshotsPage = lazy(() => import('./features/screenshots/ScreenshotsPage'));
const SkinsPage = lazy(() => import('./features/skins/SkinsPage'));
const AccountsPage = lazy(() => import('./features/accounts/AccountsPage'));
const SettingsPage = lazy(() => import('./features/settings/SettingsPage'));

const DEFAULT_SETTINGS: AppSettings = { theme: 'dark', language: null, reduced_motion: false, curseforge_base_url: null, discord_rpc_enabled: true, discord_client_id: '1587560655253274698', new_year_effects_enabled: true, new_year_seen_year: null };
const DEFAULT_CONFIG: IntegrationsConfig = {
  curseforge_configured: false,
  curseforge_source: null,
  curseforge_base_url: null,
  microsoft_client_configured: false,
  microsoft_client_source: null,
  microsoft_client_id: null,
  microsoft_browser_supported: false,
};
const NAV_ITEMS: { id: string; label: string; icon: IconName; to: string }[] = [
  { id: 'library', label: 'Library', icon: 'home', to: '/' },
  { id: 'browse', label: 'Browse', icon: 'compass', to: '/browse' },
  { id: 'screenshots', label: 'Screenshots', icon: 'image', to: '/screenshots' },
  { id: 'skins', label: 'Skins', icon: 'shirt', to: '/skins' },
  { id: 'accounts', label: 'Accounts', icon: 'user', to: '/accounts' },
  { id: 'settings', label: 'Settings', icon: 'settings', to: '/settings' },
];

const BUILT_IN_LIGHT = new Set(['light']);
const CUSTOM_THEME_VARS = [
  '--accent', '--accent-strong', '--accent-ink', '--accent-soft', '--accent-soft-strong', '--accent-ring',
  '--bg', '--bg-raised', '--surface', '--surface-2', '--surface-3', '--surface-hover', '--border', '--border-strong',
  '--text', '--text-2', '--text-3', '--text-inverse', '--blue', '--purple', '--amber', '--red', '--green',
];

function resolveTheme(theme: AppSettings['theme'], customThemes: CustomTheme[] = []): 'dark' | 'light' {
  if (theme === 'system') {
    return typeof window !== 'undefined' && window.matchMedia?.('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  }
  if (theme.startsWith('custom:')) {
    const id = theme.slice('custom:'.length);
    const found = customThemes.find((t) => t.id === id);
    return found?.base === 'light' ? 'light' : 'dark';
  }
  return BUILT_IN_LIGHT.has(theme) ? 'light' : 'dark';
}

function applyTheme(settings: AppSettings, customThemes: CustomTheme[] = []) {
  if (typeof document === 'undefined') return;
  const effective = resolveTheme(settings.theme, customThemes);
  const isCustom = settings.theme.startsWith('custom:');
  const root = document.documentElement;
  root.dataset.theme = isCustom ? settings.theme : settings.theme === 'system' ? effective : settings.theme;
  root.dataset.base = effective;
  const custom = isCustom ? customThemes.find((t) => 'custom:' + t.id === settings.theme) : undefined;
  for (const name of CUSTOM_THEME_VARS) {
    const value = custom?.colors?.[name];
    if (value) root.style.setProperty(name, value);
    else root.style.removeProperty(name);
  }
  if (settings.reduced_motion) document.documentElement.dataset.reducedMotion = 'true';
  else delete document.documentElement.dataset.reducedMotion;
  try {
    if (typeof window !== 'undefined') {
      window.localStorage.setItem('verdant.theme', effective);
      if (settings.reduced_motion) window.localStorage.setItem('verdant.reducedMotion', '1');
      else window.localStorage.removeItem('verdant.reducedMotion');
    }
  } catch {
    /* storage may be unavailable */
  }
}

function mergeJob(list: JobSnapshot[], job: JobSnapshot): JobSnapshot[] {
  const idx = list.findIndex((j) => j.id === job.id);
  if (idx === -1) return [job, ...list];
  const copy = [...list];
  copy[idx] = job;
  return copy;
}

const App: Component = () => {
  const router = createHashRouter();
  const [bridge, setBridge] = createSignal<Bridge | null>(null);
  const [booted, setBooted] = createSignal(false);
  const [bootError, setBootError] = createSignal<string | null>(null);
  const [instances, setInstances] = createSignal<InstanceRecord[]>([]);
  const [accounts, setAccounts] = createSignal<AccountRecord[]>([]);
  const [skins, setSkins] = createSignal<SkinRecord[]>([]);
  const [jobs, setJobs] = createSignal<JobSnapshot[]>([]);
  const [settings, setSettings] = createSignal<AppSettings>(DEFAULT_SETTINGS);
  const [customThemes, setCustomThemes] = createSignal<CustomTheme[]>([]);
  const tr = createTranslator(settings);
  const t = tr.t;
  const domTranslator = createDomTranslator();
  onCleanup(() => domTranslator.dispose());
  const [paths, setPaths] = createSignal<{ data_dir: string }>({ data_dir: '' });
  const [config, setConfig] = createSignal(DEFAULT_CONFIG);
  const [paletteOpen, setPaletteOpen] = createSignal(false);
  const [paletteQuery, setPaletteQuery] = createSignal('');
  const [trayOpen, setTrayOpen] = createSignal(false);
  const [themeMenuOpen, setThemeMenuOpen] = createSignal(false);
  const [clearingJobs, setClearingJobs] = createSignal(false);
  let themeMenuRef: HTMLDivElement | undefined;
  const [installedPack, setInstalledPack] = createSignal<NonNullable<PackResult['data']> | null>(null);
  const [manualQueue, setManualQueue] = createSignal<ManualDownloadItem[]>([]);
  const [draggingPack, setDraggingPack] = createSignal(false);
  const [draggingPaths, setDraggingPaths] = createSignal<string[]>([]);
  const handledTerminal = new Set<string>();
  const clearedJobs = new Set<string>();

  const activeAccount = createMemo(() => accounts().find((a) => a.active) ?? accounts()[0] ?? null);
  const activeJobCount = createMemo(() => jobs().filter(isJobActive).length);
  createEffect((previousCount: number) => {
    const count = activeJobCount();
    if (previousCount === 0 && count > 0) setTrayOpen(true);
    return count;
  }, 0);

  // While Minecraft is running, step back into the taskbar and let WebView2
  // shed memory. A launcher that was already open when the game started is
  // left alone until the next launch/exit transition.
  let launchBackgroundReady = false;
  let launchBackgroundActive = false;
  createEffect(() => {
    if (!booted()) return;
    const playing = jobs().some(
      (job) => job.kind === 'launch' && isJobActive(job) && job.message === 'Game running',
    );
    if (!launchBackgroundReady) {
      launchBackgroundReady = true;
      launchBackgroundActive = playing;
      return;
    }
    if (playing === launchBackgroundActive) return;
    launchBackgroundActive = playing;
    void bridge()?.set_window_background_mode?.(playing).catch(() => {});
  });
  const parsed = createMemo(() => parseRoute(router.route()));
  const dropTargetInstance = createMemo(() => {
    const p = parsed();
    if (p.name !== 'instance' || p.tab !== 'content') return null;
    return instances().find((instance) => instance.id === p.id) ?? null;
  });
  const dropHasSkins = createMemo(() => draggingPaths().some((path) => /\.png$/i.test(path)));
  const dropHasPacks = createMemo(() => draggingPaths().some((path) => /\.(mrpack|zip)$/i.test(path)));
  const dropHasInstanceContent = createMemo(() => draggingPaths().some((path) => /\.(jar|zip|mrpack)$/i.test(path)));
  const activeNav = createMemo(() => {
    const p = parsed();
    return p.name === 'instance' ? 'library' : p.name;
  });
  let navRef: HTMLElement | undefined;
  let navPillRef: HTMLDivElement | undefined;
  function positionNavPill() {
    if (!navRef || !navPillRef) return;
    const index = NAV_ITEMS.findIndex((item) => item.id === activeNav());
    const button = navRef.querySelectorAll<HTMLElement>('.nav-item')[index];
    if (!button) return;
    navPillRef.style.transform = `translateY(${button.offsetTop}px)`;
    navPillRef.style.height = `${button.offsetHeight}px`;
  }
  createEffect(() => {
    activeNav();
    positionNavPill();
  });
  onMount(() => {
    positionNavPill();
    const frame = window.requestAnimationFrame(() => navRef?.classList.add('is-ready'));
    const observer = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(() => positionNavPill()) : null;
    if (navRef && observer) observer.observe(navRef);
    const onResize = () => positionNavPill();
    window.addEventListener('resize', onResize);
    onCleanup(() => {
      window.cancelAnimationFrame(frame);
      observer?.disconnect();
      window.removeEventListener('resize', onResize);
    });
  });
  const pageTitle = createMemo(() => {
    const p = parsed();
    switch (p.name) {
      case 'browse':
        return { title: t('page.browse.title'), sub: t('page.browse.sub') };
      case 'screenshots':
        return { title: t('page.screenshots.title'), sub: t('page.screenshots.sub') };
      case 'skins':
        return { title: t('page.skins.title'), sub: t('page.skins.sub') };
      case 'accounts':
        return { title: t('page.accounts.title'), sub: t('page.accounts.sub') };
      case 'settings':
        return { title: t('page.settings.title'), sub: t('page.settings.sub') };
      case 'instance':
        return { title: t('page.instance.title'), sub: t('page.instance.sub') };
      default:
        return { title: t('page.library.title'), sub: t('page.library.sub') };
    }
  });

  async function reload() {
    const b = bridge();
    if (!b) return;
    try {
      const boot: Bootstrap = await b.bootstrap();
      setInstances(boot.instances);
      setAccounts(boot.accounts);
      setSkins(boot.skins);
      for (const job of boot.jobs) {
        if (isJobActive(job)) {
          if (!jobs().some((j) => j.id === job.id)) trackJob(job);
        } else {
          void handleJob(job, jobs().some((j) => j.id === job.id && isJobActive(j)));
        }
      }
      setSettings({ ...DEFAULT_SETTINGS, ...boot.settings });
      setPaths(boot.paths);
      setConfig({ ...DEFAULT_CONFIG, ...boot.config });
      void b.list_custom_themes().then(setCustomThemes).catch(() => undefined);
    } catch (err) {
      setBootError(errorMessage(err));
    }
  }

  async function reloadSkins() {
    const b = bridge();
    if (!b) return;
    try {
      const boot = await b.bootstrap();
      setSkins(boot.skins);
    } catch (err) {
      toast.error('Could not refresh skins', errorMessage(err));
    }
  }

  async function installPackFromPath(path: string, target?: InstanceRecord | null) {
    try {
      const b = bridge() ?? (await getBridge());
      if (!bridge()) setBridge(b);
      const job = target
        ? await b.install_pack_zip(target.id, path)
        : await b.install_pack_archive(path);
      trackJob(job);
    } catch (err) {
      toast.error('Could not install pack', errorMessage(err));
    }
  }

  async function installContentFromPath(path: string, target: InstanceRecord) {
    try {
      const b = bridge() ?? (await getBridge());
      if (!bridge()) setBridge(b);
      trackJob(await b.install_local_content(target.id, path));
    } catch (err) {
      toast.error('Could not install content', errorMessage(err));
    }
  }

  async function importSkinsFromPaths(paths: string[]) {
    try {
      const b = bridge() ?? (await getBridge());
      if (!bridge()) setBridge(b);
      const imported: string[] = [];
      for (const path of paths) {
        const filename = path.replace(/\\/g, '/').split('/').pop() ?? '';
        const name = (filename.replace(/\.png$/i, '') || 'Imported skin').trim().slice(0, 80);
        try {
          const rec = await b.import_skin(name || 'Imported skin', 'classic', { path });
          imported.push(rec.name);
        } catch (err) {
          toast.error(`Could not import ${filename || 'skin'}`, errorMessage(err));
        }
      }
      if (imported.length === 0) return;
      await reloadSkins();
      toast.success(
        imported.length === 1 ? 'Skin added to your wardrobe' : `${imported.length} skins added`,
        imported.length === 1 ? imported[0] : 'Drop more PNG files to add them to your wardrobe.',
      );
    } catch (err) {
      toast.error('Could not import skin', errorMessage(err));
    }
  }

  function trackJob(job: JobSnapshot) {
    if (clearedJobs.has(job.id)) return;
    setJobs((list) => {
      const previous = list.find((j) => j.id === job.id);
      if (previous && !isJobActive(previous) && isJobActive(job)) return list;
      return mergeJob(list, job);
    });
  }

  async function clearFinishedJobs() {
    const b = bridge();
    if (!b || clearingJobs()) return;
    setClearingJobs(true);
    try {
      for (const id of await b.clear_finished_jobs()) {
        clearedJobs.add(id);
        handledTerminal.delete(id);
      }
      setJobs((list) => list.filter((job) => !clearedJobs.has(job.id)));
      if (jobs().length === 0) setTrayOpen(false);
    } catch (err) {
      fail('Could not clear finished jobs', err);
    } finally {
      setClearingJobs(false);
    }
  }

  async function handleJob(job: JobSnapshot, notify: boolean) {
    if (clearedJobs.has(job.id)) return;
    trackJob(job);
    if (!isJobActive(job) && notify && !handledTerminal.has(job.id)) {
      handledTerminal.add(job.id);
      if (job.state === 'failed') {
        toast.error(`${job.label} failed`, job.message ?? 'The task did not complete.');
      } else if (job.state === 'cancelled') {
        toast.info(`${job.label} cancelled`);
      } else {
        toast.success(job.label, job.message ?? 'Done');
      }
      const b = bridge();
      let result: PackResult | null = null;
      if (b?.get_job_result) {
        try {
          result = await b.get_job_result(job.id);
        } catch {
          /* result details are optional */
        }
      }
      await reload();
      if (result?.data) setInstalledPack(result.data);
      const manual = result?.manual ?? [];
      if (manual.length) setManualQueue((queue) => [...queue, ...manual]);
    }
  }

  onMount(() => {
    const cleanups: (() => void)[] = [];
    let disposed = false;
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPaletteQuery('');
        setPaletteOpen((v) => !v);
      } else if (e.key === 'Escape') {
        setPaletteOpen(false);
        setTrayOpen(false);
        closeAllMenus();
      }
    };
    window.addEventListener('keydown', onKey);
    cleanups.push(() => window.removeEventListener('keydown', onKey));
    onCleanup(() => {
      disposed = true;
      for (const fn of cleanups) fn();
      bridge()?.dispose();
    });
    void initialize();
    async function initialize() {
      try {
        const b = await getBridge();
        if (disposed) return;
        setBridge(b);
        const boot = await b.bootstrap();
        if (disposed) return;
        setInstances(boot.instances);
        setAccounts(boot.accounts);
        setSkins(boot.skins);
        for (const job of boot.jobs) if (!isJobActive(job)) handledTerminal.add(job.id);
        setJobs(boot.jobs);
        setSettings({ ...DEFAULT_SETTINGS, ...boot.settings });
        setPaths(boot.paths);
        setConfig({ ...DEFAULT_CONFIG, ...boot.config });
        void b.list_custom_themes().then(setCustomThemes).catch(() => undefined);
        setBooted(true);

        cleanups.push(
          b.on('job://progress', (payload) => {
            const { job } = unwrapJobEvent(payload);
            if (job) void handleJob(job, true);
          }),
        );
        cleanups.push(
          b.on('auth://changed', (list: AccountRecord[]) => {
            if (Array.isArray(list)) {
              setAccounts(list);
              const added = list.find((a) => a.kind === 'microsoft' && a.active);
              if (added) toast.success('Signed in', `Welcome, ${added.username}`);
            } else {
              void reload();
            }
          }),
        );
        cleanups.push(b.on('instance://changed', () => void reload()));

        // Poll active jobs softly so progress messages and terminal states show
        // even if an event was coalesced or missed during window creation.
        const timer = window.setInterval(async () => {
          if (!jobs().some(isJobActive)) return;
          try {
            const list = await b.list_jobs();
            for (const job of list) {
              const prev = jobs().find((j) => j.id === job.id);
              void handleJob(job, !!prev && isJobActive(prev));
            }
          } catch {
            /* transient IPC errors while busy are ignored */
          }
        }, 1000);
        cleanups.push(() => window.clearInterval(timer));

        // Keep `system` theme in sync when the OS preference changes.
        const media = window.matchMedia?.('(prefers-color-scheme: light)');
        const onMedia = () => applyTheme(settings(), customThemes());
        media?.addEventListener?.('change', onMedia);
        cleanups.push(() => media?.removeEventListener?.('change', onMedia));
      } catch (err) {
        if (!disposed) setBootError(errorMessage(err, 'Could not initialise the launcher backend'));
      }
    }
  });

  onMount(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const { getCurrentWebview } = await import('@tauri-apps/api/webview');
        const off = await getCurrentWebview().onDragDropEvent((event) => {
          if (disposed) return;
          const payload = event.payload;
          if (payload.type === 'enter') {
            setDraggingPaths(payload.paths);
            setDraggingPack(true);
          } else if (payload.type === 'over') {
            setDraggingPack(true);
          } else if (payload.type === 'leave') {
            setDraggingPack(false);
            setDraggingPaths([]);
          } else if (payload.type === 'drop') {
            setDraggingPack(false);
            setDraggingPaths([]);
            const skins = payload.paths.filter((path) => /\.png$/i.test(path));
            const target = dropTargetInstance();
            if (target) {
              const contentFiles = payload.paths.filter((path) => /\.(jar|zip|mrpack)$/i.test(path));
              if (skins.length === 0 && contentFiles.length === 0) {
                toast.warning('Unsupported file', 'Drop a mod .jar, resource/shader pack .zip, .mrpack archive, or skin .png.');
                return;
              }
              if (skins.length > 0) void importSkinsFromPaths(skins);
              for (const path of contentFiles) void installContentFromPath(path, target);
              return;
            }
            const packs = payload.paths.filter((path) => /\.(mrpack|zip)$/i.test(path));
            if (skins.length === 0 && packs.length === 0) {
              if (payload.paths.some((path) => /\.jar$/i.test(path))) {
                toast.warning('Open an instance first', 'Drag mods into an instance’s Content tab to install them there.');
              } else {
                toast.warning('Unsupported file', 'Drop a .mrpack, a modpack .zip archive, or a skin .png.');
              }
              return;
            }
            if (skins.length > 0) void importSkinsFromPaths(skins);
            for (const path of packs) void installPackFromPath(path, null);
          }
        });
        if (disposed) off();
        else unlisten = off;
      } catch (err) {
        console.warn('[drag-drop] could not register native file drop', err);
      }
    })();
    onCleanup(() => {
      disposed = true;
      unlisten?.();
    });
  });

  createEffect(() => {
    applyTheme(settings(), customThemes());
    if (typeof document !== 'undefined') document.documentElement.lang = tr.locale();
    domTranslator.apply(tr.locale());
  });

  let autoUpdateChecked = false;
  createEffect(() => {
    const b = bridge();
    if (!booted() || bootError() || !b || autoUpdateChecked) return;
    autoUpdateChecked = true;
    void checkForUpdates(b);
  });

  function fail(title: string, err: unknown) {
    toast.error(title, errorMessage(err));
  }
  function ok(title: string, message?: string) {
    toast.success(title, message);
  }

  async function selectTheme(theme: AppSettings['theme']) {
    const b = bridge();
    if (!b) return;
    setThemeMenuOpen(false);
    setSettings((s) => ({ ...s, theme }));
    try {
      await b.set_setting('theme', theme);
    } catch (err) {
      fail('Could not save theme', err);
    }
  }

  async function quickToggleTheme() {
    const next: AppSettings['theme'] = resolveTheme(settings().theme, customThemes()) === 'dark' ? 'light' : 'dark';
    await selectTheme(next);
  }

  createEffect(() => {
    if (!themeMenuOpen()) return;
    const onPointer = (event: PointerEvent) => {
      if (themeMenuRef && !themeMenuRef.contains(event.target as Node)) setThemeMenuOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setThemeMenuOpen(false);
    };
    document.addEventListener('pointerdown', onPointer);
    document.addEventListener('keydown', onKey);
    onCleanup(() => {
      document.removeEventListener('pointerdown', onPointer);
      document.removeEventListener('keydown', onKey);
    });
  });

  const themeOptions = createMemo<{ value: AppSettings['theme']; label: string; icon: IconName; swatch: string }[]>(() => {
    const builtIn: { value: AppSettings['theme']; label: string; icon: IconName; swatch: string }[] = [
      { value: 'system', label: t('theme.system'), icon: 'monitor', swatch: 'linear-gradient(135deg, #edf1ee 50%, #20251f 50%)' },
      { value: 'dark', label: t('theme.dark'), icon: 'moon', swatch: '#1a1f1d' },
      { value: 'light', label: t('theme.light'), icon: 'sun', swatch: '#f4f6f4' },
      { value: 'forest', label: t('theme.forest'), icon: 'sparkles', swatch: '#45d483' },
      { value: 'ocean', label: t('theme.ocean'), icon: 'sparkles', swatch: '#4ea7f5' },
      { value: 'ember', label: t('theme.ember'), icon: 'sparkles', swatch: '#ff9b52' },
      { value: 'orchid', label: t('theme.orchid'), icon: 'sparkles', swatch: '#c987ff' },
    ];
    return [
      ...builtIn,
      ...customThemes().map((theme) => ({
        value: `custom:${theme.id}` as AppSettings['theme'],
        label: theme.name,
        icon: 'sparkles' as IconName,
        swatch: theme.colors['--accent'] || '#45d483',
      })),
    ];
  });

  const workspace: Workspace = {
    booted,
    bootError,
    instances,
    accounts,
    skins,
    jobs,
    installedPack,
    dismissInstalledPack: () => setInstalledPack(null),
    settings,
    paths,
    config,
    reload,
    reloadSkins,
    trackJob,
    applyConfig: (next: IntegrationsConfig) => setConfig((prev) => ({ ...prev, ...next })),
    fail,
    ok,
  };

  const paletteActions = createMemo(() => {
    const q = paletteQuery().trim().toLowerCase();
    const actions: { label: string; hint?: string; icon: IconName; run: () => void }[] = [
      ...NAV_ITEMS.map((n) => ({ label: `${t('shell.goTo')} ${t('nav.' + n.id)}`, icon: n.icon, hint: n.to, run: () => router.navigate(n.to) })),
      { label: 'New instance', icon: 'plus' as IconName, hint: 'Library', run: () => { router.navigate('/'); queueMicrotask(() => window.dispatchEvent(new CustomEvent('verdant:new-instance'))); } },
      { label: `${t('settings.theme')}: ${resolveTheme(settings().theme, customThemes()) === 'dark' ? 'light' : 'dark'}`, icon: 'sun' as IconName, run: () => void quickToggleTheme() },
      { label: 'Reload workspace', icon: 'refresh' as IconName, run: () => void reload() },
      ...instances().map((inst) => ({ label: `Open ${inst.name}`, icon: 'cube' as IconName, hint: `${inst.mc_version} · ${inst.loader}`, run: () => router.navigate(`/instance/${inst.id}`) })),
    ];
    return q ? actions.filter((a) => `${a.label} ${a.hint ?? ''}`.toLowerCase().includes(q)) : actions;
  });

  function runPalette(index: number) {
    const action = paletteActions()[index];
    if (!action) return;
    setPaletteOpen(false);
    action.run();
  }

  const appApi: AppApi = {
    get bridge() {
      return bridge() as Bridge;
    },
    version: '0.3.1',
    refresh: () => (booted() ? 1 : 0),
    bump: () => void reload(),
    navigate: router.navigate,
    route: router.route,
  };

  return (
    <AppContext.Provider value={appApi}>
    <WorkspaceContext.Provider value={workspace}>
      <div class="app-shell">
        <a class="skip-link" href="#main">
          {t('shell.skip')}
        </a>
        <aside class="sidebar" aria-label="Primary navigation">
          <button type="button" class="brand" data-no-translate="true" onClick={() => router.navigate('/')} aria-label="Verdant home">
            <span class="brand-mark" aria-hidden="true">
              <Icon name="sparkles" size={19} />
            </span>
            <span class="brand-text">
              <strong>Verdant</strong>
              <small>{t('shell.tagline')}</small>
            </span>
          </button>

          <nav class="nav" ref={navRef}>
            <div class="nav-pill" ref={navPillRef} aria-hidden="true" />
            <For each={NAV_ITEMS}>
              {(item) => (
                <button
                  type="button"
                  class={`nav-item ${activeNav() === item.id ? 'is-active' : ''}`}
                  aria-current={activeNav() === item.id ? 'page' : undefined}
                  onClick={() => router.navigate(item.to)}
                >
                  <Icon name={item.icon} size={18} />
                  <span>{t('nav.' + item.id)}</span>
                  <Show when={item.id === 'library' && instances().length > 0}>
                    <span class="nav-count">{instances().length}</span>
                  </Show>
                  <Show when={item.id === 'browse' && activeJobCount() > 0}>
                    <span class="nav-dot" aria-label="Jobs running" />
                  </Show>
                </button>
              )}
            </For>
          </nav>

          <div class="sidebar-spacer" />

          <button type="button" class="palette-trigger" onClick={() => setPaletteOpen(true)}>
            <Icon name="search" size={15} />
            <span>{t('shell.jump')}</span>
            <kbd>Ctrl K</kbd>
          </button>

          <button type="button" class="sidebar-account" onClick={() => router.navigate('/accounts')} aria-label={t('shell.manageAccounts')}>
            <Show when={activeAccount()} fallback={<><span class="account-ghost"><Icon name="user" size={16} /></span><span class="sidebar-account-text"><strong>{t('shell.noAccount')}</strong><small>{t('shell.addAccount')}</small></span></>}>
              {(acct) => (
                <>
                  <AccountAvatar account={acct()} size={34} />
                  <span class="sidebar-account-text">
                    <strong>{acct().username}</strong>
                    <small>{acct().kind === 'microsoft' ? t('shell.microsoftAccount') : t('shell.offlineProfile')}</small>
                  </span>
                  <Badge tone={acct().kind === 'microsoft' ? 'green' : 'amber'}>{acct().kind === 'microsoft' ? 'MSA' : 'Offline'}</Badge>
                </>
              )}
            </Show>
          </button>
          <Show when={updateInfo()?.available}>
            <button type="button" class="sidebar-update" onClick={() => router.navigate('/settings')}>
              <Icon name="download" size={14} />
              <span>{t('shell.update', { version: updateInfo()!.latest_version })}</span>
            </button>
          </Show>
          <div class="sidebar-foot" data-no-translate="true">
            <span>v0.3.1</span>
            <span>Rust + Tauri + Solid</span>
          </div>
        </aside>

        <div class="main-column">
          <header class="topbar">
            <Show when={pageTitle()}>
              {(title) => (
                <div class="topbar-title">
                  <h1>{title().title}</h1>
                  <p>{title().sub}</p>
                </div>
              )}
            </Show>
            <div class="topbar-actions">
              <Show when={activeJobCount() > 0}>
                <button type="button" class="topbar-jobs" onClick={() => setTrayOpen((v) => !v)} aria-label="Show background jobs">
                  <Spinner size={14} />
                  <span>{activeJobCount()} running</span>
                </button>
              </Show>
              <div class="theme-menu-wrap" ref={themeMenuRef}>
                <IconButton
                  icon={resolveTheme(settings().theme, customThemes()) === 'dark' ? 'sun' : 'moon'}
                  label={t('settings.theme')}
                  active={themeMenuOpen()}
                  onClick={() => setThemeMenuOpen((open) => !open)}
                />
                <Show when={themeMenuOpen()}>
                  <div class="theme-menu" role="menu" aria-label={t('settings.theme')}>
                    <For each={themeOptions()}>
                      {(option) => (
                        <button
                          type="button"
                          role="menuitemradio"
                          aria-checked={settings().theme === option.value}
                          class={`theme-menu-item ${settings().theme === option.value ? 'is-active' : ''}`}
                          onClick={() => void selectTheme(option.value)}
                        >
                          <span class="theme-menu-swatch" style={{ background: option.swatch }} aria-hidden="true" />
                          <Icon name={option.icon} size={15} />
                          <span class="theme-menu-label">{option.label}</span>
                          <Show when={settings().theme === option.value}>
                            <Icon name="check" size={14} />
                          </Show>
                        </button>
                      )}
                    </For>
                  </div>
                </Show>
              </div>
            </div>
          </header>

          <main id="main" class="content" tabindex="-1">
            <Show when={bootError()}>
              <EmptyState
                icon="error"
                title="The backend could not start"
                description={bootError() ?? ''}
                action={<Button variant="primary" icon="refresh" onClick={() => void reload()}>Try again</Button>}
              />
            </Show>

            <Show when={!bootError() && !booted()}>
              <div class="boot-screen" role="status" aria-live="polite">
                <span class="brand-mark brand-mark-large"><Icon name="sparkles" size={28} /></span>
                <Spinner size={20} />
                <p>Waking up your library…</p>
                <div class="boot-skeleton">
                  <div class="skeleton" style={{ height: '112px', 'border-radius': '16px' }} />
                  <div class="skeleton" style={{ height: '112px', 'border-radius': '16px' }} />
                  <div class="skeleton" style={{ height: '112px', 'border-radius': '16px' }} />
                </div>
              </div>
            </Show>

            <Show when={booted() && !bootError() && bridge()}>
              <Suspense fallback={<div class="page-loading"><Spinner size={20} /><span>Loading view…</span></div>}>
                <Switch>
                  <Match when={parsed().name === 'library'}>
                    <LibraryPage />
                  </Match>
                  <Match when={parsed().name === 'instance' && parsed()}>
                    {(p) => <InstancePage instanceId={(p() as { id: string }).id} tab={(p() as { tab: string }).tab} navigateTab={(tab) => router.navigate(`/instance/${(p() as { id: string }).id}/${tab}`)} />}
                  </Match>
                  <Match when={parsed().name === 'browse'}>
                    <BrowsePage initialKind={(parsed() as { kind?: string }).kind ?? 'mod'} />
                  </Match>
                  <Match when={parsed().name === 'screenshots'}>
                    <ScreenshotsPage />
                  </Match>
                  <Match when={parsed().name === 'skins'}>
                    <SkinsPage />
                  </Match>
                  <Match when={parsed().name === 'accounts'}>
                    <AccountsPage />
                  </Match>
                  <Match when={parsed().name === 'settings'}>
                    <SettingsPage />
                  </Match>
                </Switch>
              </Suspense>
            </Show>
          </main>
        </div>

        <Show when={draggingPack()}>
          <div class="pack-drop-overlay" role="status" aria-live="polite">
            <div class="pack-drop-card">
              <span class="pack-drop-icon">
                <Icon name={dropHasSkins() && !dropHasPacks() ? 'shirt' : 'package'} size={30} />
              </span>
              <strong>
                {dropHasSkins() && !dropHasInstanceContent()
                  ? 'Drop to add to your wardrobe'
                  : dropHasSkins() && dropHasInstanceContent()
                    ? 'Drop to add skins and content'
                    : dropTargetInstance()
                      ? 'Drop to add content to the instance'
                      : dropHasPacks()
                        ? 'Drop to install a modpack'
                        : 'Open an instance Content tab to add mods'}
              </strong>
              <span>
                {dropHasSkins() && !dropHasInstanceContent()
                  ? '.png skins — added to your local wardrobe'
                  : dropHasSkins() && dropHasInstanceContent()
                    ? '.png skins and files — skins go to the wardrobe, content goes into the instance'
                    : dropTargetInstance()
                      ? `.jar, .zip or .mrpack — installed into ${dropTargetInstance()!.name}`
                      : dropHasPacks()
                        ? '.mrpack or CurseForge .zip — a new instance will be added to your library'
                        : 'Drag mods into a specific instance’s Content tab'}
              </span>
            </div>
          </div>
        </Show>

        {/* Job tray: compact, fixed, and only visible while jobs exist. */}
        <Show when={jobs().length > 0}>
          <div class="job-tray">
            <Show when={trayOpen()}>
              <div class="job-panel" role="region" aria-label="Background jobs">
                <div class="job-panel-head">
                  <strong>Background jobs</strong>
                  <span>{activeJobCount() > 0 ? `${activeJobCount()} active` : 'all done'}</span>
                  <Show when={jobs().length > activeJobCount()}>
                    <Button size="sm" variant="ghost" disabled={clearingJobs()} onClick={() => void clearFinishedJobs()}>Clear finished</Button>
                  </Show>
                  <IconButton icon="chevron-down" label="Hide job list" size={15} onClick={() => setTrayOpen(false)} />
                </div>
                <div class="job-list">
                  <For each={jobs()}>
                    {(job) => (
                      <div class={`job-row job-${job.state}`}>
                        <div class="job-row-head">
                          <span class="job-label">{job.label}</span>
                          <Show when={isJobActive(job)}>
                            <IconButton
                              icon="close"
                              label="Cancel job"
                              size={13}
                              onClick={async () => {
                                try {
                                  await bridge()?.cancel_job(job.id);
                                } catch (err) {
                                  fail('Could not cancel job', err);
                                }
                              }}
                            />
                          </Show>
                          <Show when={!isJobActive(job)}>
                            <Badge tone={job.state === 'completed' ? 'green' : job.state === 'failed' ? 'red' : 'neutral'}>{job.state}</Badge>
                          </Show>
                        </div>
                        <Show when={isJobActive(job)}>
                          <ProgressBar value={job.progress} label={job.label} indeterminate={job.progress < 0} />
                        </Show>
                        <Show when={job.message}>
                          <div class="job-message">{job.message}</div>
                        </Show>
                      </div>
                    )}
                  </For>
                </div>
              </div>
            </Show>
            <button
              type="button"
              class={`job-fab ${trayOpen() ? 'is-open' : ''}`}
              onClick={() => setTrayOpen((v) => !v)}
              aria-label={trayOpen() ? 'Hide background jobs' : 'Show background jobs'}
              aria-expanded={trayOpen()}
            >
              <Show when={activeJobCount() > 0} fallback={<Icon name="check" size={18} />}>
                <Spinner size={18} label="Jobs running" />
              </Show>
              <span>{activeJobCount() > 0 ? `${activeJobCount()} running` : 'Jobs'}</span>
            </button>
          </div>
        </Show>

        {/* Toasts */}
        <div class="toast-stack" aria-live="polite" aria-atomic="false">
          <For each={toasts()}>
            {(t) => (
              <div class={`toast toast-${t.kind}`} role={t.kind === 'error' ? 'alert' : 'status'}>
                <span class="toast-icon">
                  <Icon name={t.kind === 'success' ? 'check' : t.kind === 'error' ? 'error' : t.kind === 'warning' ? 'warn' : 'info'} size={16} />
                </span>
                <div class="toast-text">
                  <strong>{t.title}</strong>
                  <Show when={t.message}>
                    <p>{t.message}</p>
                  </Show>
                </div>
                <IconButton icon="close" label="Dismiss notification" size={14} onClick={() => dismissToast(t.id)} />
              </div>
            )}
          </For>
        </div>

        {/* Manual downloads (CurseForge author-disallowed files, bad pack URLs) */}
        <Modal
          open={manualQueue().length > 0}
          title="Manual downloads needed"
          size="md"
          onClose={() => setManualQueue([])}
          footer={<Button variant="primary" onClick={() => setManualQueue([])}>Done</Button>}
        >
          <p class="modal-lead">
            Download these files in your browser and follow the instructions below.
          </p>
          <ul class="manual-list">
            <For each={manualQueue()}>
              {(item) => (
                <li class="manual-item">
                  <div>
                    <strong>{item.filename ?? item.name}</strong>
                     <Show when={item.reason}>
                       <small>{String(item.reason).replace(/_/g, ' ')}</small>
                     </Show>
                     <Show when={item.message}><small>{item.message}</small></Show>
                  </div>
                  <div class="manual-actions">
                     <Button size="sm" icon="external" onClick={async () => {
                       try {
                         if (!await bridge()?.open_external_url(item.url)) toast.warning('Could not open browser', item.url);
                       } catch (err) {
                         fail('Could not open browser', err);
                       }
                     }}>
                      Open page
                    </Button>
                    <IconButton
                      icon="copy"
                      label="Copy download link"
                      size={15}
                      onClick={async () => {
                        try {
                          await navigator.clipboard.writeText(item.url);
                          ok('Link copied');
                        } catch {
                          toast.warning('Clipboard unavailable', item.url);
                        }
                      }}
                    />
                  </div>
                </li>
              )}
            </For>
          </ul>
        </Modal>

        {/* Command palette */}
        <Show when={paletteOpen()}>
          <div class="palette-backdrop" onMouseDown={(e) => e.target === e.currentTarget && setPaletteOpen(false)}>
            <div class="palette" role="dialog" aria-modal="true" aria-label="Command palette">
              <div class="palette-input-row">
                <Icon name="search" size={18} />
                <input
                  data-autofocus
                  class="palette-input"
                  placeholder="Jump to an instance or a page…"
                  aria-label="Command palette search"
                  value={paletteQuery()}
                  onInput={(e) => setPaletteQuery(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      runPalette(0);
                    }
                  }}
                />
                <kbd>Esc</kbd>
              </div>
              <div class="palette-list" role="listbox" aria-label="Commands">
                <For each={paletteActions()} fallback={<div class="palette-empty">Nothing matches “{paletteQuery()}”.</div>}>
                  {(action, index) => (
                    <button type="button" class="palette-item" role="option" aria-selected={index() === 0} onClick={() => runPalette(index())}>
                      <Icon name={action.icon} size={16} />
                      <span>{action.label}</span>
                      <Show when={action.hint}>
                        <kbd>{action.hint}</kbd>
                      </Show>
                    </button>
                  )}
                </For>
              </div>
            </div>
          </div>
        </Show>
      </div>
    </WorkspaceContext.Provider>
    </AppContext.Provider>
  );
};

export default App;

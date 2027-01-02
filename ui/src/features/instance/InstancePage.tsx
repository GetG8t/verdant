import { For, Show, createEffect, createMemo, createResource, createSignal, onCleanup, onMount, type Component } from 'solid-js';
import Icon, { type IconName } from '../../components/Icon';
import ScreenshotGallery from '../../components/ScreenshotGallery';
import VersionPicker from '../../components/VersionPicker';
import {
  Badge,
  Banner,
  Button,
  EmptyState,
  Field,
  IconButton,
  Modal,
  ProgressBar,
  Segmented,
  Skeleton,
  TextArea,
  TextInput,
  Toggle,
  useContextMenu,
} from '../../components/ui';
import { useApp } from '../../lib/app';
import { instanceIconUrl } from '../../lib/avatars';
import { errorMessage } from '../../lib/bridge';
import { conflictSummary } from '../../lib/derive';
import { formatPlaytime, formatRelativeTime, isJobActive, loaderLabel } from '../../lib/format';
import { loaderAccent } from '../../lib/accents';
import { toast } from '../../lib/toast';
import { useWorkspace } from '../../lib/workspace';
import type { CfFile, ConflictReport, ContentRecord, HealthReport, JobSnapshot, LogLine, ModrinthVersion, UpdateInstancePatch } from '../../lib/types';

type Tab = 'content' | 'screenshots' | 'logs' | 'crashes' | 'settings';
type ContentCategory = 'mod' | 'resourcepack' | 'shader';

const CONTENT_CATEGORIES: { id: ContentCategory; label: string; singular: string; icon: IconName; route: string }[] = [
  { id: 'mod', label: 'Mods', singular: 'mod', icon: 'package', route: 'mod' },
  { id: 'resourcepack', label: 'Resource packs', singular: 'resource pack', icon: 'image', route: 'resourcepack' },
  { id: 'shader', label: 'Shaders', singular: 'shader pack', icon: 'sparkles', route: 'shader' },
];

interface SwitchVersion {
  id: string;
  name: string;
  version: string;
  channel: string;
  date?: string | null;
  detail?: string;
}

function modrinthSwitchVersion(v: ModrinthVersion): SwitchVersion {
  return {
    id: v.id,
    name: v.name,
    version: v.version_number,
    channel: v.version_type ?? 'version',
    date: v.date_published,
    detail: `MC ${(v.game_versions ?? []).slice(0, 4).join(', ')}`,
  };
}

function curseforgeSwitchVersion(f: CfFile): SwitchVersion {
  const channel = f.releaseType === 1 ? 'release' : f.releaseType === 2 ? 'beta' : f.releaseType === 3 ? 'alpha' : 'file';
  const versions = (f.gameVersions ?? []).slice(0, 4).join(', ');
  return {
    id: String(f.id),
    name: f.displayName || f.fileName,
    version: f.fileName,
    channel,
    detail: versions ? `MC ${versions}` : undefined,
  };
}

function switchChannelTone(channel: string): 'green' | 'amber' | 'red' | 'neutral' {
  const value = channel.toLowerCase();
  if (value === 'release') return 'green';
  if (value === 'beta') return 'amber';
  if (value === 'alpha') return 'red';
  return 'neutral';
}

const TABS: { id: Tab; label: string; icon: IconName }[] = [
  { id: 'content', label: 'Content', icon: 'package' },
  { id: 'screenshots', label: 'Screenshots', icon: 'image' },
  { id: 'logs', label: 'Logs', icon: 'terminal' },
  { id: 'crashes', label: 'Crash reports', icon: 'bug' },
  { id: 'settings', label: 'Settings', icon: 'settings' },
];

const LOG_LEVELS = ['ALL', 'INFO', 'WARN', 'ERROR'] as const;
const MAX_LOG_LINES_IN_DOM = 400;

function kindLabel(kind: string): string {
  return kind === 'resourcepack' ? 'Resource pack' : kind === 'modpack' ? 'Modpack' : kind[0]?.toUpperCase() + kind.slice(1);
}

const InstancePage: Component<{ instanceId: string; tab: string; navigateTab: (tab: Tab) => void }> = (props) => {
  const app = useApp();
  const ws = useWorkspace();
  const { openAt, menu: menuView } = useContextMenu();

  const instance = createMemo(() => ws.instances().find((i) => i.id === props.instanceId) ?? null);
  const tab = createMemo<Tab>(() => (['content', 'screenshots', 'logs', 'crashes', 'settings'].includes(props.tab) ? (props.tab as Tab) : 'content'));
  const activeAccount = createMemo(() => ws.accounts().find((a) => a.active) ?? ws.accounts()[0] ?? null);
  const launchJob = createMemo<JobSnapshot | null>(() => {
    const name = instance()?.name;
    if (!name) return null;
    return ws.jobs().find((j) => j.kind === 'launch' && isJobActive(j) && j.label.toLowerCase().includes(name.toLowerCase())) ?? null;
  });

  // ── Content state ──────────────────────────────────────────────
  const [content, setContent] = createSignal<ContentRecord[]>([]);
  const [contentIcons, setContentIcons] = createSignal<Record<string, string>>({});
  const [contentLoading, setContentLoading] = createSignal(true);
  const [conflicts, setConflicts] = createSignal<ConflictReport[]>([]);
  const [health, setHealth] = createSignal<HealthReport | null>(null);
  const [healthDismissed, setHealthDismissed] = createSignal(false);
  const [packPath, setPackPath] = createSignal('');
  const [packBusy, setPackBusy] = createSignal(false);
  const [packError, setPackError] = createSignal<string | null>(null);
  const [dragOver, setDragOver] = createSignal(false);
  const [switchTarget, setSwitchTarget] = createSignal<ContentRecord | null>(null);
  const [switchVersions, setSwitchVersions] = createSignal<SwitchVersion[]>([]);
  const [switchShowAll, setSwitchShowAll] = createSignal(false);
  const [switchLoading, setSwitchLoading] = createSignal(false);
  const [switchError, setSwitchError] = createSignal<string | null>(null);
  const [switchBusyId, setSwitchBusyId] = createSignal<string | null>(null);
  const [contentQuery, setContentQuery] = createSignal('');
  const [contentCategory, setContentCategory] = createSignal<ContentCategory>('mod');

  const categoryContent = createMemo(() => content().filter((rec) => rec.kind === contentCategory()));
  const categoryCount = (kind: ContentCategory) => content().filter((rec) => rec.kind === kind).length;
  const categoryMeta = createMemo(() => CONTENT_CATEGORIES.find((c) => c.id === contentCategory()) ?? CONTENT_CATEGORIES[0]);
  const filteredContent = createMemo(() => {
    const q = contentQuery().trim().toLowerCase();
    const list = categoryContent();
    if (!q) return list;
    return list.filter((rec) =>
      [rec.name, rec.filename, rec.project_id, rec.version_id, kindLabel(rec.kind), rec.provider]
        .some((value) => value.toLowerCase().includes(q)),
    );
  });
  const visibleSwitchVersions = createMemo(() =>
    switchShowAll() ? switchVersions() : switchVersions().slice(0, 30),
  );

  // ── Logs state ─────────────────────────────────────────────────
  const [logs, setLogs] = createSignal<LogLine[]>([]);
  const [logLevel, setLogLevel] = createSignal<(typeof LOG_LEVELS)[number]>('ALL');
  const [logSearch, setLogSearch] = createSignal('');
  const [autoscroll, setAutoscroll] = createSignal(true);
  const [logsRunning, setLogsRunning] = createSignal(false);
  const [logsConnected, setLogsConnected] = createSignal(false);
  let logBox: HTMLDivElement | undefined;
  let logSeq = 0;

  // ── Crash reports state ────────────────────────────────────────
  const [crashes, setCrashes] = createSignal<string[]>([]);
  const [crashLoading, setCrashLoading] = createSignal(false);
  const [selectedCrash, setSelectedCrash] = createSignal<string | null>(null);
  const [crashText, setCrashText] = createSignal('');
  const [crashError, setCrashError] = createSignal<string | null>(null);

  // ── Settings state ─────────────────────────────────────────────
  const [sName, setName] = createSignal('');
  const [sMemory, setMemory] = createSignal(2048);
  const [sJvm, setJvm] = createSignal('');
  const [sJava, setJava] = createSignal('');
  const [sGroup, setGroup] = createSignal('');
  const [sTags, setTags] = createSignal('');
  const [sNotes, setNotes] = createSignal('');
  const [sLoaderVersion, setLoaderVersion] = createSignal('');
  const [saving, setSaving] = createSignal(false);
  const [saveError, setSaveError] = createSignal<string | null>(null);
  const [loaderVersions, { refetch: retryLoaderVersions }] = createResource(
    () => {
      const inst = instance();
      return inst && inst.loader !== 'vanilla' ? { loader: inst.loader, mc: inst.mc_version } : false;
    },
    (request) => app.bridge.list_loader_versions(request.loader, request.mc),
  );
  const loaderVersionOptions = createMemo(() => {
    const list = loaderVersions.loading || loaderVersions.error ? [] : loaderVersions() ?? [];
    const current = sLoaderVersion();
    return (current && !list.includes(current) ? [current, ...list] : list).map((value) => ({ value, label: value }));
  });

  function switchTab(next: Tab) {
    const scroller = document.getElementById('main');
    const desired = scroller?.scrollTop ?? 0;
    props.navigateTab(next);
    if (!scroller || desired <= 0) return;
    let active = true;
    const restore = () => {
      if (!active) return;
      const max = scroller.scrollHeight - scroller.clientHeight;
      const target = Math.min(desired, Math.max(0, max));
      if (Math.abs(scroller.scrollTop - target) > 1) {
        const previous = scroller.style.scrollBehavior;
        scroller.style.scrollBehavior = 'auto';
        scroller.scrollTop = target;
        scroller.style.scrollBehavior = previous;
      }
    };
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(restore);
    observer?.observe(scroller.querySelector('.page') ?? scroller);
    restore();
    const timers = [50, 150, 350, 700].map((ms) => window.setTimeout(restore, ms));
    window.setTimeout(() => {
      active = false;
      observer?.disconnect();
      for (const timer of timers) window.clearTimeout(timer);
    }, 900);
  }

  function loadSettingsForm() {
    const inst = instance();
    if (!inst) return;
    setName(inst.name);
    setMemory(inst.max_memory_mb);
    setJvm((inst.jvm_args ?? []).join('\n'));
    setJava(inst.java_path ?? '');
    setGroup(inst.group_name ?? '');
    setTags((inst.tags ?? []).join(', '));
    setNotes(inst.notes ?? '');
    setLoaderVersion(inst.loader_version ?? '');
  }
  createEffect(() => {
    // Refresh the form when the instance id changes or after a reload.
    void props.instanceId;
    void ws.booted();
    loadSettingsForm();
  });

  async function refreshContent() {
    const id = props.instanceId;
    try {
      const list = await app.bridge.list_content(id);
      if (id !== props.instanceId) return;
      setContent(list);
      const projectIds = Array.from(new Set(list.filter((rec) => rec.provider === 'modrinth' && rec.project_id).map((rec) => rec.project_id)));
      if (projectIds.length && app.bridge.get_modrinth_project_icons) {
        void app.bridge.get_modrinth_project_icons(projectIds).then((icons) => {
          if (id === props.instanceId) setContentIcons((prev) => ({ ...prev, ...icons }));
        }).catch(() => {});
      }
      if (app.bridge.detect_conflicts) {
        setConflicts(await app.bridge.detect_conflicts(id).catch(() => []));
      }
    } catch (err) {
      toast.error('Could not load content', errorMessage(err));
    } finally {
      setContentLoading(false);
    }
  }

  async function refreshHealth() {
    if (!app.bridge.check_instance_health) return;
    try {
      const report = await app.bridge.check_instance_health(props.instanceId);
      setHealth(report);
      setHealthDismissed(false);
    } catch {
      setHealth(null);
    }
  }

  // Reload content/health whenever the instance record or job list changes (e.g. after a finished job).
  createEffect(() => {
    void props.instanceId;
    void ws.instances();
    void ws.jobs().map((j) => `${j.id}:${j.state}`).join(',');
    setContentLoading(true);
    void refreshContent();
    void refreshHealth();
  });

  // ── Logs: initial page + live events + light polling while running ──
  async function pullLogs(initial: boolean) {
    try {
      const page = await app.bridge.list_logs(props.instanceId, initial ? 0 : logSeq);
      setLogsConnected(true);
      setLogsRunning(page.running);
      if (page.lines.length > 0) {
        setLogs((prev) => {
          const next = [...(initial ? [] : prev), ...page.lines];
          return next.length > 2000 ? next.slice(next.length - 2000) : next;
        });
      }
      logSeq = Math.max(logSeq, page.next_seq);
    } catch {
      setLogsConnected(false);
    }
  }

  createEffect(() => {
    if (tab() !== 'logs') return;
    logSeq = 0;
    setLogs([]);
    void pullLogs(true);
  });

  onMount(() => {
    const off = app.bridge.on('log://line', (payload: LogLine) => {
      if (!payload || payload.instance_id !== props.instanceId) return;
      setLogs((prev) => {
        if (payload.seq <= logSeq && logSeq > 0 && prev.length > 0) return prev;
        if (prev.length > 0 && prev[prev.length - 1].seq >= payload.seq) return prev;
        const next = [...prev, payload];
        return next.length > 2000 ? next.slice(next.length - 2000) : next;
      });
      if (payload.seq >= logSeq) logSeq = payload.seq + 1;
    });
    const timer = window.setInterval(() => {
      if (tab() === 'logs' && (logsRunning() || (launchJob() !== null && logs().length > 0 && logsConnected()))) void pullLogs(false);
    }, 1500);
    onCleanup(() => {
      off();
      window.clearInterval(timer);
    });
  });

  const filteredLogs = createMemo(() => {
    const level = logLevel();
    const q = logSearch().trim().toLowerCase();
    return logs().filter((line) => {
      if (level !== 'ALL' && line.level !== level) return false;
      if (q && !`${line.level} ${line.logger} ${line.message}`.toLowerCase().includes(q)) return false;
      return true;
    });
  });
  const visibleLogs = createMemo(() => {
    const list = filteredLogs();
    return list.length > MAX_LOG_LINES_IN_DOM ? list.slice(list.length - MAX_LOG_LINES_IN_DOM) : list;
  });

  function scrollLogsToBottom() {
    if (autoscroll() && logBox) logBox.scrollTop = logBox.scrollHeight;
  }
  createEffect(() => {
    visibleLogs();
    if (tab() === 'logs') queueMicrotask(scrollLogsToBottom);
  });

  // ── Crash reports ─────────────────────────────────────────────
  async function refreshCrashes() {
    setCrashLoading(true);
    try {
      const list = await app.bridge.list_crash_reports(props.instanceId);
      setCrashes(list);
      const current = selectedCrash();
      if (current && !list.includes(current)) {
        setSelectedCrash(null);
        setCrashText('');
      } else if (!current && list.length > 0) {
        void openCrash(list[0]);
      }
    } catch (err) {
      toast.error('Could not read crash reports', errorMessage(err));
    } finally {
      setCrashLoading(false);
    }
  }

  async function openCrash(name: string) {
    setSelectedCrash(name);
    setCrashError(null);
    try {
      const text = await app.bridge.read_crash_report(props.instanceId, name);
      setCrashText(text);
    } catch (err) {
      setCrashText('');
      setCrashError(errorMessage(err));
    }
  }

  createEffect(() => {
    if (tab() !== 'crashes') return;
    void refreshCrashes();
  });

  async function copyText(text: string, title: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(title);
    } catch {
      toast.warning('Clipboard is not available here', 'Select the text and copy it manually.');
    }
  }

  // ── Actions ───────────────────────────────────────────────────
  async function play() {
    const inst = instance();
    if (!inst) return;
    const account = activeAccount();
    if (!account) {
      toast.warning('No account selected', 'Add an account first.');
      app.navigate('/accounts');
      return;
    }
    try {
      await app.bridge.launch_instance(inst.id, account.id);
    } catch (err) {
      toast.error('Launch failed', errorMessage(err));
    }
  }

  async function repairInstall() {
    const inst = instance();
    if (!inst) return;
    try {
      await app.bridge.repair_instance(inst.id);
    } catch (err) {
      toast.error('Repair failed', errorMessage(err));
    }
  }

  async function toggleContent(rec: ContentRecord, enabled: boolean) {
    // Optimistic toggle with rollback on failure.
    setContent((list) => list.map((c) => (c.id === rec.id ? { ...c, enabled } : c)));
    try {
      await app.bridge.set_content_enabled(rec.id, enabled);
      await refreshContent();
    } catch (err) {
      setContent((list) => list.map((c) => (c.id === rec.id ? { ...c, enabled: rec.enabled } : c)));
      toast.error(enabled ? 'Could not enable content' : 'Could not disable content', errorMessage(err));
    }
  }

  async function updateContent(rec: ContentRecord) {
    try {
      await app.bridge.update_content(rec.id);
    } catch (err) {
      toast.error('Update failed', errorMessage(err));
    }
  }

  async function removeContent(rec: ContentRecord) {
    try {
      await app.bridge.remove_content(rec.id);
      await refreshContent();
      toast.success('Removed', rec.name);
    } catch (err) {
      toast.error('Could not remove content', errorMessage(err));
    }
  }

  async function openVersionSwitcher(rec: ContentRecord) {
    setSwitchTarget(rec);
    setSwitchVersions([]);
    setSwitchShowAll(false);
    setSwitchError(null);
    setSwitchLoading(true);
    try {
      const inst = instance();
      if (rec.provider === 'curseforge') {
        const files = await app.bridge.get_curseforge_files(rec.project_id, inst?.mc_version ?? null, inst?.loader ?? null);
        setSwitchVersions(files.map(curseforgeSwitchVersion));
      } else {
        const versions = await app.bridge.get_modrinth_versions(rec.project_id, inst?.mc_version ?? null, inst?.loader ?? null);
        setSwitchVersions(versions.map(modrinthSwitchVersion));
      }
    } catch (err) {
      setSwitchError(errorMessage(err));
    } finally {
      setSwitchLoading(false);
    }
  }

  async function pickVersion(version: SwitchVersion) {
    const rec = switchTarget();
    if (!rec) return;
    setSwitchBusyId(version.id);
    try {
      await app.bridge.switch_content_version(rec.id, version.id);
      setSwitchTarget(null);
      await refreshContent();
    } catch (err) {
      setSwitchError(errorMessage(err));
    } finally {
      setSwitchBusyId(null);
    }
  }

  async function choosePack() {
    try {
      const path = await app.bridge.pick_pack_file();
      if (path) {
        setPackPath(path);
        setPackError(null);
      }
    } catch (err) {
      setPackError(errorMessage(err));
    }
  }

  async function installPack() {
    const path = packPath().trim();
    if (!path) return setPackError('Enter the path to a .mrpack or CurseForge zip.');
    setPackBusy(true);
    setPackError(null);
    try {
      await app.bridge.install_pack_zip(props.instanceId, path);
      setPackPath('');
      toast.info('Installing pack', 'Progress is shown in the job tray.');
    } catch (err) {
      setPackError(errorMessage(err));
    } finally {
      setPackBusy(false);
    }
  }

  async function saveSettings() {
    const inst = instance();
    if (!inst) return;
    if (!sName().trim()) return setSaveError('Name cannot be empty.');
    setSaving(true);
    setSaveError(null);
    try {
      const nextLoaderVersion = inst.loader === 'vanilla' ? null : sLoaderVersion().trim() || null;
      const loaderChanged = inst.loader !== 'vanilla' && (inst.loader_version ?? null) !== nextLoaderVersion;
      const patch: UpdateInstancePatch = {
        name: sName().trim(),
        max_memory_mb: sMemory(),
        min_memory_mb: Math.min(512, sMemory()),
        jvm_args: sJvm().split(/\s+/).filter(Boolean),
        java_path: sJava().trim() || null,
        group_name: sGroup().trim() || null,
        tags: sTags().split(',').map((t) => t.trim()).filter(Boolean),
        notes: sNotes().trim() || null,
      };
      if (inst.loader !== 'vanilla') patch.loader_version = nextLoaderVersion;
      await app.bridge.update_instance(inst.id, patch);
      await ws.reload();
      if (loaderChanged) {
        try {
          ws.trackJob(await app.bridge.install_instance(inst.id));
          toast.info('Loader version changed', 'Preparing the new loader files in the background.');
        } catch (err) {
          toast.warning('Settings saved, but loader install could not start', errorMessage(err));
        }
      } else {
        toast.success('Instance saved', inst.name);
      }
    } catch (err) {
      setSaveError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  }

  // Auto-reload the log list when the launch job starts so the header chip flips to "Running".
  createEffect(() => {
    if (launchJob() && tab() === 'logs') void pullLogs(false);
  });

  const healthMessages = createMemo(() => health()?.messages ?? []);
  const showHealthBanner = createMemo(() => {
    const h = health();
    return !!h && !h.skipped && !h.ok && !healthDismissed() && healthMessages().length > 0;
  });

  async function exportInstance() {
    const current = instance();
    if (!current) return;
    try {
      const destination = await app.bridge.pick_export_destination(current.name);
      if (!destination) return;
      toast.info('Exporting instance', 'Packaging the instance files…');
      await app.bridge.export_instance(current.id, destination);
      toast.success('Instance exported', destination);
    } catch (err) {
      toast.error('Could not export instance', errorMessage(err));
    }
  }

  async function openInstanceFolder() {
    const current = instance();
    if (!current) return;
    try {
      await app.bridge.open_instance_folder(current.id);
    } catch (err) {
      toast.error('Could not open instance folder', errorMessage(err));
    }
  }

  return (
    <Show when={instance()} fallback={<div class="page"><EmptyState icon="cube" title={ws.booted() ? 'Instance not found' : 'Loading instance…'} description={ws.booted() ? 'It may have been deleted or cloned under a new id.' : undefined} action={<Button icon="home" onClick={() => app.navigate('/')}>Back to library</Button>} /></div>}>
      {(inst) => (
        <div class="page instance-page">
          <header class="instance-hero" style={{ '--loader-accent': loaderAccent(inst().loader) }}>
            <div class="instance-hero-left">
              <button type="button" class="back-btn" onClick={() => app.navigate('/')} aria-label="Back to library">
                <Icon name="chevron-left" size={18} />
              </button>
              <div class="instance-hero-icon" aria-hidden="true">
                <Show when={instanceIconUrl(inst().icon)} fallback={inst().name.trim().slice(0, 2).toUpperCase()}>
                  <img src={instanceIconUrl(inst().icon)!} alt="" />
                </Show>
              </div>
              <div class="instance-hero-text">
                <div class="instance-title-row">
                  <h2>{inst().name}</h2>
                  <Show when={inst().group_name}>
                    <span class="group-tag"><Icon name="tag" size={11} /> {inst().group_name}</span>
                  </Show>
                </div>
                <div class="instance-badges">
                  <Badge tone="neutral">
                    <span class="loader-dot" style={{ background: loaderAccent(inst().loader) }} />
                    {loaderLabel(inst().loader)}
                    <Show when={inst().loader_version}> · {inst().loader_version}</Show>
                  </Badge>
                  <Badge tone="neutral">Minecraft {inst().mc_version}</Badge>
                  <Badge tone="neutral">{inst().max_memory_mb} MB</Badge>
                  <span class="meta-dim">
                    <Icon name="clock" size={12} /> {inst().total_play_ms > 0 ? formatPlaytime(inst().total_play_ms) : 'Never played'} · {inst().last_played_at ? formatRelativeTime(inst().last_played_at) : 'fresh install'}
                  </span>
                </div>
              </div>
            </div>
            <div class="instance-hero-actions">
              <Show when={launchJob()}>
                {(job) => (
                  <div class="hero-job" role="status">
                    <ProgressBar value={job().progress} label="Launch job" indeterminate={job().progress < 0} />
                    <span>{job().message ?? 'Launching…'}</span>
                    <IconButton
                      icon="close"
                      label="Cancel launch"
                      size={14}
                      onClick={async () => {
                        try {
                          await app.bridge.cancel_job(job().id);
                        } catch (err) {
                          toast.error('Could not cancel', errorMessage(err));
                        }
                      }}
                    />
                  </div>
                )}
              </Show>
              <Button variant="secondary" icon="download" onClick={() => void repairInstall()} disabled={launchJob() !== null}>
                Repair files
              </Button>
              <Button variant="primary" size="lg" icon="play" onClick={() => void play()} disabled={launchJob() !== null}>
                {launchJob() ? 'Launching…' : 'Play'}
              </Button>
              <IconButton
                icon="more"
                label="Instance actions"
                aria-haspopup="menu"
                onClick={(e) =>
                  openAt(
                    e,
                    [
                      { label: 'Edit settings', icon: 'edit', onSelect: () => props.navigateTab('settings') },
                      { label: 'Check installation', icon: 'shield', onSelect: () => void refreshHealth() },
                      { label: 'Export instance…', icon: 'upload', onSelect: () => void exportInstance() },
                      { label: 'Open instance folder', icon: 'folder', onSelect: () => void openInstanceFolder() },
                      {
                        label: 'Copy instance id',
                        icon: 'copy',
                        onSelect: () => void copyText(inst().id, 'Instance id copied'),
                      },
                      {
                        label: 'Clone instance',
                        icon: 'copy',
                        onSelect: async () => {
                          try {
                            await app.bridge.clone_instance(inst().id);
                            await ws.reload();
                            toast.success('Instance cloned');
                          } catch (err) {
                            toast.error('Clone failed', errorMessage(err));
                          }
                        },
                      },
                    ],
                    'Instance actions',
                  )
                }
              />
            </div>
          </header>

          <Show when={showHealthBanner()}>
            <Banner tone="warn" onDismiss={() => setHealthDismissed(true)} action={<Button size="sm" icon="download" onClick={() => void repairInstall()}>Repair</Button>}>
              <strong>Installation needs attention.</strong> {healthMessages().join(' ')}
            </Banner>
          </Show>

          <div class="tabs" role="tablist" aria-label="Instance sections">
            <For each={TABS}>
              {(t) => (
                <button type="button" role="tab" aria-selected={tab() === t.id} class={`tab ${tab() === t.id ? 'is-active' : ''}`} onClick={() => switchTab(t.id)}>
                  <Icon name={t.icon} size={15} />
                  {t.label}
                  <Show when={t.id === 'content' && content().length > 0}>
                    <span class="tab-count">{content().length}</span>
                  </Show>
                  <Show when={t.id === 'crashes' && crashes().length > 0}>
                    <span class="tab-count tab-count-warn">{crashes().length}</span>
                  </Show>
                </button>
              )}
            </For>
          </div>

          {/* ── CONTENT TAB ─────────────────────────────────────── */}
          <Show when={tab() === 'content'}>
            <section class="panel" aria-label="Installed content">
              <Show when={conflicts().length > 0}>
                <Banner tone="warn" icon="warn">
                  <strong>Possible conflicts:</strong> {conflictSummary(conflicts()).join(' · ')}
                </Banner>
              </Show>

              <div class="content-quick-add" aria-label="Browse content for this instance">
                <div class="content-category-tabs" role="tablist" aria-label="Installed content categories">
                  <For each={CONTENT_CATEGORIES}>
                    {(cat) => (
                      <button
                        type="button"
                        role="tab"
                        aria-selected={contentCategory() === cat.id}
                        class={`content-category-tab ${contentCategory() === cat.id ? 'is-active' : ''}`}
                        onClick={() => {
                          setContentCategory(cat.id);
                          setContentQuery('');
                        }}
                      >
                        <Icon name={cat.icon} size={15} />
                        {cat.label}
                        <span class="content-category-count">{categoryCount(cat.id)}</span>
                      </button>
                    )}
                  </For>
                </div>
                <div class="content-download-row" aria-label="Download content">
                  <Button size="sm" icon="package" onClick={() => app.navigate(`/browse/mod?instance=${encodeURIComponent(inst().id)}`)}>Download mod</Button>
                  <Button size="sm" icon="image" onClick={() => app.navigate(`/browse/resourcepack?instance=${encodeURIComponent(inst().id)}`)}>Download resource pack</Button>
                  <Button size="sm" icon="sparkles" onClick={() => app.navigate(`/browse/shader?instance=${encodeURIComponent(inst().id)}`)}>Download shader</Button>
                </div>
              </div>
              <div class="content-drop-hint">
                <Icon name="upload" size={15} />
                <span>Drop a .jar mod, .zip resource/shader pack or .mrpack here to add it to this instance.</span>
              </div>

              <div
                class={`drop-zone ${dragOver() ? 'is-over' : ''}`}
                onDragOver={(e) => {
                  e.preventDefault();
                  setDragOver(true);
                }}
                onDragLeave={() => setDragOver(false)}
                onDrop={() => setDragOver(false)}
              >
                <Icon name="package" size={18} />
                <div class="drop-text">
                  <strong>Install a modpack</strong>
                  <span>.mrpack (Modrinth) or CurseForge zip — it must match Minecraft {inst().mc_version} and {loaderLabel(inst().loader)}.</span>
                </div>
                <div class="drop-row">
                  <Button variant="ghost" icon="folder" onClick={() => void choosePack()}>
                    Choose file
                  </Button>
                  <TextInput
                    placeholder="C:\\Downloads\\pack.mrpack"
                    aria-label="Path to modpack archive"
                    value={packPath()}
                    onInput={(e) => setPackPath(e.currentTarget.value)}
                    onKeyDown={(e) => e.key === 'Enter' && void installPack()}
                    class="drop-input"
                  />
                  <Button variant="secondary" icon="download" loading={packBusy()} onClick={() => void installPack()}>
                    Install pack
                  </Button>
                  <Button variant="ghost" icon="compass" onClick={() => app.navigate(`/browse?instance=${encodeURIComponent(inst().id)}`)}>
                    Browse
                  </Button>
                </div>
                <Show when={packError()}>
                  <div class="form-error" role="alert"><Icon name="warn" size={14} /> {packError()}</div>
                </Show>
              </div>

              <Show when={content().length > 0}>
                <div class="content-search-row">
                  <TextInput
                    icon="search"
                    placeholder={`Search installed ${categoryMeta().label.toLowerCase()}…`}
                    aria-label="Search installed content"
                    value={contentQuery()}
                    onInput={(e) => setContentQuery(e.currentTarget.value)}
                    clearable
                    onClear={() => setContentQuery('')}
                  />
                  <span class="meta-dim">
                    {filteredContent().length} of {categoryContent().length}
                  </span>
                </div>
              </Show>

              <Show when={contentLoading() && content().length === 0}>
                <div class="skeleton-list">
                  <Skeleton height="56px" radius="12px" />
                  <Skeleton height="56px" radius="12px" />
                  <Skeleton height="56px" radius="12px" />
                </div>
              </Show>

              <Show when={!contentLoading() && categoryContent().length === 0 && contentQuery().trim() === ''}>
                <EmptyState
                  icon={categoryMeta().icon}
                  title={`No ${categoryMeta().label.toLowerCase()} installed yet`}
                  description={`Download a ${categoryMeta().singular} for this instance, drop a file above, or install a modpack archive.`}
                  action={<Button variant="primary" icon="compass" onClick={() => app.navigate(`/browse/${categoryMeta().route}?instance=${encodeURIComponent(inst().id)}`)}>Download {categoryMeta().singular}</Button>}
                />
              </Show>

              <Show when={filteredContent().length > 0}>
                <ul class="content-list" aria-label="Installed content list">
                  <For each={filteredContent()}>
                    {(rec) => {
                      const [iconFailed, setIconFailed] = createSignal(false);
                      const iconSrc = () => {
                        const meta = rec.meta as { icon_url?: unknown } | null | undefined;
                        if (meta && typeof meta.icon_url === 'string' && meta.icon_url) return meta.icon_url;
                        if (rec.provider === 'modrinth' && rec.project_id) {
                          return contentIcons()[rec.project_id] ?? `https://cdn.modrinth.com/data/${encodeURIComponent(rec.project_id)}/icon.png`;
                        }
                        return null;
                      };
                      const showImage = () => !!iconSrc() && !iconFailed();
                      return (
                        <li class={`content-row ${rec.enabled ? '' : 'is-disabled'}`}>
                          <div class={`content-kind content-thumb ${showImage() ? 'has-image' : ''}`} data-kind={rec.kind} aria-hidden="true">
                            <Show when={showImage()} fallback={rec.kind === 'mod' ? <Icon name="package" size={16} /> : rec.kind === 'resourcepack' ? <Icon name="image" size={16} /> : rec.kind === 'shader' ? <Icon name="sparkles" size={16} /> : <Icon name="layers" size={16} />}>
                              <img src={iconSrc()!} alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" onError={() => setIconFailed(true)} />
                            </Show>
                          </div>
                          <div class="content-main" data-no-translate="true">
                            <strong class="content-name">{rec.name}</strong>
                            <div class="content-meta">
                              <span class="content-file" title={rec.filename}>{rec.filename}</span>
                              <Badge tone={rec.provider === 'modrinth' ? 'green' : rec.provider === 'curseforge' ? 'amber' : 'neutral'}>
                                {rec.provider === 'modrinth' ? 'Modrinth' : rec.provider === 'curseforge' ? 'CurseForge' : 'Local'}
                              </Badge>
                              <Badge tone="neutral">{kindLabel(rec.kind)}</Badge>
                              <span class="meta-dim">v{rec.version_id.length > 16 ? `${rec.version_id.slice(0, 12)}…` : rec.version_id}</span>
                              <span class="meta-dim">installed {formatRelativeTime(rec.installed_at)}</span>
                            </div>
                          </div>
                          <div class="content-actions">
                            <Toggle checked={rec.enabled} onChange={(v) => void toggleContent(rec, v)} label={rec.enabled ? `Disable ${rec.name}` : `Enable ${rec.name}`} size="sm" />
                            <Show when={(rec.provider === 'modrinth' || rec.provider === 'curseforge') && rec.kind === 'mod'}>
                              <IconButton icon="layers" label={`Switch version of ${rec.name}`} onClick={() => void openVersionSwitcher(rec)} />
                            </Show>
                            <Show when={rec.provider !== 'local'}>
                              <IconButton icon="refresh" label={`Update ${rec.name}`} onClick={() => void updateContent(rec)} />
                            </Show>
                            <IconButton icon="trash" label={`Remove ${rec.name}`} onClick={() => void removeContent(rec)} />
                          </div>
                        </li>
                      );
                    }}
                  </For>
                </ul>
                <p class="panel-foot">
                  Disabled files are renamed with a <code>.disabled</code> suffix so the game ignores them. Removing a file never deletes shared library blobs — other instances keep working.
                </p>
              </Show>

              <Show when={categoryContent().length > 0 && filteredContent().length === 0}>
                <EmptyState
                  icon="search"
                  title={`No matching ${categoryMeta().label.toLowerCase()}`}
                  description={`Nothing in this instance’s ${categoryMeta().label.toLowerCase()} matches “${contentQuery().trim()}”.`}
                  action={<Button size="sm" icon="close" onClick={() => setContentQuery('')}>Clear search</Button>}
                />
              </Show>
            </section>
          </Show>

          {/* ── SCREENSHOTS TAB ────────────────────────────────── */}
          <Show when={tab() === 'screenshots'}>
            <section class="panel screenshots-panel" aria-label="Game screenshots">
              <ScreenshotGallery instanceId={inst().id} />
            </section>
          </Show>

          {/* ── LOGS TAB ────────────────────────────────────────── */}
          <Show when={tab() === 'logs'}>
            <section class="panel logs-panel" aria-label="Game logs">
              <div class="logs-toolbar">
                <Segmented
                  ariaLabel="Log level"
                  size="sm"
                  value={logLevel()}
                  onChange={(v) => setLogLevel(v as (typeof LOG_LEVELS)[number])}
                  options={LOG_LEVELS.map((l) => ({ value: l, label: l === 'ALL' ? 'All' : l }))}
                />
                <TextInput
                  icon="search"
                  size={28}
                  placeholder="Filter messages…"
                  aria-label="Filter log messages"
                  value={logSearch()}
                  onInput={(e) => setLogSearch(e.currentTarget.value)}
                  clearable
                  onClear={() => setLogSearch('')}
                  class="logs-search"
                />
                <span class="logs-status" role="status">
                  <Show when={logsRunning()} fallback={<><span class="status-dot" /> Game not running · showing last session</>}>
                    <><span class="status-dot status-dot-live" /> Game running</>
                  </Show>
                </span>
                <Toggle checked={autoscroll()} onChange={setAutoscroll} label="Auto-scroll logs" size="sm" />
                <span class="logs-auto-label">Auto-scroll</span>
                <IconButton
                  icon="copy"
                  label="Copy filtered log"
                  onClick={() => void copyText(filteredLogs().map((l) => (l.logger ? `[${l.level}] [${l.logger}] ${l.message}` : `[${l.level}] ${l.message}`)).join('\n'), 'Log copied')}
                />
                <IconButton icon="trash" label="Clear visible log buffer" onClick={() => setLogs([])} />
              </div>

              <div ref={logBox} class="log-box" role="log" aria-live="off" aria-label="Log output" tabIndex={0}>
                <Show when={visibleLogs().length === 0}>
                  <div class="log-empty">
                    <Icon name="terminal" size={22} />
                    <p>{logs().length === 0 ? 'No log lines yet. Press Play to launch the game — output streams here live and is saved to logs/verdant-launch.log.' : 'No lines match the current filter.'}</p>
                  </div>
                </Show>
                <For each={visibleLogs()}>
                  {(line) => (
                    <div class={`log-line log-${line.level.toLowerCase()}`}>
                      <span class="log-seq">{line.seq}</span>
                      <span class="log-level">{line.level}</span>
                      <Show when={line.logger}>
                        <span class="log-logger">{line.logger}</span>
                      </Show>
                      <span class="log-msg">{line.message}</span>
                    </div>
                  )}
                </For>
              </div>
              <p class="panel-foot">
                Showing {visibleLogs().length} of {filteredLogs().length} filtered lines ({logs().length} buffered, last 2000 kept). Access tokens and bearer headers are redacted by the backend before they reach this view.
              </p>
            </section>
          </Show>

          {/* ── CRASH REPORTS TAB ───────────────────────────────── */}
          <Show when={tab() === 'crashes'}>
            <section class="panel crash-panel" aria-label="Crash reports">
              <Show when={crashLoading() && crashes().length === 0}>
                <Skeleton height="48px" radius="10px" />
              </Show>
              <Show when={!crashLoading() && crashes().length === 0}>
                <EmptyState icon="shield" title="No crash reports" description="If the game crashes, Minecraft writes a report into crash-reports/. It will appear here to copy or share." action={<Button icon="refresh" onClick={() => void refreshCrashes()}>Refresh</Button>} />
              </Show>
              <Show when={crashes().length > 0}>
                <div class="crash-layout">
                  <ul class="crash-list" aria-label="Crash report files">
                    <For each={crashes()}>
                      {(name) => (
                        <li>
                          <button type="button" class={`crash-item ${selectedCrash() === name ? 'is-active' : ''}`} onClick={() => void openCrash(name)}>
                            <Icon name="bug" size={15} />
                            <span>{name}</span>
                          </button>
                        </li>
                      )}
                    </For>
                  </ul>
                  <div class="crash-view">
                    <Show when={crashError()}>
                      <Banner tone="error">{crashError()}</Banner>
                    </Show>
                    <div class="crash-actions">
                      <strong>{selectedCrash() ?? 'Select a report'}</strong>
                      <div class="crash-buttons">
                        <Button size="sm" icon="copy" onClick={() => void copyText(crashText(), 'Crash report copied')} disabled={!crashText()}>
                          Copy report
                        </Button>
                        <Button size="sm" icon="upload" onClick={() => void copyText(`Verdant crash bundle for ${inst().name} (${inst().mc_version}, ${loaderLabel(inst().loader)})\n\n${crashText()}`, 'Share bundle copied')} disabled={!crashText()}>
                          Copy share bundle
                        </Button>
                      </div>
                    </div>
                    <pre class="crash-text" tabIndex={0} aria-label="Crash report content">
                      {crashText() || 'Select a crash report to view it here.'}
                    </pre>
                    <p class="panel-foot">
                      Clicking “Copy share bundle” copies the report plus the instance header, ready to paste into an issue or chat. Tokens are redacted. Attach the full logs/verdant-launch.log manually if support asks for it.
                    </p>
                  </div>
                </div>
              </Show>
            </section>
          </Show>

          {/* ── SETTINGS TAB ────────────────────────────────────── */}
          <Show when={tab() === 'settings'}>
            <section class="panel settings-panel" aria-label="Instance settings">
              <Show when={saveError()}>
                <div class="form-error" role="alert"><Icon name="warn" size={15} /> {saveError()}</div>
              </Show>
              <div class="form-grid">
                <div class="form-grid-two">
                  <Field label="Name" forId="iname">
                    <TextInput id="iname" value={sName()} maxlength={60} onInput={(e) => setName(e.currentTarget.value)} />
                  </Field>
                  <Field label="Group" forId="igroup">
                    <TextInput id="igroup" value={sGroup()} placeholder="Ungrouped" onInput={(e) => setGroup(e.currentTarget.value)} />
                  </Field>
                </div>
                <div class="form-grid-two">
                  <Field label={`Maximum memory: ${sMemory()} MB`} forId="imem" hint="Passed as -Xmx to the JVM; -Xms is set to min(512 MB, max).">
                    <input id="imem" class="range" type="range" min="512" max="32768" step="256" value={sMemory()} onInput={(e) => setMemory(Number(e.currentTarget.value))} />
                  </Field>
                  <Field label="Tags" forId="itags" hint="Comma separated.">
                    <TextInput id="itags" value={sTags()} placeholder="performance, coop" onInput={(e) => setTags(e.currentTarget.value)} />
                  </Field>
                </div>
                <div class="form-grid-two">
                  <Field label="Java executable" forId="ijava" hint="Empty = auto (managed Temurin or a matching system Java).">
                    <TextInput id="ijava" value={sJava()} placeholder="Auto" onInput={(e) => setJava(e.currentTarget.value)} />
                  </Field>
                  <Show when={inst().loader !== 'vanilla'}>
                    <Field label={`${loaderLabel(inst().loader)} version`} forId="ilv" hint="Changing this starts an install job to fetch the matching loader files.">
                      <VersionPicker
                        id="ilv"
                        value={sLoaderVersion()}
                        onChange={setLoaderVersion}
                        options={loaderVersionOptions()}
                        loading={loaderVersions.loading}
                        error={loaderVersions.error ? errorMessage(loaderVersions.error) : undefined}
                        onRetry={() => void retryLoaderVersions()}
                        empty="No compatible loader versions."
                      />
                    </Field>
                  </Show>
                </div>
                <Field label="JVM arguments" forId="ijvm" hint="Space or newline separated. -Xms and -Xmx are controlled by the memory slider.">
                  <TextArea id="ijvm" rows={2} value={sJvm()} placeholder="-XX:+UseG1GC" onInput={(e) => setJvm(e.currentTarget.value)} />
                </Field>
                <Field label="Notes" forId="inotes">
                  <TextArea id="inotes" rows={3} value={sNotes()} onInput={(e) => setNotes(e.currentTarget.value)} />
                </Field>
                <div class="panel-actions">
                  <Button variant="primary" icon="check" loading={saving()} onClick={() => void saveSettings()}>
                    Save settings
                  </Button>
                  <Button icon="folder" onClick={() => void copyText(`${ws.paths().data_dir}\\instances\\${inst().id}`, 'Instance folder copied')}>
                    Copy instance folder path
                  </Button>
                </div>
              </div>
            </section>
          </Show>

          {menuView()}

          {/* Version switcher for Modrinth content */}
          <Modal
            open={switchTarget() !== null}
            title={`Versions · ${switchTarget()?.name ?? ''}`}
            size="md"
            onClose={() => switchBusyId() === null && setSwitchTarget(null)}
            dismissable={switchBusyId() === null}
          >
            <p class="modal-lead">
              Only versions compatible with Minecraft {inst().mc_version} and {loaderLabel(inst().loader)} are listed. The current version is marked; switching downloads the new file, verifies it and removes the old one.
            </p>
            <Show when={switchLoading()}>
              <div class="skeleton-list">
                <Skeleton height="44px" radius="10px" />
                <Skeleton height="44px" radius="10px" />
              </div>
            </Show>
            <Show when={switchError()}>
              <Banner tone="error">{switchError()}</Banner>
            </Show>
            <Show when={!switchLoading() && switchVersions().length === 0 && !switchError()}>
              <EmptyState icon="layers" title="No compatible versions" description="This project publishes no files for this Minecraft version and loader." />
            </Show>
            <ul class="version-list">
              <For each={visibleSwitchVersions()}>
                {(v) => {
                  const current = () => v.id === switchTarget()?.version_id;
                  return (
                    <li class={`version-row ${current() ? 'is-current' : ''}`}>
                      <div class="version-main">
                        <strong>{v.name}</strong>
                        <div class="version-meta">
                          <Badge tone={switchChannelTone(v.channel)}>{v.channel}</Badge>
                          <span class="meta-dim">{v.version}</span>
                          <Show when={v.date}>
                            <span class="meta-dim">{v.date!.slice(0, 10)}</span>
                          </Show>
                          <Show when={v.detail}>
                            <span class="meta-dim">{v.detail}</span>
                          </Show>
                        </div>
                      </div>
                      <Show when={current()} fallback={<Button size="sm" variant="primary" loading={switchBusyId() === v.id} disabled={switchBusyId() !== null} onClick={() => void pickVersion(v)}>Switch</Button>}>
                        <Badge tone="green" icon="check">Current</Badge>
                      </Show>
                    </li>
                  );
                }}
              </For>
            </ul>
            <Show when={switchVersions().length > visibleSwitchVersions().length}>
              <div class="browse-more">
                <Button icon="chevron-down" onClick={() => setSwitchShowAll(true)}>
                  Show all {switchVersions().length} versions
                </Button>
              </div>
            </Show>
          </Modal>
        </div>
      )}
    </Show>
  );
};

export default InstancePage;

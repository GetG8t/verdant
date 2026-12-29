import type { AccountRecord, ContentKind, ContentRecord, InstanceRecord, JobSnapshot, Loader } from './types';

export const LOADER_LABELS: Record<Loader, string> = {
  vanilla: 'Vanilla',
  fabric: 'Fabric',
  quilt: 'Quilt',
  forge: 'Forge',
  neoforge: 'NeoForge',
};

export function loaderLabel(loader: string): string {
  return LOADER_LABELS[loader as Loader] ?? capitalize(loader);
}

export const KIND_LABELS: Record<string, string> = {
  mod: 'Mods',
  modpack: 'Modpacks',
  resourcepack: 'Resource packs',
  shader: 'Shaders',
  datapack: 'Datapacks',
  world: 'Worlds',
  unknown: 'Other',
};

export function kindLabel(kind: ContentKind | string): string {
  return KIND_LABELS[kind] ?? capitalize(kind);
}

export function kindSingular(kind: ContentKind | string): string {
  switch (kind) {
    case 'mod':
      return 'Mod';
    case 'modpack':
      return 'Modpack';
    case 'resourcepack':
      return 'Resource pack';
    case 'shader':
      return 'Shader';
    case 'datapack':
      return 'Datapack';
    case 'world':
      return 'World';
    default:
      return 'File';
  }
}

export function providerLabel(provider: string): string {
  return provider === 'curseforge' ? 'CurseForge' : provider === 'modrinth' ? 'Modrinth' : capitalize(provider);
}

export function capitalize(value: string): string {
  return value ? value.charAt(0).toUpperCase() + value.slice(1) : '';
}

/** 0 → "0m"; 45s → "<1m"; 3h 7m → "3h 7m". */
export function formatPlaytime(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return '0m';
  const totalMinutes = Math.floor(ms / 60_000);
  if (totalMinutes < 1) return '<1m';
  if (totalMinutes < 60) return `${totalMinutes}m`;
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  if (hours >= 1000) return `${hours}h`;
  return minutes === 0 ? `${hours}h` : `${hours}h ${minutes}m`;
}

/** Friendly relative timestamp, e.g. "Just now", "5 min ago", "Yesterday". */
export function formatRelativeTime(timestamp: number | null | undefined, now = Date.now()): string {
  if (timestamp == null || !Number.isFinite(timestamp)) return 'Never';
  const diff = now - timestamp;
  if (diff < 0) return 'Just now';
  const minute = 60_000;
  const hour = 60 * minute;
  const day = 24 * hour;
  if (diff < minute) return 'Just now';
  if (diff < hour) return `${Math.floor(diff / minute)} min ago`;
  if (diff < day) {
    const h = Math.floor(diff / hour);
    return `${h} hour${h === 1 ? '' : 's'} ago`;
  }
  if (diff < 2 * day) return 'Yesterday';
  if (diff < 7 * day) return `${Math.floor(diff / day)} days ago`;
  if (diff < 30 * day) {
    const w = Math.floor(diff / (7 * day));
    return `${w} week${w === 1 ? '' : 's'} ago`;
  }
  return formatDate(timestamp);
}

export function formatDate(timestamp: number | null | undefined): string {
  if (timestamp == null || !Number.isFinite(timestamp)) return '—';
  try {
    return new Intl.DateTimeFormat(undefined, { year: 'numeric', month: 'short', day: 'numeric' }).format(new Date(timestamp));
  } catch {
    return new Date(timestamp).toDateString();
  }
}

export function formatDateTime(timestamp: number | null | undefined): string {
  if (timestamp == null || !Number.isFinite(timestamp)) return '—';
  try {
    return new Intl.DateTimeFormat(undefined, {
      year: 'numeric',
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
    }).format(new Date(timestamp));
  } catch {
    return new Date(timestamp).toLocaleString();
  }
}

export function formatClock(timestamp: number): string {
  const d = new Date(timestamp);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/** 1536 → "1.5 KB" using binary units. */
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return '—';
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ${units[unit]}`;
}

/** Compact counts: 999 → "999", 12400 → "12.4K", 1_250_000 → "1.3M". */
export function formatCount(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return '0';
  const abs = Math.abs(n);
  if (abs < 1000) return String(Math.round(n));
  const units: [number, string][] = [
    [1e9, 'B'],
    [1e6, 'M'],
    [1e3, 'K'],
  ];
  for (const [div, suffix] of units) {
    if (abs >= div) {
      const v = n / div;
      const digits = Math.abs(v) >= 100 ? 0 : 1;
      return `${v.toFixed(digits).replace(/\.0$/, '')}${suffix}`;
    }
  }
  return String(n);
}

/** 2048 → "2 GB", 1536 → "1.5 GB", 768 → "768 MB". */
export function formatMemory(mb: number | null | undefined): string {
  if (mb == null || !Number.isFinite(mb)) return '—';
  if (mb >= 1024) {
    const gb = mb / 1024;
    return `${Number.isInteger(gb) ? gb : gb.toFixed(1)} GB`;
  }
  return `${Math.round(mb)} MB`;
}

export function formatDuration(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${m}:${String(r).padStart(2, '0')}`;
}

/** Normalise backend progress (-1 indeterminate, 0..1 fraction or 0..100 percent). */
export function progressPercent(progress: number): number | null {
  if (!Number.isFinite(progress) || progress < 0) return null;
  if (progress <= 1) return Math.max(0, Math.min(100, progress * 100));
  return Math.max(0, Math.min(100, progress));
}

export function progressLabel(progress: number): string {
  const pct = progressPercent(progress);
  return pct == null ? '' : `${Math.round(pct)}%`;
}

export function isJobActive(job: Pick<JobSnapshot, 'state'>): boolean {
  return job.state === 'pending' || job.state === 'running';
}

export function isJobTerminal(job: Pick<JobSnapshot, 'state'>): boolean {
  return job.state === 'completed' || job.state === 'failed' || job.state === 'cancelled';
}

export function activeAccount(accounts: AccountRecord[]): AccountRecord | null {
  return accounts.find((a) => a.active) ?? null;
}

export function canApplySkins(accounts: AccountRecord[]): { ok: boolean; reason: string | null; account: AccountRecord | null } {
  const acct = activeAccount(accounts);
  if (!acct) return { ok: false, reason: 'Add an account to apply skins.', account: null };
  if (acct.kind !== 'microsoft') {
    return {
      ok: false,
      reason: 'Offline accounts cannot apply skins. Sign in with Microsoft to use your wardrobe.',
      account: acct,
    };
  }
  return { ok: true, reason: null, account: acct };
}

export function sortInstances(list: InstanceRecord[], sort: LibrarySort): InstanceRecord[] {
  const copy = [...list];
  switch (sort) {
    case 'name':
      copy.sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
      break;
    case 'playtime':
      copy.sort((a, b) => b.total_play_ms - a.total_play_ms || a.name.localeCompare(b.name));
      break;
    case 'lastPlayed':
    default:
      copy.sort((a, b) => (b.last_played_at ?? 0) - (a.last_played_at ?? 0) || b.created_at - a.created_at);
      break;
  }
  return copy;
}

export type LibrarySort = 'lastPlayed' | 'name' | 'playtime';

export function slugify(value: string): string {
  return (
    value
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '') || 'untitled'
  );
}

export function parseTags(value: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of value.split(',')) {
    const tag = raw.trim().toLowerCase().replace(/\s+/g, '-');
    if (tag && !seen.has(tag)) {
      seen.add(tag);
      out.push(tag);
    }
  }
  return out;
}

export function parseJvmArgs(value: string): string[] {
  return value
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean);
}

export function usernameInitial(name: string): string {
  return (name.trim()[0] ?? '?').toUpperCase();
}

export function formatLogLine(line: { seq: number; level: string; logger: string; message: string; timestamp?: number | null }): string {
  const time = line.timestamp ? `[${formatClock(line.timestamp)}] ` : '';
  const level = (line.level || 'INFO').toUpperCase().padEnd(5, ' ');
  return `${time}[${level}] [${line.logger || 'Minecraft'}]: ${line.message}`;
}

export interface ConflictInfo {
  id: string;
  message: string;
  files: string[];
}

/**
 * Inspect content metadata for declared conflicts plus duplicate enabled
 * versions of the same project. Works regardless of whether the backend
 * reports conflicts as strings or objects.
 */
export function detectContentConflicts(content: ContentRecord[]): ConflictInfo[] {
  const seen = new Set<string>();
  const out: ConflictInfo[] = [];
  for (const rec of content) {
    if (!rec.enabled) continue;
    const meta = (rec.meta && typeof rec.meta === 'object' ? rec.meta : null) as Record<string, unknown> | null;
    if (!meta) continue;
    const raw = meta.conflicts ?? meta.conflicts_with ?? meta.conflictsWith;
    if (!raw) continue;
    const list = Array.isArray(raw) ? raw : [raw];
    for (const entry of list) {
      let withName = '';
      let reason = '';
      if (typeof entry === 'string') withName = entry;
      else if (entry && typeof entry === 'object') {
        const e = entry as Record<string, unknown>;
        withName = String(e.with ?? e.name ?? e.filename ?? e.project ?? '');
        reason = String(e.reason ?? e.message ?? '');
      }
      if (!withName) continue;
      const key = [withName, rec.filename].sort().join('|');
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({
        id: key,
        message: reason || `${rec.name} conflicts with ${withName}. Disable one of them to avoid crashes.`,
        files: [rec.filename, withName],
      });
    }
  }
  // Duplicate enabled versions of the same project.
  const byProject = new Map<string, ContentRecord[]>();
  for (const rec of content) {
    if (!rec.enabled || rec.kind === 'resourcepack' || rec.kind === 'shader') continue;
    const key = `${rec.provider}:${rec.project_id}`;
    const arr = byProject.get(key) ?? [];
    arr.push(rec);
    byProject.set(key, arr);
  }
  for (const arr of byProject.values()) {
    if (arr.length > 1) {
      const label = arr[0].name.split(/\s+/)[0];
      out.push({
        id: `duplicate:${arr[0].provider}:${arr[0].project_id}`,
        message: `${arr.length} enabled versions of ${label} are installed (${arr.map((r) => r.filename).join(', ')}). Keep only one.`,
        files: arr.map((r) => r.filename),
      });
    }
  }
  return out;
}

export function throttleMicrotask<T extends (...args: any[]) => void>(fn: T): T {
  let queued = false;
  let lastArgs: any[];
  const wrapped = ((...args: any[]) => {
    lastArgs = args;
    if (queued) return;
    queued = true;
    queueMicrotask(() => {
      queued = false;
      fn(...lastArgs);
    });
  }) as T;
  return wrapped;
}

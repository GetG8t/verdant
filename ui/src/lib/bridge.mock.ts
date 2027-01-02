import type { Bridge, BridgeEvent } from './bridge';
import type {
  AccountRecord,
  AppSettings,
  Bootstrap,
  Cape,
  CfFile,
  CfMod,
  CfSearchResult,
  ConflictReport,
  ContentRecord,
  CreateInstanceInput,
  HealthReport,
  InstanceRecord,
  IntegrationTestResult,
  IntegrationsConfig,
  JobSnapshot,
  LogLine,
  LogsPage,
  Loader,
  PackResult,
  MicrosoftLoginMethod,
  MicrosoftLoginStart,
  ModrinthProject,
  ModrinthSearch,
  ModrinthVersion,
  ScreenshotRecord,
  SearchCurseforgeArgs,
  SearchHit,
  SearchModrinthArgs,
  SkinTag,
  SkinRecord,
  SkinVariant,
  UpdateInfo,
  UpdateInstancePatch,
} from './types';
import { makeDemoSkin, generateSkinPng, SKIN_PALETTES, bytesToDataUrl } from '../features/skins/demo-skin';
import { isJobActive } from './format';

/**
 * In-memory mock of the Tauri backend used when the UI runs in a plain browser
 * (dev server, tests, screenshots). It mirrors the command semantics of the
 * Rust service: instances survive in memory, jobs run with timers, logs stream,
 * skins validate PNG headers, and CurseForge obeys a "key configured" switch.
 */

type Handler = (payload: any) => void;

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

function mockLoaderVersions(loader: Loader, mc: string): string[] {
  switch (loader) {
    case 'vanilla': return [];
    case 'fabric': return ['0.16.10', '0.16.9'];
    case 'quilt': return ['0.27.0', '0.26.4'];
    case 'forge': return mc === '1.21.1' ? ['52.1.2', '52.1.0'] : ['47.3.0', '47.2.0'];
    case 'neoforge': return mc === '1.21.1' ? ['21.1.72', '21.1.70'] : [];
  }
}

function uid(): string {
  return typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID() : `id-${Math.random().toString(36).slice(2)}-${Date.now()}`;
}

function now(): number {
  return Date.now();
}

const REPO_URL = 'https://github.com/verdant-launcher/verdant';

function seededValue(seed: string): number {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function pngSize(bytes: Uint8Array): { width: number; height: number } | null {
  if (bytes.length < 24 || bytes[0] !== 0x89 || bytes[1] !== 0x50 || bytes[2] !== 0x4e || bytes[3] !== 0x47) return null;
  const width = (bytes[16] << 24) | (bytes[17] << 16) | (bytes[18] << 8) | bytes[19];
  const height = (bytes[20] << 24) | (bytes[21] << 16) | (bytes[22] << 8) | bytes[23];
  return { width, height };
}

function base64ToBytes(b64: string): Uint8Array {
  const clean = b64.includes(',') ? b64.slice(b64.indexOf(',') + 1) : b64;
  const bin = atob(clean);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function fnv1a(bytes: Uint8Array): string {
  // Deterministic 64-bit-ish hex digest for demo IDs (SHA-like length).
  const parts: string[] = [];
  let h1 = 0xcbf29ce4 ^ bytes.length;
  let h2 = 0x84222325 ^ (bytes.length * 2654435761);
  for (let i = 0; i < bytes.length; i++) {
    h1 = Math.imul(h1 ^ bytes[i], 0x01000193) >>> 0;
    h2 = Math.imul(h2 ^ bytes[bytes.length - 1 - i], 0x01000193) >>> 0;
    if (i % 8 === 7) {
      parts.push((h2 >>> 0).toString(16).padStart(8, '0'), (h1 >>> 0).toString(16).padStart(8, '0'));
      h1 = (h1 ^ parts.length) >>> 0;
    }
  }
  let out = parts.join('').slice(0, 64);
  if (out.length < 64) out = out.padEnd(64, '0');
  return out;
}

interface CatalogItem {
  id: string;
  slug: string;
  title: string;
  author: string;
  description: string;
  kind: 'mod' | 'modpack' | 'resourcepack' | 'shader';
  categories: string[];
  loaders: string[];
  versions: string[];
  downloads: number;
  follows: number;
  iconColor: [string, string];
}

const MODRINTH_CATALOG: CatalogItem[] = [
  {
    id: 'AANobbMI',
    slug: 'sodium',
    title: 'Sodium',
    author: 'CaffeineMC',
    description: 'A modern rendering engine for Minecraft that greatly improves frame rates and reduces micro-stutter.',
    kind: 'mod',
    categories: ['optimization', 'fabric', 'quilt', 'neoforge'],
    loaders: ['fabric', 'quilt', 'neoforge'],
    versions: ['1.21.1', '1.21', '1.20.6', '1.20.4', '1.20.1'],
    downloads: 84213377,
    follows: 12384,
    iconColor: ['#0d3b2a', '#1bd96a'],
  },
  {
    id: 'P7dR8mSH',
    slug: 'fabric-api',
    title: 'Fabric API',
    author: 'FabricMC',
    description: 'Lightweight and modular API providing common hooks and intercompatibility measures utilized by mods using the Fabric toolchain.',
    kind: 'mod',
    categories: ['library', 'fabric'],
    loaders: ['fabric'],
    versions: ['1.21.1', '1.21', '1.20.6', '1.20.1'],
    downloads: 52400112,
    follows: 8400,
    iconColor: ['#3a2b15', '#f0c674'],
  },
  {
    id: 'gvQqBUqZ',
    slug: 'lithium',
    title: 'Lithium',
    author: 'CaffeineMC',
    description: 'No-compromises game logic and server optimizations that improve tick performance without changing behavior.',
    kind: 'mod',
    categories: ['optimization', 'fabric', 'neoforge'],
    loaders: ['fabric', 'quilt', 'neoforge'],
    versions: ['1.21.1', '1.20.6', '1.20.1'],
    downloads: 45123078,
    follows: 7200,
    iconColor: ['#1c1f3a', '#6c8cff'],
  },
  {
    id: 'YL57xq9U',
    slug: 'iris',
    title: 'Iris Shaders',
    author: 'IrisShaders',
    description: 'A modern shaders mod intended as a replacement for OptiFine that works with Sodium for great performance.',
    kind: 'mod',
    categories: ['shaders', 'fabric'],
    loaders: ['fabric', 'neoforge'],
    versions: ['1.21.1', '1.20.6', '1.20.1'],
    downloads: 39012331,
    follows: 6100,
    iconColor: ['#1c2a4a', '#4fb4f6'],
  },
  {
    id: '9s6osm5g',
    slug: 'cloth-config',
    title: 'Cloth Config API',
    author: 'shedaniel',
    description: 'Configuration screen builder with syncing between client and server. Required by many mods.',
    kind: 'mod',
    categories: ['library', 'fabric'],
    loaders: ['fabric', 'quilt', 'neoforge'],
    versions: ['1.21.1', '1.20.6', '1.20.1'],
    downloads: 30045120,
    follows: 2900,
    iconColor: ['#352033', '#e88fd4'],
  },
  {
    id: '1KVo5zza',
    slug: 'fabulously-optimized',
    title: 'Fabulously Optimized',
    author: 'Robotkoer',
    description: 'A simple Fabric modpack with all the performance mods, a clean look, and great visuals — install and play.',
    kind: 'modpack',
    categories: ['optimization', 'fabric', 'lightweight'],
    loaders: ['fabric'],
    versions: ['1.21.1', '1.20.6', '1.20.1'],
    downloads: 12045001,
    follows: 2200,
    iconColor: ['#16352a', '#3ee382'],
  },
  {
    id: '9sUZ2sVv',
    slug: 'simply-optimized',
    title: 'Simply Optimized',
    author: 'HyperSoop',
    description: 'A lightweight modpack focused purely on performance with Sodium, Lithium and friends configured out of the box.',
    kind: 'modpack',
    categories: ['optimization', 'fabric'],
    loaders: ['fabric'],
    versions: ['1.21.1', '1.20.6', '1.20.1'],
    downloads: 802100,
    follows: 190,
    iconColor: ['#3a1a1a', '#f26d6d'],
  },
  {
    id: 'bGWb92sn',
    slug: 'faithful-32',
    title: 'Faithful 32×',
    author: 'Faithful Team',
    description: 'A double-resolution resource pack that stays true to the original Minecraft look.',
    kind: 'resourcepack',
    categories: ['32x', 'vanilla-like'],
    loaders: ['vanilla'],
    versions: ['1.21.1', '1.20.6', '1.20.1'],
    downloads: 21004500,
    follows: 3300,
    iconColor: ['#23331f', '#9ad65d'],
  },
  {
    id: 'rP2d3s81',
    slug: 'fresh-animations',
    title: 'Fresh Animations',
    author: 'FreshLX',
    description: 'Adds life to every mob with smoothly animated faces, limbs and movement.',
    kind: 'resourcepack',
    categories: ['animations', 'themed'],
    loaders: ['vanilla'],
    versions: ['1.21.1', '1.20.6'],
    downloads: 18023000,
    follows: 2800,
    iconColor: ['#2a2340', '#b48cf2'],
  },
  {
    id: 'sh3d3r01',
    slug: 'complementary-unbound',
    title: 'Complementary Shaders — Unbound',
    author: 'EminGT',
    description: 'High quality yet performance friendly shaders with a rich, natural look and deep customization.',
    kind: 'shader',
    categories: ['shaders', 'atmosphere'],
    loaders: ['vanilla'],
    versions: ['1.21.1', '1.20.6', '1.20.1'],
    downloads: 15032000,
    follows: 2500,
    iconColor: ['#0d2f38', '#38bdf8'],
  },
  {
    id: 'sh4d3r02',
    slug: 'photon-shader',
    title: 'Photon Shader',
    author: 'SixthSurge',
    description: 'A point of view you have never seen — stylised lighting with excellent performance on mid-range GPUs.',
    kind: 'shader',
    categories: ['shaders', 'stylized'],
    loaders: ['vanilla'],
    versions: ['1.21.1', '1.21'],
    downloads: 3200400,
    follows: 610,
    iconColor: ['#3b2314', '#f7a64a'],
  },
];

interface CfCatalogItem {
  id: number;
  name: string;
  slug: string;
  summary: string;
  className: 'mod' | 'modpack' | 'resourcepack' | 'shader';
  downloads: number;
  loaders: string[];
  versions: string[];
  author: string;
  allowDistribution: boolean;
  color: [string, string];
}

const CF_CATALOG: CfCatalogItem[] = [
  {
    id: 238222,
    name: 'Just Enough Items',
    slug: 'just-enough-items',
    summary: 'View Items and Recipes — the classic recipe viewer for Forge and NeoForge.',
    className: 'mod',
    downloads: 310000000,
    loaders: ['forge', 'neoforge'],
    versions: ['1.21.1', '1.20.1'],
    author: 'mezz',
    allowDistribution: true,
    color: ['#1d2b45', '#5e9cf5'],
  },
  {
    id: 306612,
    name: 'Fabric API',
    slug: 'fabric-api',
    summary: 'Lightweight and modular API providing common hooks and intercompatibility measures.',
    className: 'mod',
    downloads: 140000000,
    loaders: ['fabric'],
    versions: ['1.21.1', '1.20.1'],
    author: 'FabricMC',
    allowDistribution: true,
    color: ['#3a2b15', '#f0c674'],
  },
  {
    id: 447831,
    name: 'Skies 2 — Skyblock Adventure',
    slug: 'skies-2',
    summary: 'A complete skyblock modpack with quests, custom mobs and progression. (Fixture: one file needs manual download.)',
    className: 'modpack',
    downloads: 420000,
    loaders: ['neoforge'],
    versions: ['1.21.1'],
    author: 'CF Demo Author',
    allowDistribution: false,
    color: ['#3a233a', '#e88fd4'],
  },
  {
    id: 272608,
    name: 'OptiFine',
    slug: 'optifine',
    summary: 'OptiFine is a Minecraft optimization mod. (Fixture: author disallows third-party downloads — shown as manual.)',
    className: 'mod',
    downloads: 98000000,
    loaders: ['forge'],
    versions: ['1.21.1', '1.20.1'],
    author: 'sp614x',
    allowDistribution: false,
    color: ['#33231a', '#f0a04b'],
  },
  {
    id: 400013,
    name: 'Better Leaves',
    slug: 'better-leaves',
    summary: 'Makes trees look fuller. A tiny resource pack sample for the CurseForge catalog.',
    className: 'resourcepack',
    downloads: 3200000,
    loaders: ['vanilla'],
    versions: ['1.21.1'],
    author: 'Motschen',
    allowDistribution: true,
    color: ['#1e3a1f', '#7fcf5a'],
  },
];

export function createMockBridge(): Bridge {
  const deletedScreenshots = new Set<string>();
  const listeners = new Map<BridgeEvent, Set<Handler>>();
  const timers = new Set<ReturnType<typeof setTimeout>>();
  const intervals = new Set<ReturnType<typeof setInterval>>();
  let disposed = false;

  const emit = (event: BridgeEvent, payload: any) => {
    const set = listeners.get(event);
    if (!set) return;
    for (const handler of [...set]) {
      try {
        handler(payload);
      } catch (err) {
        console.error(`[mock] listener for ${event} threw`, err);
      }
    }
  };

  const later = (fn: () => void, ms: number) => {
    const t = setTimeout(() => {
      timers.delete(t);
      if (!disposed) fn();
    }, ms);
    timers.add(t);
  };

  // ── State ────────────────────────────────────────────────────────────
  const settings: AppSettings = { theme: 'dark', reduced_motion: false, curseforge_base_url: null, discord_rpc_enabled: true, discord_client_id: '1587560655253274698', new_year_effects_enabled: true, new_year_seen_year: null };
  const SKIN_TAG_COLORS = ['#1bd96a', '#4fb4f6', '#c78bfa', '#f7b04a', '#f472b6', '#f26d6d'];
  const config: IntegrationsConfig = {
    curseforge_configured: true,
    curseforge_source: 'keyring',
    curseforge_base_url: null,
    microsoft_client_configured: true,
    microsoft_client_source: 'settings',
    microsoft_client_id: '4f1c2a7e-9b3d-4d61-8a2f-0c5e7b1d9a42',
    microsoft_browser_supported: true,
  };
  // Demo-only flag: a saved key containing the word "invalid" simulates a
  // rejected key so the failure state can be previewed without a backend.
  let curseforgeKeyLooksInvalid = false;
  const CLIENT_ID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
  /** Public Nintendo Switch test client id: legacy device-code-only flow. */
  const SWITCH_CLIENT_ID = '00000000441cc96b';
  const isSwitchClientId = (value: string | null | undefined) => (value ?? '').trim().toLowerCase() === SWITCH_CLIENT_ID;
  const isValidClientId = (value: string) => CLIENT_ID_RE.test(value) || isSwitchClientId(value);

  const makeInstance = (name: string, mc: string, loader: InstanceRecord['loader'], loaderVersion: string | null, memory: number, extra: Partial<InstanceRecord> = {}): InstanceRecord => ({
    id: uid(),
    name,
    icon: null,
    mc_version: mc,
    loader,
    loader_version: loaderVersion,
    java_path: null,
    min_memory_mb: Math.min(512, memory),
    max_memory_mb: memory,
    jvm_args: [],
    group_name: null,
    tags: [],
    created_at: now() - 1000 * 60 * 60 * 24 * 5,
    last_played_at: null,
    total_play_ms: 0,
    notes: null,
    ...extra,
  });

  const instances: InstanceRecord[] = [
    makeInstance('Cozy Fabric', '1.21.1', 'fabric', '0.16.10', 2048, {
      group_name: 'Everyday',
      tags: ['performance', 'coop'],
      last_played_at: now() - 1000 * 60 * 60 * 3,
      total_play_ms: 1000 * 60 * 60 * 14 + 1000 * 60 * 23,
      notes: 'Main survival world with the kids.',
    }),
    makeInstance('Skyblock Studio', '1.21.1', 'neoforge', '21.1.72', 4096, {
      group_name: 'Packs',
      tags: ['pack'],
      last_played_at: now() - 1000 * 60 * 60 * 30,
      total_play_ms: 1000 * 60 * 42,
    }),
    makeInstance('Old Faithful', '1.20.1', 'forge', '47.3.0', 3072, {
      group_name: 'Everyday',
      last_played_at: null,
      total_play_ms: 0,
    }),
    makeInstance('Vanilla Snapshot', '1.21.1', 'vanilla', null, 1024, {
      group_name: null,
      total_play_ms: 1000 * 3600 * 3 + 1000 * 60 * 5,
      last_played_at: now() - 1000 * 60 * 60 * 24 * 6,
    }),
  ];

  const accounts: AccountRecord[] = [
    { id: 'acc-ms', username: 'VerdantAlex', uuid: '5c7a3f4e-9c0b-4a55-a0e2-2a7f1e1c9d11', kind: 'microsoft', skin_variant: 'classic', active: true, created_at: now() - 1000 * 60 * 60 * 24 * 12 },
    { id: 'acc-off', username: 'LocalSteve', uuid: 'b50ad385-829d-3141-a216-7e7d7539ba7f', kind: 'offline', skin_variant: null, active: false, created_at: now() - 1000 * 60 * 60 * 24 * 4 },
  ];

  const content: ContentRecord[] = [
    // Cozy Fabric
    { id: 'c-sodium', instance_id: instances[0].id, provider: 'modrinth', project_id: 'AANobbMI', version_id: 'mc1.21.1-0.6.5', name: 'Sodium', filename: 'sodium-fabric-0.6.5+mc1.21.1.jar', kind: 'mod', enabled: true, installed_at: now() - 1000 * 60 * 60 * 20, meta: {} },
    { id: 'c-lithium', instance_id: instances[0].id, provider: 'modrinth', project_id: 'gvQqBUqZ', version_id: 'mc1.21.1-0.14.2', name: 'Lithium', filename: 'lithium-fabric-0.14.2+mc1.21.1.jar', kind: 'mod', enabled: true, installed_at: now() - 1000 * 60 * 60 * 20, meta: {} },
    { id: 'c-iris', instance_id: instances[0].id, provider: 'modrinth', project_id: 'YL57xq9U', version_id: '1.8.1+mc1.21.1', name: 'Iris Shaders', filename: 'iris-fabric-1.8.1+mc1.21.1.jar', kind: 'mod', enabled: false, installed_at: now() - 1000 * 60 * 60 * 18, meta: {} },
    { id: 'c-fapi', instance_id: instances[0].id, provider: 'modrinth', project_id: 'P7dR8mSH', version_id: '0.116.0+1.21.1', name: 'Fabric API', filename: 'fabric-api-0.116.0+1.21.1.jar', kind: 'mod', enabled: true, installed_at: now() - 1000 * 60 * 60 * 20, meta: {} },
    { id: 'c-faithful', instance_id: instances[0].id, provider: 'modrinth', project_id: 'bGWb92sn', version_id: '8.4.0', name: 'Faithful 32×', filename: 'Faithful 32x - 1.21.zip', kind: 'resourcepack', enabled: true, installed_at: now() - 1000 * 60 * 60 * 16, meta: {} },
    { id: 'c-local', instance_id: instances[0].id, provider: 'local', project_id: '', version_id: 'local', name: 'Custom Local Mod', filename: 'custom-local-mod.jar', kind: 'mod', enabled: true, installed_at: now() - 1000 * 60 * 60 * 14, meta: { relative_path: 'mods/custom-local-mod.jar', local: true } },
    // Skyblock Studio
    { id: 'c-jei', instance_id: instances[1].id, provider: 'curseforge', project_id: '238222', version_id: '5724001', name: 'Just Enough Items', filename: 'jei-1.21.1-neoforge-19.18.6.110.jar', kind: 'mod', enabled: true, installed_at: now() - 1000 * 60 * 60 * 29, meta: { relative_path: 'mods/jei-1.21.1-neoforge-19.18.6.110.jar' } },
    { id: 'c-jei-old', instance_id: instances[1].id, provider: 'curseforge', project_id: '238222', version_id: '5640000', name: 'Just Enough Items (old)', filename: 'jei-1.21.1-neoforge-19.16.1.99.jar', kind: 'mod', enabled: false, installed_at: now() - 1000 * 60 * 60 * 40, meta: { relative_path: 'mods/jei-1.21.1-neoforge-19.16.1.99.jar' } },
    { id: 'c-complementary', instance_id: instances[1].id, provider: 'modrinth', project_id: 'sh3d3r01', version_id: 'r5.3', name: 'Complementary Shaders — Unbound', filename: 'ComplementaryUnbound_r5.3.zip', kind: 'shader', enabled: true, installed_at: now() - 1000 * 60 * 60 * 28, meta: {} },
  ];

  const skins: SkinRecord[] = [];
  const skinBytes = new Map<string, Uint8Array>();
  const skinDownloads = new Map<string, number>();
  const modrinthVersions = new Map<string, ModrinthVersion[]>();
  const cfFiles = new Map<string, CfFile[]>();
  const jobs: JobSnapshot[] = [];
  const jobResults = new Map<string, PackResult>();
  const logs = new Map<string, LogLine[]>();
  const logSeq = new Map<string, number>();
  const crashing = new Set<string>();
  const crashes = new Map<string, string[]>();
  const capes: Cape[] = [
    { id: 'migrator', state: 'ACTIVE', alias: 'Migrator', url: null },
    { id: 'cherry', state: 'INACTIVE', alias: 'Cherry Blossom', url: null },
    { id: 'vanilla', state: 'INACTIVE', alias: 'Vanilla', url: null },
  ];

  function ensureVersions(item: CatalogItem): ModrinthVersion[] {
    const existing = modrinthVersions.get(item.id);
    if (existing) return existing;
    const list: ModrinthVersion[] = [];
    const bases: Record<string, number[]> = {
      '1.21.1': [0, 3, 7],
      '1.21': [0, 2],
      '1.20.6': [0, 1],
      '1.20.4': [0, 1],
      '1.20.1': [0, 4],
    };
    for (const mc of item.versions) {
      const offsets = bases[mc] ?? [0];
      for (const off of offsets) {
        for (const loader of item.loaders.slice(0, item.kind === 'mod' ? 2 : 1)) {
          const major = item.kind === 'mod' ? 1 + (off % 3) : item.kind === 'modpack' ? 2 + off : 1 + off;
          const minor = (seededValue(item.id + mc + loader) >> 8) % 20;
          const patch = (seededValue(mc + loader) >> 4) % 10;
          const versionNumber = `${major}.${minor}.${patch}`;
          const id = `${item.id}-${mc}-${loader}-${versionNumber}`;
          const suffix = item.kind === 'mod' ? `-fabric-${versionNumber}+mc${mc}` : '';
          const filename = `${item.slug}${suffix}.${item.kind === 'resourcepack' || item.kind === 'shader' ? 'zip' : item.kind === 'modpack' ? 'mrpack' : 'jar'}`;
          list.push({
            id,
            project_id: item.id,
            name: `${item.title} ${versionNumber}`,
            version_number: versionNumber,
            version_type: off === 0 ? 'release' : off === 1 ? 'beta' : 'release',
            game_versions: [mc],
            loaders: [loader],
            dependencies: item.id === 'YL57xq9U' ? [{ project_id: 'AANobbMI', dependency_type: 'required' }] : [],
            files: [{ url: `${REPO_URL}#mock/${item.id}/${encodeURIComponent(filename)}`, filename, primary: true, size: 480000 + ((seededValue(filename) >> 4) % 2500000) }],
            date_published: new Date(now() - off * 1000 * 60 * 60 * 24 * 9 - (seededValue(mc) % 5) * 86400000).toISOString(),
            downloads: Math.round(item.downloads / (off + 2)),
          });
        }
      }
    }
    list.sort((a, b) => (b.date_published ?? '').localeCompare(a.date_published ?? ''));
    modrinthVersions.set(item.id, list);
    return list;
  }

  function ensureCfFiles(item: CfCatalogItem): CfFile[] {
    const existing = cfFiles.get(String(item.id));
    if (existing) return existing;
    const list: CfFile[] = [];
    for (const mc of item.versions) {
      for (const loader of item.loaders) {
        const base = 5700000 + (seededValue(item.id + mc + loader) % 90000);
        const display = `${item.summary}`;
        const file = `${item.slug}-${mc}-${loader}-${1 + (seededValue(mc) % 4)}.${item.className === 'mod' ? 'jar' : 'zip'}`;
        const id = base + list.length * 37;
        list.push({
          id,
          modId: item.id,
          displayName: `${display}`,
          fileName: file,
          releaseType: 1,
          fileStatus: 4,
          hashes: { '1': fnv1a(new TextEncoder().encode(file)).slice(0, 40) },
          downloadUrl: item.allowDistribution ? `https://edge.forgecdn.net/files/${Math.floor(id / 1000)}/${id % 1000}/${encodeURIComponent(file)}` : null,
          fileLength: 120000 + ((seededValue(file) >> 5) % 4000000),
          gameVersions: [mc, loader],
          dependencies: [],
          isAvailable: true,
        });
      }
    }
    cfFiles.set(String(item.id), list);
    return list;
  }

  function makeHit(item: CatalogItem): SearchHit {
    return {
      project_id: item.id,
      project_type: item.kind,
      author: item.author,
      title: item.title,
      description: item.description,
      categories: item.categories,
      versions: item.versions,
      downloads: item.downloads,
      follows: item.follows,
      icon_url: null,
    };
  }

  function makeCfMod(item: CfCatalogItem): CfMod {
    return {
      id: item.id,
      name: item.name,
      slug: item.slug,
      summary: item.summary,
      classId: item.className === 'modpack' ? 4471 : item.className === 'resourcepack' ? 12 : item.className === 'shader' ? 6552 : 6,
      downloadCount: item.downloads,
      logo: null,
      latestFilesIndexes: item.versions.flatMap((v) => item.loaders.map((l) => ({ gameVersion: v, fileId: 0, modLoader: l, filename: null }))),
      allowModDistribution: item.allowDistribution,
    };
  }

  function pushLog(instanceId: string, stream: string, level: string, logger: string, message: string) {
    const seq = logSeq.get(instanceId) ?? 0;
    const line: LogLine = { instance_id: instanceId, seq, stream, level, logger, message };
    logSeq.set(instanceId, seq + 1);
    const list = logs.get(instanceId) ?? [];
    list.push(line);
    if (list.length > 2000) list.splice(0, list.length - 2000);
    logs.set(instanceId, list);
    emit('log://line', line);
  }

  function makeJob(kind: string, label: string): JobSnapshot {
    const job: JobSnapshot = { id: uid(), kind, label, state: 'running', progress: -1, message: null, current: 0, total: null, created_at: now() };
    jobs.unshift(job);
    emit('job://progress', { ...job });
    return job;
  }

  function setJob(job: JobSnapshot, patch: Partial<JobSnapshot>) {
    Object.assign(job, patch);
    emit('job://progress', { ...job });
  }

  function finishJob(job: JobSnapshot, state: JobSnapshot['state'], message: string | null, result?: PackResult) {
    job.state = state;
    job.message = message;
    if (state === 'completed') job.progress = 1;
    if (result) jobResults.set(job.id, { ...result, message: message ?? undefined });
    emit('job://progress', { ...job });
  }

  function runSteps(job: JobSnapshot, steps: { at: number; progress: number; message: string }[], totalMs: number, done: (cancelled: boolean) => void) {
    for (const step of steps) {
      later(() => {
        if (job.state === 'running') setJob(job, { progress: step.progress, message: step.message, current: Math.round(step.progress * 100), total: 100 });
      }, Math.round((step.at / 1) * totalMs));
    }
    later(() => {
      if (job.state === 'running') done(false);
    }, totalMs);
  }

  function logAndFinishLaunch(instance: InstanceRecord, job: JobSnapshot, launchMs: number) {
    const script: [number, string, string, string, string][] = [
      [50, 'stdout', 'INFO', 'launcher/Verdant', `Launching ${instance.name} (Minecraft ${instance.mc_version}, ${instance.loader}${instance.loader_version ? ' ' + instance.loader_version : ''})`],
      [140, 'stdout', 'INFO', 'launcher/Verdant', `Loaded ${instance.loader === 'vanilla' ? 'vanilla' : instance.loader} profile · ${Math.max(3, content.filter((c) => c.instance_id === instance.id && c.enabled && c.kind === 'mod').length * 2 + 1)} libraries on classpath`],
      [230, 'stdout', 'INFO', 'minecraft/Main', 'Setting user: VerdantAlex'],
      [320, 'stdout', 'INFO', 'minecraft/Minecraft', 'Backend library: LWJGL version 3.3.3+5'],
      [430, 'stdout', 'INFO', 'minecraft/Minecraft', 'OpenGL debug message: Using hardware GPU, Mesa/vendor driver'],
      [520, 'stdout', 'INFO', 'fabric/FabricLoader', `Loading ${content.filter((c) => c.instance_id === instance.id && c.enabled && c.kind === 'mod').length} mods:`],
      ...content
        .filter((c) => c.instance_id === instance.id && c.enabled && c.kind === 'mod')
        .map((c, i) => [560 + i * 25, 'stdout', 'INFO', 'fabric/FabricLoader', `  - ${c.name} ${c.version_id}`] as [number, string, string, string, string]),
      [700, 'stdout', 'INFO', 'minecraft/Minecraft', 'Sound engine started'],
      [760, 'stdout', 'INFO', 'minecraft/Minecraft', 'Created: 1024x1024x4 minecraft:textures/atlas/blocks.png-atlas'],
      [840, 'err', 'WARN', 'fabric/ModLoader', 'Deprecated mod metadata field detected in one mod (fixture warning on stderr)'],
      [920, 'stdout', 'INFO', 'minecraft/Minecraft', 'Preparing spawn area: 100%'],
      [1000, 'stdout', 'INFO', 'minecraft/Minecraft', 'Joined world “Cozy Survival” (demo session)'],
    ];
    const total = Math.max(launchMs, 1300);
    for (const [t, stream, level, logger, message] of script) later(() => pushLog(instance.id, stream, level, logger, message), t);
    if (crashing.has(instance.name)) {
      later(() => {
        pushLog(instance.id, 'err', 'ERROR', 'minecraft/Minecraft', 'Exception ticking world: java.lang.NullPointerException (fixture crash)');
        pushLog(instance.id, 'err', 'ERROR', 'minecraft/Minecraft', 'This crash has been saved to crash-reports/crash-2026-12-26_14.32.08-client.txt');
      }, 1100);
    }
    later(() => {
      if (job.state !== 'running') return;
      if (crashing.has(instance.name)) {
        crashing.delete(instance.name);
        const name = 'crash-2026-12-26_14.32.08-client.txt';
        const report = `---- Minecraft Crash Report ----\n// Who set us up the TNT?\n\nTime: 2026-12-26 14:32:08\nDescription: Ticking world entity (fixture crash)\n\njava.lang.NullPointerException: Cannot invoke "World.getBlockState(BlockPos)" because "world" is null\n\tat net.minecraft.world.entity.Entity.tick(Entity.java:1234)\n\tat net.minecraft.client.multiplayer.ClientLevel.tickEntities(ClientLevel.java:567)\n\tat net.minecraft.client.Minecraft.tick(Minecraft.java:890)\n\n-- System Details --\nMinecraft Version: ${instance.mc_version}\nMod Loader: ${instance.loader} ${instance.loader_version ?? ''}\nOperating System: Windows 11 (amd64) — simulated fixture\nJava Version: 21.0.5, Eclipse Adoptium\nLaunched by: Verdant Launcher 0.2.1\n\n-- Affected mods --\n${content
          .filter((c) => c.instance_id === instance.id && c.enabled && c.kind === 'mod')
          .map((c) => `${c.name} ${c.version_id} (${c.filename})`)
          .join('\n') || 'none'}\n\n-- Access token redaction note --\nTokens passed with --accessToken are masked as <redacted> by the launcher.`;
        const list = crashes.get(instance.id) ?? [];
        list.unshift(name);
        crashes.set(instance.id, list);
        crashBodies.set(`${instance.id}/${name}`, report);
        later(() => pushLog(instance.id, 'stdout', 'INFO', 'launcher/Verdant', `Crash report saved: crash-reports/${name}`), 20);
        later(() => {
          if (job.state === 'running') finishJob(job, 'failed', 'Game exited with code 1 (crash report saved)');
        }, 50);
      } else {
        pushLog(instance.id, 'stdout', 'INFO', 'minecraft/Minecraft', 'Stopping!');
        later(() => pushLog(instance.id, 'stdout', 'INFO', 'launcher/Verdant', `Game process exited with 0 after ${(total / 1000).toFixed(1)}s`), 30);
        later(() => {
          if (job.state !== 'running') return;
          const elapsed = Math.max(1500, launchMs);
          instance.total_play_ms += elapsed;
          instance.last_played_at = now();
          finishJob(job, 'completed', `Game closed after ${(elapsed / 1000).toFixed(1)}s`);
        }, 60);
      }
    }, total);
  }
  const crashBodies = new Map<string, string>();

  function findInstance(id: string): InstanceRecord {
    const inst = instances.find((i) => i.id === id);
    if (!inst) throw new Error(`not found: instance ${id}`);
    return inst;
  }

  function seedSkins() {
    if (skins.length > 0) return;
    (Object.keys(SKIN_PALETTES) as string[]).slice(0, 4).forEach((palette, index) => {
      const bytes = makeDemoSkin(palette);
      const hash = fnv1a(bytes);
      const rec: SkinRecord = {
        id: `skin-${hash.slice(0, 10)}`,
        name: `${palette[0].toUpperCase()}${palette.slice(1)} classic`,
        variant: index % 2 === 0 ? 'classic' : 'slim',
        hash,
        filename: `${hash}.png`,
        created_at: now() - (index + 1) * 1000 * 60 * 60 * 30,
        tags: index % 2 === 0 ? [{ name: 'classic', color: '#1bd96a' }, { name: palette, color: '#4fb4f6' }] : [{ name: 'slim', color: '#f7b04a' }],
      };
      skins.push(rec);
      skinBytes.set(rec.id, bytes);
    });
  }

  const queueMicro = (fn: () => void, ms = 120) => later(fn, ms);

  function startCatalogPack(provider: 'modrinth' | 'curseforge', projectId: string, versionId: string, title: string, mc: string, loader: Loader) {
    const job = makeJob('modpack', `Installing ${title}`);
    runSteps(job, [{ at: 0.2, progress: 0.3, message: 'Downloading and verifying pack archive…' }], 1200, () => {
      let name = title;
      for (let i = 2; instances.some((instance) => instance.name === name); i++) name = `${title} (${i})`;
      const instance = makeInstance(name, mc, loader, mockLoaderVersions(loader, mc)[0] ?? null, 2048, { created_at: now() });
      instances.unshift(instance);
      content.push({ id: uid(), instance_id: instance.id, provider, project_id: projectId, version_id: versionId, name: title, filename: `${projectId}.${provider === 'modrinth' ? 'mrpack' : 'zip'}`, kind: 'modpack', enabled: true, installed_at: now(), meta: { from_pack: true } });
      finishJob(job, 'completed', `${name} is in your library`, { data: { instance_id: instance.id, instance_name: name } });
    });
    return { ...job };
  }

  const bridge: Bridge = {
    kind: 'mock',
    async bootstrap(): Promise<Bootstrap> {
      seedSkins();
      await sleep(60);
      return {
        instances: instances.map((i) => ({ ...i })),
        accounts: accounts.map((a) => ({ ...a })),
        skins: skins.map((s) => ({ ...s })),
        settings: { ...settings },
        jobs: jobs.map((j) => ({ ...j })),
        paths: { data_dir: 'C:\\Users\\demo\\AppData\\Local\\Verdant\\Verdant Launcher (mock)' },
        config: { ...config },
      };
    },
    async list_instances() {
      await sleep(30);
      return instances.map((i) => ({ ...i }));
    },
    async list_minecraft_versions(includeSnapshots) {
      await sleep(50);
      return [...(includeSnapshots ? [{ id: '25w01a', kind: 'snapshot', release_time: null, latest: true }] : []), ...['1.21.1', '1.21', '1.20.1', '1.19.4'].map((id, i) => ({ id, kind: 'release', release_time: null, latest: i === 0 }))];
    },
    async list_loader_versions(loader, mc) {
      await sleep(50);
      return mockLoaderVersions(loader, mc);
    },
    async create_instance(input: CreateInstanceInput) {
      await sleep(150);
      const name = input.name.trim();
      if (!name) throw { code: 'invalid_input', message: 'Instance name must not be empty' };
      if (instances.some((i) => i.name.toLowerCase() === name.toLowerCase())) {
        throw { code: 'conflict', message: `An instance named “${name}” already exists` };
      }
      if (input.loader !== 'vanilla' && !(input.loader_version ?? '').trim()) {
        throw { code: 'invalid_input', message: 'A loader version is required for modded instances' };
      }
      const rec = makeInstance(name, input.mc_version.trim(), input.loader, input.loader === 'vanilla' ? null : (input.loader_version ?? '').trim(), input.max_memory_mb ?? 2048, { created_at: now() });
      if (input.icon) rec.icon = input.icon;
      instances.unshift(rec);
      return { ...rec };
    },
    async update_instance(id: string, patch: UpdateInstancePatch) {
      await sleep(120);
      const inst = findInstance(id);
      if (patch.name !== undefined) {
        if (!patch.name.trim()) throw { code: 'invalid_input', message: 'Instance name must not be empty' };
        inst.name = patch.name.trim();
      }
      if (patch.max_memory_mb !== undefined) inst.max_memory_mb = Math.max(256, Math.min(262144, patch.max_memory_mb));
      if (patch.min_memory_mb !== undefined) inst.min_memory_mb = Math.min(inst.max_memory_mb, Math.max(128, patch.min_memory_mb));
      if (patch.jvm_args !== undefined) inst.jvm_args = [...patch.jvm_args];
      if (patch.java_path !== undefined) inst.java_path = patch.java_path || null;
      if (patch.group_name !== undefined) inst.group_name = patch.group_name?.trim() || null;
      if (patch.tags !== undefined) inst.tags = patch.tags.map((t) => t.trim()).filter(Boolean).slice(0, 16);
      if (patch.notes !== undefined) inst.notes = patch.notes || null;
      if (patch.icon !== undefined) inst.icon = patch.icon?.trim() || null;
      if (patch.loader_version !== undefined) inst.loader_version = patch.loader_version || null;
      return { ...inst };
    },
    async delete_instance(id: string) {
      await sleep(150);
      if (jobs.some((j) => j.kind === 'launch' && j.state === 'running' && j.label.toLowerCase().includes(findInstance(id).name.toLowerCase()))) {
        throw { code: 'conflict', message: 'Stop the game before deleting the instance' };
      }
      const idx = instances.findIndex((i) => i.id === id);
      if (idx === -1) throw { code: 'not_found', message: `Instance ${id} not found` };
      instances.splice(idx, 1);
      for (let i = content.length - 1; i >= 0; i--) if (content[i].instance_id === id) content.splice(i, 1);
      logs.delete(id);
    },
    async clone_instance(id: string) {
      await sleep(220);
      const src = findInstance(id);
      const copy: InstanceRecord = { ...src, id: uid(), name: `${src.name} (copy)`, created_at: now(), last_played_at: null, total_play_ms: 0 };
      instances.unshift(copy);
      for (const rec of content.filter((c) => c.instance_id === id)) content.push({ ...rec, id: uid(), instance_id: copy.id });
      return { ...copy };
    },
    async export_instance(id: string, destPath: string) {
      await sleep(260);
      findInstance(id);
      if (!destPath.toLowerCase().endsWith('.zip')) throw { code: 'invalid_input', message: 'The export path must end with .zip' };
    },
    async open_instance_folder(instanceId: string) {
      await sleep(40);
      findInstance(instanceId);
    },
    async import_instance(zipPath: string) {
      await sleep(300);
      if (!zipPath.toLowerCase().endsWith('.zip')) throw { code: 'invalid_input', message: 'The backup path must end with .zip' };
      const source = instances.find((i) => zipPath.toLowerCase().includes(i.name.replace(/\s+/g, '_').toLowerCase())) ?? instances[0];
      const copy: InstanceRecord = { ...source, id: uid(), name: `${source.name} (imported)`, created_at: now(), last_played_at: null, total_play_ms: 0 };
      instances.unshift(copy);
      for (const rec of content.filter((c) => c.instance_id === source.id)) content.push({ ...rec, id: uid(), instance_id: copy.id });
      return { ...copy };
    },
    async pick_pack_file() {
      await sleep(40);
      return 'C:\\Users\\demo\\Downloads\\Cozy Pack.mrpack';
    },
    async pick_backup_file() {
      await sleep(40);
      return 'C:\\Users\\demo\\Backups\\instance-backup.zip';
    },
    async pick_export_destination(suggestedName?: string | null) {
      await sleep(40);
      return `C:\\Users\\demo\\Backups\\${(suggestedName ?? 'instance').replace(/[^A-Za-z0-9_-]+/g, '-')}.zip`;
    },
    async install_pack_archive(packPath: string) {
      await sleep(60);
      const lower = packPath.toLowerCase();
      if (!lower.endsWith('.mrpack') && !lower.endsWith('.zip')) throw { code: 'invalid_input', message: 'Pick a .mrpack or CurseForge .zip modpack archive' };
      const base = packPath.split(/[\\/]/).pop()?.replace(/\.(mrpack|zip)$/i, '').trim() || 'Local modpack';
      const isCf = lower.includes('cf') || lower.includes('curse');
      return startCatalogPack(
        isCf ? 'curseforge' : 'modrinth',
        isCf ? 'local-cf' : 'local-mrpack',
        isCf ? 'local-file' : 'local-version',
        base,
        '1.21.1',
        isCf ? 'forge' : 'fabric',
      );
    },
    async install_instance(id: string) {
      await sleep(60);
      const inst = findInstance(id);
      const job = makeJob('install', `Installing ${inst.name}`);
      runSteps(
        job,
        [
          { at: 0.05, progress: 0.08, message: 'Resolving version profile…' },
          { at: 0.25, progress: 0.35, message: `Downloading libraries for ${inst.loader} ${inst.loader_version ?? ''}…` },
          { at: 0.5, progress: 0.62, message: 'Checking asset index and objects…' },
          { at: 0.75, progress: 0.86, message: 'Verifying SHA-1 / SHA-512 checksums…' },
          { at: 0.9, progress: 0.96, message: 'Writing readiness marker…' },
        ],
        1700,
        () => finishJob(job, 'completed', 'Ready to play (fixture install)'),
      );
      return { ...job };
    },
    async repair_instance(id: string) {
      await sleep(60);
      const inst = findInstance(id);
      const job = makeJob('repair', `Repairing ${inst.name}`);
      runSteps(
        job,
        [
          { at: 0.05, progress: 0.08, message: 'Verifying version profile…' },
          { at: 0.3, progress: 0.4, message: 'Checking SHA-1 of libraries and client jar…' },
          { at: 0.6, progress: 0.7, message: 'Checking native libraries and asset index…' },
          { at: 0.85, progress: 0.95, message: 'Rewriting readiness marker…' },
        ],
        1700,
        () => finishJob(job, 'completed', 'Installation verified and repaired (fixture repair)'),
      );
      return { ...job };
    },
    async launch_instance(id: string, accountId: string) {
      await sleep(60);
      const inst = findInstance(id);
      if (jobs.some((j) => j.kind === 'launch' && j.state === 'running' && j.label.toLowerCase().includes(inst.name.toLowerCase()))) {
        throw { code: 'conflict', message: 'This instance is already running' };
      }
      if (!accounts.some((a) => a.id === accountId)) throw { code: 'not_found', message: 'Choose an account before launching' };
      const job = makeJob('launch', `Launching ${inst.name}`);
      setJob(job, { progress: -1, message: 'Preparing files…' });
      const launchMs = 2600 + ((seededValue(inst.id) % 5) * 250);
      logAndFinishLaunch(inst, job, launchMs);
      return { ...job };
    },
    async check_instance_health(id: string): Promise<HealthReport> {
      await sleep(80);
      if (jobs.some((j) => j.kind === 'launch' && j.state === 'running')) return { ok: true, skipped: true, messages: ['Instance is currently running.'] };
      const inst = findInstance(id);
      const isFresh = inst.id === instances[instances.length - 1]?.id && instances.length > 0 && !inst.last_played_at;
      if (inst.name === 'Old Faithful') {
        return { ok: false, skipped: false, messages: [`Missing client jar: instances/${inst.id}/.minecraft/versions/${inst.mc_version}/${inst.mc_version}.jar`, '2 classpath file(s) are missing. Click Repair files.'] };
      }
      if (isFresh && !inst.last_played_at && inst.tags.length === 0 && !inst.notes) {
        return { ok: true, skipped: true, messages: ['Installation has not been prepared yet. Click Install to download libraries and assets.'] };
      }
      return { ok: true, skipped: false, messages: [] };
    },
    async list_jobs() {
      await sleep(30);
      return jobs.map((j) => ({ ...j }));
    },
    async clear_finished_jobs() {
      const finished = jobs.filter((job) => !isJobActive(job)).map((job) => job.id);
      jobs.splice(0, jobs.length, ...jobs.filter(isJobActive));
      for (const id of finished) jobResults.delete(id);
      return finished;
    },
    async cancel_job(id: string) {
      const job = jobs.find((j) => j.id === id);
      if (!job) return;
      if (job.state === 'running' || job.state === 'pending') {
        finishJob(job, 'cancelled', 'Cancelled');
      }
    },
    async get_job_result(id: string) {
      await sleep(20);
      return jobResults.get(id) ?? null;
    },
    async list_content(instanceId: string) {
      await sleep(100);
      return content.filter((c) => c.instance_id === instanceId).map((c) => ({ ...c }));
    },
    async set_content_enabled(id: string, enabled: boolean) {
      await sleep(90);
      const rec = content.find((c) => c.id === id);
      if (!rec) throw { code: 'not_found', message: 'Content item not found' };
      rec.enabled = enabled;
      return { ...rec };
    },
    async remove_content(id: string) {
      await sleep(150);
      const idx = content.findIndex((c) => c.id === id);
      if (idx === -1) throw { code: 'not_found', message: 'Content item not found' };
      content.splice(idx, 1);
    },
    async switch_content_version(id: string, versionId: string) {
      await sleep(50);
      const rec = content.find((c) => c.id === id);
      if (!rec) throw { code: 'not_found', message: 'Content item not found' };
      if (rec.provider === 'curseforge') {
        const cfItem = CF_CATALOG.find((item) => String(item.id) === rec.project_id);
        const targetFile = cfItem ? ensureCfFiles(cfItem).find((f) => String(f.id) === String(versionId)) : undefined;
        if (!cfItem || !targetFile) throw { code: 'not_found', message: 'Version is no longer available' };
        const job = makeJob('content', `Switching ${rec.name}`);
        runSteps(
          job,
          [
            { at: 0.1, progress: 0.2, message: `Downloading ${targetFile.fileName}…` },
            { at: 0.5, progress: 0.6, message: 'Verifying checksums…' },
            { at: 0.85, progress: 0.9, message: 'Removing previous version…' },
          ],
          1400,
          () => {
            content.splice(content.indexOf(rec), 1);
            const updated: ContentRecord = { ...rec, version_id: String(targetFile.id), filename: targetFile.fileName, name: cfItem.name, installed_at: now() };
            content.push(updated);
            finishJob(job, 'completed', `Installed 1 file(s) · switched to ${targetFile.displayName}`);
          },
        );
        return { ...job };
      }
      const item = MODRINTH_CATALOG.find((m) => m.id === rec.project_id);
      const versions = item ? ensureVersions(item) : [];
      const target = versions.find((v) => v.id === versionId);
      if (!target) throw { code: 'not_found', message: 'Version is no longer available' };
      const job = makeJob('content', `Switching ${rec.name}`);
      runSteps(
        job,
        [
          { at: 0.1, progress: 0.2, message: `Downloading ${target.files[0]?.filename ?? target.name}…` },
          { at: 0.5, progress: 0.6, message: 'Verifying checksums…' },
          { at: 0.85, progress: 0.9, message: 'Removing previous version…' },
        ],
        1400,
        () => {
          const filename = target.files[0]?.filename ?? `${rec.filename.replace(/(\d+\.\d+(\.\d+)?)(\+mc[\d.]+)?(\.jar|\.zip)$/, `$1$3$4`)}`;
          content.splice(content.indexOf(rec), 1);
          const updated: ContentRecord = { ...rec, version_id: target.id, filename, name: item?.title ?? rec.name, installed_at: now() };
          content.push(updated);
          finishJob(job, 'completed', `Installed 1 file(s) · switched to ${target.version_number}`);
        },
      );
      return { ...job };
    },
    async update_content(id: string) {
      await sleep(50);
      const rec = content.find((c) => c.id === id);
      if (!rec) throw { code: 'not_found', message: 'Content item not found' };
      const job = makeJob('content', `Updating ${rec.name}`);
      const inst = findInstance(rec.instance_id);
      if (rec.provider === 'modrinth') {
        const item = MODRINTH_CATALOG.find((m) => m.id === rec.project_id);
        const latest = item ? ensureVersions(item).find((v) => v.game_versions.includes(inst.mc_version)) : undefined;
        if (!item || !latest) {
          runSteps(job, [{ at: 0.3, progress: 0.5, message: 'Looking for a compatible version…' }], 900, () => finishJob(job, 'completed', `${rec.name}: no compatible version for Minecraft ${inst.mc_version}`, { warnings: [`${rec.name}: no compatible version for Minecraft ${inst.mc_version} / ${inst.loader}`] }));
          return { ...job };
        }
        if (latest.id === rec.version_id) {
          runSteps(job, [{ at: 0.3, progress: 0.5, message: 'Checking for updates…' }], 800, () => finishJob(job, 'completed', `${rec.name} is already up to date`, { warnings: [`${rec.name} is already up to date`] }));
          return { ...job };
        }
        runSteps(
          job,
          [
            { at: 0.1, progress: 0.25, message: `Update found: ${latest.version_number}. Downloading…` },
            { at: 0.6, progress: 0.7, message: 'Verifying checksums…' },
          ],
          1300,
          () => {
            rec.version_id = latest.id;
            rec.filename = latest.files[0]?.filename ?? rec.filename;
            rec.name = item.title;
            rec.installed_at = now();
            finishJob(job, 'completed', `Updated ${item.title} to ${latest.version_number}`);
          },
        );
      } else {
        const cf = CF_CATALOG.find((c) => String(c.id) === rec.project_id);
        const files = cf ? ensureCfFiles(cf).filter((f) => (f.gameVersions ?? []).includes(inst.mc_version)) : [];
        if (cf && !cf.allowDistribution && files.length > 0) {
          runSteps(job, [{ at: 0.3, progress: 0.5, message: 'Asking CurseForge for the download…' }], 900, () => {
            const manual = [{ name: cf.name, url: `https://www.curseforge.com/minecraft/mc-mods/${cf.slug}`, filename: files[0].fileName, reason: 'author_disallowed', project_id: cf.id, file_id: files[0].id }];
            finishJob(job, 'completed', 'Installed 0 file(s); 1 need a manual download', { manual, warnings: [`Could not update ${cf.name}: the author disallowed third-party downloads.`] });
          });
        } else {
          runSteps(job, [{ at: 0.3, progress: 0.5, message: 'Checking for updates…' }], 800, () => finishJob(job, 'completed', `${rec.name} is already up to date`, { warnings: [`${rec.name} is already up to date`] }));
        }
      }
      return { ...job };
    },
    async install_modrinth_project(instanceId: string, projectId: string, kind: string, versionId?: string | null) {
      await sleep(60);
      const inst = findInstance(instanceId);
      const item = MODRINTH_CATALOG.find((m) => m.id === projectId);
      if (!item) throw { code: 'not_found', message: `No compatible versions of ${projectId} for ${inst.mc_version}` };
      if (inst.loader === 'vanilla' && kind === 'mod') throw { code: 'invalid_input', message: 'Mods require a mod loader' };
      const jobsOut: JobSnapshot = makeJob('install', `Installing ${item.title}`);
      const versions = ensureVersions(item);
      const chosen = versionId ? versions.find((v) => v.id === versionId) : versions.find((v) => v.game_versions.includes(inst.mc_version) && (kind !== 'mod' || v.loaders.includes(inst.loader)));
      if (!chosen) {
        later(() => finishJob(jobsOut, 'failed', `No compatible versions of ${item.title} for Minecraft ${inst.mc_version} / ${inst.loader}`), 250);
        return { ...jobsOut };
      }
      // Resolve required dependencies for mods.
      const plan: { item: CatalogItem; version: ModrinthVersion }[] = [{ item, version: chosen }];
      for (const dep of chosen.dependencies ?? []) {
        if (dep.dependency_type !== 'required' || !dep.project_id) continue;
        const depItem = MODRINTH_CATALOG.find((m) => m.id === dep.project_id);
        const depVersion = depItem ? ensureVersions(depItem).find((v) => v.game_versions.includes(inst.mc_version) && v.loaders.includes(inst.loader)) : undefined;
        if (depItem && depVersion) plan.push({ item: depItem, version: depVersion });
      }
      runSteps(
        jobsOut,
        [
          { at: 0.05, progress: 0.08, message: `Resolved ${item.title} ${chosen.version_number}${plan.length > 1 ? ` + ${plan.length - 1} required dependency` : ''}` },
          { at: 0.3, progress: 0.35, message: `Downloading ${chosen.files[0]?.filename ?? item.slug}…` },
          { at: 0.62, progress: 0.7, message: 'Verifying checksums and adding to the shared store…' },
          { at: 0.88, progress: 0.94, message: 'Linking files into the instance…' },
        ],
        1500,
        () => {
          for (const entry of plan) {
            const recKind: ContentRecord['kind'] = entry.item.kind === 'modpack' ? 'modpack' : entry.item.kind;
            const existing = content.find((c) => c.instance_id === instanceId && c.project_id === entry.item.id && c.kind === recKind);
            const filename = entry.version.files[0]?.filename ?? `${entry.item.slug}.jar`;
            if (existing) {
              existing.version_id = entry.version.id;
              existing.filename = filename;
              existing.enabled = true;
              existing.installed_at = now();
            } else {
              content.push({ id: uid(), instance_id: instanceId, provider: 'modrinth', project_id: entry.item.id, version_id: entry.version.id, name: entry.item.title, filename, kind: recKind, enabled: true, installed_at: now(), meta: { relative_path: `${recKind === 'mod' ? 'mods' : recKind === 'resourcepack' ? 'resourcepacks' : 'shaderpacks'}/${filename}` } });
            }
          }
          finishJob(jobsOut, 'completed', `Installed ${plan.length} file(s)`, { installed: plan.length });
        },
      );
      return { ...jobsOut };
    },
    async install_curseforge_file(instanceId: string, projectId: string, fileId: string) {
      await sleep(60);
      if (!config.curseforge_configured) throw { code: 'unsupported', message: 'CurseForge API key is not configured. Add a key in Settings \u2192 Integrations or set CURSEFORGE_API_KEY.' };
      const item = CF_CATALOG.find((c) => String(c.id) === String(projectId));
      if (!item) throw { code: 'not_found', message: `CurseForge project ${projectId} not found` };
      const file = ensureCfFiles(item).find((f) => String(f.id) === String(fileId));
      if (!file) throw { code: 'not_found', message: `CurseForge file ${fileId} not found` };
      const job = makeJob('install', `Installing ${item.name}`);
      if (!file.downloadUrl) {
        const manual = [{ name: item.name, url: `https://www.curseforge.com/minecraft/mc-mods/${item.slug}`, filename: file.fileName, reason: 'author_disallowed', project_id: item.id, file_id: file.id, message: 'The author of this file did not allow third-party distribution. Download it manually in a browser and add it to the instance.' }];
        runSteps(job, [{ at: 0.3, progress: 0.5, message: 'CurseForge reports the file needs a manual download…' }], 900, () => finishJob(job, 'completed', 'Installed 0 file(s); 1 needs a manual download', { manual, installed: 0 }));
        return { ...job };
      }
      runSteps(
        job,
        [
          { at: 0.1, progress: 0.2, message: `Downloading ${file.fileName}…` },
          { at: 0.6, progress: 0.72, message: 'Verifying CurseForge hash…' },
        ],
        1300,
        () => {
          const existing = content.find((c) => c.instance_id === instanceId && c.provider === 'curseforge' && c.project_id === String(item.id));
          if (existing) {
            existing.version_id = String(file.id);
            existing.filename = file.fileName;
            existing.enabled = true;
            existing.installed_at = now();
          } else {
            content.push({ id: uid(), instance_id: instanceId, provider: 'curseforge', project_id: String(item.id), version_id: String(file.id), name: item.name, filename: file.fileName, kind: item.className, enabled: true, installed_at: now(), meta: { relative_path: `mods/${file.fileName}`, cf_project: item.id, cf_file: file.id } });
          }
          finishJob(job, 'completed', 'Installed 1 file(s)', { installed: 1 });
        },
      );
      return { ...job };
    },
    async install_modrinth_modpack(projectId, versionId) {
      const project = MODRINTH_CATALOG.find((item) => item.id === projectId && item.kind === 'modpack');
      if (!project) throw { code: 'not_found', message: 'Modrinth pack not found' };
      const versions = ensureVersions(project);
      const version = versionId ? versions.find((item) => item.id === versionId) : versions[0];
      if (!version) throw { code: 'not_found', message: 'Modrinth pack version not found' };
      return startCatalogPack('modrinth', projectId, version.id, project.title, version.game_versions[0], version.loaders[0] as Loader);
    },
    async install_curseforge_modpack(modId, fileId) {
      if (!config.curseforge_configured) throw { code: 'unsupported', message: 'CurseForge API key is not configured.' };
      const project = CF_CATALOG.find((item) => String(item.id) === modId && item.className === 'modpack');
      if (!project) throw { code: 'not_found', message: 'CurseForge pack not found' };
      const files = ensureCfFiles(project);
      const file = fileId ? files.find((item) => String(item.id) === fileId) : files[0];
      if (!file) throw { code: 'not_found', message: 'CurseForge pack file not found' };
      if (!file.downloadUrl) {
        const job = makeJob('modpack', `Installing ${project.name}`);
        runSteps(job, [], 350, () => finishJob(job, 'completed', 'This archive needs a manual download', { manual: [{ name: file.fileName, filename: file.fileName, reason: 'author_disallowed', url: `https://www.curseforge.com/minecraft/modpacks/${project.slug}/files/${file.id}`, message: 'Download this archive and use Install pack in a compatible instance.' }] }));
        return { ...job };
      }
      return startCatalogPack('curseforge', modId, String(file.id), project.name, project.versions[0], project.loaders[0] as Loader);
    },
    async install_local_content(instanceId: string, path: string, kindHint?: string | null) {
      await sleep(60);
      const inst = findInstance(instanceId);
      const lower = path.toLowerCase();
      if (!lower.endsWith('.jar') && !lower.endsWith('.zip') && !lower.endsWith('.mrpack')) {
        throw { code: 'invalid_input', message: 'Drop a .jar, .zip or .mrpack file' };
      }
      const job = makeJob('install', `Installing ${path.split(/[\\/]/).pop() ?? 'content'} · ${inst.name}`);
      const kind = kindHint ?? (lower.endsWith('.jar') ? 'mod' : lower.includes('shader') ? 'shader' : 'resourcepack');
      if (kind === 'mod' && inst.loader === 'vanilla') {
        later(() => finishJob(job, 'failed', 'Mods require a mod loader; this instance is Vanilla'), 220);
        return { ...job };
      }
      runSteps(job, [{ at: 0.15, progress: 0.3, message: 'Copying to the instance folder…' }, { at: 0.7, progress: 0.85, message: 'Registering content…' }], 500, () => {
        const filename = path.split(/[\\/]/).pop() ?? 'dropped-content';
        const id = `local:${instanceId}:${kind === 'mod' ? 'mods' : kind === 'shader' ? 'shaderpacks' : 'resourcepacks'}/${filename}`;
        if (!content.some((c) => c.id === id)) {
          content.push({ id, instance_id: instanceId, provider: 'local', project_id: '', version_id: 'local', name: filename.replace(/\.(jar|zip)$/i, ''), filename, kind: kind as ContentRecord['kind'], enabled: true, installed_at: now(), meta: { local: true } });
        }
        finishJob(job, 'completed', 'Installed 1 file');
      });
      return { ...job };
    },
    async install_pack_zip(instanceId: string, zipPath: string) {
      await sleep(60);
      const inst = findInstance(instanceId);
      const lower = zipPath.toLowerCase();
      if (!lower.endsWith('.zip') && !lower.endsWith('.mrpack')) throw { code: 'invalid_input', message: 'Pick a .mrpack or CurseForge .zip modpack archive' };
      const job = makeJob('install', `Installing pack · ${inst.name}`);
      if (inst.loader === 'vanilla') {
        later(() => finishJob(job, 'failed', 'The pack requires a mod loader, but the instance is Vanilla'), 250);
        return { ...job };
      }
      const isCf = lower.includes('cf') || lower.includes('curse');
      const manual = isCf ? [{ name: 'OptiFine', url: 'https://www.curseforge.com/minecraft/mc-mods/optifine', filename: 'OptiFine_1.21.1_HD_U_I6.jar', reason: 'author_disallowed', project_id: 272608, file_id: 5703110, message: 'The author of this file did not allow third-party distribution. Download it manually in a browser and add it to the instance.' }] : [];
      runSteps(
        job,
        [
          { at: 0.05, progress: 0.06, message: `Reading ${isCf ? 'CurseForge manifest.json' : 'modrinth.index.json'}…` },
          { at: 0.2, progress: 0.25, message: 'Extracting overrides (client-overrides take precedence)…' },
          { at: 0.38, progress: 0.48, message: 'Downloading pack files with checksum verification…' },
          { at: 0.64, progress: 0.78, message: 'Linking verified files from the shared store…' },
          { at: 0.86, progress: 0.94, message: 'Registering installed content…' },
        ],
        2100,
        () => {
          const existing = content.find((c) => c.instance_id === instanceId && c.project_id === (isCf ? '447831' : '1KVo5zza'));
          if (!existing) {
            content.push({ id: uid(), instance_id: instanceId, provider: isCf ? 'curseforge' : 'modrinth', project_id: isCf ? '447831' : '1KVo5zza', version_id: isCf ? '5700901' : 'FO-5.12.1', name: isCf ? 'Skies 2 — Skyblock Adventure' : 'Fabulously Optimized', filename: isCf ? 'skies2-manifest.jar' : 'fabulously-optimized-5.12.1.mrpack', kind: 'modpack', enabled: true, installed_at: now(), meta: { from_pack: true } });
          }
          finishJob(job, 'completed', manual.length > 0 ? 'Installed 6 file(s); 1 needs a manual download' : 'Installed 7 file(s)', { manual, warnings: manual.length > 0 ? ['OptiFine: author disallowed third-party downloads'] : [], installed: 6 });
        },
      );
      return { ...job };
    },
    async detect_conflicts(instanceId: string): Promise<ConflictReport[]> {
      await sleep(40);
      const items = content.filter((c) => c.instance_id === instanceId);
      const reports: ConflictReport[] = [];
      const byProject = new Map<string, ContentRecord[]>();
      for (const c of items) {
        const key = `${c.provider}:${c.project_id}:${c.kind}`;
        byProject.set(key, [...(byProject.get(key) ?? []), c]);
      }
      for (const group of byProject.values()) {
        const versions = new Set(group.map((g) => g.version_id));
        if (group.length > 1 && versions.size > 1) {
          reports.push({ filename: group[0].filename, reason: 'Several versions of the same project are installed', items: group.map((g) => ({ id: g.id, name: g.name, filename: g.filename, enabled: g.enabled })) });
        }
      }
      return reports;
    },
    async search_modrinth(args: SearchModrinthArgs): Promise<ModrinthSearch> {
      await sleep(260);
      const q = args.query.trim().toLowerCase();
      const list = MODRINTH_CATALOG.filter((m) => {
        if (args.kind && m.kind !== args.kind) return false;
        if (args.game_version && !m.versions.includes(args.game_version)) return false;
        if (args.loader && args.loader !== 'vanilla' && !m.loaders.includes(args.loader)) return false;
        if (q && !`${m.title} ${m.slug} ${m.description} ${m.author}`.toLowerCase().includes(q)) return false;
        return true;
      });
      const sorted = [...list].sort((a, b) => {
        if (args.index === 'newest') return (seededValue(b.id) % 100) - (seededValue(a.id) % 100);
        if (args.index === 'follows') return b.follows - a.follows;
        if (args.index === 'relevance' && q) return Number(`${b.title} ${b.slug}`.toLowerCase().includes(q)) - Number(`${a.title} ${a.slug}`.toLowerCase().includes(q)) || b.downloads - a.downloads;
        return b.downloads - a.downloads;
      });
      const page = sorted.slice(args.offset, args.offset + args.limit).map(makeHit);
      return { hits: page, total_hits: sorted.length };
    },
    async get_modrinth_project(idOrSlug: string): Promise<ModrinthProject> {
      await sleep(180);
      const slug = idOrSlug.split('#')[0].toLowerCase();
      const item = MODRINTH_CATALOG.find((m) => m.id === idOrSlug || m.slug === slug);
      if (!item) throw { code: 'not_found', message: `Project ${idOrSlug} was not found on Modrinth` };
      return {
        id: item.id,
        slug: item.slug,
        title: item.title,
        description: item.description,
        project_type: item.kind,
        icon_url: null,
        body: `# ${item.title}\n\n${item.description}\n\nMade for Minecraft ${item.versions.slice(0, 3).join(', ')}. Works with ${item.loaders.map((l) => l.charAt(0).toUpperCase() + l.slice(1)).join(', ')}.\n\n- Lightweight and focused\n- Installs in one click\n- Keeps your existing content`,
        gallery: [
          {
            url: `data:image/svg+xml;utf8,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="320" height="180"><rect width="100%" height="100%" fill="#1bd96a"/><text x="50%" y="50%" text-anchor="middle" fill="#06210f" font-family="sans-serif" font-size="20">Preview</text></svg>')}`,
            title: 'Preview',
            featured: true,
            ordering: 0,
          },
        ],
        categories: item.categories,
        additional_categories: [],
        game_versions: item.versions,
        loaders: item.loaders,
        downloads: item.downloads,
        followers: item.follows,
        client_side: 'required',
        server_side: 'optional',
      };
    },
    async get_modrinth_versions(projectId: string, gameVersion?: string | null, loader?: string | null) {
      await sleep(240);
      const item = MODRINTH_CATALOG.find((m) => m.id === projectId || m.slug === projectId.split('#')[0]);
      if (!item) throw { code: 'not_found', message: `Project ${projectId} was not found on Modrinth` };
      return ensureVersions(item).filter((v) => (!gameVersion || v.game_versions.includes(gameVersion)) && (!loader || loader === 'vanilla' || v.loaders.includes(loader))).map((v) => ({ ...v }));
    },
    async search_curseforge(args: SearchCurseforgeArgs): Promise<CfSearchResult> {
      await sleep(300);
      if (!config.curseforge_configured) throw { code: 'unsupported', message: 'CurseForge API key is not configured. Add a key in Settings \u2192 Integrations or set CURSEFORGE_API_KEY.' };
      const q = args.query.trim().toLowerCase();
      const list = CF_CATALOG.filter((m) => {
        if (args.kind && m.className !== args.kind) return false;
        if (args.game_version && !m.versions.includes(args.game_version)) return false;
        if (args.loader && args.loader !== 'vanilla' && !m.loaders.includes(args.loader)) return false;
        if (q && !`${m.name} ${m.slug} ${m.summary}`.toLowerCase().includes(q)) return false;
        return true;
      });
      const page = list.slice(args.index, args.index + args.page_size).map(makeCfMod);
      return { data: page, pagination: { index: args.index, pageSize: args.page_size, resultCount: page.length, totalCount: list.length } };
    },
    async get_curseforge_project(modId: string | number): Promise<CfMod> {
      await sleep(180);
      if (!config.curseforge_configured) throw { code: 'unsupported', message: 'CurseForge API key is not configured. Add a key in Settings \u2192 Integrations or set CURSEFORGE_API_KEY.' };
      const item = CF_CATALOG.find((c) => String(c.id) === String(modId));
      if (!item) throw { code: 'not_found', message: `CurseForge project ${modId} was not found` };
      return {
        ...makeCfMod(item),
        description: `<p>${item.summary}</p><p>Compatible with Minecraft ${item.versions.slice(0, 3).join(', ')}.</p>`,
        screenshots: [],
      };
    },
    async get_curseforge_files(modId: string | number, gameVersion?: string | null, loader?: string | null) {
      await sleep(240);
      if (!config.curseforge_configured) throw { code: 'unsupported', message: 'CurseForge API key is not configured. Add a key in Settings \u2192 Integrations or set CURSEFORGE_API_KEY.' };
      const item = CF_CATALOG.find((c) => String(c.id) === String(modId));
      if (!item) throw { code: 'not_found', message: `CurseForge project ${modId} was not found` };
      return ensureCfFiles(item).filter((f) => (!gameVersion || (f.gameVersions ?? []).includes(gameVersion)) && (!loader || loader === 'vanilla' || (f.gameVersions ?? []).includes(loader))).map((f) => ({ ...f }));
    },
    async list_logs(instanceId: string, afterSeq: number): Promise<LogsPage> {
      await sleep(40);
      const all = logs.get(instanceId) ?? [];
      const lines = all.filter((l) => l.seq >= afterSeq);
      const running = jobs.some((j) => j.kind === 'launch' && j.state === 'running' && j.label.toLowerCase().includes(findInstance(instanceId).name.toLowerCase()));
      return { lines, next_seq: logSeq.get(instanceId) ?? 0, running };
    },
    async list_crash_reports(instanceId: string) {
      await sleep(80);
      return [...(crashes.get(instanceId) ?? [])];
    },
    async read_crash_report(instanceId: string, name: string) {
      await sleep(60);
      const body = crashBodies.get(`${instanceId}/${name}`);
      if (!body) throw { code: 'not_found', message: `Crash report ${name} was not found` };
      return body;
    },
    async list_screenshots(instanceId?: string | null): Promise<ScreenshotRecord[]> {
      await sleep(60);
      const list: ScreenshotRecord[] = instances.filter((inst) => !deletedScreenshots.has(inst.id)).map((inst, i) => ({
        instance_id: inst.id,
        instance_name: inst.name,
        filename: `2026-12-29_12.${String(i + 10).padStart(2, '0')}.00.png`,
        path: `data:image/svg+xml;utf8,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360"><rect width="100%" height="100%" fill="#173d2b"/><text x="50%" y="52%" text-anchor="middle" fill="#d7f5e2" font-family="sans-serif" font-size="28">${inst.name}</text><text x="50%" y="64%" text-anchor="middle" fill="#8dddb0" font-family="sans-serif" font-size="16">Screenshot preview</text></svg>`)}`,
        taken_at: Date.now() - i * 3600_000,
        size: 284_112,
      }));
      return instanceId ? list.filter((shot) => shot.instance_id === instanceId) : list;
    },
    async screenshot_thumbnail(_instanceId: string, filename: string) {
      const shot = (await this.list_screenshots())[0];
      return shot?.path ?? filename;
    },
    async delete_screenshot(instanceId: string, _filename: string) {
      await sleep(40);
      deletedScreenshots.add(instanceId);
    },
    async set_window_background_mode(_enabled: boolean) {
      /* no-op outside Tauri */
    },
    async get_skin_png(skinId: string) {
      await sleep(60);
      const bytes = skinBytes.get(skinId);
      if (!bytes) throw { code: 'not_found', message: `Skin ${skinId} was not found` };
      return Array.from(bytes);
    },
    async import_skin(name: string, variant: SkinVariant, opts?: { png_base64?: string | null; path?: string | null }) {
      await sleep(260);
      const trimmed = name.trim();
      if (!trimmed || trimmed.length > 80) throw { code: 'invalid_input', message: 'Skin name must be 1..=80 characters' };
      if (variant !== 'classic' && variant !== 'slim') throw { code: 'invalid_input', message: "Skin variant must be 'classic' or 'slim'" };
      let bytes: Uint8Array;
      if (opts?.png_base64) {
        bytes = base64ToBytes(opts.png_base64);
      } else if (opts?.path) {
        const lower = opts.path.toLowerCase();
        if (!lower.endsWith('.png')) throw { code: 'invalid_input', message: 'Skin must be a PNG image' };
        // Demo fallback for path imports in a plain browser.
        const palette = (Object.keys(SKIN_PALETTES).find((p) => lower.includes(p)) ?? 'verdant') as string;
        bytes = makeDemoSkin(palette);
      } else {
        throw { code: 'invalid_input', message: 'Provide png_base64 or path' };
      }
      if (bytes.length > 1024 * 1024) throw { code: 'invalid_input', message: 'Skin file is too large (max 1 MiB)' };
      const size = pngSize(bytes);
      if (!size) throw { code: 'invalid_input', message: 'Skin must be a PNG image' };
      if (!((size.width === 64 && size.height === 64) || (size.width === 64 && size.height === 32))) {
        throw { code: 'invalid_input', message: `Skin must be 64×64 or 64×32 pixels, got ${size.width}×${size.height}` };
      }
      const hash = fnv1a(bytes);
      const rec: SkinRecord = { id: uid(), name: trimmed, variant, hash, filename: `${hash}.png`, created_at: now(), tags: [] };
      skins.unshift(rec);
      skinBytes.set(rec.id, bytes);
      return { ...rec };
    },
    async delete_skin(id: string) {
      await sleep(120);
      const idx = skins.findIndex((s) => s.id === id);
      if (idx === -1) throw { code: 'not_found', message: `Skin ${id} was not found` };
      skins.splice(idx, 1);
      skinBytes.delete(id);
    },
    async rename_skin(id: string, name: string) {
      await sleep(120);
      const trimmed = name.trim();
      if (!trimmed || trimmed.length > 80) throw { code: 'invalid_input', message: 'Skin name must be 1..=80 characters' };
      const rec = skins.find((s) => s.id === id);
      if (!rec) throw { code: 'not_found', message: `Skin ${id} was not found` };
      rec.name = trimmed;
      return { ...rec };
    },
    async set_skin_variant(id: string, variant: SkinVariant) {
      await sleep(80);
      if (variant !== 'classic' && variant !== 'slim') throw { code: 'invalid_input', message: "Skin variant must be 'classic' or 'slim'" };
      const rec = skins.find((s) => s.id === id);
      if (!rec) throw { code: 'not_found', message: `Skin ${id} was not found` };
      rec.variant = variant;
      return { ...rec };
    },
    async set_skin_tags(id: string, tags: SkinTag[]) {
      await sleep(80);
      const rec = skins.find((s) => s.id === id);
      if (!rec) throw { code: 'not_found', message: `Skin ${id} was not found` };
      const normalized: SkinTag[] = [];
      for (const raw of tags) {
        const name = raw.name.trim();
        if (!name) continue;
        if (name.length > 24) throw { code: 'invalid_input', message: 'skin tags must be 1..=24 characters' };
        if (!SKIN_TAG_COLORS.includes(raw.color)) throw { code: 'invalid_input', message: 'skin tag color is not supported' };
        if (!normalized.some((existing) => existing.name.toLowerCase() === name.toLowerCase())) normalized.push({ name, color: raw.color });
      }
      if (normalized.length > 12) throw { code: 'invalid_input', message: 'a skin can have at most 12 tags' };
      rec.tags = normalized;
      return { ...rec, tags: rec.tags.map((tag) => ({ ...tag })) };
    },
    async reorder_skins(ids: string[]) {
      await sleep(60);
      if (ids.length !== skins.length || ids.some((id) => !skins.some((s) => s.id === id))) {
        throw { code: 'invalid_input', message: 'skin order did not match the saved wardrobe' };
      }
      skins.sort((a, b) => ids.indexOf(a.id) - ids.indexOf(b.id));
    },
    async apply_skin(skinId: string, variant: SkinVariant) {
      await sleep(60);
      const rec = skins.find((s) => s.id === skinId);
      if (!rec) throw { code: 'not_found', message: `Skin ${skinId} was not found` };
      const active = accounts.find((a) => a.active) ?? accounts[0];
      if (!active || active.kind !== 'microsoft') {
        throw { code: 'unsupported', message: 'Sign in with a Microsoft account that owns Minecraft to change skins and capes. Offline profiles cannot use this.' };
      }
      if (!config.microsoft_client_configured) throw { code: 'unsupported', message: 'Microsoft Client ID is not configured' };
      const job = makeJob('skin', 'Applying skin');
      const limit = (skinDownloads.get(active.id) ?? 0) + 1;
      skinDownloads.set(active.id, limit);
      runSteps(
        job,
        [
          { at: 0.15, progress: 0.3, message: 'Refreshing Minecraft session token…' },
          { at: 0.5, progress: 0.65, message: `Uploading ${rec.name} (${variant}) to ${active.username}…` },
        ],
        1400,
        () => {
          if (limit >= 5) {
            finishJob(job, 'failed', 'apply skin: rate limited by Minecraft Services; wait a moment and retry');
            skinDownloads.set(active.id, 0);
          } else {
            active.skin_variant = variant;
            finishJob(job, 'completed', `Skin “${rec.name}” applied to ${active.username}`);
          }
        },
      );
      return { ...job };
    },
    async list_capes() {
      await sleep(180);
      const active = accounts.find((a) => a.active) ?? accounts[0];
      if (!active || active.kind !== 'microsoft') throw { code: 'unsupported', message: 'Sign in with a Microsoft account to see your capes' };
      return capes.map((c) => ({ ...c }));
    },
    async get_cape_png(_url: string) {
      await sleep(40);
      return Array.from(new Uint8Array([137, 80, 78, 71]));
    },
    async set_cape(capeId: string | null) {
      await sleep(50);
      const active = accounts.find((a) => a.active) ?? accounts[0];
      if (!active || active.kind !== 'microsoft') throw { code: 'unsupported', message: 'Sign in with a Microsoft account to change your cape' };
      const job = makeJob('skin', capeId ? 'Updating cape' : 'Hiding cape');
      runSteps(job, [{ at: 0.3, progress: 0.5, message: capeId ? `Equipping “${capes.find((c) => c.id === capeId)?.alias ?? capeId}”…` : 'Removing cape…' }], 1000, () => {
        for (const c of capes) c.state = c.id === capeId ? 'ACTIVE' : 'INACTIVE';
        finishJob(job, 'completed', capeId ? 'Cape updated' : 'Cape hidden');
      });
      return { ...job };
    },
    async add_offline_account(username: string) {
      await sleep(200);
      const value = username.trim();
      if (!/^[A-Za-z0-9_]{3,16}$/.test(value)) throw { code: 'invalid_input', message: 'Offline username must be 3-16 characters: letters, digits or underscore' };
      if (accounts.some((a) => a.kind === 'offline' && a.username.toLowerCase() === value.toLowerCase())) {
        throw { code: 'conflict', message: `Offline account ${value} already exists` };
      }
      const fakeUuid = `${fnv1a(new TextEncoder().encode(`OfflinePlayer:${value}`)).slice(0, 8)}-${fnv1a(new TextEncoder().encode(value)).slice(8, 12)}-3141-a216-${fnv1a(new TextEncoder().encode(`${value}x`)).slice(20, 32)}`;
      const rec: AccountRecord = { id: uid(), username: value, uuid: fakeUuid, kind: 'offline', skin_variant: null, active: accounts.length === 0, created_at: now() };
      accounts.push(rec);
      return { ...rec };
    },
    async remove_account(id: string) {
      await sleep(150);
      const idx = accounts.findIndex((a) => a.id === id);
      if (idx === -1) throw { code: 'not_found', message: 'Account not found' };
      accounts.splice(idx, 1);
      if (accounts.length > 0 && !accounts.some((a) => a.active)) accounts[0].active = true;
    },
    async set_active_account(id: string) {
      await sleep(90);
      if (!accounts.some((a) => a.id === id)) throw { code: 'not_found', message: 'Account not found' };
      for (const a of accounts) a.active = a.id === id;
    },
    async start_microsoft_login(method?: MicrosoftLoginMethod): Promise<MicrosoftLoginStart> {
      await sleep(220);
      if (!config.microsoft_client_configured) {
        throw {
          code: 'unsupported',
          message: 'Microsoft Client ID is not configured. Add your Azure client id in Settings \u2192 Integrations or set VERDANT_MS_CLIENT_ID.',
        };
      }
      const useBrowser = method === 'device' ? false : config.microsoft_browser_supported;
      if (method === 'browser' && !config.microsoft_browser_supported) {
        throw {
          code: 'unsupported',
          message:
            'The Nintendo Switch test client id supports only Device Code sign-in. Add your own Azure app registration in Settings \u2192 Integrations to use browser sign-in.',
        };
      }
      const flowId = uid();
      const job = makeJob('auth', 'Signing in to Microsoft');
      setJob(job, { progress: -1, message: 'Waiting for sign-in in your browser…' });
      later(() => {
        if (job.state !== 'running') return;
        const existing = accounts.find((a) => a.kind === 'microsoft' && a.username === 'VerdantAlex');
        if (existing) existing.active = true;
        for (const a of accounts) a.active = existing ? a.id === existing.id : a.active;
        finishJob(job, 'completed', 'Signed in as VerdantAlex');
        emit('auth://changed', accounts.map((a) => ({ ...a })));
      }, 3200);
      if (useBrowser) {
        const redirectUri = `http://localhost:${53682 + (parseInt(flowId.replace(/\D/g, '').slice(0, 4) || '0', 10) % 1000)}`;
        const challenge = 'demo-pkce-challenge-' + uid().replace(/-/g, '').padEnd(20, 'x').slice(0, 20);
        const state = uid().replace(/-/g, '');
        const authorizeUrl = `https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?client_id=${config.microsoft_client_id}&response_type=code&redirect_uri=${encodeURIComponent(redirectUri)}&response_mode=query&scope=${encodeURIComponent('XboxLive.signin offline_access')}&state=${state}&code_challenge=${challenge}&code_challenge_method=S256&prompt=select_account`;
        return {
          flow_id: flowId,
          method: 'browser',
          user_code: '',
          verification_uri: authorizeUrl,
          authorize_url: authorizeUrl,
          redirect_uri: redirectUri,
          opened: true,
          message: 'Finish signing in in your browser. Verdant is listening on 127.0.0.1 for the redirect.',
          expires_in: 600,
          job,
        };
      }
      const code = 'VERD-ANT7';
      return {
        flow_id: flowId,
        method: 'device',
        user_code: code,
        verification_uri: 'https://www.microsoft.com/link',
        authorize_url: null,
        redirect_uri: null,
        opened: null,
        message: 'To sign in, open the Microsoft page and enter the one-time code below.',
        expires_in: 900,
        job,
      };
    },
    async reopen_microsoft_login(flowId: string) {
      void flowId;
      await sleep(40);
      return jobs.some((j) => j.kind === 'auth' && j.state === 'running');
    },
    async cancel_microsoft_login(flowId: string) {
      void flowId;
      await sleep(30);
      const running = jobs.find((j) => j.kind === 'auth' && j.state === 'running');
      if (running) finishJob(running, 'cancelled', 'Sign-in cancelled');
    },
    async open_external_url(url: string) {
      await sleep(20);
      if (!/^https:\/\//i.test(url.trim())) {
        throw { code: 'invalid_input', message: 'only https links can be opened in the system browser' };
      }
      return true;
    },
    async set_discord_rpc(enabled: boolean, clientId: string) {
      await sleep(80);
      settings.discord_rpc_enabled = enabled;
      settings.discord_client_id = clientId.trim() || null;
    },
    async check_for_update(): Promise<UpdateInfo> {
      await sleep(40);
      return {
        current_version: '0.3.1',
        latest_version: '0.3.1',
        available: false,
        title: 'Verdant 0.3.1',
        notes: '',
        html_url: 'https://github.com/GetG8t/verdant/releases',
        published_at: null,
        asset_name: 'Verdant_0.3.1_x64-setup.exe',
        asset_url: 'https://github.com/GetG8t/verdant/releases/download/v0.3.1/Verdant_0.3.1_x64-setup.exe',
        asset_size: 4_700_000,
      };
    },
    async install_update() {
      await sleep(160);
    },
    async set_setting(key: string, value: unknown) {
      await sleep(80);
      if (key === 'theme') {
        const theme = String(value);
        if (!['dark', 'light', 'system'].includes(theme)) throw { code: 'invalid_input', message: 'theme must be dark, light or system' };
        settings.theme = theme as AppSettings['theme'];
      } else if (key === 'reduced_motion') {
        settings.reduced_motion = value === true || value === 'true';
      } else if (key === 'new_year_effects_enabled') {
        settings.new_year_effects_enabled = value === true || value === 'true';
      } else if (key === 'new_year_seen_year') {
        const parsed = Number(value);
        settings.new_year_seen_year = Number.isFinite(parsed) ? parsed : null;
      } else {
        throw { code: 'invalid_input', message: `unknown setting: ${key}` };
      }
    },
    async set_curseforge_key(key: string): Promise<IntegrationsConfig> {
      await sleep(120);
      const trimmed = key.trim();
      if (!trimmed) return this.clear_curseforge_key();
      if (trimmed.length < 8 || trimmed.length > 256 || !/^[\x21-\x7e]+$/.test(trimmed)) {
        throw {
          code: 'invalid_input',
          message: 'CurseForge API key looks malformed: expected a single line of 8-256 ASCII characters',
        };
      }
      curseforgeKeyLooksInvalid = /invalid/i.test(trimmed);
      config.curseforge_configured = true;
      config.curseforge_source = 'keyring';
      return { ...config };
    },
    async clear_curseforge_key(): Promise<IntegrationsConfig> {
      await sleep(80);
      curseforgeKeyLooksInvalid = false;
      config.curseforge_configured = false;
      config.curseforge_source = null;
      config.curseforge_base_url = null;
      return { ...config };
    },
    async test_curseforge(): Promise<IntegrationTestResult> {
      await sleep(260);
      if (!config.curseforge_configured) {
        return {
          ok: false,
          message: 'Add a CurseForge API key first. Keys are issued at console.curseforge.com.',
        };
      }
      if (curseforgeKeyLooksInvalid) {
        return {
          ok: false,
          message:
            'CurseForge rejected the API key (HTTP 401/403). Check that the key is still active in the CurseForge console and paste it again.',
        };
      }
      return {
        ok: true,
        message:
          config.curseforge_source === 'environment'
            ? 'CurseForge accepted the key from CURSEFORGE_API_KEY.'
            : 'CurseForge accepted the saved API key.',
      };
    },
    async set_microsoft_client_id(clientId: string): Promise<IntegrationsConfig> {
      await sleep(120);
      const trimmed = clientId.trim();
      if (!trimmed) return this.clear_microsoft_client_id();
      if (!isValidClientId(trimmed)) {
        throw {
          code: 'invalid_input',
          message:
            'Microsoft client id must be an Azure application (client) ID GUID such as 00000000-0000-0000-0000-000000000000, or the Nintendo Switch test id 00000000441cc96b (device code only)',
        };
      }
      config.microsoft_client_configured = true;
      config.microsoft_client_source = 'settings';
      config.microsoft_client_id = isSwitchClientId(trimmed) ? SWITCH_CLIENT_ID : trimmed;
      config.microsoft_browser_supported = !isSwitchClientId(trimmed);
      return { ...config };
    },
    async clear_microsoft_client_id(): Promise<IntegrationsConfig> {
      await sleep(80);
      config.microsoft_client_configured = false;
      config.microsoft_client_source = null;
      config.microsoft_client_id = null;
      config.microsoft_browser_supported = false;
      return { ...config };
    },
    async test_microsoft_client_id(): Promise<IntegrationTestResult> {
      await sleep(320);
      if (!config.microsoft_client_configured) {
        return { ok: false, message: 'Add your Azure application (client) ID first.' };
      }
      if (isSwitchClientId(config.microsoft_client_id)) {
        return {
          ok: true,
          message:
            'Microsoft accepted the Nintendo Switch test client id and issued a device sign-in code (valid for 15 minutes). This id supports Device Code sign-in only.',
        };
      }
      if ((config.microsoft_client_id ?? '').toLowerCase().startsWith('00000000-0000')) {
        return {
          ok: false,
          message:
            'Microsoft rejected this client id. In Azure check that the app registration supports personal Microsoft accounts and that Authentication \u2192 Advanced settings \u2192 "Allow public client flows" is enabled.',
        };
      }
      return {
        ok: true,
        message:
          'Microsoft accepted the client id and issued a device sign-in code (valid for 15 minutes).',
      };
    },
    async scan_launcher_imports() {
      await sleep(180);
      return { instances: [], skins: [] };
    },
    async import_external_instances(ids: string[]) {
      await sleep(180);
      return { imported: [], skipped: ids };
    },
    async import_external_skins(ids: string[]) {
      await sleep(180);
      return { imported: [], skipped: ids };
    },
    async list_custom_themes() {
      await sleep(60);
      return [];
    },
    async pick_and_import_theme_zip() {
      await sleep(120);
      return null;
    },
    async delete_custom_theme(_id: string) {
      await sleep(60);
    },
    async report_bug(input) {
      await sleep(280);
      return {
        delivered: true,
        channel: 'demo',
        message: 'Bug report prepared (demo mode, nothing was sent).',
        log_file: input.attach_log ? 'latest.log' : null,
        log_bytes: input.attach_log ? 1024 : null,
      };
    },
    async latest_log_info() {
      await sleep(60);
      return { name: 'latest.log', bytes: 1024 };
    },
    on(event, handler) {
      const set = listeners.get(event) ?? new Set<Handler>();
      set.add(handler);
      listeners.set(event, set);
      return () => set.delete(handler);
    },
    dispose() {
      disposed = true;
      for (const t of timers) clearTimeout(t);
      for (const i of intervals) clearInterval(i);
      timers.clear();
      intervals.clear();
      for (const set of listeners.values()) set.clear();
      queueMicro(() => undefined, 0);
    },
  };

  // Demo skin data URLs are generated lazily for the wardrobe? Not needed by the
  // UI; keep the helper referenced so bundlers keep tree-shaking deterministic.
  void bytesToDataUrl;
  void (async () => {
    // Pre-warm one generated PNG so the 3D preview renders instantly on first visit.
    for (const palette of Object.keys(SKIN_PALETTES)) {
      try {
        const png = await generateSkinPng(palette);
        if (png.length > 0) break;
      } catch {
        break;
      }
    }
  })();

  return bridge;
}

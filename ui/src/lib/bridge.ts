import { convertFileSrc } from '@tauri-apps/api/core';
import type {
  AccountRecord,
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
  JobEventPayload,
  JobSnapshot,
  Loader,
  LogLine,
  LogsPage,
  McVersionInfo,
  MicrosoftLoginMethod,
  MicrosoftLoginStart,
  ModrinthProject,
  ModrinthSearch,
  ModrinthVersion,
  PackResult,
  ScreenshotRecord,
  SearchCurseforgeArgs,
  SearchModrinthArgs,
  SkinRecord,
  SkinTag,
  SkinVariant,
  UpdateInfo,
  UpdateInstancePatch,
  ExternalImportScan,
  ExternalImportResult,
  ExternalSkinImportResult,
  CustomTheme,
  BugReportInput,
  BugReportResult,
  LatestLogInfo,
} from './types';

/**
 * Typed surface between the UI and the backend.
 * Implemented by the Tauri bridge (real IPC) and the in-memory mock bridge.
 */
export interface Bridge {
  readonly kind: 'tauri' | 'mock';
  bootstrap(): Promise<Bootstrap>;

  // ── Instances ────────────────────────────────────────────────
  list_instances(): Promise<InstanceRecord[]>;
  list_minecraft_versions(includeSnapshots: boolean): Promise<McVersionInfo[]>;
  list_loader_versions(loader: Loader, mcVersion: string): Promise<string[]>;
  create_instance(input: CreateInstanceInput): Promise<InstanceRecord>;
  update_instance(id: string, patch: UpdateInstancePatch): Promise<InstanceRecord>;
  delete_instance(id: string): Promise<void>;
  clone_instance(id: string): Promise<InstanceRecord>;
  export_instance(id: string, destPath: string): Promise<void>;
  import_instance(zipPath: string): Promise<InstanceRecord>;
  open_instance_folder(instanceId: string): Promise<void>;
  /** Native file picker for `.mrpack` / CurseForge pack archives. */
  pick_pack_file(): Promise<string | null>;
  pick_backup_file(): Promise<string | null>;
  pick_export_destination(suggestedName?: string | null): Promise<string | null>;
  /** Installs a local `.mrpack` / pack `.zip` as a brand-new instance. */
  install_pack_archive(path: string): Promise<JobSnapshot>;
  install_instance(id: string): Promise<JobSnapshot>;
  /** Re-verify every prepared file and re-download anything missing or corrupt. */
  repair_instance(id: string): Promise<JobSnapshot>;
  launch_instance(id: string, accountId: string): Promise<JobSnapshot>;
  check_instance_health?(id: string): Promise<HealthReport>;

  // ── Jobs ─────────────────────────────────────────────────────
  list_jobs(): Promise<JobSnapshot[]>;
  clear_finished_jobs(): Promise<string[]>;
  cancel_job(id: string): Promise<void>;
  /** Optional: richer job payload (manual download list for pack installs). */
  get_job_result?(id: string): Promise<PackResult | null>;

  // ── Content ──────────────────────────────────────────────────
  list_content(instanceId: string): Promise<ContentRecord[]>;
  set_content_enabled(id: string, enabled: boolean): Promise<ContentRecord>;
  remove_content(id: string): Promise<void>;
  switch_content_version(id: string, versionId: string): Promise<JobSnapshot>;
  update_content(id: string): Promise<JobSnapshot>;
  install_modrinth_project(instanceId: string, projectId: string, kind: string, versionId?: string | null): Promise<JobSnapshot>;
  install_curseforge_file?(instanceId: string, projectId: string, fileId: string): Promise<JobSnapshot>;
  install_local_content(instanceId: string, path: string, kind?: string | null): Promise<JobSnapshot>;
  install_pack_zip(instanceId: string, zipPath: string): Promise<JobSnapshot>;
  install_modrinth_modpack(projectId: string, versionId: string | null, title: string): Promise<JobSnapshot>;
  install_curseforge_modpack(modId: string, fileId: string | null, title: string): Promise<JobSnapshot>;
  detect_conflicts?(instanceId: string): Promise<ConflictReport[]>;

  // ── Providers ────────────────────────────────────────────────
  // ── Import from other launchers ─────────────────────────────
  scan_launcher_imports(): Promise<ExternalImportScan>;
  import_external_instances(ids: string[]): Promise<ExternalImportResult>;
  import_external_skins(ids: string[]): Promise<ExternalSkinImportResult>;

  // ── Themes ──────────────────────────────────────────────────
  list_custom_themes(): Promise<CustomTheme[]>;
  pick_and_import_theme_zip(): Promise<CustomTheme | null>;
  delete_custom_theme(id: string): Promise<void>;

  // ── Bug reports ─────────────────────────────────────────────
  report_bug(input: BugReportInput): Promise<BugReportResult>;
  latest_log_info(): Promise<LatestLogInfo | null>;

  search_modrinth(args: SearchModrinthArgs): Promise<ModrinthSearch>;
  get_modrinth_project(idOrSlug: string): Promise<ModrinthProject>;
  get_modrinth_versions(projectId: string, gameVersion?: string | null, loader?: string | null): Promise<ModrinthVersion[]>;
  get_modrinth_project_icons?(projectIds: string[]): Promise<Record<string, string>>;
  search_curseforge(args: SearchCurseforgeArgs): Promise<CfSearchResult>;
  get_curseforge_project(modId: string | number): Promise<CfMod>;
  get_curseforge_files(modId: string | number, gameVersion?: string | null, loader?: string | null): Promise<CfFile[]>;

  // ── Logs & crash reports ─────────────────────────────────────
  list_logs(instanceId: string, afterSeq: number): Promise<LogsPage>;
  list_crash_reports(instanceId: string): Promise<string[]>;
  read_crash_report(instanceId: string, name: string): Promise<string>;
  list_screenshots(instanceId?: string | null): Promise<ScreenshotRecord[]>;
  /** Local cached JPEG preview for a screenshot card. */
  screenshot_thumbnail?(instanceId: string, filename: string): Promise<string>;
  delete_screenshot(instanceId: string, filename: string): Promise<void>;
  /** Minimizes and lowers WebView2 memory while a game is running. */
  set_window_background_mode?(enabled: boolean): Promise<void>;

  // ── Skins ────────────────────────────────────────────────────
  get_skin_png(skinId: string): Promise<number[]>;
  import_skin(name: string, variant: SkinVariant, opts?: { png_base64?: string | null; path?: string | null }): Promise<SkinRecord>;
  delete_skin(id: string): Promise<void>;
  rename_skin(id: string, name: string): Promise<SkinRecord>;
  set_skin_variant(id: string, variant: SkinVariant): Promise<SkinRecord>;
  set_skin_tags(id: string, tags: SkinTag[]): Promise<SkinRecord>;
  reorder_skins(ids: string[]): Promise<void>;
  apply_skin(skinId: string, variant: SkinVariant, accountId?: string | null): Promise<JobSnapshot>;
  list_capes(accountId?: string | null): Promise<Cape[]>;
  get_cape_png(url: string): Promise<number[]>;
  set_cape(capeId: string | null, accountId?: string | null): Promise<JobSnapshot>;

  // ── Accounts ─────────────────────────────────────────────────
  add_offline_account(username: string): Promise<AccountRecord>;
  remove_account(id: string): Promise<void>;
  set_active_account(id: string): Promise<void>;
  /**
   * Defaults to browser PKCE for Entra and device code for the Switch test id.
   * Explicit `browser` requires an Entra client id.
   */
  start_microsoft_login(method?: MicrosoftLoginMethod): Promise<MicrosoftLoginStart>;
  /** Re-opens the authorize URL of an active browser sign-in in the system browser. */
  reopen_microsoft_login(flowId: string): Promise<boolean>;
  cancel_microsoft_login(flowId: string): Promise<void>;
  /** Opens an https link (Microsoft sign-in page, Azure portal) in the system browser. */
  open_external_url(url: string): Promise<boolean>;

  // ── Settings ─────────────────────────────────────────────────
  set_setting(key: string, value: unknown): Promise<void>;
  set_discord_rpc(enabled: boolean, clientId: string): Promise<void>;
  check_for_update(): Promise<UpdateInfo>;
  install_update(): Promise<void>;
  /** Save a CurseForge API key in the OS keyring and switch to it. */
  set_curseforge_key(key: string): Promise<IntegrationsConfig>;
  clear_curseforge_key(): Promise<IntegrationsConfig>;
  /** Uncached live check of the effective CurseForge key. */
  test_curseforge(): Promise<IntegrationTestResult>;
  /** Save an Azure application (client) id (public GUID, not a secret). */
  set_microsoft_client_id(clientId: string): Promise<IntegrationsConfig>;
  clear_microsoft_client_id(): Promise<IntegrationsConfig>;
  /** Requests a device code with the effective client id without signing in. */
  test_microsoft_client_id(): Promise<IntegrationTestResult>;

  // ── Events ───────────────────────────────────────────────────
  /** Subscribe to a backend event; returns an unsubscribe function. */
  on(event: BridgeEvent, handler: (payload: any) => void): () => void;
  /** Release all listeners/timers owned by the bridge. */
  dispose(): void;
}

export type BridgeEvent = 'job://progress' | 'log://line' | 'auth://changed' | 'instance://changed';

export type EventPayloads = {
  'job://progress': JobEventPayload | JobSnapshot;
  'log://line': LogLine;
  'auth://changed': AccountRecord[];
  'instance://changed': InstanceRecord[] | { kind?: string; id?: string } | null;
};

/** Normalise a job://progress payload (backend may send a bare snapshot or a wrapped one). */
export function unwrapJobEvent(payload: JobEventPayload | JobSnapshot): JobEventPayload {
  if (payload && typeof payload === 'object' && 'job' in payload && (payload as JobEventPayload).job) {
    return payload as JobEventPayload;
  }
  return { job: payload as JobSnapshot };
}

/** True when running inside the Tauri webview. */
export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/** Resolves a launcher-local screenshot path into a WebView-loadable URL. */
export function screenshotSrc(path: string): string {
  return isTauriRuntime() ? convertFileSrc(path) : path;
}

let bridgePromise: Promise<Bridge> | null = null;

/**
 * Resolve the active bridge. The mock implementation lives in its own module
 * and is only fetched when not running under Tauri.
 */
export function getBridge(): Promise<Bridge> {
  if (!bridgePromise) {
    bridgePromise = isTauriRuntime()
      ? import('./bridge.tauri').then((m) => m.createTauriBridge())
      : import('./bridge.mock').then((m) => m.createMockBridge());
  }
  return bridgePromise;
}

/** Test helper: drop the cached bridge instance. */
export function resetBridgeForTests(): void {
  if (bridgePromise) {
    void bridgePromise.then((b) => b.dispose()).catch(() => {});
  }
  bridgePromise = null;
}

/** Extract a readable message from errors produced by Tauri (string | {code,message} | Error). */
export function errorMessage(err: unknown, fallback = 'Something went wrong'): string {
  if (err == null) return fallback;
  if (typeof err === 'string') return err.trim() || fallback;
  if (err instanceof Error) return err.message || fallback;
  if (typeof err === 'object') {
    const anyErr = err as Record<string, unknown>;
    const msg = anyErr.message ?? anyErr.error ?? anyErr.msg;
    if (typeof msg === 'string' && msg.trim()) {
      const code = anyErr.code;
      if (typeof code === 'string' && code && !msg.toLowerCase().includes(code.toLowerCase())) {
        return `${msg} (${code})`;
      }
      return msg;
    }
    if (typeof anyErr.code === 'string') return anyErr.code;
    try {
      return JSON.stringify(err);
    } catch {
      return fallback;
    }
  }
  return String(err) || fallback;
}

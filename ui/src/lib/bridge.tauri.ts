import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { type Bridge, type BridgeEvent } from './bridge';
import type {
  AccountRecord,
  AppSettings,
  Bootstrap,
  Cape,
  CfFile,
  CfMod,
  CfSearchResult,
  CreateInstanceInput,
  InstanceRecord,
  IntegrationTestResult,
  IntegrationsConfig,
  JobSnapshot,
  LogsPage,
  MicrosoftLoginMethod,
  MicrosoftLoginStart,
  ModrinthProject,
  ModrinthSearch,
  ModrinthVersion,
  ScreenshotRecord,
  SearchCurseforgeArgs,
  SearchModrinthArgs,
  SkinRecord,
  SkinTag,
  SkinVariant,
  UpdateInfo,
  UpdateInstancePatch,
} from './types';

/**
 * Real Tauri IPC bridge. Command names and argument shapes follow the
 * backend contract exactly; payloads are sent through `invoke`.
 */
export function createTauriBridge(): Bridge {
  const listeners = new Map<BridgeEvent, Set<(payload: any) => void>>();
  const unlistens: Promise<() => void>[] = [];
  let disposed = false;

  const events: BridgeEvent[] = ['job://progress', 'log://line', 'auth://changed', 'instance://changed'];
  for (const name of events) {
    listeners.set(name, new Set());
    unlistens.push(
      listen(name, (event) => {
        const set = listeners.get(name);
        if (!set) return;
        for (const handler of set) {
          try {
            handler(event.payload);
          } catch (err) {
            console.error(`[bridge] listener for ${name} threw`, err);
          }
        }
      }).catch((err) => {
        console.warn(`[bridge] failed to listen for ${name}`, err);
        return () => {};
      }),
    );
  }

  const call = <T>(cmd: string, args?: Record<string, unknown>) =>
    invoke<T>(cmd, args).catch((err) => {
      throw err;
    });

  return {
    kind: 'tauri',
    bootstrap: () => call<Bootstrap>('bootstrap'),
  list_instances: () => call<InstanceRecord[]>('list_instances'),
    list_minecraft_versions: (includeSnapshots) => call('list_minecraft_versions', { include_snapshots: includeSnapshots }),
    list_loader_versions: (loader, mcVersion) => call('list_loader_versions', { loader, mc_version: mcVersion }),
    create_instance: (input: CreateInstanceInput) => call<InstanceRecord>('create_instance', { input }),
    update_instance: (id: string, patch: UpdateInstancePatch) => call<InstanceRecord>('update_instance', { id, patch }),
    delete_instance: (id: string) => call<void>('delete_instance', { id }),
    clone_instance: (id: string) => call<InstanceRecord>('clone_instance', { id }),
    export_instance: (id: string, destPath: string) => call<void>('export_instance', { id, dest_path: destPath }),
    import_instance: (zipPath: string) => call<InstanceRecord>('import_instance', { zip_path: zipPath }),
    open_instance_folder: (instanceId: string) => call<void>('open_instance_folder', { instance_id: instanceId }),
    pick_pack_file: () => call<string | null>('pick_pack_file'),
    pick_backup_file: () => call<string | null>('pick_backup_file'),
    pick_export_destination: (suggestedName?: string | null) =>
      call<string | null>('pick_export_destination', { suggested_name: suggestedName ?? null }),
    install_pack_archive: (path: string) => call<JobSnapshot>('install_pack_archive', { path }),
    install_instance: (id: string) => call<JobSnapshot>('install_instance', { id }),
    repair_instance: (id: string) => call<JobSnapshot>('repair_instance', { id }),
    launch_instance: (id: string, accountId: string) => call<JobSnapshot>('launch_instance', { id, account_id: accountId }),
    check_instance_health: (id: string) => call('check_instance_health', { id }),
    list_jobs: () => call<JobSnapshot[]>('list_jobs'),
    clear_finished_jobs: () => call('clear_finished_jobs'),
    cancel_job: (id: string) => call<void>('cancel_job', { id }),
    get_job_result: (id: string) => call('get_job_result', { id }),
    list_content: (instanceId: string) => call('list_content', { instance_id: instanceId }),
    set_content_enabled: (id: string, enabled: boolean) => call('set_content_enabled', { id, enabled }),
    remove_content: (id: string) => call<void>('remove_content', { id }),
    switch_content_version: (id: string, versionId: string) => call<JobSnapshot>('switch_content_version', { id, version_id: versionId }),
    update_content: (id: string) => call<JobSnapshot>('update_content', { id }),
    install_modrinth_project: (instanceId: string, projectId: string, kind: string, versionId?: string | null) =>
      call<JobSnapshot>('install_modrinth_project', { instance_id: instanceId, project_id: projectId, kind, version_id: versionId ?? null }),
    install_curseforge_file: (instanceId: string, projectId: string, fileId: string) =>
      call<JobSnapshot>('install_curseforge_file', { instance_id: instanceId, project_id: projectId, file_id: fileId }),
    install_local_content: (instanceId: string, path: string, kind?: string | null) =>
      call<JobSnapshot>('install_local_content', { instance_id: instanceId, path, kind: kind ?? null }),
    install_pack_zip: (instanceId: string, zipPath: string) => call<JobSnapshot>('install_pack_zip', { instance_id: instanceId, zip_path: zipPath }),
    install_modrinth_modpack: (projectId, versionId, title) => call('install_modrinth_modpack', { project_id: projectId, version_id: versionId, title }),
    install_curseforge_modpack: (modId, fileId, title) => call('install_curseforge_modpack', { mod_id: modId, file_id: fileId, title }),
    detect_conflicts: (instanceId: string) => call('detect_conflicts', { instance_id: instanceId }),
    search_modrinth: (args: SearchModrinthArgs) => call<ModrinthSearch>('search_modrinth', { ...args }),
    get_modrinth_project: (idOrSlug: string) => call<ModrinthProject>('get_modrinth_project', { id_or_slug: idOrSlug }),
    get_modrinth_versions: (projectId: string, gameVersion?: string | null, loader?: string | null) =>
      call<ModrinthVersion[]>('get_modrinth_versions', { project_id: projectId, game_version: gameVersion ?? null, loader: loader ?? null }),
    get_modrinth_project_icons: (projectIds: string[]) =>
      call<Record<string, string>>('get_modrinth_project_icons', { project_ids: projectIds }),
    search_curseforge: (args: SearchCurseforgeArgs) => call<CfSearchResult>('search_curseforge', { ...args }),
    get_curseforge_project: (modId: string | number) => call<CfMod>('get_curseforge_project', { mod_id: modId }),
    get_curseforge_files: (modId: string | number, gameVersion?: string | null, loader?: string | null) =>
      call<CfFile[]>('get_curseforge_files', { mod_id: modId, game_version: gameVersion ?? null, loader: loader ?? null }),
    list_logs: (instanceId: string, afterSeq: number) => call<LogsPage>('list_logs', { instance_id: instanceId, after_seq: afterSeq }),
    list_crash_reports: (instanceId: string) => call<string[]>('list_crash_reports', { instance_id: instanceId }),
    read_crash_report: (instanceId: string, name: string) => call<string>('read_crash_report', { instance_id: instanceId, name }),
    list_screenshots: (instanceId?: string | null) => call<ScreenshotRecord[]>('list_screenshots', { instance_id: instanceId ?? null }),
    screenshot_thumbnail: (instanceId: string, filename: string) => call<string>('screenshot_thumbnail', { instance_id: instanceId, filename }),
    delete_screenshot: (instanceId: string, filename: string) => call<void>('delete_screenshot', { instance_id: instanceId, filename }),
    set_window_background_mode: (enabled: boolean) => call<void>('set_window_background_mode', { enabled }),
    get_skin_png: (skinId: string) => call<number[]>('get_skin_png', { skin_id: skinId }),
    import_skin: (name: string, variant: SkinVariant, opts?: { png_base64?: string | null; path?: string | null }) =>
      call<SkinRecord>('import_skin', { name, variant, png_base64: opts?.png_base64 ?? null, path: opts?.path ?? null }),
    delete_skin: (id: string) => call<void>('delete_skin', { id }),
    rename_skin: (id: string, name: string) => call<SkinRecord>('rename_skin', { id, name }),
    set_skin_variant: (id: string, variant: SkinVariant) => call<SkinRecord>('set_skin_variant', { id, variant }),
    set_skin_tags: (id: string, tags: SkinTag[]) => call<SkinRecord>('set_skin_tags', { id, tags }),
    reorder_skins: (ids: string[]) => call<void>('reorder_skins', { ids }),
    apply_skin: (skinId: string, variant: SkinVariant, accountId?: string | null) =>
      call<JobSnapshot>('apply_skin', { skin_id: skinId, variant, account_id: accountId ?? null }),
    list_capes: (accountId?: string | null) => call<Cape[]>('list_capes', { account_id: accountId ?? null }),
    get_cape_png: (url: string) => call<number[]>('get_cape_png', { url }),
    set_cape: (capeId: string | null, accountId?: string | null) =>
      call<JobSnapshot>('set_cape', { cape_id: capeId, account_id: accountId ?? null }),
    add_offline_account: (username: string) => call<AccountRecord>('add_offline_account', { username }),
    remove_account: (id: string) => call<void>('remove_account', { id }),
    set_active_account: (id: string) => call<void>('set_active_account', { id }),
    start_microsoft_login: (method?: MicrosoftLoginMethod) => call<MicrosoftLoginStart>('start_microsoft_login', { method: method ?? null }),
    reopen_microsoft_login: (flowId: string) => call<boolean>('reopen_microsoft_login', { flow_id: flowId }),
    cancel_microsoft_login: (flowId: string) => call<void>('cancel_microsoft_login', { flow_id: flowId }),
    open_external_url: (url: string) => call<boolean>('open_external_url', { url }),
    set_setting: (key: string, value: unknown) => call<void>('set_setting', { key, value }),
    scan_launcher_imports: () => call('scan_launcher_imports'),
    import_external_instances: (ids: string[]) => call('import_external_instances', { ids }),
    import_external_skins: (ids: string[]) => call('import_external_skins', { ids }),
    list_custom_themes: () => call('list_custom_themes'),
    pick_and_import_theme_zip: () => call('pick_and_import_theme_zip'),
    delete_custom_theme: (id: string) => call<void>('delete_custom_theme', { id }),
    report_bug: (input) => call('report_bug', { input }),
    latest_log_info: () => call('latest_log_info'),
    set_discord_rpc: (enabled: boolean, clientId: string) =>
      call<void>('set_discord_rpc', { enabled, client_id: clientId }),
    check_for_update: () => call<UpdateInfo>('check_for_update'),
    install_update: () => call<void>('install_update'),
    set_curseforge_key: (key: string) => call<IntegrationsConfig>('set_curseforge_key', { key }),
    clear_curseforge_key: () => call<IntegrationsConfig>('clear_curseforge_key'),
    test_curseforge: () => call<IntegrationTestResult>('test_curseforge'),
    set_microsoft_client_id: (clientId: string) => call<IntegrationsConfig>('set_microsoft_client_id', { client_id: clientId }),
    clear_microsoft_client_id: () => call<IntegrationsConfig>('clear_microsoft_client_id'),
    test_microsoft_client_id: () => call<IntegrationTestResult>('test_microsoft_client_id'),
    on: (event, handler) => {
      const set = listeners.get(event);
      if (!set) return () => {};
      set.add(handler);
      return () => {
        set.delete(handler);
      };
    },
    dispose: () => {
      if (disposed) return;
      disposed = true;
      for (const set of listeners.values()) set.clear();
      for (const p of unlistens) {
        p.then((un) => {
          try {
            un();
          } catch {
            /* ignore */
          }
        });
      }
      unlistens.length = 0;
    },
  };
}

export type { AppSettings };

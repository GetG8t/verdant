/**
 * Shared data model for the Verdant frontend.
 *
 * Field names mirror the Rust `serde` structs (snake_case) so values coming
 * from the Tauri bridge can be used as-is.
 */

export type Theme = 'dark' | 'light' | 'system' | 'forest' | 'ocean' | 'ember' | 'orchid' | `custom:${string}`;

export type Loader = 'vanilla' | 'fabric' | 'quilt' | 'forge' | 'neoforge';
export const LOADERS: Loader[] = ['vanilla', 'fabric', 'quilt', 'forge', 'neoforge'];

export type Provider = 'modrinth' | 'curseforge' | 'local';
export type ContentKind = 'mod' | 'modpack' | 'resourcepack' | 'shader' | 'datapack' | 'world' | 'unknown';
/** Catalog kinds that can be browsed. */
export type BrowseKind = 'mod' | 'modpack' | 'resourcepack' | 'shader';

export type AccountKind = 'microsoft' | 'offline';
export type SkinVariant = 'classic' | 'slim';

export type JobState = 'pending' | 'running' | 'completed' | 'failed' | 'cancelled';

export interface InstanceRecord {
  id: string;
  name: string;
  icon: string | null;
  mc_version: string;
  loader: Loader;
  loader_version: string | null;
  java_path: string | null;
  min_memory_mb: number;
  max_memory_mb: number;
  jvm_args: string[];
  group_name: string | null;
  tags: string[];
  created_at: number;
  last_played_at: number | null;
  total_play_ms: number;
  notes: string | null;
}

export interface ContentRecord {
  id: string;
  instance_id: string;
  provider: Provider;
  project_id: string;
  version_id: string;
  name: string;
  filename: string;
  kind: ContentKind;
  enabled: boolean;
  installed_at: number;
  meta: unknown;
}

export interface AccountRecord {
  id: string;
  username: string;
  uuid: string;
  kind: AccountKind;
  skin_variant: string | null;
  active: boolean;
  created_at: number;
}

export interface SkinTag {
  name: string;
  color: string;
}

export interface SkinRecord {
  id: string;
  name: string;
  variant: SkinVariant;
  hash: string;
  filename: string;
  created_at: number;
  tags: SkinTag[];
}

export interface Cape {
  id: string;
  state?: string | null;
  url?: string | null;
  alias?: string | null;
}

export interface JobSnapshot {
  id: string;
  kind: string;
  label: string;
  state: JobState;
  /** -1 means indeterminate. */
  progress: number;
  message: string | null;
  current: number;
  total: number | null;
  created_at: number;
}

export interface AppSettings {
  theme: Theme;
  language?: string | null;
  reduced_motion: boolean;
  curseforge_base_url?: string | null;
  discord_rpc_enabled?: boolean;
  discord_client_id?: string | null;
  new_year_effects_enabled?: boolean;
  new_year_seen_year?: number | null;
}

export type CredentialSource = 'environment' | 'keyring' | 'settings' | 'bundled';

/** Integration state from the backend. Secrets are never sent to the UI. */
export interface IntegrationsConfig {
  curseforge_configured: boolean;
  /** `environment` (CURSEFORGE_API_KEY / CF_API_KEY), `keyring` (saved in Settings) or null. */
  curseforge_source: CredentialSource | null;
  curseforge_base_url: string | null;
  microsoft_client_configured: boolean;
  /** `environment` (VERDANT_MS_CLIENT_ID), `settings` (saved in Settings) or null. */
  microsoft_client_source: CredentialSource | null;
  /** Public OAuth identifier, safe to echo back so Settings can show it. */
  microsoft_client_id: string | null;
  /**
   * True for a modern Microsoft Entra app registration: browser sign-in
   * (authorization code + PKCE via 127.0.0.1 loopback) and device code are both
   * available. False for the Nintendo Switch test client id (device code only).
   */
  microsoft_browser_supported: boolean;
}

export interface IntegrationTestResult {
  ok: boolean;
  message: string;
}

export interface Bootstrap {
  instances: InstanceRecord[];
  accounts: AccountRecord[];
  skins: SkinRecord[];
  settings: AppSettings;
  jobs: JobSnapshot[];
  paths: { data_dir: string };
  config: IntegrationsConfig;
}

export interface LogLine {
  instance_id: string;
  seq: number;
  stream: string;
  level: string;
  logger: string;
  message: string;
}

export interface LogsPage {
  lines: LogLine[];
  next_seq: number;
  running: boolean;
}

export interface SearchHit {
  project_id: string;
  title: string;
  description: string;
  author: string;
  project_type: string;
  icon_url: string | null;
  downloads: number;
  follows: number;
  categories: string[];
  versions: string[];
}

export interface ModrinthSearch {
  hits: SearchHit[];
  total_hits: number;
}

export interface ModrinthDependency {
  version_id?: string | null;
  project_id?: string | null;
  dependency_type: string;
}

export interface ModrinthVersionFile {
  url: string;
  filename: string;
  primary?: boolean;
  size?: number;
}

export interface ModrinthVersion {
  id: string;
  project_id: string;
  name: string;
  version_number: string;
  version_type?: string;
  game_versions: string[];
  loaders: string[];
  dependencies?: ModrinthDependency[];
  files: ModrinthVersionFile[];
  date_published?: string | null;
  downloads?: number | null;
}

export interface ModrinthGalleryImage {
  url: string;
  featured?: boolean;
  title?: string | null;
  description?: string | null;
  ordering?: number | null;
}

export interface ModrinthProject {
  id: string;
  slug?: string;
  title: string;
  description: string;
  project_type?: string;
  icon_url: string | null;
  body?: string | null;
  gallery?: ModrinthGalleryImage[] | null;
  categories?: string[];
  additional_categories?: string[];
  game_versions?: string[];
  loaders?: string[];
  downloads?: number;
  followers?: number;
  client_side?: string | null;
  server_side?: string | null;
  [key: string]: unknown;
}

export interface CfLatestFile {
  gameVersion?: string;
  fileId?: number;
  modLoader?: string | null;
  filename?: string | null;
}

export interface CfScreenshot {
  title?: string | null;
  description?: string | null;
  thumbnailUrl?: string | null;
  url?: string | null;
}

export interface CfLogo {
  url?: string | null;
  thumbnailUrl?: string | null;
}

export interface CfMod {
  id: number | string;
  name: string;
  slug?: string;
  summary?: string;
  description?: string | null;
  screenshots?: CfScreenshot[] | null;
  classId?: number | null;
  downloadCount?: number | null;
  logo?: CfLogo | null;
  latestFilesIndexes?: CfLatestFile[];
  allowModDistribution?: boolean | null;
  allowModDistributionMissing?: boolean;
  gameVersionLatestFiles?: { gameVersion?: string; modLoader?: number | string | null; projectFileName?: string | null }[];
  [key: string]: unknown;
}

export interface CfPagination {
  index: number;
  pageSize?: number;
  page_size?: number;
  resultCount?: number;
  result_count?: number;
  totalCount?: number;
  total_count?: number;
}

export interface CfSearchResult {
  data: CfMod[];
  pagination?: CfPagination | null;
}

export interface CfFile {
  id: number | string;
  modId?: number | string;
  displayName: string;
  fileName: string;
  releaseType?: number | null;
  fileStatus?: number | null;
  hashes?: Record<string, string>;
  downloadUrl?: string | null;
  fileLength?: number | null;
  gameVersions?: string[];
  dependencies?: { modId: number | string; relationType: number }[];
  isAvailable?: boolean | null;
  [key: string]: unknown;
}

export type MicrosoftLoginMethod = 'browser' | 'device';

/** Result of starting a Microsoft sign-in flow (browser PKCE or device code). */
export interface MicrosoftLoginStart {
  flow_id: string;
  method: MicrosoftLoginMethod;
  /** One-time code for the device flow; empty for browser sign-in. */
  user_code: string;
  /** Verification page (device flow) or the authorize URL (browser flow). */
  verification_uri: string;
  authorize_url?: string | null;
  /** `http://localhost:<port>` loopback URI used by the browser flow. */
  redirect_uri?: string | null;
  /** Whether the system browser was launched automatically. */
  opened?: boolean | null;
  message: string;
  expires_in: number;
  job: JobSnapshot;
}

export interface HealthReport {
  ok: boolean;
  skipped: boolean;
  messages: string[];
}

export interface ConflictReport {
  filename: string;
  items: { id: string; name: string; filename: string; enabled: boolean }[];
  reason?: string | null;
}

export interface McVersionInfo {
  id: string;
  kind: string;
  release_time: string | null;
  latest: boolean;
}

export interface PackResult {
  data?: { instance_id: string; instance_name: string } | null;
  manual?: ManualDownloadItem[];
  warnings?: string[];
  installed?: number;
  [key: string]: unknown;
}

export interface ManualDownloadItem {
  name: string;
  url: string;
  message?: string | null;
  filename?: string | null;
  reason?: string | null;
  project_id?: string | number | null;
  file_id?: string | number | null;
}

export interface CreateInstanceInput {
  name: string;
  mc_version: string;
  loader: Loader;
  loader_version?: string | null;
  max_memory_mb?: number | null;
  icon?: string | null;
}

export interface ScreenshotRecord {
  instance_id: string;
  instance_name: string;
  filename: string;
  path: string;
  taken_at: number;
  size: number;
}

export interface UpdateInstancePatch {
  name?: string;
  max_memory_mb?: number;
  min_memory_mb?: number;
  jvm_args?: string[];
  java_path?: string | null;
  group_name?: string | null;
  tags?: string[];
  notes?: string | null;
  icon?: string | null;
  loader_version?: string | null;
}

export interface SearchModrinthArgs {
  query: string;
  kind: string;
  game_version?: string | null;
  loader?: string | null;
  /** relevance | downloads | newest | follows | updated */
  index?: string | null;
  offset: number;
  limit: number;
}

export interface SearchCurseforgeArgs {
  query: string;
  kind: string;
  game_version?: string | null;
  loader?: string | null;
  index: number;
  page_size: number;
  /** Optional sort field (1=featured, 2=popularity, 3=lastUpdated, 6=totalDownloads). */
  sort_field?: number | null;
}

export interface JobEventPayload {
  job: JobSnapshot;
  /** Present for pack installs: manual downloads + warnings returned with the job result. */
  manual?: ManualDownloadItem[];
  warnings?: string[];
  [key: string]: unknown;
}


export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  available: boolean;
  title: string;
  notes: string;
  html_url: string;
  published_at?: string | null;
  asset_name?: string | null;
  asset_url?: string | null;
  asset_size?: number | null;
}


export interface ExternalInstance {
  id: string;
  source: string;
  source_key: string;
  name: string;
  mc_version: string;
  loader: Loader;
  loader_version: string | null;
  path: string;
  mods: number;
  worlds: number;
  resource_packs: number;
  shader_packs: number;
  max_memory_mb: number | null;
}

export interface ExternalSkin {
  id: string;
  source: string;
  source_key: string;
  name: string;
  variant: SkinVariant;
  preview: string;
  path: string;
}

export interface ExternalImportScan {
  instances: ExternalInstance[];
  skins: ExternalSkin[];
}

export interface ExternalImportResult {
  imported: InstanceRecord[];
  skipped: string[];
}

export interface ExternalSkinImportResult {
  imported: SkinRecord[];
  skipped: string[];
}

export interface CustomTheme {
  id: string;
  name: string;
  author?: string | null;
  description?: string | null;
  base: 'dark' | 'light';
  colors: Record<string, string>;
  css: string;
  installed_at: number;
}

export interface BugReportInput {
  description: string;
  attach_log: boolean;
  include_system?: boolean;
  language?: string | null;
  app_version?: string | null;
}

export interface BugReportResult {
  delivered: boolean;
  channel: string;
  message: string;
  log_file?: string | null;
  log_bytes?: number | null;
  mailto_url?: string | null;
}

export interface LatestLogInfo {
  name: string;
  bytes: number;
}

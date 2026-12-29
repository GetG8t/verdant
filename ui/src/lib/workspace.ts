import { createContext, useContext, type Accessor } from 'solid-js';
import type { AccountRecord, AppSettings, InstanceRecord, IntegrationsConfig, JobSnapshot, PackResult, SkinRecord } from './types';

export interface Workspace {
  booted: Accessor<boolean>;
  bootError: Accessor<string | null>;
  instances: Accessor<InstanceRecord[]>;
  accounts: Accessor<AccountRecord[]>;
  skins: Accessor<SkinRecord[]>;
  jobs: Accessor<JobSnapshot[]>;
  installedPack: Accessor<NonNullable<PackResult['data']> | null>;
  dismissInstalledPack(): void;
  settings: Accessor<AppSettings>;
  paths: Accessor<{ data_dir: string }>;
  config: Accessor<IntegrationsConfig>;
  /** Reload the bootstrap snapshot from the backend. */
  reload(): Promise<void>;
  /** Reload only skins (cheaper after a wardrobe edit). */
  reloadSkins(): Promise<void>;
  /**
   * Register a job snapshot returned by a start command (apply skin, cape,
   * etc.) so the job tray polls it and the UI can react to its completion.
   * A terminal snapshot already known for this id is never downgraded.
   */
  trackJob(job: JobSnapshot): void;
  /** Apply integration state returned by the credential commands (no full reload). */
  applyConfig(next: IntegrationsConfig): void;
  /** Report a user-facing error toast and log to console in dev. */
  fail(title: string, err: unknown): void;
  ok(title: string, message?: string): void;
}

export const WorkspaceContext = createContext<Workspace>();

export function useWorkspace(): Workspace {
  const ctx = useContext(WorkspaceContext);
  if (!ctx) throw new Error('useWorkspace must be used inside App');
  return ctx;
}

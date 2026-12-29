import type { ConflictReport, InstanceRecord, JobSnapshot } from '../lib/types';

/** Status derived from live jobs that applies to one instance (by label/kind). */
export function instanceBusyJob(
  jobs: JobSnapshot[],
  instance: Pick<InstanceRecord, 'name' | 'id'>,
  kinds: string[] = ['install', 'content', 'launch'],
): JobSnapshot | null {
  const active = jobs.find((j) => (j.state === 'running' || j.state === 'pending') && kinds.includes(j.kind));
  if (!active) return null;
  // The backend labels jobs with the instance name ("Installing Smarty", "Launching Smarty").
  if (instance.name && active.label.toLowerCase().includes(instance.name.toLowerCase())) return active;
  return null;
}

export function isLaunchRunning(jobs: JobSnapshot[], instanceName: string): boolean {
  return jobs.some((j) => j.kind === 'launch' && (j.state === 'running' || j.state === 'pending') && j.label.toLowerCase().includes(instanceName.toLowerCase()));
}

/** Snippet before first differing character, used for conflict messages. */
export function conflictSummary(reports: ConflictReport[]): string[] {
  return reports.map((r) => {
    const files = r.items.map((i) => i.filename).join(', ');
    return r.reason ? `${r.reason}: ${files}` : `Possible conflict: ${files}`;
  });
}

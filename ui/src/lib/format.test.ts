import { describe, expect, it } from 'vitest';
import {
  activeAccount,
  canApplySkins,
  detectContentConflicts,
  formatCount,
  formatMemory,
  formatPlaytime,
  formatRelativeTime,
  isJobActive,
  isJobTerminal,
  parseJvmArgs,
  parseTags,
  progressPercent,
  sortInstances,
} from './format';
import type { AccountRecord, ContentRecord, InstanceRecord } from './types';

const instance = (over: Partial<InstanceRecord>): InstanceRecord => ({
  id: 'i1',
  name: 'Alpha',
  icon: null,
  mc_version: '1.21.1',
  loader: 'fabric',
  loader_version: '0.16.10',
  java_path: null,
  min_memory_mb: 512,
  max_memory_mb: 2048,
  jvm_args: [],
  group_name: null,
  tags: [],
  created_at: 1000,
  last_played_at: null,
  total_play_ms: 0,
  notes: null,
  ...over,
});

const content = (over: Partial<ContentRecord>): ContentRecord => ({
  id: 'c1',
  instance_id: 'i1',
  provider: 'modrinth',
  project_id: 'p1',
  version_id: 'v1',
  name: 'Mod',
  filename: 'mod.jar',
  kind: 'mod',
  enabled: true,
  installed_at: 0,
  meta: {},
  ...over,
});

describe('format helpers', () => {
  it('formats playtime and relative time', () => {
    expect(formatPlaytime(0)).toBe('0m');
    expect(formatPlaytime(90_000)).toBe('1m');
    expect(formatPlaytime(3_600_000 + 23 * 60_000)).toBe('1h 23m');
    expect(formatPlaytime(25 * 3_600_000)).toBe('25h');
    expect(formatRelativeTime(null)).toBe('Never');
    expect(formatRelativeTime(Date.now() - 2 * 3_600_000)).toMatch(/hour/);
  });

  it('formats counts and memory', () => {
    expect(formatCount(999)).toBe('999');
    expect(formatCount(12_345)).toMatch(/12\.3K/i);
    expect(formatMemory(2048)).toContain('2');
  });

  it('parses tags and JVM args while dropping empties', () => {
    expect(parseTags(' performance, coop ,,  ')).toEqual(['performance', 'coop']);
    expect(parseJvmArgs('-XX:+UseG1GC\n-XX:MaxGCPauseMillis=50  ')).toEqual(['-XX:+UseG1GC', '-XX:MaxGCPauseMillis=50']);
  });

  it('normalises job progress', () => {
    expect(progressPercent(-1)).toBeNull();
    expect(progressPercent(0.5)).toBe(50);
    expect(progressPercent(150)).toBe(100);
    expect(isJobActive({ state: 'running' })).toBe(true);
    expect(isJobActive({ state: 'completed' })).toBe(false);
    expect(isJobTerminal({ state: 'cancelled' })).toBe(true);
  });
});

describe('instance sorting', () => {
  it('sorts by last played, name and playtime without mutating input', () => {
    const a = instance({ id: 'a', name: 'Zeta', last_played_at: 100, total_play_ms: 500 });
    const b = instance({ id: 'b', name: 'Alpha', last_played_at: 300, total_play_ms: 100 });
    const c = instance({ id: 'c', name: 'Mid', last_played_at: null, total_play_ms: 900 });
    expect(sortInstances([a, b, c], 'lastPlayed').map((i) => i.id)).toEqual(['b', 'a', 'c']);
    expect(sortInstances([a, b, c], 'name').map((i) => i.id)).toEqual(['b', 'c', 'a']);
    expect(sortInstances([a, b, c], 'playtime').map((i) => i.id)).toEqual(['c', 'a', 'b']);
    expect([a, b, c].map((i) => i.id)).toEqual(['a', 'b', 'c']);
  });
});

describe('accounts', () => {
  const ms: AccountRecord = { id: 'm', username: 'Alex', uuid: 'u1', kind: 'microsoft', skin_variant: null, active: false, created_at: 0 };
  const off: AccountRecord = { id: 'o', username: 'Steve', uuid: 'u2', kind: 'offline', skin_variant: null, active: true, created_at: 0 };

  it('prefers the active account', () => {
    expect(activeAccount([ms, off])?.id).toBe('o');
    expect(activeAccount([])).toBeNull();
  });

  it('only allows Microsoft accounts to apply skins', () => {
    expect(canApplySkins([{ ...ms, active: true }]).ok).toBe(true);
    expect(canApplySkins([off]).ok).toBe(false);
    expect(canApplySkins([]).ok).toBe(false);
  });
});

describe('content conflict detection', () => {
  it('flags duplicate enabled versions of the same project', () => {
    const reports = detectContentConflicts([
      content({ id: 'a', project_id: 'p1', version_id: 'v1', filename: 'foo-1.jar' }),
      content({ id: 'b', project_id: 'p1', version_id: 'v2', filename: 'foo-2.jar' }),
    ]);
    expect(reports.length).toBeGreaterThan(0);
    expect(reports[0].message).toMatch(/conflict|version/i);
  });

  it('ignores a disabled duplicate and unrelated files', () => {
    const reports = detectContentConflicts([
      content({ id: 'a', project_id: 'p1', version_id: 'v1', filename: 'foo-1.jar' }),
      content({ id: 'b', project_id: 'p1', version_id: 'v2', filename: 'foo-2.jar', enabled: false }),
      content({ id: 'c', project_id: 'p2', version_id: 'v1', filename: 'bar.jar' }),
    ]);
    expect(reports).toEqual([]);
  });
});

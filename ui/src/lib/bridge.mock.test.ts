import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockBridge } from './bridge.mock';
import type { Bridge } from './bridge';
import type { JobSnapshot } from './types';

describe('mock bridge', () => {
  let bridge: Bridge;

  beforeEach(() => {
    vi.useFakeTimers();
    bridge = createMockBridge();
  });

  afterEach(() => {
    bridge.dispose();
    vi.useRealTimers();
  });

  async function advance(ms: number) {
    await vi.advanceTimersByTimeAsync(ms);
  }

  it('boots with demo instances, accounts and generated local skins', async () => {
    const p = bridge.bootstrap();
    await advance(100);
    const boot = await p;
    expect(boot.instances.length).toBeGreaterThanOrEqual(3);
    expect(boot.accounts.some((a) => a.kind === 'microsoft' && a.active)).toBe(true);
    expect(boot.accounts.some((a) => a.kind === 'offline')).toBe(true);
    expect(boot.skins.length).toBeGreaterThanOrEqual(3);
    expect(boot.skins.every((s) => s.hash.length === 64 && s.filename.endsWith('.png'))).toBe(true);
    expect(boot.config.curseforge_configured).toBe(true);
    expect(boot.config.curseforge_source).toBe('keyring');
    expect(boot.config.microsoft_client_configured).toBe(true);
    expect(boot.config.microsoft_client_source).toBe('settings');
    expect(boot.config.microsoft_browser_supported).toBe(true);
  });

  it('validates, tests and clears integration credentials', async () => {
    const bootP = bridge.bootstrap();
    await advance(100);
    expect((await bootP).config.microsoft_client_id).toMatch(/^[0-9a-f-]{36}$/);

    // CurseForge: malformed keys are rejected before any state changes.
    const shortP = bridge.set_curseforge_key('short');
    const shortCheck = expect(shortP).rejects.toMatchObject({ code: 'invalid_input' });
    await advance(150);
    await shortCheck;

    // A key that the demo backend considers rejected: saved, but the live test fails.
    const badKeyP = bridge.set_curseforge_key('demo-invalid-key-01');
    await advance(150);
    expect((await badKeyP).curseforge_source).toBe('keyring');
    const badTestP = bridge.test_curseforge();
    await advance(300);
    const badTest = await badTestP;
    expect(badTest.ok).toBe(false);
    expect(badTest.message).toContain('rejected the API key');

    const goodKeyP = bridge.set_curseforge_key('cf-good-key-0123456789');
    await advance(150);
    expect((await goodKeyP).curseforge_configured).toBe(true);
    const goodTestP = bridge.test_curseforge();
    await advance(300);
    const goodTest = await goodTestP;
    expect(goodTest.ok).toBe(true);
    expect(goodTest.message).toContain('accepted the saved API key');

    const clearedP = bridge.clear_curseforge_key();
    await advance(120);
    const cleared = await clearedP;
    expect(cleared.curseforge_configured).toBe(false);
    expect(cleared.curseforge_source).toBeNull();
    const noKeyTestP = bridge.test_curseforge();
    await advance(300);
    expect((await noKeyTestP).message).toContain('Add a CurseForge API key first');

    // Microsoft: the client id must be a GUID; the Azure-shaped zero GUID is rejected by the fake issuer.
    const badGuidP = bridge.set_microsoft_client_id('not-a-guid');
    const badGuidCheck = expect(badGuidP).rejects.toMatchObject({ code: 'invalid_input' });
    await advance(150);
    await badGuidCheck;

    const zeroP = bridge.set_microsoft_client_id('00000000-0000-0000-0000-000000000000');
    await advance(150);
    expect((await zeroP).microsoft_client_source).toBe('settings');
    const rejectedP = bridge.test_microsoft_client_id();
    await advance(350);
    const rejected = await rejectedP;
    expect(rejected.ok).toBe(false);
    expect(rejected.message).toContain('Allow public client flows');

    const validP = bridge.set_microsoft_client_id('4f1c2a7e-9b3d-4d61-8a2f-0c5e7b1d9a42');
    await advance(150);
    const valid = await validP;
    expect(valid.microsoft_client_id).toBe('4f1c2a7e-9b3d-4d61-8a2f-0c5e7b1d9a42');
    const acceptedP = bridge.test_microsoft_client_id();
    await advance(350);
    const accepted = await acceptedP;
    expect(accepted.ok).toBe(true);
    expect(accepted.message).toContain('accepted the client id');

    const clearedMsP = bridge.clear_microsoft_client_id();
    await advance(120);
    const clearedMs = await clearedMsP;
    expect(clearedMs.microsoft_client_configured).toBe(false);
    expect(clearedMs.microsoft_client_source).toBeNull();
    expect(clearedMs.microsoft_client_id).toBeNull();

    // Sign-in is refused with an actionable message until a client id is configured again.
    const loginP = bridge.start_microsoft_login();
    const loginCheck = expect(loginP).rejects.toMatchObject({ code: 'unsupported' });
    await advance(250);
    await loginCheck;
    const loginRejected = await loginP.catch((err) => err as { message: string });
    expect(loginRejected.message).toContain('Settings');
    expect(loginRejected.message).toContain('VERDANT_MS_CLIENT_ID');
  });

  it('creates, clones and deletes instances while keeping content isolated', async () => {
    const created = bridge.create_instance({ name: 'Test Pack', mc_version: '1.21.1', loader: 'fabric', loader_version: '0.16.10', max_memory_mb: 3072 });
    await advance(200);
    const inst = await created;
    expect(inst.name).toBe('Test Pack');
    expect(inst.max_memory_mb).toBe(3072);
    expect(inst.loader_version).toBe('0.16.10');

    const dup = bridge.create_instance({ name: 'Test Pack', mc_version: '1.21.1', loader: 'fabric', loader_version: '0.16.10' });
    const dupCheck = expect(dup).rejects.toMatchObject({ code: 'conflict' });
    await advance(200);
    await dupCheck;

    const noVersion = bridge.create_instance({ name: 'Bad', mc_version: '1.21.1', loader: 'fabric' });
    const noVersionCheck = expect(noVersion).rejects.toMatchObject({ code: 'invalid_input' });
    await advance(200);
    await noVersionCheck;

    const cloneP = bridge.clone_instance(inst.id);
    await advance(300);
    const clone = await cloneP;
    expect(clone.id).not.toBe(inst.id);
    expect(clone.name).toContain('(copy)');
    expect(clone.total_play_ms).toBe(0);

    const listP = bridge.list_instances();
    await advance(50);
    const list = await listP;
    expect(list.filter((i) => i.name.startsWith('Test Pack')).length).toBe(2);

    const delP = bridge.delete_instance(clone.id);
    await advance(200);
    await delP;
    const list2P = bridge.list_instances();
    await advance(50);
    expect((await list2P).some((i) => i.id === clone.id)).toBe(false);
  });

  it('installs a Modrinth project as a job and emits progress events', async () => {
    const listP = bridge.list_instances();
    await advance(50);
    const inst = (await listP).find((i) => i.name === 'Cozy Fabric')!;
    const events: JobSnapshot[] = [];
    bridge.on('job://progress', (job: JobSnapshot) => events.push(job));

    const jobP = bridge.install_modrinth_project(inst.id, 'gvQqBUqZ', 'mod');
    await advance(100);
    const job = await jobP;
    expect(job.state).toBe('running');
    await advance(2000);
    expect(events.some((e) => e.id === job.id && e.state === 'completed')).toBe(true);
    expect(events.some((e) => e.id === job.id && (e.progress ?? -1) > 0 && (e.progress ?? -1) < 1)).toBe(true);

    const contentP = bridge.list_content(inst.id);
    await advance(150);
    const items = await contentP;
    const lithium = items.find((c) => c.project_id === 'gvQqBUqZ');
    expect(lithium).toBeDefined();
    expect(lithium!.kind).toBe('mod');
    expect(items.filter((c) => c.project_id === 'gvQqBUqZ').length).toBe(1);
  });

  it('resolves required Modrinth dependencies alongside the root project', async () => {
    const listP = bridge.list_instances();
    await advance(50);
    const inst = (await listP).find((i) => i.name === 'Cozy Fabric')!;
    const jobP = bridge.install_modrinth_project(inst.id, 'YL57xq9U', 'mod', null);
    await advance(100);
    await jobP;
    await advance(2000);
    const contentP = bridge.list_content(inst.id);
    await advance(150);
    const items = await contentP;
    // Iris depends on Sodium (required) in the mock catalog.
    expect(items.some((c) => c.project_id === 'YL57xq9U')).toBe(true);
    expect(items.some((c) => c.project_id === 'AANobbMI')).toBe(true);
  });

  it('reports manual downloads for author-disallowed CurseForge files', async () => {
    const listP = bridge.list_instances();
    await advance(50);
    const inst = (await listP).find((i) => i.name === 'Skyblock Studio')!;
    const filesP = bridge.get_curseforge_files(272608, '1.21.1', 'forge');
    await advance(300);
    const file = (await filesP)[0];
    expect(file.downloadUrl).toBeNull();
    const jobP = bridge.install_curseforge_file!(inst.id, '272608', String(file.id));
    await advance(100);
    const job = await jobP;
    await advance(1100);
    const jobsP = bridge.list_jobs();
    await advance(50);
    const finished = (await jobsP).find((j) => j.id === job.id)!;
    expect(finished.state).toBe('completed');
    expect(finished.message).toContain('manual');
    const resultP = bridge.get_job_result!(job.id);
    await advance(50);
    const result = await resultP;
    expect(result?.manual?.length).toBe(1);
    expect(result?.manual?.[0].url).toContain('curseforge.com');
    expect(result?.manual?.[0].filename).toBeTruthy();
  });

  it('checks CurseForge configuration and search filters', async () => {
    const searchP = bridge.search_curseforge({ query: 'just enough', kind: 'mod', index: 0, page_size: 20 });
    await advance(350);
    const res = await searchP;
    expect(res.data.length).toBeGreaterThanOrEqual(1);
    expect(res.data[0].name).toMatch(/Just Enough Items/);
    // Filter by a Minecraft version only the pack supports.
    const packP = bridge.search_curseforge({ query: '', kind: 'modpack', game_version: '1.21.1', index: 0, page_size: 20 });
    await advance(350);
    const packs = await packP;
    expect(packs.data.every((m) => m.classId === 4471)).toBe(true);
  });

  it('imports valid PNG skins, rejects invalid ones, and gates applying by account type', async () => {
    const bootP = bridge.bootstrap();
    await advance(100);
    const boot = await bootP;
    const classicSkin = boot.skins[0];

    const png = (w: number, h: number) => {
      const bytes = new Uint8Array(24 + 16);
      bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
      const view = new DataView(bytes.buffer);
      view.setUint32(16, w);
      view.setUint32(20, h);
      let b64 = '';
      for (const b of bytes) b64 += String.fromCharCode(b);
      return btoa(b64);
    };

    const badP = bridge.import_skin('Square', 'classic', { png_base64: png(128, 128) });
    const badCheck = expect(badP).rejects.toMatchObject({ code: 'invalid_input' });
    await advance(300);
    await badCheck;

    const goodP = bridge.import_skin('Fresh', 'slim', { png_base64: png(64, 64) });
    await advance(300);
    const imported = await goodP;
    expect(imported.name).toBe('Fresh');
    expect(imported.variant).toBe('slim');
    expect(imported.hash).toHaveLength(64);

    // Make the offline account active: applying must be refused.
    const offP = bridge.set_active_account('acc-off');
    await advance(120);
    await offP;
    const applyOff = bridge.apply_skin(imported.id, 'slim');
    const applyOffCheck = expect(applyOff).rejects.toMatchObject({ code: 'unsupported' });
    await advance(100);
    await applyOffCheck;

    // Switch back to the Microsoft account: apply completes as a job.
    const msP = bridge.set_active_account('acc-ms');
    await advance(120);
    await msP;
    const applyP = bridge.apply_skin(classicSkin.id, 'classic');
    await advance(100);
    const job = await applyP;
    expect(job.kind).toBe('skin');
    await advance(1600);
    const jobsP = bridge.list_jobs();
    await advance(50);
    expect((await jobsP).find((j) => j.id === job.id)?.state).toBe('completed');
  });

  it('device-code login completes in the background and emits auth changes', async () => {
    const changed: number[] = [];
    bridge.on('auth://changed', (accounts: unknown[]) => changed.push(accounts.length));
    const loginP = bridge.start_microsoft_login('device');
    await advance(300);
    const login = await loginP;
    expect(login.method).toBe('device');
    expect(login.user_code).toBeTruthy();
    expect(login.verification_uri).toContain('microsoft.com');
    expect(login.authorize_url).toBeNull();
    await advance(3500);
    expect(changed.length).toBe(1);
  });

  it('browser PKCE login is the default for modern client ids and can be reopened', async () => {
    const changed: number[] = [];
    bridge.on('auth://changed', (accounts: unknown[]) => changed.push(accounts.length));
    // No method: modern client id defaults to the system-browser PKCE flow.
    const loginP = bridge.start_microsoft_login();
    await advance(300);
    const login = await loginP;
    expect(login.method).toBe('browser');
    expect(login.user_code).toBe('');
    expect(login.redirect_uri).toMatch(/^http:\/\/localhost:\d+$/);
    expect(login.opened).toBe(true);
    expect(login.expires_in).toBe(600);
    expect(login.authorize_url).toContain('login.microsoftonline.com');
    expect(login.authorize_url).toContain('response_type=code');
    expect(login.authorize_url).toContain('code_challenge_method=S256');
    const authorize = new URL(login.authorize_url!);
    expect(authorize.searchParams.get('client_id')).toBe('4f1c2a7e-9b3d-4d61-8a2f-0c5e7b1d9a42');
    expect(authorize.searchParams.get('code_challenge')).toBeTruthy();
    expect(authorize.searchParams.get('state')).toBeTruthy();
    expect(authorize.searchParams.get('redirect_uri')).toBe(login.redirect_uri);

    const reopenP = bridge.reopen_microsoft_login(login.flow_id);
    await advance(60);
    expect(await reopenP).toBe(true);

    await advance(3500);
    expect(changed.length).toBe(1);
    const reopenDoneP = bridge.reopen_microsoft_login(login.flow_id);
    await advance(60);
    expect(await reopenDoneP).toBe(false);
  });

  it('accepts the Nintendo Switch test client id as device-code only', async () => {
    // The public Switch test id is accepted…
    const switchP = bridge.set_microsoft_client_id('00000000441cc96b');
    await advance(150);
    const cfg = await switchP;
    expect(cfg.microsoft_client_configured).toBe(true);
    expect(cfg.microsoft_client_id).toBe('00000000441cc96b');
    expect(cfg.microsoft_browser_supported).toBe(false);

    // …the live test reports the legacy device-code flow…
    const testP = bridge.test_microsoft_client_id();
    await advance(350);
    const tested = await testP;
    expect(tested.ok).toBe(true);
    expect(tested.message).toContain('Nintendo Switch');
    expect(tested.message).toContain('Device Code sign-in only');

    // …browser sign-in is refused with guidance…
    const browserP = bridge.start_microsoft_login('browser');
    const browserCheck = expect(browserP).rejects.toMatchObject({ code: 'unsupported' });
    await advance(250);
    await browserCheck;
    const refused = await browserP.catch((err) => err as { message: string });
    expect(refused.message).toContain('Device Code sign-in');

    // …and the default method falls back to the one-time code.
    const loginP = bridge.start_microsoft_login();
    await advance(300);
    const login = await loginP;
    expect(login.method).toBe('device');
    expect(login.user_code).toBeTruthy();
    await advance(3500);

    // Switching back to an Azure GUID re-enables browser sign-in.
    const guidP = bridge.set_microsoft_client_id('4f1c2a7e-9b3d-4d61-8a2f-0c5e7b1d9a42');
    await advance(150);
    expect((await guidP).microsoft_browser_supported).toBe(true);
  });

  it('only opens https external links', async () => {
    const okP = bridge.open_external_url('https://www.microsoft.com/link');
    await advance(40);
    expect(await okP).toBe(true);
    const badP = bridge.open_external_url('file:///C:/Windows/System32/cmd.exe');
    const check = expect(badP).rejects.toMatchObject({ code: 'invalid_input' });
    await advance(40);
    await check;
  });

  it('saves skin tags and manual wardrobe order', async () => {
    const bootP = bridge.bootstrap();
    await advance(100);
    const boot = await bootP;
    const [first, second] = boot.skins;
    expect(Array.isArray(first.tags)).toBe(true);

    const tagsP = bridge.set_skin_tags(first.id, [
      { name: '  Winter  ', color: '#4fb4f6' },
      { name: 'winter', color: '#f26d6d' },
      { name: 'pvp', color: '#f7b04a' },
    ]);
    await advance(100);
    expect((await tagsP).tags).toEqual([
      { name: 'Winter', color: '#4fb4f6' },
      { name: 'pvp', color: '#f7b04a' },
    ]);

    const invalidP = bridge.set_skin_tags(first.id, [{ name: 'x'.repeat(25), color: '#1bd96a' }]);
    const invalidCheck = expect(invalidP).rejects.toMatchObject({ code: 'invalid_input' });
    await advance(100);
    await invalidCheck;

    const badColorP = bridge.set_skin_tags(first.id, [{ name: 'bad', color: '#000000' }]);
    const badColorCheck = expect(badColorP).rejects.toMatchObject({ code: 'invalid_input' });
    await advance(100);
    await badColorCheck;

    const order = boot.skins.map((skin) => skin.id).reverse();
    const reorderP = bridge.reorder_skins(order);
    await advance(100);
    await reorderP;
    const afterP = bridge.bootstrap();
    await advance(100);
    expect((await afterP).skins.map((skin) => skin.id)).toEqual(order);
    expect(second.id).toBe(order[order.length - 2]);
  });

  it('launches a fixture game, streams logs and updates playtime', async () => {
    const listP = bridge.list_instances();
    await advance(50);
    const inst = (await listP).find((i) => i.name === 'Skyblock Studio')!;
    const before = inst.total_play_ms;
    const lines: string[] = [];
    bridge.on('log://line', (line: { instance_id: string; level: string; message: string }) => {
      if (line.instance_id === inst.id) lines.push(`${line.level}:${line.message}`);
    });

    const jobP = bridge.launch_instance(inst.id, 'acc-ms');
    await advance(100);
    const job = await jobP;
    expect(job.kind).toBe('launch');

    // Mid-launch: running log lines arrive, logs report running=true.
    await advance(1600);
    const midLogsP = bridge.list_logs(inst.id, 0);
    await advance(80);
    const midLogs = await midLogsP;
    expect(midLogs.running).toBe(true);
    expect(midLogs.lines.some((l) => l.message.includes('Sound engine started'))).toBe(true);
    expect(lines.some((l) => l.includes('WARN'))).toBe(true);

    await advance(4000);
    const jobsP = bridge.list_jobs();
    await advance(50);
    const finished = (await jobsP).find((j) => j.id === job.id);
    expect(finished?.state).toBe('completed');
    expect(finished?.message).toContain('Game closed');

    const afterP = bridge.list_instances();
    await advance(50);
    const after = (await afterP).find((i) => i.id === inst.id)!;
    expect(after.total_play_ms).toBeGreaterThan(before);
    expect(after.last_played_at).not.toBeNull();
  });
});

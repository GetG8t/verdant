import { For, Show, createEffect, createMemo, createResource, createSignal, onCleanup, onMount, type Component } from 'solid-js';
import Icon from '../../components/Icon';
import PickerSelect from '../../components/PickerSelect';
import VersionPicker from '../../components/VersionPicker';
import { Badge, Button, EmptyState, Field, IconButton, Modal, ProgressBar, Skeleton, TextArea, TextInput, useContextMenu } from '../../components/ui';
import { useApp } from '../../lib/app';
import { AVATAR_PRESETS, instanceIconUrl, presetIconValue, randomPresetIcon } from '../../lib/avatars';
import { errorMessage } from '../../lib/bridge';
import { formatPlaytime, formatRelativeTime, loaderLabel, parseJvmArgs, parseTags, sortInstances, type LibrarySort } from '../../lib/format';
import { loaderAccent } from '../../lib/accents';
import { isLaunchRunning } from '../../lib/derive';
import { toast } from '../../lib/toast';
import { useWorkspace } from '../../lib/workspace';
import { LOADERS, type InstanceRecord, type Loader } from '../../lib/types';
import ImportLauncherModal from '../imports/ImportLauncherModal';
import { useI18n } from '../../lib/i18n';

const SORT_OPTIONS: { value: LibrarySort; label: string }[] = [
  { value: 'lastPlayed', label: 'Last played' },
  { value: 'name', label: 'Name (A–Z)' },
  { value: 'playtime', label: 'Most played' },
];

function gradientFor(name: string): string {
  const palettes = [
    ['#173d2b', '#1bd96a'],
    ['#2b2148', '#b48cf2'],
    ['#143145', '#4fb4f6'],
    ['#46301a', '#f7a64a'],
    ['#3e1e2c', '#f472b6'],
  ];
  let hash = 0;
  for (const c of name) hash = (hash * 31 + c.charCodeAt(0)) >>> 0;
  const [a, b] = palettes[hash % palettes.length];
  return `linear-gradient(135deg, ${a}, ${b}44)`;
}

const LibraryPage: Component = () => {
  const app = useApp();
  const ws = useWorkspace();
  const { t } = useI18n();
  const [importOpen, setImportOpen] = createSignal(false);
  const { openAt, menu: contextMenuView } = useContextMenu();

  const [query, setQuery] = createSignal('');
  const [sort, setSort] = createSignal<LibrarySort>('lastPlayed');
  const [group, setGroup] = createSignal<string>('__all__');

  const [createOpen, setCreateOpen] = createSignal(false);
  const [name, setName] = createSignal('');
  const [mcSelection, setMcVersion] = createSignal('');
  const [snapshots, setSnapshots] = createSignal(false);
  const [loader, setLoader] = createSignal<Loader>('fabric');
  const [loaderSelection, setLoaderVersion] = createSignal('');
  const [memory, setMemory] = createSignal(2048);
  const [createIcon, setCreateIcon] = createSignal(randomPresetIcon());
  const [creating, setCreating] = createSignal(false);
  const [formError, setFormError] = createSignal<string | null>(null);

  const [minecraftVersions, { refetch: retryMinecraft }] = createResource(
    () => createOpen() ? { snapshots: snapshots() } : false,
    (request) => app.bridge.list_minecraft_versions(request.snapshots),
  );
  const mcOptions = () => minecraftVersions.loading || minecraftVersions.error ? [] : minecraftVersions() ?? [];
  const mcVersion = createMemo(() => mcOptions().find((v) => v.id === mcSelection())?.id
    ?? mcOptions().find((v) => v.latest && v.kind === 'release')?.id ?? mcOptions()[0]?.id ?? '');
  const [loaderVersions, { refetch: retryLoaders }] = createResource(
    () => createOpen() && mcVersion() && loader() !== 'vanilla' ? { loader: loader(), mc: mcVersion() } : false,
    (request) => app.bridge.list_loader_versions(request.loader, request.mc),
  );
  const loaderOptions = () => loaderVersions.loading || loaderVersions.error ? [] : loaderVersions() ?? [];
  const loaderVersion = createMemo(() => loaderOptions().includes(loaderSelection()) ? loaderSelection() : loaderOptions()[0] ?? '');
  createEffect(() => {
    mcVersion();
    loader();
    setLoaderVersion('');
  });
  const canCreate = () => !!mcVersion() && (loader() === 'vanilla' || !!loaderVersion());

  const [editTarget, setEditTarget] = createSignal<InstanceRecord | null>(null);
  const [editName, setEditName] = createSignal('');
  const [editMemory, setEditMemory] = createSignal(2048);
  const [editJvm, setEditJvm] = createSignal('');
  const [editJava, setEditJava] = createSignal('');
  const [editGroup, setEditGroup] = createSignal('');
  const [editTags, setEditTags] = createSignal('');
  const [editNotes, setEditNotes] = createSignal('');
  const [editIcon, setEditIcon] = createSignal('');
  const [editLoaderVersion, setEditLoaderVersion] = createSignal('');
  const [editError, setEditError] = createSignal<string | null>(null);
  const [savingEdit, setSavingEdit] = createSignal(false);
  let iconInput: HTMLInputElement | undefined;
  const [editLoaderVersions, { refetch: retryEditLoaderVersions }] = createResource(
    () => {
      const target = editTarget();
      return target && target.loader !== 'vanilla' ? { loader: target.loader, mc: target.mc_version } : false;
    },
    (request) => app.bridge.list_loader_versions(request.loader, request.mc),
  );
  const editLoaderOptions = createMemo(() => {
    const list = editLoaderVersions.loading || editLoaderVersions.error ? [] : editLoaderVersions() ?? [];
    const current = editLoaderVersion();
    return (current && !list.includes(current) ? [current, ...list] : list).map((value) => ({ value, label: value }));
  });

  const [pathModal, setPathModal] = createSignal<{ mode: 'import' | 'export'; instance?: InstanceRecord } | null>(null);
  const [pathValue, setPathValue] = createSignal('');
  const [pathBusy, setPathBusy] = createSignal(false);
  const [pathError, setPathError] = createSignal<string | null>(null);

  const [deleteTarget, setDeleteTarget] = createSignal<InstanceRecord | null>(null);
  const [deleting, setDeleting] = createSignal(false);

  const groups = createMemo(() => {
    const set = new Set<string>();
    for (const inst of ws.instances()) if (inst.group_name) set.add(inst.group_name);
    return Array.from(set).sort((a, b) => a.localeCompare(b));
  });

  const filtered = createMemo(() => {
    const q = query().trim().toLowerCase();
    const g = group();
    let list = sortInstances(ws.instances(), sort());
    if (g !== '__all__') {
      list = list.filter((i) => (g === '__none__' ? !i.group_name : i.group_name === g));
    }
    if (q) {
      list = list.filter((i) => `${i.name} ${i.mc_version} ${i.loader} ${i.loader_version ?? ''} ${(i.tags ?? []).join(' ')}`.toLowerCase().includes(q));
    }
    return list;
  });

  const activeAccount = createMemo(() => ws.accounts().find((a) => a.active) ?? ws.accounts()[0] ?? null);

  function openCreate() {
    setName('');
    setMcVersion('');
    setSnapshots(false);
    setLoader('fabric');
    setMemory(2048);
    setCreateIcon(randomPresetIcon());
    setFormError(null);
    setCreateOpen(true);
  }

  onMount(() => {
    const handler = () => openCreate();
    window.addEventListener('verdant:new-instance', handler);
    onCleanup(() => window.removeEventListener('verdant:new-instance', handler));
  });

  async function submitCreate() {
    if (creating() || !canCreate()) return;
    setFormError(null);
    const trimmed = name().trim();
    if (!trimmed) return setFormError('Give your instance a name.');
    setCreating(true);
    try {
      const inst = await app.bridge.create_instance({
        name: trimmed,
        mc_version: mcVersion().trim(),
        loader: loader(),
        loader_version: loader() === 'vanilla' ? null : loaderVersion().trim(),
        max_memory_mb: memory(),
        icon: createIcon() || null,
      });
      await ws.reload();
      setCreateOpen(false);
      toast.success('Instance created', `${inst.name} is ready to install.`);
      // Kick off the install job so the new card turns into a playable instance.
      try {
        ws.trackJob(await app.bridge.install_instance(inst.id));
      } catch (err) {
        toast.warning('Created, but install could not start', errorMessage(err));
      }
    } catch (err) {
      setFormError(errorMessage(err));
    } finally {
      setCreating(false);
    }
  }

  async function play(inst: InstanceRecord) {
    const account = activeAccount();
    if (!account) {
      toast.warning('No account selected', 'Add an account in the Accounts tab first.');
      app.navigate('/accounts');
      return;
    }
    try {
      await app.bridge.launch_instance(inst.id, account.id);
      // Job events update the UI; no further action here.
    } catch (err) {
      toast.error('Could not start the game', errorMessage(err));
    }
  }

  async function install(inst: InstanceRecord) {
    try {
      await app.bridge.install_instance(inst.id);
    } catch (err) {
      toast.error('Could not prepare the instance', errorMessage(err));
    }
  }

  async function addPack() {
    try {
      const path = await app.bridge.pick_pack_file();
      if (!path) return;
      const job = await app.bridge.install_pack_archive(path);
      ws.trackJob(job);
    } catch (err) {
      toast.error('Could not add pack', errorMessage(err));
    }
  }

  async function clone(inst: InstanceRecord) {
    try {
      const copy = await app.bridge.clone_instance(inst.id);
      await ws.reload();
      toast.success('Instance cloned', `${copy.name} was created.`);
    } catch (err) {
      toast.error('Clone failed', errorMessage(err));
    }
  }

  async function confirmDelete() {
    const target = deleteTarget();
    if (!target) return;
    setDeleting(true);
    try {
      await app.bridge.delete_instance(target.id);
      await ws.reload();
      setDeleteTarget(null);
      toast.success('Instance deleted', target.name);
    } catch (err) {
      toast.error('Could not delete instance', errorMessage(err));
    } finally {
      setDeleting(false);
    }
  }

  function openEdit(inst: InstanceRecord) {
    setEditTarget(inst);
    setEditName(inst.name);
    setEditMemory(inst.max_memory_mb);
    setEditJvm((inst.jvm_args ?? []).join('\n'));
    setEditJava(inst.java_path ?? '');
    setEditGroup(inst.group_name ?? '');
    setEditTags((inst.tags ?? []).join(', '));
    setEditNotes(inst.notes ?? '');
    setEditIcon(inst.icon ?? '');
    setEditLoaderVersion(inst.loader_version ?? '');
    setEditError(null);
  }

  async function readIconFile(file: File) {
    if (file.size > 4 * 1024 * 1024) {
      toast.error('Image is too large', 'Choose an image up to 4 MB.');
      return;
    }
    const dataUrl = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result ?? ''));
      reader.onerror = () => reject(reader.error ?? new Error('Could not read image'));
      reader.readAsDataURL(file);
    });
    try {
      const img = new Image();
      img.src = dataUrl;
      await new Promise<void>((resolve, reject) => {
        img.onload = () => resolve();
        img.onerror = () => reject(new Error('Unsupported image'));
      });
      const size = 256;
      const canvas = document.createElement('canvas');
      canvas.width = size;
      canvas.height = size;
      const ctx = canvas.getContext('2d');
      if (ctx) {
        const scale = Math.max(size / img.width, size / img.height);
        const width = img.width * scale;
        const height = img.height * scale;
        ctx.drawImage(img, (size - width) / 2, (size - height) / 2, width, height);
        setEditIcon(canvas.toDataURL('image/png'));
        return;
      }
    } catch {
      /* fall back to the original file as a data URL */
    }
    setEditIcon(dataUrl);
  }

  async function saveEdit() {
    const target = editTarget();
    if (!target) return;
    if (!editName().trim()) return setEditError('Name cannot be empty.');
    setSavingEdit(true);
    setEditError(null);
    try {
      const nextLoaderVersion = target.loader === 'vanilla' ? null : editLoaderVersion().trim() || null;
      const loaderChanged = target.loader !== 'vanilla' && (target.loader_version ?? null) !== nextLoaderVersion;
      await app.bridge.update_instance(target.id, {
        name: editName().trim(),
        max_memory_mb: editMemory(),
        min_memory_mb: Math.min(512, editMemory()),
        jvm_args: parseJvmArgs(editJvm()),
        java_path: editJava().trim() || null,
        group_name: editGroup().trim() || null,
        tags: parseTags(editTags()),
        notes: editNotes().trim() || null,
        icon: editIcon().trim(),
        ...(target.loader !== 'vanilla' ? { loader_version: nextLoaderVersion } : {}),
      });
      await ws.reload();
      setEditTarget(null);
      if (loaderChanged) {
        ws.trackJob(await app.bridge.install_instance(target.id));
        toast.info('Loader version changed', 'Preparing the new loader files in the background.');
      } else {
        toast.success('Settings saved', target.name);
      }
    } catch (err) {
      setEditError(errorMessage(err));
    } finally {
      setSavingEdit(false);
    }
  }

  function openPath(mode: 'import' | 'export', inst?: InstanceRecord) {
    setPathModal({ mode, instance: inst });
    setPathValue(mode === 'import' ? '' : `${(inst?.name ?? 'instance').replace(/[^\w\-]+/g, '_')}.zip`);
    setPathError(null);
  }

  async function browsePath() {
    const modal = pathModal();
    if (!modal) return;
    try {
      const picked =
        modal.mode === 'import'
          ? await app.bridge.pick_backup_file()
          : await app.bridge.pick_export_destination(modal.instance?.name ?? 'instance');
      if (picked) {
        setPathValue(picked);
        setPathError(null);
      }
    } catch (err) {
      setPathError(errorMessage(err));
    }
  }

  async function submitPath() {
    const modal = pathModal();
    if (!modal) return;
    const value = pathValue().trim();
    if (!value) return setPathError('Enter a file path.');
    if (modal.mode === 'import') {
      if (!value.toLowerCase().endsWith('.zip')) return setPathError('An instance export is a .zip file.');
    } else if (!value.toLowerCase().endsWith('.zip')) {
      setPathError('Use a path ending in .zip.');
      return;
    }
    setPathBusy(true);
    setPathError(null);
    try {
      if (modal.mode === 'import') {
        const rec = await app.bridge.import_instance(value);
        await ws.reload();
        toast.success('Instance imported', rec.name);
      } else if (modal.instance) {
        await app.bridge.export_instance(modal.instance.id, value);
        toast.success('Export complete', value);
      }
      setPathModal(null);
    } catch (err) {
      setPathError(errorMessage(err));
    } finally {
      setPathBusy(false);
    }
  }

  async function openFolder(inst: InstanceRecord) {
    try {
      await app.bridge.open_instance_folder(inst.id);
    } catch (err) {
      toast.error('Could not open instance folder', errorMessage(err));
    }
  }

  function openMenu(e: MouseEvent, inst: InstanceRecord) {
    openAt(
      e,
      [
        { label: 'Play', icon: 'play', disabled: !activeAccount() || isLaunchRunning(ws.jobs(), inst.name), onSelect: () => void play(inst) },
        { label: 'Open instance', icon: 'cube', onSelect: () => app.navigate(`/instance/${inst.id}`) },
        { label: 'Open folder', icon: 'folder', onSelect: () => void openFolder(inst) },
        { label: 'Install / repair', icon: 'download', onSelect: () => void install(inst) },
        { label: 'Edit settings', icon: 'edit', onSelect: () => openEdit(inst) },
        { label: 'Clone', icon: 'copy', separatorBefore: true, onSelect: () => void clone(inst) },
        { label: 'Export…', icon: 'upload', onSelect: () => openPath('export', inst) },
        { label: 'Delete', icon: 'trash', danger: true, separatorBefore: true, onSelect: () => setDeleteTarget(inst) },
      ],
      `${inst.name} actions`,
    );
  }

  return (
    <div class="page library-page">
      <section class="library-toolbar" aria-label="Library controls">
        <TextInput
          icon="search"
          placeholder="Search instances, versions, tags…"
          aria-label="Search instances"
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          clearable
          onClear={() => setQuery('')}
          class="library-search"
        />
        <div class="library-toolbar-right">
          <PickerSelect
            ariaLabel="Sort instances"
            value={sort()}
            onChange={(value) => setSort(value as LibrarySort)}
            options={SORT_OPTIONS}
          />
          <Button icon="download" onClick={() => setImportOpen(true)} title={t('import.fromLauncher')}>
            {t('library.importToolbar')}
          </Button>
          <Button icon="upload" onClick={() => openPath('import')} title="Restore an instance exported by Verdant">
            Import instance
          </Button>
          <Button icon="package" onClick={() => void addPack()} title="Install a .mrpack or CurseForge pack .zip as a new instance">
            Add pack
          </Button>
          <Button variant="primary" icon="plus" onClick={openCreate}>
            New instance
          </Button>
        </div>
      </section>

      <Show when={groups().length > 0 || group() !== '__all__'}>
        <div class="chip-row" role="group" aria-label="Filter by group">
          <button type="button" class={`chip ${group() === '__all__' ? 'is-active' : ''}`} onClick={() => setGroup('__all__')}>
            All <span>{ws.instances().length}</span>
          </button>
          <For each={groups()}>
            {(g) => (
              <button type="button" class={`chip ${group() === g ? 'is-active' : ''}`} onClick={() => setGroup(g)}>
                <Icon name="tag" size={13} /> {g}
              </button>
            )}
          </For>
          <button type="button" class={`chip ${group() === '__none__' ? 'is-active' : ''}`} onClick={() => setGroup('__none__')}>
            Ungrouped
          </button>
        </div>
      </Show>

      <Show when={!ws.booted()}>
        <div class="card-grid">
          <For each={[0, 1, 2]}>
            {() => (
              <div class="instance-card is-skeleton">
                <Skeleton height="64px" width="64px" radius="16px" />
                <div class="skeleton-lines">
                  <Skeleton height="18px" width="55%" />
                  <Skeleton height="12px" width="35%" />
                  <Skeleton height="28px" width="100%" radius="10px" />
                </div>
              </div>
            )}
          </For>
        </div>
      </Show>

      <Show when={ws.booted() && ws.instances().length === 0}>
        <EmptyState
          icon="cube"
          title="Your library is empty"
          description="Create a fresh instance, import an instance backup, or pull a modpack into an instance."
          action={
            <div class="empty-actions">
              <Button variant="primary" icon="plus" onClick={openCreate}>
                Create an instance
              </Button>
              <Button icon="upload" onClick={() => openPath('import')}>
                Import backup
              </Button>
              <Button icon="package" onClick={() => void addPack()}>
                Add pack
              </Button>
              <Button variant="ghost" icon="compass" onClick={() => app.navigate('/browse')}>
                Browse content
              </Button>
            </div>
          }
        />
      </Show>

      <Show when={ws.booted() && ws.instances().length > 0 && filtered().length === 0}>
        <EmptyState
          icon="search"
          title="No instances match"
          description="Try a different search term or clear the active group filter."
          action={
            <Button
              icon="refresh"
              onClick={() => {
                setQuery('');
                setGroup('__all__');
              }}
            >
              Clear filters
            </Button>
          }
        />
      </Show>

      <Show when={ws.booted() && filtered().length > 0}>
        <div class="card-grid" role="list" aria-label="Instances">
          <For each={filtered()}>
            {(inst) => {
              const launchJob = () => (isLaunchRunning(ws.jobs(), inst.name) ? ws.jobs().find((j) => j.kind === 'launch' && (j.state === 'running' || j.state === 'pending')) : null);
              const installJob = () =>
                ws.jobs().find(
                  (j) => j.kind === 'install' && (j.state === 'running' || j.state === 'pending') && j.label.toLowerCase().includes(inst.name.toLowerCase()),
                ) ?? null;
              const launching = () => launchJob() !== null;
              const busy = () => installJob() !== null;
              return (
                <article class="instance-card" role="listitem" style={{ '--card-accent': loaderAccent(inst.loader) }}>
                  <button type="button" class="instance-main" onClick={() => app.navigate(`/instance/${inst.id}`)} aria-label={`Open ${inst.name}`}>
                    <span class="instance-icon" style={instanceIconUrl(inst.icon) ? undefined : { background: gradientFor(inst.name) }} aria-hidden="true">
                      <Show when={instanceIconUrl(inst.icon)} fallback={inst.name.trim().slice(0, 2).toUpperCase()}>
                        <img src={instanceIconUrl(inst.icon)!} alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" />
                      </Show>
                    </span>
                    <span class="instance-info">
                      <span class="instance-name-row">
                        <strong class="instance-name" data-no-translate="true">{inst.name}</strong>
                        <Show when={inst.group_name}>
                          <span class="group-tag">
                            <Icon name="tag" size={11} /> {inst.group_name}
                          </span>
                        </Show>
                      </span>
                      <span class="instance-meta">
                        <Badge tone="neutral" class="loader-badge">
                          <span class="loader-dot" style={{ background: loaderAccent(inst.loader) }} />
                          {inst.loader === 'neoforge' ? 'NeoForge' : inst.loader === 'vanilla' ? 'Vanilla' : inst.loader[0].toUpperCase() + inst.loader.slice(1)}
                        </Badge>
                        <Badge tone="neutral">MC {inst.mc_version}</Badge>
                        <Show when={inst.loader_version && inst.loader !== 'vanilla'}>
                          <span class="meta-dim">{inst.loader_version}</span>
                        </Show>
                      </span>
                      <span class="instance-stats">
                        <span>
                          <Icon name="clock" size={13} /> {inst.total_play_ms > 0 ? formatPlaytime(inst.total_play_ms) : 'Never played'}
                        </span>
                        <span class="meta-dim">{inst.last_played_at ? formatRelativeTime(inst.last_played_at) : 'New instance'}</span>
                        <span class="meta-dim">{inst.max_memory_mb} MB</span>
                      </span>
                    </span>
                  </button>

                  <div class="instance-actions">
                    <Show when={launching()}>
                      <div class="instance-busy" role="status">
                        <ProgressBar value={launchJob()?.progress ?? -1} label="Game running" indeterminate={(launchJob()?.progress ?? -1) < 0} />
                        <span>{launchJob()?.message ?? 'Game running'}</span>
                      </div>
                    </Show>
                    <Show when={!launching() && busy()}>
                      <div class="instance-busy" role="status">
                        <ProgressBar value={installJob()?.progress ?? -1} label="Installing" indeterminate={(installJob()?.progress ?? -1) < 0} />
                        <span>{installJob()?.message ?? 'Preparing files…'}</span>
                      </div>
                    </Show>
                    <div class="instance-action-row">
                      <Show when={!launching()}>
                        <Button
                          variant="primary"
                          icon={busy() ? 'download' : 'play'}
                          size="md"
                          onClick={() => (busy() ? void install(inst) : void play(inst))}
                          title={!activeAccount() ? 'Add an account to play' : busy() ? 'Re-run installation' : 'Launch this instance'}
                        >
                          {busy() ? 'Installing…' : 'Play'}
                        </Button>
                      </Show>
                      <Show when={launching()}>
                        <Button variant="secondary" icon="refresh" disabled>
                          Running
                        </Button>
                      </Show>
                      <IconButton icon="edit" label={`Edit ${inst.name}`} onClick={() => openEdit(inst)} />
                      <IconButton icon="more" label={`More actions for ${inst.name}`} aria-haspopup="menu" onClick={(e) => openMenu(e, inst)} />
                    </div>
                  </div>
                </article>
              );
            }}
          </For>
        </div>
      </Show>

      {contextMenuView()}

      {/* Create instance dialog */}
      <Modal
        open={createOpen()}
        title="New instance"
        size="md"
        onClose={() => !creating() && setCreateOpen(false)}
        dismissable={!creating()}
        footer={
          <>
            <Button variant="ghost" onClick={() => setCreateOpen(false)} disabled={creating()}>
              Cancel
            </Button>
            <Button variant="primary" icon="plus" loading={creating()} disabled={!canCreate()} onClick={() => void submitCreate()}>
              Create & install
            </Button>
          </>
        }
      >
        <div class="form-grid">
          <Field label="Name" forId="new-instance-name" error={formError()}>
            <TextInput
              id="new-instance-name"
              data-autofocus
              placeholder="e.g. Cozy Fabric"
              value={name()}
              maxlength={60}
              onInput={(e) => setName(e.currentTarget.value)}
              onKeyDown={(e) => e.key === 'Enter' && void submitCreate()}
            />
          </Field>
          <div class="form-grid-two">
            <Field label="Minecraft version" forId="new-instance-mc">
              <VersionPicker id="new-instance-mc" value={mcVersion()} onChange={setMcVersion}
                options={mcOptions().map((v) => ({ value: v.id, label: v.id + (v.kind === 'snapshot' ? ' · Snapshot' : v.latest ? ' · Latest release' : '') }))}
                loading={minecraftVersions.loading} error={minecraftVersions.error ? errorMessage(minecraftVersions.error) : undefined}
                onRetry={() => void retryMinecraft()} empty="No Minecraft versions found." />
              <label class="version-picker-status"><input type="checkbox" checked={snapshots()} onChange={(event) => setSnapshots(event.currentTarget.checked)} /> Show snapshots</label>
            </Field>
            <Field label="Mod loader" forId="new-instance-loader">
              <VersionPicker
                id="new-instance-loader"
                value={loader()}
                valueLabel={loaderLabel(loader())}
                onChange={(value) => setLoader(value as Loader)}
                options={LOADERS.map((l) => ({ value: l, label: loaderLabel(l) }))}
                loading={false}
                onRetry={() => {}}
                empty="No loaders."
              />
            </Field>
          </div>
          <Show when={loader() !== 'vanilla'}>
            <Field label={`${loaderLabel(loader())} version`} forId="new-instance-loader-version">
              <VersionPicker id="new-instance-loader-version" value={loaderVersion()} onChange={setLoaderVersion}
                options={loaderOptions().map((v) => ({ value: v, label: v }))}
                loading={!mcVersion() || loaderVersions.loading} error={loaderVersions.error ? errorMessage(loaderVersions.error) : undefined}
                onRetry={() => void retryLoaders()} empty="No compatible loader versions. Try another loader or Minecraft version." />
            </Field>
          </Show>
          <Field label="Instance avatar" forId="new-instance-avatar" hint="Pick a preset — you can upload your own picture later in Edit.">
            <div id="new-instance-avatar" class="avatar-picker" role="radiogroup" aria-label="Instance avatar">
              <For each={AVATAR_PRESETS}>
                {(preset) => (
                  <button
                    type="button"
                    role="radio"
                    aria-checked={createIcon() === presetIconValue(preset.id)}
                    aria-label={preset.label}
                    title={preset.label}
                    class={`avatar-choice ${createIcon() === presetIconValue(preset.id) ? 'is-selected' : ''}`}
                    onClick={() => setCreateIcon(presetIconValue(preset.id))}
                  >
                    <img src={preset.url} alt="" />
                  </button>
                )}
              </For>
            </div>
          </Field>
          <Field label={`Memory: ${memory()} MB`} forId="new-instance-memory" hint="Minimum 512 MB; 2–4 GB is plenty for most packs.">
            <input
              id="new-instance-memory"
              class="range"
              type="range"
              min="512"
              max="16384"
              step="256"
              value={memory()}
              onInput={(e) => setMemory(Number(e.currentTarget.value))}
            />
          </Field>
        </div>
      </Modal>

      {/* Edit instance dialog */}
      <Modal
        open={editTarget() !== null}
        title={`Settings · ${editTarget()?.name ?? ''}`}
        size="lg"
        onClose={() => !savingEdit() && setEditTarget(null)}
        dismissable={!savingEdit()}
        footer={
          <>
            <Button variant="ghost" onClick={() => setEditTarget(null)} disabled={savingEdit()}>
              Cancel
            </Button>
            <Button variant="primary" icon="check" loading={savingEdit()} onClick={() => void saveEdit()}>
              Save changes
            </Button>
          </>
        }
      >
        <Show when={editError()}>
          <div class="form-error" role="alert">
            <Icon name="warn" size={15} /> {editError()}
          </div>
        </Show>
        <div class="form-grid">
          <div class="form-grid-two">
            <Field label="Name" forId="edit-instance-name">
              <TextInput id="edit-instance-name" data-autofocus value={editName()} onInput={(e) => setEditName(e.currentTarget.value)} />
            </Field>
            <Field label="Group" forId="edit-instance-group" hint="Used for filter chips in the library.">
              <TextInput id="edit-instance-group" value={editGroup()} placeholder="e.g. Friends" onInput={(e) => setEditGroup(e.currentTarget.value)} />
            </Field>
          </div>
          <Show when={editTarget() && editTarget()!.loader !== 'vanilla'}>
            <Field label={`${loaderLabel(editTarget()!.loader)} version`} forId="edit-instance-loader-version" hint="Changing this starts an install job to fetch the matching loader files.">
              <VersionPicker
                id="edit-instance-loader-version"
                value={editLoaderVersion()}
                onChange={setEditLoaderVersion}
                options={editLoaderOptions()}
                loading={editLoaderVersions.loading}
                error={editLoaderVersions.error ? errorMessage(editLoaderVersions.error) : undefined}
                onRetry={() => void retryEditLoaderVersions()}
                empty="No compatible loader versions."
              />
            </Field>
          </Show>
          <Field label="Instance avatar" forId="edit-instance-icon" hint="Pick a preset, upload an image or paste an image URL. Leave empty to use the instance initials.">
            <div class="icon-edit-row">
              <span class="instance-icon icon-edit-preview" style={instanceIconUrl(editIcon()) ? undefined : { background: gradientFor(editName() || 'Instance') }} aria-hidden="true">
                <Show when={instanceIconUrl(editIcon())} fallback={(editName().trim() || 'IN').slice(0, 2).toUpperCase()}>
                  <img src={instanceIconUrl(editIcon())!} alt="" />
                </Show>
              </span>
              <TextInput
                id="edit-instance-icon"
                value={editIcon().startsWith('data:') || editIcon().startsWith('preset:') ? '' : editIcon()}
                placeholder="https://… or upload an image"
                onInput={(e) => setEditIcon(e.currentTarget.value)}
              />
              <input
                ref={iconInput}
                type="file"
                accept="image/png,image/jpeg,image/webp,image/gif"
                class="visually-hidden"
                aria-label="Choose an avatar image"
                onChange={(e) => {
                  const file = e.currentTarget.files?.[0];
                  if (file) void readIconFile(file);
                  e.currentTarget.value = '';
                }}
              />
              <Button size="sm" icon="upload" onClick={() => iconInput?.click()}>Upload</Button>
              <Show when={editIcon()}>
                <IconButton icon="close" label="Remove avatar" size={14} onClick={() => setEditIcon('')} />
              </Show>
            </div>
            <div class="avatar-picker" role="radiogroup" aria-label="Avatar presets">
              <For each={AVATAR_PRESETS}>
                {(preset) => (
                  <button
                    type="button"
                    role="radio"
                    aria-checked={editIcon() === presetIconValue(preset.id)}
                    aria-label={preset.label}
                    title={preset.label}
                    class={`avatar-choice ${editIcon() === presetIconValue(preset.id) ? 'is-selected' : ''}`}
                    onClick={() => setEditIcon(presetIconValue(preset.id))}
                  >
                    <img src={preset.url} alt="" />
                  </button>
                )}
              </For>
            </div>
            <Show when={editIcon().startsWith('data:')}>
              <span class="meta-dim">Uploaded image selected — save the changes to apply it.</span>
            </Show>
          </Field>
          <div class="form-grid-two">
            <Field label={`Maximum memory: ${editMemory()} MB`} forId="edit-instance-memory">
              <input id="edit-instance-memory" class="range" type="range" min="512" max="32768" step="256" value={editMemory()} onInput={(e) => setEditMemory(Number(e.currentTarget.value))} />
            </Field>
            <Field label="Tags" forId="edit-instance-tags" hint="Comma separated, up to 16 tags.">
              <TextInput id="edit-instance-tags" value={editTags()} placeholder="performance, coop" onInput={(e) => setEditTags(e.currentTarget.value)} />
            </Field>
          </div>
          <div class="form-grid-two">
            <Field label="Java executable (optional)" forId="edit-instance-java" hint="Leave empty to auto-select Temurin for the required Java version.">
              <TextInput id="edit-instance-java" value={editJava()} placeholder="C:\\Program Files\\Eclipse Adoptium\\…\\java.exe" onInput={(e) => setEditJava(e.currentTarget.value)} />
            </Field>
            <Field label="JVM arguments" forId="edit-instance-jvm" hint="One or more per line. -Xms/-Xmx are managed by the memory slider.">
              <TextArea id="edit-instance-jvm" rows={2} value={editJvm()} placeholder="-XX:+UseG1GC" onInput={(e) => setEditJvm(e.currentTarget.value)} />
            </Field>
          </div>
          <Field label="Notes" forId="edit-instance-notes">
            <TextArea id="edit-instance-notes" rows={3} value={editNotes()} placeholder="What is this instance for?" onInput={(e) => setEditNotes(e.currentTarget.value)} />
          </Field>
        </div>
      </Modal>

      {/* Import / export dialog */}
      <Modal
        open={pathModal() !== null}
        title={pathModal()?.mode === 'import' ? 'Import instance backup' : `Export ${pathModal()?.instance?.name ?? ''}`}
        size="md"
        onClose={() => !pathBusy() && setPathModal(null)}
        dismissable={!pathBusy()}
        footer={
          <>
            <Button variant="ghost" onClick={() => setPathModal(null)} disabled={pathBusy()}>
              Cancel
            </Button>
            <Button variant="primary" icon={pathModal()?.mode === 'import' ? 'upload' : 'download'} loading={pathBusy()} onClick={() => void submitPath()}>
              {pathModal()?.mode === 'import' ? 'Import' : 'Export'}
            </Button>
          </>
        }
      >
        <p class="modal-lead">
          {pathModal()?.mode === 'import'
            ? 'Pick the .zip produced by “Export”. The instance is restored under a new id and your existing instances are not touched. Share the archive with another Verdant user to transfer the whole build.'
            : 'The archive contains verdant-instance.json, settings, mods, configs and the full .minecraft folder. Send it to another Verdant user; they can import it with Import instance.'}
        </p>
        <Field
          label={pathModal()?.mode === 'import' ? 'Path to backup zip' : 'Save archive as'}
          forId="path-modal-input"
          error={pathError()}
          hint={pathModal()?.mode === 'import' ? 'Example: D:\\Backups\\cozy-fabric.zip' : 'Use an absolute path or a path relative to the launcher.'}
        >
          <div class="path-input-row">
            <TextInput
              id="path-modal-input"
              data-autofocus
              value={pathValue()}
              placeholder="D:\\Backups\\instance.zip"
              onInput={(e) => setPathValue(e.currentTarget.value)}
              onKeyDown={(e) => e.key === 'Enter' && void submitPath()}
            />
            <Button icon="folder" disabled={pathBusy()} onClick={() => void browsePath()}>
              Browse…
            </Button>
          </div>
        </Field>
      </Modal>

      {/* Delete confirmation */}
      <Modal
        open={deleteTarget() !== null}
        title="Delete instance?"
        size="sm"
        onClose={() => !deleting() && setDeleteTarget(null)}
        dismissable={!deleting()}
        footer={
          <>
            <Button variant="ghost" onClick={() => setDeleteTarget(null)} disabled={deleting()}>
              Keep it
            </Button>
            <Button variant="danger" icon="trash" loading={deleting()} onClick={() => void confirmDelete()}>
              Delete permanently
            </Button>
          </>
        }
      >
        <p class="modal-lead">
          <strong>{deleteTarget()?.name}</strong> and its game directory will be removed. Shared library blobs in the CAS stay cached for other instances. This cannot be undone.
        </p>
      </Modal>
      <ImportLauncherModal open={importOpen()} kind="instances" onClose={() => setImportOpen(false)} />
    </div>
  );
};

export default LibraryPage;

import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount, type Component } from 'solid-js';
import { Portal } from 'solid-js/web';
import Icon from '../../components/Icon';
import Markdown, { markupToText } from '../../components/Markdown';
import PickerSelect from '../../components/PickerSelect';
import { Badge, Banner, Button, EmptyState, IconButton, Modal, Segmented, Skeleton, TextInput } from '../../components/ui';
import { useApp } from '../../lib/app';
import { instanceIconUrl } from '../../lib/avatars';
import { errorMessage } from '../../lib/bridge';
import { formatCount, loaderLabel } from '../../lib/format';
import { toast } from '../../lib/toast';
import { useWorkspace } from '../../lib/workspace';
import type { BrowseKind, CfFile, CfMod, InstanceRecord, Loader, ModrinthProject, ModrinthVersion, SearchHit } from '../../lib/types';

interface PreviewImage {
  url: string;
  title: string;
}

interface Row {
  id: string;
  title: string;
  author: string;
  description: string;
  icon: string | null;
  downloads: number;
  categories: string[];
  versions: string[];
}

const KINDS: { value: BrowseKind; label: string }[] = [
  { value: 'mod', label: 'Mods' },
  { value: 'modpack', label: 'Modpacks' },
  { value: 'resourcepack', label: 'Resource packs' },
  { value: 'shader', label: 'Shaders' },
];

const LOADER_FILTERS = [
  { value: '', label: 'Any loader' },
  { value: 'fabric', label: 'Fabric' },
  { value: 'quilt', label: 'Quilt' },
  { value: 'forge', label: 'Forge' },
  { value: 'neoforge', label: 'NeoForge' },
  { value: 'vanilla', label: 'Vanilla' },
];

function normalizeKind(value: string | undefined): BrowseKind {
  return value === 'modpack' || value === 'resourcepack' || value === 'shader' ? value : 'mod';
}

function rowFromModrinth(hit: SearchHit): Row {
  return {
    id: hit.project_id,
    title: hit.title,
    author: hit.author,
    description: hit.description,
    icon: hit.icon_url,
    downloads: hit.downloads,
    categories: hit.categories ?? [],
    versions: hit.versions ?? [],
  };
}

function rowFromCurseforge(mod: CfMod): Row {
  const logo = mod.logo?.thumbnailUrl ?? mod.logo?.url ?? null;
  const versions = Array.from(new Set((mod.latestFilesIndexes ?? []).map((f) => f.gameVersion).filter((v): v is string => !!v))).slice(0, 6);
  const loaders = Array.from(new Set((mod.latestFilesIndexes ?? []).map((f) => f.modLoader).filter((v): v is string => !!v)));
  return {
    id: String(mod.id),
    title: mod.name,
    author: mod.slug ?? `CurseForge #${mod.id}`,
    description: mod.summary ?? '',
    icon: logo,
    downloads: mod.downloadCount ?? 0,
    categories: loaders,
    versions,
  };
}

function targetCompatible(inst: InstanceRecord | null, kind: BrowseKind): { ok: boolean; reason: string } {
  if (!inst) return { ok: false, reason: 'Create an instance first.' };
  if (kind === 'mod' && inst.loader === 'vanilla') {
    return { ok: false, reason: `${inst.name} is Vanilla — mods need Fabric, Quilt, Forge or NeoForge.` };
  }
  return { ok: true, reason: '' };
}

function readTargetFromHash(): string {
  if (typeof window === 'undefined') return '';
  const query = window.location.hash.split('?')[1] ?? '';
  return new URLSearchParams(query).get('instance') ?? '';
}

const BrowsePage: Component<{ initialKind: string }> = (props) => {
  const app = useApp();
  const ws = useWorkspace();

  const initialTarget = readTargetFromHash();
  const [source, setSource] = createSignal<'modrinth' | 'curseforge'>('modrinth');
  const [kind, setKind] = createSignal<BrowseKind>(normalizeKind(props.initialKind));
  const [query, setQuery] = createSignal('');
  const [mcFilter, setMcFilter] = createSignal('');
  const [loaderFilter, setLoaderFilter] = createSignal('');
  const [sortIndex, setSortIndex] = createSignal('downloads');
  const [rows, setRows] = createSignal<Row[]>([]);
  const [total, setTotal] = createSignal(0);
  const [offset, setOffset] = createSignal(0);
  const [loading, setLoading] = createSignal(false);
  const [loadingMore, setLoadingMore] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [searched, setSearched] = createSignal(false);
  const [targetId, setTargetId] = createSignal(initialTarget);

  const [installRow, setInstallRow] = createSignal<Row | null>(null);
  const [project, setProject] = createSignal<ModrinthProject | null>(null);
  const [cfProject, setCfProject] = createSignal<CfMod | null>(null);
  const [versions, setVersions] = createSignal<ModrinthVersion[]>([]);
  const [files, setFiles] = createSignal<CfFile[]>([]);
  const [detailLoading, setDetailLoading] = createSignal(false);
  const [detailError, setDetailError] = createSignal<string | null>(null);
  const [selectedVersion, setSelectedVersion] = createSignal('');
  const [selectedFile, setSelectedFile] = createSignal('');
  const [showAllVersions, setShowAllVersions] = createSignal(false);
  const [installing, setInstalling] = createSignal(false);
  const [installError, setInstallError] = createSignal<string | null>(null);
  const [lightbox, setLightbox] = createSignal<PreviewImage | null>(null);
  const [installingRowId, setInstallingRowId] = createSignal<string | null>(null);
  const [packJobs, setPackJobs] = createSignal<Record<string, string>>({});
  const packBusy = (row: Row) => {
    const id = packJobs()[`${source()}:${row.id}`];
    return ws.jobs().some((job) => job.id === id && (job.state === 'pending' || job.state === 'running'));
  };

  const targetInstance = createMemo<InstanceRecord | null>(() => {
    const id = targetId() || initialTarget;
    return ws.instances().find((i) => i.id === id) ?? ws.instances()[0] ?? null;
  });
  const compat = createMemo(() => targetCompatible(targetInstance(), kind()));
  const isModpack = createMemo(() => kind() === 'modpack');
  const cfBlocked = createMemo(() => source() === 'curseforge' && !ws.config().curseforge_configured);
  const previewImages = createMemo<PreviewImage[]>(() => {
    if (source() === 'modrinth') {
      return [...(project()?.gallery ?? [])]
        .sort((a, b) => Number(!!b.featured) - Number(!!a.featured) || (a.ordering ?? 0) - (b.ordering ?? 0))
        .map((g) => ({ url: g.url, title: g.title || g.description || 'Project image' }))
        .filter((g) => g.url);
    }
    return (cfProject()?.screenshots ?? [])
      .map((s) => ({ url: s.thumbnailUrl || s.url || '', title: s.title || s.description || 'Project screenshot' }))
      .filter((s) => s.url);
  });
  const previewBody = createMemo(() => {
    if (source() === 'modrinth') return markupToText(project()?.body ?? '');
    return markupToText(cfProject()?.description ?? '');
  });
  const visibleVersions = createMemo(() => (showAllVersions() ? versions() : versions().slice(0, 30)));
  const visibleFiles = createMemo(() => (showAllVersions() ? files() : files().slice(0, 30)));

  onMount(() => {
    // Default to an instance that makes sense for the selected kind.
    if (!targetInstance()) return;
    if (!targetId()) setTargetId(targetInstance()!.id);
  });

  // Debounced search whenever inputs change.
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let searchGeneration = 0;
  let detailGeneration = 0;

  async function runSearch(reset: boolean) {
    const generation = ++searchGeneration;
    const isReset = reset;
    if (isReset) {
      setLoading(true);
      setError(null);
    } else {
      if (loading() || loadingMore()) return;
      setLoadingMore(true);
    }
    const nextOffset = isReset ? 0 : offset();
    const src = source();
    const k = kind();
    const loaderValue = loaderFilter() || null;
    try {
      if (src === 'modrinth') {
        const res = await app.bridge.search_modrinth({
          query: query().trim(),
          kind: k,
          game_version: mcFilter().trim() || null,
          loader: (loaderValue as Loader | null) ?? null,
          index: sortIndex(),
          offset: nextOffset,
          limit: 20,
        });
        if (generation !== searchGeneration) return;
        const hits = (res.hits ?? []).map(rowFromModrinth);
        setRows((prev) => (isReset ? hits : [...prev, ...hits]));
        setTotal(res.total_hits ?? hits.length);
      } else {
        const res = await app.bridge.search_curseforge({
          query: query().trim(),
          kind: k,
          game_version: mcFilter().trim() || null,
          loader: (loaderValue as Loader | null) ?? null,
          index: nextOffset,
          page_size: 20,
        });
        if (generation !== searchGeneration) return;
        const hits = (res.data ?? []).map(rowFromCurseforge);
        setRows((prev) => (isReset ? hits : [...prev, ...hits]));
        setTotal(res.pagination?.totalCount ?? res.pagination?.total_count ?? hits.length);
      }
      setOffset(nextOffset + 20);
      setSearched(true);
    } catch (err) {
      if (generation === searchGeneration) {
        setError(errorMessage(err));
        if (isReset) {
          setRows([]);
          setTotal(0);
          setSearched(true);
        }
      }
    } finally {
      if (generation === searchGeneration) {
        setLoading(false);
        setLoadingMore(false);
      }
    }
  }

  createEffect(() => {
    // Track all search-affecting inputs.
    source();
    kind();
    query();
    mcFilter();
    loaderFilter();
    sortIndex();
    void ws.config().curseforge_configured;
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => void runSearch(true), 350);
  });
  onCleanup(() => searchTimer && clearTimeout(searchTimer));

  function switchSource(next: string) {
    setSource(next as 'modrinth' | 'curseforge');
    setRows([]);
    setOffset(0);
    setSearched(false);
    setError(null);
  }

  function openKind(k: BrowseKind) {
    setKind(k);
    setRows([]);
    setOffset(0);
    setSearched(false);
  }

  async function openDetails(row: Row) {
    const generation = ++detailGeneration;
    setInstallRow(row);
    setProject(null);
    setCfProject(null);
    setVersions([]);
    setFiles([]);
    setSelectedVersion('');
    setSelectedFile('');
    setShowAllVersions(false);
    setDetailError(null);
    setInstallError(null);
    setDetailLoading(true);
    const inst = targetInstance();
    const filterLoader = kind() === 'mod' ? inst?.loader ?? null : null;
    try {
      if (source() === 'modrinth') {
        if (isModpack()) {
          // Project metadata is still useful on the detail sheet.
          const [proj, vers] = await Promise.all([
            app.bridge.get_modrinth_project(row.id).catch(() => null),
            app.bridge.get_modrinth_versions(row.id, null, null),
          ]);
          if (generation !== detailGeneration) return;
          setProject(proj);
          const packs = vers.filter((version) => version.files?.some((file) => file.filename.toLowerCase().endsWith('.mrpack')));
          setVersions(packs);
          if (packs[0]) setSelectedVersion(packs[0].id);
        } else {
          const loaderValue = filterLoader && filterLoader !== 'vanilla' ? filterLoader : null;
          const [proj, vers] = await Promise.all([
            app.bridge.get_modrinth_project(row.id).catch(() => null),
            app.bridge.get_modrinth_versions(row.id, inst?.mc_version ?? null, loaderValue),
          ]);
          if (generation !== detailGeneration) return;
          setProject(proj);
          const compatible = vers.filter((v) => !inst || (v.game_versions ?? []).includes(inst.mc_version));
          setVersions(compatible.length > 0 ? compatible : vers);
          if ((compatible.length > 0 ? compatible : vers)[0]) setSelectedVersion((compatible.length > 0 ? compatible : vers)[0].id);
        }
      } else {
        const loaderValue = filterLoader && filterLoader !== 'vanilla' ? filterLoader : null;
        const [proj, files] = await Promise.all([
          app.bridge.get_curseforge_project(row.id).catch(() => null),
          app.bridge.get_curseforge_files(row.id, isModpack() ? null : inst?.mc_version ?? null, loaderValue),
        ]);
        if (generation !== detailGeneration) return;
        setCfProject(proj);
        const list = isModpack() ? files.filter((file) => file.fileName.toLowerCase().endsWith('.zip')) : files;
        setFiles(list);
        if (list[0]) setSelectedFile(String(list[0].id));
      }
    } catch (err) {
      if (generation === detailGeneration) setDetailError(errorMessage(err));
    } finally {
      if (generation === detailGeneration) setDetailLoading(false);
    }
  }

  async function startPack(row: Row, versionId: string | null) {
    const provider = source();
    const job = provider === 'modrinth'
      ? await app.bridge.install_modrinth_modpack(row.id, versionId, row.title)
      : await app.bridge.install_curseforge_modpack(row.id, versionId, row.title);
    ws.trackJob(job);
    setPackJobs((jobs) => ({ ...jobs, [`${provider}:${row.id}`]: job.id }));
  }

  async function quickInstall(row: Row) {
    const inst = targetInstance();
    const c = compat();
    if (!isModpack() && (!inst || !c.ok)) {
      toast.warning('Pick a compatible instance', c.reason || 'No target instance selected.');
      return;
    }
    setInstallingRowId(row.id);
    try {
      if (isModpack()) {
        await startPack(row, null);
      } else if (source() === 'modrinth' && inst) {
        ws.trackJob(await app.bridge.install_modrinth_project(inst.id, row.id, kind(), null));
        toast.info('Installing latest compatible version', `${row.title} → ${inst.name}`);
      } else {
        await openDetails(row);
      }
    } catch (err) {
      toast.error('Install could not start', errorMessage(err));
    } finally {
      setInstallingRowId(null);
    }
  }

  async function submitInstall() {
    const row = installRow();
    const inst = targetInstance();
    if (!row || (!inst && !isModpack())) return;
    setInstalling(true);
    setInstallError(null);
    try {
      if (isModpack()) {
        const version = source() === 'modrinth' ? selectedVersion() : selectedFile();
        if (!version) return;
        await startPack(row, version);
      } else if (source() === 'modrinth' && inst) {
        if (!selectedVersion()) return setInstallError('Pick a version to install.');
        ws.trackJob(await app.bridge.install_modrinth_project(inst.id, row.id, kind(), selectedVersion()));
      } else if (inst) {
        if (!selectedFile()) return setInstallError('Pick a file to install.');
        if (!app.bridge.install_curseforge_file) return setInstallError('CurseForge installs are not available in this build.');
        ws.trackJob(await app.bridge.install_curseforge_file(inst.id, row.id, selectedFile()));
      }
      if (!isModpack() && inst) toast.info('Installing', `${row.title} → ${inst.name}`);
      setInstallRow(null);
    } catch (err) {
      setInstallError(errorMessage(err));
    } finally {
      setInstalling(false);
    }
  }

  function goToInstance() {
    const inst = targetInstance();
    if (!inst) return;
    app.navigate(`/instance/${inst.id}/content`);
  }

  const targetOptions = createMemo(() =>
    ws.instances().map((i) => ({
      value: i.id,
      label: `${i.name} · ${i.mc_version} · ${loaderLabel(i.loader)}`,
      icon: instanceIconUrl(i.icon),
      fallback: i.name.trim().slice(0, 2).toUpperCase(),
    })),
  );

  return (
    <div class="page browse-page">
      <section class="browse-controls">
        <div class="browse-source-row">
          <Segmented
            ariaLabel="Content source"
            value={source()}
            onChange={switchSource}
            options={[
              { value: 'modrinth', label: 'Modrinth', icon: 'sparkles' },
              { value: 'curseforge', label: 'CurseForge', icon: 'sword' },
            ]}
          />
          <Show when={!isModpack()} fallback={<span class="meta-dim">Each modpack installs into a new instance</span>}>
          <div class="browse-target">
            <span class="browse-target-label">Install into</span>
            <Show when={ws.instances().length > 0} fallback={<Button size="sm" icon="plus" onClick={() => app.navigate('/')}>New instance</Button>}>
              <PickerSelect
                ariaLabel="Target instance"
                value={targetInstance()?.id ?? ''}
                onChange={setTargetId}
                options={targetOptions()}
                class="target-select"
              />
            </Show>
          </div>
          </Show>
        </div>

        <div class="browse-kind-row">
          <div class="browse-kinds" role="tablist" aria-label="Content type">
            <For each={KINDS}>
              {(k) => (
                <button type="button" role="tab" aria-selected={kind() === k.value} class={`browse-kind ${kind() === k.value ? 'is-active' : ''}`} onClick={() => openKind(k.value)}>
                  {k.label}
                </button>
              )}
            </For>
          </div>
          <div class="browse-filters">
            <TextInput
              icon="search"
              placeholder={`Search ${KINDS.find((k) => k.value === kind())?.label.toLowerCase()} on ${source() === 'modrinth' ? 'Modrinth' : 'CurseForge'}…`}
              aria-label="Search catalog"
              value={query()}
              onInput={(e) => setQuery(e.currentTarget.value)}
              clearable
              onClear={() => setQuery('')}
              class="browse-search"
            />
            <TextInput placeholder="MC version (e.g. 1.21.1)" aria-label="Filter by Minecraft version" value={mcFilter()} onInput={(e) => setMcFilter(e.currentTarget.value)} class="browse-mc" />
            <PickerSelect ariaLabel="Filter by mod loader" value={loaderFilter()} onChange={setLoaderFilter} options={LOADER_FILTERS} />
            <Show when={source() === 'modrinth'}>
              <PickerSelect
                ariaLabel="Sort results"
                value={sortIndex()}
                onChange={setSortIndex}
                options={[
                  { value: 'relevance', label: 'Relevance' },
                  { value: 'downloads', label: 'Downloads' },
                  { value: 'follows', label: 'Followers' },
                  { value: 'newest', label: 'Newest' },
                  { value: 'updated', label: 'Recently updated' },
                ]}
              />
            </Show>
          </div>
        </div>
      </section>

      <Show when={cfBlocked()}>
        <Banner tone="warn" icon="key">
          <strong>CurseForge API key is not configured.</strong> Add your key in <strong>Settings → Integrations</strong> (stored in the OS keyring), or set <code>CURSEFORGE_API_KEY</code> (or <code>CF_API_KEY</code>) before starting Verdant. Until then CurseForge search returns an error; Modrinth works without a key.
        </Banner>
      </Show>

      <Show when={ws.installedPack()}>
        {(pack) => (
          <Banner tone="info" icon="package" action={<>
            <Button size="sm" onClick={() => {
              app.navigate(`/instance/${pack().instance_id}/content`);
              ws.dismissInstalledPack();
            }}>Open instance</Button>
            <IconButton icon="close" label="Dismiss modpack result" onClick={ws.dismissInstalledPack} />
          </>}>
            <strong>{pack().instance_name}</strong> was added to your library.
          </Banner>
        )}
      </Show>

      <Show when={targetInstance() && !compat().ok && !isModpack()}>
        <Banner tone="warn" icon="warn">
          <strong>Target instance is not compatible:</strong> {compat().reason} Pick another instance above or create a modded one in Library.
        </Banner>
      </Show>

      <Show when={error()}>
        <Banner tone="error" icon="error" action={<Button size="sm" icon="refresh" onClick={() => void runSearch(true)}>Retry</Button>}>
          <strong>Search failed.</strong> {error()}
        </Banner>
      </Show>

      <div class="browse-summary" role="status" aria-live="polite">
        <Show when={!loading() && !error() && searched()}>
          <span>
            {formatCount(total())} result{total() === 1 ? '' : 's'} · {source() === 'modrinth' ? 'Modrinth' : 'CurseForge'}
          </span>
        </Show>
        <Show when={loading()}>
          <span class="browse-loading"><span class="spinner" style={{ width: '14px', height: '14px' }} /> Searching…</span>
        </Show>
      </div>

      <Show when={loading() && rows().length === 0}>
        <div class="browse-list">
          <For each={[0, 1, 2, 3, 4]}>
            {() => (
              <div class="browse-row is-skeleton">
                <Skeleton width="56px" height="56px" radius="12px" />
                <div class="browse-row-main" data-no-translate="true">
                  <Skeleton width="35%" height="18px" />
                  <Skeleton width="80%" height="13px" />
                  <Skeleton width="50%" height="12px" />
                </div>
                <Skeleton width="96px" height="34px" radius="10px" />
              </div>
            )}
          </For>
        </div>
      </Show>

      <Show when={!loading() && !error() && searched() && rows().length === 0}>
        <EmptyState
          icon="search"
          title="Nothing found"
          description={cfBlocked() ? 'Configure a CurseForge API key or switch the source to Modrinth.' : 'Try a shorter query, a different loader, or clear the Minecraft version filter.'}
          action={
            <Button
              icon="refresh"
              onClick={() => {
                setQuery('');
                setMcFilter('');
                setLoaderFilter('');
              }}
            >
              Clear filters
            </Button>
          }
        />
      </Show>

      <Show when={rows().length > 0}>
        <div class="browse-list" role="list" aria-label="Search results">
          <For each={rows()}>
            {(row, index) => (
              <article class="browse-row is-clickable" role="listitem" style={{ '--row-index': Math.min(index(), 8) }} onClick={(e) => {
                if ((e.target as HTMLElement).closest('button')) return;
                void openDetails(row);
              }}>
                <div class="browse-icon" aria-hidden="true">
                  <Show when={row.icon} fallback={<span class="browse-icon-fallback">{row.title.slice(0, 2).toUpperCase()}</span>}>
                    <img src={row.icon!} alt="" loading="lazy" decoding="async" />
                  </Show>
                </div>
                <div class="browse-row-main" data-no-translate="true">
                  <div class="browse-title-row" data-no-translate="true">
                    <button type="button" class="browse-title" onClick={() => void openDetails(row)}>
                      {row.title}
                    </button>
                    <span class="browse-author">by {row.author}</span>
                  </div>
                  <p class="browse-desc">{row.description}</p>
                  <div class="browse-chips">
                    <For each={row.categories.slice(0, 4)}>
                      {(c) => <Badge tone="neutral">{c}</Badge>}
                    </For>
                    <Show when={row.versions.length > 0}>
                      <span class="meta-dim">MC {row.versions.slice(0, 4).join(', ')}{row.versions.length > 4 ? '…' : ''}</span>
                    </Show>
                    <span class="meta-dim browse-downloads">
                      <Icon name="download" size={12} /> {formatCount(row.downloads)}
                    </span>
                  </div>
                </div>
                <div class="browse-row-actions">
                  <Button size="sm" variant="ghost" icon="layers" onClick={() => void openDetails(row)}>
                    {isModpack() ? 'Details' : 'Versions'}
                  </Button>
                   <Show when={isModpack() || source() === 'modrinth'}>
                     <Button size="sm" variant="primary" icon="download" loading={installingRowId() === row.id || packBusy(row)} disabled={cfBlocked() || (!isModpack() && !compat().ok) || installingRowId() !== null || packBusy(row)} title={isModpack() ? 'Install into a new instance' : compat().ok ? 'Install the newest compatible version into the selected instance' : compat().reason} onClick={() => void quickInstall(row)}>
                      Install
                    </Button>
                  </Show>
                  <Show when={!isModpack() && source() === 'curseforge'}>
                    <Button size="sm" variant="primary" icon="download" disabled={!compat().ok || cfBlocked()} onClick={() => void openDetails(row)}>
                      Choose file
                    </Button>
                  </Show>
                </div>
              </article>
            )}
          </For>
        </div>

        <div class="browse-more">
          <Show when={rows().length < total()}>
            <Button icon="chevron-down" loading={loadingMore()} disabled={loading()} onClick={() => void runSearch(false)}>
              Load more ({rows().length} of {formatCount(total())})
            </Button>
          </Show>
           <Show when={!isModpack() && targetInstance()}>
            <Button variant="ghost" icon="cube" onClick={goToInstance}>
              Open {targetInstance()!.name} content
            </Button>
          </Show>
        </div>
      </Show>

      {/* Details / version picker */}
      <Modal
        open={installRow() !== null}
        title={installRow()?.title ?? 'Details'}
        size="lg"
        onClose={() => !installing() && setInstallRow(null)}
        dismissable={!installing()}
        footer={
          <>
             <Show when={targetInstance() || isModpack()}>
              <span class="modal-footer-note">
                 {isModpack() ? 'Installs into a new instance' : `Installs into ${targetInstance()!.name} · MC ${targetInstance()!.mc_version}`}
              </span>
            </Show>
            <Button variant="ghost" onClick={() => setInstallRow(null)} disabled={installing()}>
              Close
            </Button>
               <Button
                variant="primary"
                icon="download"
                loading={installing()}
                 disabled={cfBlocked() || (!isModpack() && !compat().ok) || detailLoading() || installing() || (!!installRow() && packBusy(installRow()!)) || (source() === 'modrinth' ? !selectedVersion() : !selectedFile())}
                 title={!isModpack() && !compat().ok ? compat().reason : undefined}
                onClick={() => void submitInstall()}
              >
                {source() === 'modrinth' ? 'Install version' : 'Install file'}
              </Button>
          </>
        }
      >
        <Show when={installRow()}>
          {(row) => (
            <>
              <div class="detail-head">
                <div class="browse-icon browse-icon-large" aria-hidden="true">
                  <Show when={row().icon} fallback={<span class="browse-icon-fallback">{row().title.slice(0, 2).toUpperCase()}</span>}>
                    <img src={row().icon!} alt="" loading="lazy" decoding="async" />
                  </Show>
                </div>
                <div>
                  <p class="detail-desc" data-no-translate="true">{project()?.description || row().description}</p>
                  <div class="browse-chips">
                    <Badge tone="neutral">by {row().author}</Badge>
                    <For each={(project()?.categories ?? row().categories).slice(0, 5)}>{(c) => <Badge tone="neutral">{c}</Badge>}</For>
                    <Show when={project()?.downloads != null || row().downloads > 0}>
                      <span class="meta-dim"><Icon name="download" size={12} /> {formatCount(project()?.downloads ?? row().downloads)} downloads</span>
                    </Show>
                  </div>
                </div>
              </div>

              <Show when={previewImages().length > 0}>
                <div class="detail-gallery" role="list" aria-label="Project gallery">
                  <For each={previewImages()}>
                    {(img) => (
                      <button
                        type="button"
                        class="detail-gallery-item"
                        role="listitem"
                        title={img.title}
                        onClick={() => setLightbox(img)}
                      >
                        <img src={img.url} alt={img.title} loading="lazy" decoding="async" referrerpolicy="no-referrer" />
                      </button>
                    )}
                  </For>
                </div>
              </Show>

              <Show when={previewBody().trim().length > 0}>
                <div class="detail-about" data-no-translate="true">
                  <div class="detail-about-title">About this {kind()}</div>
                  <div class="detail-about-body">
                    <Markdown text={previewBody()} />
                  </div>
                </div>
              </Show>

              <Show when={!compat().ok && !isModpack()}>
                <Banner tone="warn" icon="warn">{compat().reason}</Banner>
              </Show>
              <Show when={detailError()}>
                <Banner tone="error" icon="error">{detailError()}</Banner>
              </Show>
              <Show when={installError()}>
                <Banner tone="error" icon="error">{installError()}</Banner>
              </Show>

              <Show when={detailLoading()}>
                <div class="skeleton-list">
                  <Skeleton height="52px" radius="10px" />
                  <Skeleton height="52px" radius="10px" />
                  <Skeleton height="52px" radius="10px" />
                </div>
              </Show>

              <Show when={!detailLoading() && source() === 'modrinth'}>
                <Show when={versions().length === 0 && !detailError()}>
                  <EmptyState icon="layers" title="No versions found" description={isModpack() ? 'This project has no .mrpack archives.' : targetInstance() ? `No files match Minecraft ${targetInstance()!.mc_version} / ${loaderLabel(targetInstance()!.loader)}.` : 'This project has no versions.'} />
                </Show>
                <ul class="version-list" aria-label="Available versions">
                  <For each={visibleVersions()}>
                    {(v) => (
                      <li class={`version-row version-selectable ${selectedVersion() === v.id ? 'is-current' : ''}`}>
                        <label class="version-label">
                          <input type="radio" name="browse-version" checked={selectedVersion() === v.id} onChange={() => setSelectedVersion(v.id)} />
                          <span class="version-main">
                            <strong>{v.name}</strong>
                            <span class="version-meta">
                              <Badge tone={v.version_type === 'release' ? 'green' : v.version_type === 'beta' ? 'amber' : 'red'}>{v.version_type ?? 'version'}</Badge>
                              <span class="meta-dim">{v.version_number}</span>
                              <span class="meta-dim">{(v.loaders ?? []).join(', ')}</span>
                              <span class="meta-dim">MC {(v.game_versions ?? []).slice(0, 4).join(', ')}</span>
                              <Show when={v.files?.[0]?.filename}>
                                <span class="meta-dim">{v.files[0].filename}</span>
                              </Show>
                            </span>
                          </span>
                        </label>
                      </li>
                    )}
                  </For>
                </ul>
              </Show>

              <Show when={!detailLoading() && source() === 'curseforge'}>
                <Show when={files().length === 0 && !detailError()}>
                  <EmptyState icon="layers" title="No matching files" description={isModpack() ? 'CurseForge returned no pack archives for this project.' : 'CurseForge returned no files for the selected instance.'} />
                </Show>
                <ul class="version-list" aria-label="Available CurseForge files">
                  <For each={visibleFiles()}>
                    {(f) => (
                      <li class={`version-row version-selectable ${selectedFile() === String(f.id) ? 'is-current' : ''}`}>
                        <label class="version-label">
                          <input type="radio" name="browse-file" checked={selectedFile() === String(f.id)} onChange={() => setSelectedFile(String(f.id))} />
                          <span class="version-main">
                            <strong>{f.displayName || f.fileName}</strong>
                            <span class="version-meta">
                              <Badge tone="amber">CurseForge</Badge>
                              <span class="meta-dim">{f.fileName}</span>
                              <Show when={f.fileLength}>
                                <span class="meta-dim">{Math.max(1, Math.round((f.fileLength ?? 0) / 1024))} KB</span>
                              </Show>
                              <span title="The author may not allow automatic downloads; the launcher will report it after installing.">
                                <Show when={!f.downloadUrl}>
                                  <Badge tone="amber" icon="warn">May need manual download</Badge>
                                </Show>
                              </span>
                            </span>
                          </span>
                        </label>
                      </li>
                    )}
                  </For>
                </ul>
                <p class="panel-foot">
                  Some CurseForge authors disable third-party downloads. Verdant installs everything else, then lists those files with a link so you can add them manually — it never bypasses distribution settings.
                </p>
              </Show>

              <Show when={source() === 'modrinth' ? versions().length > visibleVersions().length : files().length > visibleFiles().length}>
                <div class="browse-more">
                  <Button icon="chevron-down" onClick={() => setShowAllVersions(true)}>
                    Show all {source() === 'modrinth' ? versions().length : files().length} versions
                  </Button>
                </div>
              </Show>

              <Show when={!isModpack() && targetInstance()}>
                <div class="detail-target">
                  <Button variant="ghost" size="sm" icon="cube" onClick={goToInstance}>
                    Open {targetInstance()!.name} content
                  </Button>
                  <IconButton icon="close" label="Close details" size={14} onClick={() => setInstallRow(null)} />
                </div>
              </Show>
            </>
          )}
        </Show>
      </Modal>

      <Show when={lightbox()}>
        {(img) => (
          <Portal>
          <div
            class="image-lightbox"
            role="dialog"
            aria-modal="true"
            aria-label={img().title}
            onClick={(e) => {
              if (e.target === e.currentTarget) setLightbox(null);
            }}
          >
            <button type="button" class="image-lightbox-close" aria-label="Close image" onClick={() => setLightbox(null)}>
              <Icon name="close" size={20} />
            </button>
            <img class="image-lightbox-img" src={img().url} alt={img().title} />
            <div class="image-lightbox-caption">{img().title}</div>
          </div>
          </Portal>
        )}
      </Show>
    </div>
  );
};

export default BrowsePage;

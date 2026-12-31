import { For, Show, createEffect, createMemo, createSignal, type Component } from 'solid-js';
import Icon from '../../components/Icon';
import { Badge, Button, Checkbox, EmptyState, IconButton, Modal, Spinner } from '../../components/ui';
import { useApp } from '../../lib/app';
import { errorMessage } from '../../lib/bridge';
import { useI18n } from '../../lib/i18n';
import { toast } from '../../lib/toast';
import { useWorkspace } from '../../lib/workspace';
import type { ExternalImportScan, ExternalInstance, ExternalSkin } from '../../lib/types';

interface Props {
  open: boolean;
  kind: 'instances' | 'skins';
  onClose: () => void;
}

type ExternalItem = ExternalInstance | ExternalSkin;

const ImportLauncherModal: Component<Props> = (props) => {
  const app = useApp();
  const ws = useWorkspace();
  const { t } = useI18n();
  const [scan, setScan] = createSignal<ExternalImportScan | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [selected, setSelected] = createSignal<Record<string, boolean>>({});
  const [sourceFilter, setSourceFilter] = createSignal('all');

  function runScan() {
    setLoading(true);
    setError(null);
    void app.bridge
      .scan_launcher_imports()
      .then((result) => setScan(result))
      .catch((err) => setError(errorMessage(err)))
      .finally(() => setLoading(false));
  }

  createEffect(() => {
    if (!props.open) return;
    setScan(null);
    setSelected({});
    setSourceFilter('all');
    setError(null);
    runScan();
  });

  const items = createMemo<ExternalItem[]>(() =>
    props.kind === 'instances' ? (scan()?.instances ?? []) : (scan()?.skins ?? []),
  );
  const sources = createMemo(() => Array.from(new Set(items().map((item) => item.source))).sort());
  const visibleItems = createMemo(() =>
    sourceFilter() === 'all' ? items() : items().filter((item) => item.source === sourceFilter()),
  );
  const groups = createMemo(() =>
    sources()
      .filter((source) => sourceFilter() === 'all' || source === sourceFilter())
      .map((source) => ({ source, items: visibleItems().filter((item) => item.source === source) }))
      .filter((group) => group.items.length > 0),
  );
  const selectedIds = () => Object.entries(selected()).filter(([, on]) => on).map(([id]) => id);
  const allVisibleSelected = () =>
    visibleItems().length > 0 && visibleItems().every((item) => !!selected()[item.id]);

  function toggle(id: string, on: boolean) {
    setSelected((prev) => ({ ...prev, [id]: on }));
  }

  function toggleAll(on: boolean) {
    setSelected((prev) => {
      const next = { ...prev };
      for (const item of visibleItems()) next[item.id] = on;
      return next;
    });
  }

  async function submit() {
    const ids = selectedIds();
    if (ids.length === 0) {
      setError(t('import.noneSelected'));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (props.kind === 'instances') {
        const result = await app.bridge.import_external_instances(ids);
        await ws.reload();
        if (result.imported.length > 0) {
          toast.success(t('import.success.instances', { count: result.imported.length }), result.imported.map((i) => i.name).join(', '));
        }
        if (result.skipped.length > 0) {
          toast.warning('Some items were skipped', result.skipped.join(', '));
        }
      } else {
        const result = await app.bridge.import_external_skins(ids);
        await ws.reloadSkins();
        if (result.imported.length > 0) {
          toast.success(t('import.success.skins', { count: result.imported.length }), result.imported.map((s) => s.name).join(', '));
        }
        if (result.skipped.length > 0) {
          toast.warning('Some items were skipped', result.skipped.join(', '));
        }
      }
      props.onClose();
    } catch (err) {
      setError(errorMessage(err));
      toast.error(t('import.importFailed'), errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const instanceSub = (item: ExternalInstance) => {
    const parts = [t('import.loader', { loader: item.loader, version: item.loader_version ?? item.mc_version })];
    if (item.mods > 0) parts.push(t('import.mods', { count: item.mods }));
    if (item.worlds > 0) parts.push(t('import.worlds', { count: item.worlds }));
    if (item.resource_packs > 0) parts.push(t('import.resourcePacks', { count: item.resource_packs }));
    if (item.shader_packs > 0) parts.push(t('import.shaders', { count: item.shader_packs }));
    return parts.join(' · ');
  };

  return (
    <Modal
      open={props.open}
      title={props.kind === 'instances' ? t('import.title.instances') : t('import.title.skins')}
      onClose={() => !busy() && props.onClose()}
      size="lg"
      dismissable={!busy()}
      footer={
        <>
          <Button variant="ghost" onClick={props.onClose} disabled={busy()}>
            {t('common.cancel')}
          </Button>
          <Button
            variant="primary"
            icon="download"
            loading={busy()}
            disabled={loading() || selectedIds().length === 0}
            onClick={() => void submit()}
          >
            {busy() ? t('common.importing') : t('common.importSelected', { count: selectedIds().length })}
          </Button>
        </>
      }
    >
      <p class="modal-lead">{props.kind === 'instances' ? t('import.description.instances') : t('import.description.skins')}</p>
      <Show when={error()}>
        <p class="form-error" role="alert">{error()}</p>
      </Show>
      <Show when={loading()}>
        <div class="import-loading" role="status">
          <Spinner size={16} />
          <span>{t('common.importing')}</span>
        </div>
      </Show>
      <Show when={!loading() && items().length > 0}>
        <div class="import-toolbar">
          <Checkbox checked={allVisibleSelected()} onChange={toggleAll} label={allVisibleSelected() ? t('import.clearAll') : t('import.selectAll')} />
          <div class="import-toolbar-actions">
            <span class="meta-dim">{t('import.found', { count: items().length })}</span>
            <IconButton icon="refresh" label={t('import.refresh')} size={15} disabled={busy()} onClick={runScan} />
          </div>
        </div>
        <div class="chip-row import-source-chips" role="group" aria-label={t('import.groupByLauncher')}>
          <button type="button" class={`chip ${sourceFilter() === 'all' ? 'is-active' : ''}`} onClick={() => setSourceFilter('all')}>
            {t('import.allSources')} <span>{items().length}</span>
          </button>
          <For each={sources()}>
            {(source) => (
              <button type="button" class={`chip ${sourceFilter() === source ? 'is-active' : ''}`} onClick={() => setSourceFilter(source)}>
                {source} <span>{items().filter((item) => item.source === source).length}</span>
              </button>
            )}
          </For>
        </div>
        <div class="import-list" role="list">
          <For each={groups()}>
            {(group) => (
              <div class="import-group">
                <div class="import-group-head">
                  <span>{group.source}</span>
                  <span class="meta-dim">{group.items.length}</span>
                </div>
                <For each={group.items}>
                  {(item) => (
                    <div class="import-row" role="listitem">
                      <Checkbox checked={!!selected()[item.id]} onChange={(on) => toggle(item.id, on)} label={item.name} />
                      <Show
                        when={props.kind === 'skins'}
                        fallback={
                          <div class="import-row-body">
                            <div class="import-row-title">
                              <strong>{item.name}</strong>
                              <Badge tone="neutral">{(item as ExternalInstance).source}</Badge>
                            </div>
                            <span class="meta-dim">{instanceSub(item as ExternalInstance)}</span>
                          </div>
                        }
                      >
                        <div class="import-row-body import-skin-row">
                          <img class="import-skin-preview" src={(item as ExternalSkin).preview} alt="" />
                          <div>
                            <div class="import-row-title">
                              <strong>{item.name}</strong>
                              <Badge tone="neutral">{(item as ExternalSkin).source}</Badge>
                              <Badge tone="neutral">{(item as ExternalSkin).variant}</Badge>
                            </div>
                          </div>
                        </div>
                      </Show>
                    </div>
                  )}
                </For>
              </div>
            )}
          </For>
        </div>
      </Show>
      <Show when={!loading() && !error() && scan() && items().length === 0}>
        <EmptyState
          icon={props.kind === 'instances' ? 'cube' : 'shirt'}
          title={props.kind === 'instances' ? t('import.empty.instances') : t('import.empty.skins')}
        />
      </Show>
      <Show when={!loading() && !error() && scan() && items().length > 0 && visibleItems().length === 0}>
        <EmptyState icon="search" title={t('import.noneSelected')} />
      </Show>
      <Show when={!loading() && error() && !scan()}>
        <div class="import-error">
          <Icon name="warn" size={16} /> {t('import.scanFailed')}
        </div>
      </Show>
    </Modal>
  );
};

export default ImportLauncherModal;

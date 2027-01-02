import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount, type Component } from 'solid-js';
import Icon from '../../components/Icon';
import { Badge, Banner, Button, EmptyState, IconButton, Modal, Segmented, TextInput, Toggle } from '../../components/ui';
import { useApp } from '../../lib/app';
import { rememberSkinForAccount } from '../../lib/accountAvatars';
import { errorMessage } from '../../lib/bridge';
import { canApplySkins, formatRelativeTime, isJobActive } from '../../lib/format';
import { bytesToBase64 } from '../../lib/png';
import { toast } from '../../lib/toast';
import { useWorkspace } from '../../lib/workspace';
import { capeDataUrl, capeIconDataUrl } from './cape';
import type { OverlayVisibility, SkinRenderer } from './renderer';
import type { Cape, SkinRecord, SkinTag, SkinVariant } from '../../lib/types';
import ImportLauncherModal from '../imports/ImportLauncherModal';
import { useI18n } from '../../lib/i18n';

const MAX_CLIENT_BYTES = 1024 * 1024;
const SKIN_TAG_COLORS = [
  { value: '#1bd96a', label: 'Mint' },
  { value: '#4fb4f6', label: 'Sky' },
  { value: '#c78bfa', label: 'Violet' },
  { value: '#f7b04a', label: 'Amber' },
  { value: '#f472b6', label: 'Pink' },
  { value: '#f26d6d', label: 'Coral' },
];

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

const SkinsPage: Component = () => {
  const app = useApp();
  const ws = useWorkspace();
  const { t } = useI18n();
  const [importOpen, setImportOpen] = createSignal(false);

  let fileInputRef: HTMLInputElement | undefined;
  let glCanvasRef: HTMLCanvasElement | undefined;
  let stageRef: HTMLDivElement | undefined;
  let renderer: SkinRenderer | null = null;
  let disposeRenderer: (() => void) | null = null;

  const [rendererReady, setRendererReady] = createSignal(false);
  const [rendererError, setRendererError] = createSignal<string | null>(null);
  const [selectedId, setSelectedId] = createSignal<string | null>(null);
  const [variantOverride, setVariantOverride] = createSignal<SkinVariant | null>(null);
  const [walking, setWalking] = createSignal(false);
  const [overlays, setOverlays] = createSignal<OverlayVisibility>({ hat: true, jacket: true, sleeves: true, pants: true, cape: true });
  const [search, setSearch] = createSignal('');
  const [dragging, setDragging] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [applyJobId, setApplyJobId] = createSignal<string | null>(null);
  const [capes, setCapes] = createSignal<Cape[]>([]);
  const [capesLoading, setCapesLoading] = createSignal(false);
  const [capesError, setCapesError] = createSignal<string | null>(null);
  const [capeSwatches, setCapeSwatches] = createSignal<Record<string, string>>({});
  const [selectedCape, setSelectedCape] = createSignal<string | null>(null);
  const [capeApplied, setCapeApplied] = createSignal(false);
  const [capeJobId, setCapeJobId] = createSignal<string | null>(null);
  const [capeTargetId, setCapeTargetId] = createSignal<string | null>(null);
  const [currentSkinBytes, setCurrentSkinBytes] = createSignal<Uint8Array | null>(null);
  const [inView, setInView] = createSignal(true);
  const [thumbs, setThumbs] = createSignal<Record<string, string>>({});
  const [renameTarget, setRenameTarget] = createSignal<SkinRecord | null>(null);
  const [renameValue, setRenameValue] = createSignal('');
  const [renameError, setRenameError] = createSignal<string | null>(null);
  const [savingName, setSavingName] = createSignal(false);
  const [tagTarget, setTagTarget] = createSignal<SkinRecord | null>(null);
  const [tagInput, setTagInput] = createSignal('');
  const [tagColor, setTagColor] = createSignal(SKIN_TAG_COLORS[0].value);
  const [tagDraft, setTagDraft] = createSignal<SkinTag[]>([]);
  const [tagError, setTagError] = createSignal<string | null>(null);
  const [savingTags, setSavingTags] = createSignal(false);
  const [dragSkinId, setDragSkinId] = createSignal<string | null>(null);
  const [dragOverId, setDragOverId] = createSignal<string | null>(null);
  const [reordering, setReordering] = createSignal(false);

  const skins = createMemo(() => ws.skins());
  const canReorder = createMemo(() => !search().trim() && !reordering());
  const filteredSkins = createMemo(() => {
    const q = search().trim().toLowerCase();
    return q ? skins().filter((s) => s.name.toLowerCase().includes(q) || s.tags.some((tag) => tag.name.toLowerCase().includes(q))) : skins();
  });

  const current = createMemo<SkinRecord | null>(() => {
    const list = skins();
    return list.find((s) => s.id === selectedId()) ?? list[0] ?? null;
  });
  const effectiveVariant = createMemo<SkinVariant>(() => variantOverride() ?? current()?.variant ?? 'classic');

  const skinPermission = createMemo(() => canApplySkins(ws.accounts()));

  // Skin/cape uploads run as background jobs in the backend. Track the job
  // id and derive busy/done/error state from the workspace job list so the
  // button stays disabled until Mojang has actually answered.
  const applyJob = createMemo(() => {
    const id = applyJobId();
    return id ? (ws.jobs().find((j) => j.id === id) ?? null) : null;
  });
  const applying = createMemo(() => {
    const job = applyJob();
    return !!job && isJobActive(job);
  });
  const applyDone = createMemo(() => applyJob()?.state === 'completed');
  const applyError = createMemo(() => {
    const job = applyJob();
    return job?.state === 'failed' ? (job.message ?? 'Minecraft Services rejected the skin upload.') : null;
  });
  const capeJob = createMemo(() => {
    const id = capeJobId();
    return id ? (ws.jobs().find((j) => j.id === id) ?? null) : null;
  });
  const capeBusy = createMemo(() => {
    const job = capeJob();
    return !!job && isJobActive(job);
  });

  // ── Renderer lifecycle: loaded lazily on this route, disposed on unmount ──

  async function createRenderer() {
    if (!glCanvasRef) return;
    setRendererError(null);
    try {
      const mod = await import('./renderer');
      if (renderer) {
        disposeRenderer?.();
        disposeRenderer = null;
      }
      renderer = new mod.SkinRenderer(glCanvasRef, { antialias: true });
      disposeRenderer = () => {
        try {
          renderer?.dispose();
        } catch {
          /* already lost */
        }
        renderer = null;
      };
      setRendererReady(true);
      // Apply current UI state to the fresh renderer.
      renderer.setOverlay(overlays());
      renderer.setWalking(walking());
      renderer.setInView(inView() && !document.hidden);
      renderer.setVariant(effectiveVariant());
      const initial = current();
      if (initial) await selectSkin(initial.id);
      await applySelectedCape(selectedCape());
    } catch (err) {
      setRendererError(errorMessage(err, '3D preview is not available on this device.'));
      setRendererReady(false);
    }
  }

  const capeTextureCache = new Map<string, Uint8Array>();
  const requestedCapeSwatches = new Set<string>();

  createEffect(() => {
    for (const cape of capes()) {
      if (requestedCapeSwatches.has(cape.id)) continue;
      requestedCapeSwatches.add(cape.id);
      void capePngBytes(cape).then(async (bytes) => {
        if (!bytes) return;
        const icon = await capeIconDataUrl(bytes).catch(() => null);
        setCapeSwatches((prev) => ({
          ...prev,
          [cape.id]: icon ?? `data:image/png;base64,${bytesToBase64(bytes)}`,
        }));
      }).catch(() => {});
    }
  });

  async function capePngBytes(cape: Cape | null): Promise<Uint8Array | null> {
    if (!cape) return null;
    if (cape.url) {
      const cached = capeTextureCache.get(cape.url);
      if (cached) return cached;
      const arr = await app.bridge.get_cape_png(cape.url);
      const bytes = new Uint8Array(arr as unknown as number[]);
      capeTextureCache.set(cape.url, bytes);
      return bytes;
    }
    if (app.bridge.kind === 'mock') {
      // Mock mode has no real texture host; draw the local swatch instead.
      const b64 = capeDataUrl(cape.id).split(',')[1] ?? '';
      return base64ToBytes(b64);
    }
    return null;
  }

  async function applySelectedCape(capeId: string | null) {
    if (!renderer) return;
    const cape = capeId ? (capes().find((item) => item.id === capeId) ?? null) : null;
    try {
      const bytes = await capePngBytes(cape);
      await renderer.setCapePng(bytes);
    } catch {
      await renderer.setCapePng(null).catch(() => {});
    }
  }

  async function importFromFile(file: File) {
    if (file.size > MAX_CLIENT_BYTES) {
      toast.error('Skin is too large', 'A skin PNG must be at most 1 MiB (64×64 pixels).');
      return;
    }
    setBusy(true);
    try {
      const buf = new Uint8Array(await file.arrayBuffer());
      // Quick local signature/dimension check before sending to the backend.
      if (buf.length < 24 || buf[0] !== 0x89 || buf[1] !== 0x50 || buf[2] !== 0x4e || buf[3] !== 0x47) {
        throw new Error('Skin must be a PNG image.');
      }
      const width = (buf[16] << 24) | (buf[17] << 16) | (buf[18] << 8) | buf[19];
      const height = (buf[20] << 24) | (buf[21] << 16) | (buf[22] << 8) | buf[23];
      if (!((width === 64 && (height === 64 || height === 32)))) {
        throw new Error(`Skin must be 64×64 or 64×32 pixels (got ${width}×${height}).`);
      }
      const name = file.name.replace(/\.png$/i, '') || 'Imported skin';
      const rec = await app.bridge.import_skin(name, effectiveVariant(), { png_base64: bytesToBase64(buf) });
      await ws.reloadSkins();
      selectSkin(rec.id);
      toast.success('Skin added to wardrobe', rec.name);
    } catch (err) {
      toast.error('Could not import skin', errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function importFromPath() {
    const path = window.prompt('Path to a skin PNG (64×64 or 64×32):');
    if (!path) return;
    setBusy(true);
    try {
      const rec = await app.bridge.import_skin(path.replace(/\\/g, '/').split('/').pop()?.replace(/\.png$/i, '') || 'Imported skin', effectiveVariant(), { path });
      await ws.reloadSkins();
      selectSkin(rec.id);
      toast.success('Skin added to wardrobe', rec.name);
    } catch (err) {
      toast.error('Could not import skin', errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  async function pickLocalFile() {
    if (!fileInputRef) return;
    fileInputRef.value = '';
    fileInputRef.click();
  }

  async function selectSkin(id: string) {
    setSelectedId(id);
    const rec = skins().find((s) => s.id === id);
    if (!rec) return;
    setVariantOverride(null);
    try {
      const arr = await app.bridge.get_skin_png(id);
      const bytes = new Uint8Array(arr as unknown as number[]);
      setCurrentSkinBytes(bytes);
      if (renderer) {
        await renderer.setVariant(rec.variant);
        await renderer.setSkinPng(bytes);
      }
    } catch (err) {
      toast.error('Could not load skin texture', errorMessage(err));
    }
  }

  async function deleteSkin(rec: SkinRecord) {
    if (!window.confirm(`Delete “${rec.name}” from your local wardrobe?`)) return;
    try {
      await app.bridge.delete_skin(rec.id);
      if (selectedId() === rec.id) setSelectedId(null);
      await ws.reloadSkins();
      toast.success('Skin deleted', rec.name);
    } catch (err) {
      toast.error('Could not delete skin', errorMessage(err));
    }
  }

  async function applySkin() {
    const rec = current();
    if (!rec) return;
    if (!skinPermission().ok || applying()) return;
    try {
      const accountId = skinPermission().account?.id ?? null;
      const job = await app.bridge.apply_skin(rec.id, effectiveVariant(), accountId);
      ws.trackJob(job);
      setApplyJobId(job.id);
      if (accountId) rememberSkinForAccount(accountId, rec.id);
    } catch (err) {
      toast.error('Could not apply skin', errorMessage(err));
    }
  }

  async function changeVariant(variant: SkinVariant) {
    setVariantOverride(variant);
    renderer?.setVariant(variant);
    const rec = current();
    if (!rec) return;
    try {
      await app.bridge.set_skin_variant(rec.id, variant);
      await ws.reloadSkins();
      setVariantOverride(null);
    } catch (err) {
      setVariantOverride(null);
      toast.error('Could not save skin model', errorMessage(err));
    }
  }

  function openRename(rec: SkinRecord) {
    setRenameTarget(rec);
    setRenameValue(rec.name);
    setRenameError(null);
  }

  async function saveRename() {
    const rec = renameTarget();
    if (!rec || savingName()) return;
    const name = renameValue().trim();
    if (!name) {
      setRenameError('Enter a name for this skin.');
      return;
    }
    setSavingName(true);
    setRenameError(null);
    try {
      await app.bridge.rename_skin(rec.id, name);
      await ws.reloadSkins();
      setRenameTarget(null);
      toast.success('Skin renamed', name);
    } catch (err) {
      setRenameError(errorMessage(err));
    } finally {
      setSavingName(false);
    }
  }

  function openTags(rec: SkinRecord) {
    setTagTarget(rec);
    setTagDraft(rec.tags.map((tag) => ({ ...tag })));
    setTagInput('');
    setTagColor(SKIN_TAG_COLORS[0].value);
    setTagError(null);
  }

  function addTag() {
    const name = tagInput().trim();
    if (!name) return;
    if (name.length > 24) {
      setTagError('A tag must be at most 24 characters.');
      return;
    }
    if (tagDraft().some((existing) => existing.name.toLowerCase() === name.toLowerCase())) {
      setTagInput('');
      return;
    }
    if (tagDraft().length >= 12) {
      setTagError('A skin can have at most 12 tags.');
      return;
    }
    setTagDraft([...tagDraft(), { name, color: tagColor() }]);
    setTagInput('');
    setTagError(null);
  }

  function removeTag(name: string) {
    setTagDraft(tagDraft().filter((item) => item.name !== name));
  }

  function cycleTagColor(name: string) {
    setTagDraft((draft) =>
      draft.map((tag) => {
        if (tag.name !== name) return tag;
        const index = SKIN_TAG_COLORS.findIndex((color) => color.value === tag.color);
        return { ...tag, color: SKIN_TAG_COLORS[(index + 1) % SKIN_TAG_COLORS.length].value };
      }),
    );
  }

  async function saveTags() {
    const rec = tagTarget();
    if (!rec || savingTags()) return;
    setSavingTags(true);
    setTagError(null);
    try {
      await app.bridge.set_skin_tags(rec.id, tagDraft());
      await ws.reloadSkins();
      setTagTarget(null);
      toast.success('Tags saved', rec.name);
    } catch (err) {
      setTagError(errorMessage(err));
    } finally {
      setSavingTags(false);
    }
  }

  let pendingDrag: { id: string; pointerId: number; startX: number; startY: number; active: boolean } | null = null;
  let suppressClickUntil = 0;

  function clearSkinDrag() {
    window.removeEventListener('pointermove', onSkinPointerMove);
    window.removeEventListener('pointerup', onSkinPointerUp);
    window.removeEventListener('pointercancel', onSkinPointerCancel);
    document.body.classList.remove('is-skin-reordering');
    pendingDrag = null;
    setDragSkinId(null);
    setDragOverId(null);
  }

  function beginSkinDrag(e: PointerEvent, rec: SkinRecord) {
    if (!canReorder() || e.button !== 0 || !e.isPrimary) return;
    if ((e.target as HTMLElement | null)?.closest('.wardrobe-card-actions')) return;
    pendingDrag = {
      id: rec.id,
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      active: false,
    };
    window.addEventListener('pointermove', onSkinPointerMove, { passive: false });
    window.addEventListener('pointerup', onSkinPointerUp);
    window.addEventListener('pointercancel', onSkinPointerCancel);
  }

  function onSkinPointerMove(e: PointerEvent) {
    const drag = pendingDrag;
    if (!drag || e.pointerId !== drag.pointerId) return;
    if (!drag.active) {
      if (Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) < 6) return;
      drag.active = true;
      setDragSkinId(drag.id);
      document.body.classList.add('is-skin-reordering');
      window.getSelection()?.removeAllRanges();
    }
    const card = (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)?.closest<HTMLElement>('[data-skin-id]');
    const overId = card?.dataset.skinId ?? null;
    setDragOverId(overId && overId !== drag.id ? overId : null);
    if (e.cancelable) e.preventDefault();
  }

  function onSkinPointerUp(e: PointerEvent) {
    const drag = pendingDrag;
    if (!drag || e.pointerId !== drag.pointerId) return;
    const draggedId = drag.id;
    const droppedOn = dragOverId();
    const moved = drag.active;
    clearSkinDrag();
    if (!moved) return;
    suppressClickUntil = performance.now() + 350;
    if (droppedOn && droppedOn !== draggedId) void moveSkin(draggedId, droppedOn);
  }

  function onSkinPointerCancel(e: PointerEvent) {
    if (!pendingDrag || e.pointerId !== pendingDrag.pointerId) return;
    clearSkinDrag();
  }

  onCleanup(clearSkinDrag);

  async function moveSkin(draggedId: string, targetId: string) {
    if (draggedId === targetId || !canReorder()) return;
    const order = skins().map((skin) => skin.id);
    const from = order.indexOf(draggedId);
    const to = order.indexOf(targetId);
    if (from === -1 || to === -1) return;
    order.splice(from, 1);
    order.splice(to, 0, draggedId);
    setReordering(true);
    try {
      await app.bridge.reorder_skins(order);
      await ws.reloadSkins();
    } catch (err) {
      toast.error('Could not reorder skins', errorMessage(err));
    } finally {
      setReordering(false);
    }
  }

  const requestedThumbs = new Set<string>();
  async function loadThumb(rec: SkinRecord) {
    if (thumbs()[rec.id] || requestedThumbs.has(rec.id)) return;
    requestedThumbs.add(rec.id);
    try {
      const arr = await app.bridge.get_skin_png(rec.id);
      const blob = new Blob([new Uint8Array(arr as unknown as number[])], { type: 'image/png' });
      const url = URL.createObjectURL(blob);
      setThumbs((prev) => (prev[rec.id] ? prev : { ...prev, [rec.id]: url }));
    } catch {
      /* the fallback shirt icon stays visible */
    } finally {
      requestedThumbs.delete(rec.id);
    }
  }

  function setOverlay(key: keyof OverlayVisibility, value: boolean) {
    setOverlays((prev) => {
      const next = { ...prev, [key]: value };
      if (key !== 'cape') renderer?.setOverlay(next);
      return next;
    });
  }

  async function loadCapes() {
    if (!skinPermission().ok) {
      setCapes([]);
      return;
    }
    setCapesLoading(true);
    setCapesError(null);
    try {
      const list = await app.bridge.list_capes(skinPermission().account?.id ?? null);
      setCapes(list);
      const activeCape = list.find((c) => c.state === 'ACTIVE');
      setSelectedCape(activeCape?.id ?? null);
      setCapeApplied(true);
      void applySelectedCape(activeCape?.id ?? null);
    } catch (err) {
      setCapesError(errorMessage(err));
    } finally {
      setCapesLoading(false);
    }
  }

  async function chooseCape(capeId: string | null) {
    if (capeBusy()) return;
    setSelectedCape(capeId);
    setCapeApplied(false);
    if (renderer) await applySelectedCape(capeId);
  }

  async function saveCape() {
    if (!skinPermission().ok || capeBusy()) return;
    const target = selectedCape();
    try {
      const job = await app.bridge.set_cape(target, skinPermission().account?.id ?? null);
      setCapeTargetId(target);
      ws.trackJob(job);
      setCapeJobId(job.id);
    } catch (err) {
      toast.error('Could not update cape', errorMessage(err));
    }
  }

  // Reflect a completed cape job locally only after the backend confirmed it;
  // a failed job keeps “Save cape selection” enabled for a retry.
  createEffect(() => {
    const job = capeJob();
    if (!job || isJobActive(job)) return;
    if (job.state === 'completed') {
      const target = capeTargetId();
      setCapes((list) => list.map((c) => ({ ...c, state: c.id === target ? 'ACTIVE' : 'INACTIVE' })));
      setCapeApplied(true);
    }
  });

  let capesAccountId: string | null | undefined;
  createEffect(() => {
    const id = skinPermission().account?.id ?? null;
    if (capesAccountId === id) return;
    capesAccountId = id;
    void loadCapes();
  });

  onMount(() => {
    void createRenderer();
    const onVis = () => {
      setInView(!document.hidden);
      renderer?.setInView(!document.hidden && !!stageRef);
    };
    document.addEventListener('visibilitychange', onVis);
    onCleanup(() => {
      document.removeEventListener('visibilitychange', onVis);
      disposeRenderer?.();
    });
  });

  // Keep the renderer's variant/animation flags in sync with controls.
  createEffect(() => {
    if (!rendererReady()) return;
    renderer?.setVariant(effectiveVariant());
  });
  createEffect(() => {
    if (!rendererReady()) return;
    renderer?.setWalking(walking());
  });

  // Face previews for the wardrobe cards, loaded once per skin.
  createEffect(() => {
    for (const rec of skins()) void loadThumb(rec);
  });
  onCleanup(() => {
    for (const url of Object.values(thumbs())) URL.revokeObjectURL(url);
  });

  return (
    <div class="page skins-page">
      <Show when={rendererError()}>
        <Banner tone="warn" icon="warn">
          <strong>3D preview unavailable.</strong> {rendererError()} You can still manage and apply skins from the wardrobe.
        </Banner>
      </Show>

      <div class="skins-layout">
        <section class="skin-stage" aria-label="3D skin preview" ref={stageRef}>
          <div class="skin-canvas-wrap">
            <canvas ref={glCanvasRef} class="skin-canvas" width={640} height={720} aria-label="Interactive 3D character preview" />
            <Show when={!rendererReady() && !rendererError()}>
              <div class="skin-canvas-overlay">
                <span class="spinner" style={{ width: '22px', height: '22px' }} />
                <span>Loading 3D preview…</span>
              </div>
            </Show>
            <Show when={current()?.name}>
              <div class="skin-nameplate">
                <span>{current()?.name}</span>
                <Badge tone={effectiveVariant() === 'slim' ? 'purple' : 'green'}>{effectiveVariant() === 'slim' ? 'Slim · Alex' : 'Classic · Steve'}</Badge>
              </div>
            </Show>
          </div>

          <div class="skin-controls">
            <Segmented
              ariaLabel="Skin model"
              size="sm"
              value={effectiveVariant()}
              onChange={(v) => void changeVariant(v as SkinVariant)}
              options={[
                { value: 'classic', label: 'Classic', title: 'Steve model (4px arms)' },
                { value: 'slim', label: 'Slim', title: 'Alex model (3px arms)' },
              ]}
            />
            <div class="skin-control-group" role="group" aria-label="Animation">
              <IconButton icon={walking() ? 'pause' : 'walk'} label={walking() ? 'Stop running animation' : 'Play running animation'} active={walking()} onClick={() => setWalking((v) => !v)} />
              <IconButton icon="refresh" label="Reset camera" onClick={() => renderer?.resetView()} />
            </div>
          </div>

          <div class="skin-toggles">
            <span class="skin-toggles-title">Layers</span>
            <label class="layer-toggle"><Toggle size="sm" checked={overlays().hat} onChange={(v) => setOverlay('hat', v)} label="Hat layer" /><span>Hat</span></label>
            <label class="layer-toggle"><Toggle size="sm" checked={overlays().jacket} onChange={(v) => setOverlay('jacket', v)} label="Jacket layer" /><span>Jacket</span></label>
            <label class="layer-toggle"><Toggle size="sm" checked={overlays().sleeves} onChange={(v) => setOverlay('sleeves', v)} label="Sleeves layer" /><span>Sleeves</span></label>
            <label class="layer-toggle"><Toggle size="sm" checked={overlays().pants} onChange={(v) => setOverlay('pants', v)} label="Pants layer" /><span>Pants</span></label>
            <label class="layer-toggle"><Toggle size="sm" checked={overlays().cape} onChange={(v) => setOverlay('cape', v)} label="Show cape" /><span>Cape</span></label>
          </div>
          <p class="skin-hint">
            <Icon name="info" size={13} /> Drag to rotate · drag on touchscreens · the preview pauses when this tab is hidden and releases GPU memory when you leave the page.
          </p>
        </section>

        <section class="wardrobe" aria-label="Skin wardrobe">
          <div class="wardrobe-head">
            <div>
              <h2>Wardrobe</h2>
              <p>{skins().length} local skin{skins().length === 1 ? '' : 's'} · files are validated and stored content-addressed</p>
            </div>
            <div class="wardrobe-actions">
              <input
                ref={fileInputRef}
                type="file"
                accept="image/png,.png"
                class="visually-hidden"
                aria-label="Choose a skin PNG file"
                onChange={(e) => {
                  const file = e.currentTarget.files?.[0];
                  if (file) void importFromFile(file);
                }}
              />
              <Button variant="primary" icon="plus" loading={busy()} onClick={() => void pickLocalFile()}>
                Add skin
              </Button>
              <Button icon="download" onClick={() => setImportOpen(true)} title={t('import.fromLauncher')}>
                {t('skins.importToolbar')}
              </Button>
              <IconButton icon="folder" label="Import skin from a file path" onClick={() => void importFromPath()} />
            </div>
          </div>

          <div class="wardrobe-tools">
            <div class="input-wrap wardrobe-search">
              <Icon name="search" size={15} class="input-icon" />
              <input class="input has-icon" placeholder="Search skins and tags" aria-label="Search local skins and tags" value={search()} onInput={(e) => setSearch(e.currentTarget.value)} />
            </div>
            <Show when={!skinPermission().ok}>
              <Banner tone="info" icon="user">
                {skinPermission().reason} <button type="button" class="link-btn" onClick={() => app.navigate('/accounts')}>Go to Accounts</button>
              </Banner>
            </Show>
          </div>

          <div
            class={`wardrobe-drop ${dragging() ? 'is-over' : ''}`}
            onDragOver={(e) => {
              if (dragSkinId()) return;
              e.preventDefault();
              e.currentTarget.classList.add('is-over');
              setDragging(true);
            }}
            onDragLeave={(e) => {
              if (dragSkinId()) return;
              if (!e.currentTarget.contains(e.relatedTarget as Node)) setDragging(false);
            }}
            onDrop={(e) => {
              if (dragSkinId()) return;
              e.preventDefault();
              setDragging(false);
              const file = Array.from(e.dataTransfer?.files ?? []).find((f) => f.type === 'image/png' || f.name.toLowerCase().endsWith('.png'));
              if (file) void importFromFile(file);
              else toast.warning('Not a skin PNG', 'Drop a .png file (64×64 or 64×32).');
            }}
          >
            <Show when={dragging()}>
              <div class="drop-overlay">
                <Icon name="upload" size={28} />
                <strong>Drop a skin PNG to add it</strong>
                <span>64×64 modern or 64×32 legacy · max 1 MiB</span>
              </div>
            </Show>

            <Show when={skins().length === 0}>
              <EmptyState
                icon="shirt"
                title="No saved skins yet"
                description="Drop a .png here, or use “Add skin”. Modern 64×64 and legacy 64×32 skins are supported, for both Classic and Slim models."
              />
            </Show>

            <Show when={skins().length > 0 && filteredSkins().length === 0}>
              <EmptyState icon="search" title="No skins match" description={`Nothing in your wardrobe is named or tagged “${search()}”.`} />
            </Show>

            <Show when={skins().length > 1}>
              <p class="wardrobe-reorder-hint">
                {canReorder() ? 'Drag cards to reorder your wardrobe — the order is saved automatically.' : search().trim() ? 'Clear the search to drag and reorder skins.' : 'Saving wardrobe order…'}
              </p>
            </Show>

            <div class="wardrobe-grid" role="list" aria-label="Saved skins">
              <For each={filteredSkins()}>
                {(rec) => (
                  <div
                    role="listitem"
                    data-skin-id={rec.id}
                    class={`wardrobe-card ${canReorder() ? 'can-reorder' : ''} ${selectedId() === rec.id ? 'is-selected' : ''} ${dragSkinId() === rec.id ? 'is-dragging' : ''} ${dragOverId() === rec.id ? 'is-drop-target' : ''}`}
                    onPointerDown={(e) => beginSkinDrag(e, rec)}
                  >
                    <button
                      type="button"
                      class="wardrobe-card-main"
                      onClick={() => {
                        if (performance.now() < suppressClickUntil) return;
                        void selectSkin(rec.id);
                      }}
                      aria-pressed={selectedId() === rec.id}
                    >
                      <span class="skin-thumb" aria-hidden="true" classList={{ 'has-preview': !!thumbs()[rec.id] }} style={{ 'background-image': thumbs()[rec.id] ? `url("${thumbs()[rec.id]}")` : 'none' }}>
                        <Show when={!thumbs()[rec.id]}>
                          <Icon name="shirt" size={26} />
                        </Show>
                      </span>
                      <span class="wardrobe-card-text">
                        <strong>{rec.name}</strong>
                        <small>
                          {rec.variant === 'slim' ? 'Slim' : 'Classic'} · {formatRelativeTime(rec.created_at)}
                        </small>
                        <Show when={rec.tags.length > 0}>
                          <span class="wardrobe-tags">
                            <For each={rec.tags.slice(0, 3)}>
                              {(tag) => <span class="skin-tag" style={`--tag-color:${tag.color}`}>{tag.name}</span>}
                            </For>
                            <Show when={rec.tags.length > 3}>
                              <span class="skin-tag">+{rec.tags.length - 3}</span>
                            </Show>
                          </span>
                        </Show>
                      </span>
                      <Show when={selectedId() === rec.id}>
                        <span class="wardrobe-check"><Icon name="check" size={12} /></span>
                      </Show>
                    </button>
                    <div class="wardrobe-card-actions">
                      <IconButton icon="tag" label={`Edit tags for ${rec.name}`} size={14} onClick={() => openTags(rec)} />
                      <IconButton icon="edit" label={`Rename ${rec.name}`} size={14} onClick={() => openRename(rec)} />
                      <IconButton icon="trash" label={`Delete ${rec.name}`} size={14} onClick={() => void deleteSkin(rec)} />
                    </div>
                  </div>
                )}
              </For>
            </div>

            <div class="wardrobe-apply">
              <div class="wardrobe-apply-info">
                <strong>{current()?.name ?? 'Preview'}</strong>
                <span>
                  {skinPermission().ok
                    ? `Uploads to ${skinPermission().account?.username}'s Minecraft profile immediately — restart Minecraft to see it in game.`
                    : 'Preview only — sign in with a Microsoft account and make it active to apply skins.'}
                </span>
                <Show when={applying()}>
                  <small class="wardrobe-apply-status" role="status">
                    Uploading to Minecraft Services… {applyJob()?.message ?? ''}
                  </small>
                </Show>
                <Show when={!applying() && applyDone()}>
                  <small class="wardrobe-apply-status is-ok" role="status">
                    <Icon name="check" size={12} /> Skin applied to {skinPermission().account?.username ?? 'your account'} — restart Minecraft to see it in game.
                  </small>
                </Show>
                <Show when={!applying() && applyError()}>
                  <small class="wardrobe-apply-status is-error" role="status">
                    <Icon name="warn" size={12} /> {applyError()}
                  </small>
                </Show>
              </div>
              <Button
                variant="primary"
                size="lg"
                icon="check"
                loading={applying()}
                disabled={!skinPermission().ok || !current() || applying()}
                title={!skinPermission().ok ? skinPermission().reason ?? 'Sign in to apply' : 'Upload this skin to your Microsoft account'}
                onClick={() => void applySkin()}
              >
                {applying() ? 'Applying…' : 'Apply to account'}
              </Button>
            </div>
          </div>

          <div class="capes-section">
            <div class="section-title-row">
              <h3>Capes</h3>
              <span class="meta-dim">Provided by your account</span>
            </div>
            <Show when={!skinPermission().ok}>
              <p class="panel-foot">Capes are controlled by the account. Sign in with Microsoft to see the capes you own.</p>
            </Show>
            <Show when={skinPermission().ok}>
              <Show when={capesError()}>
                <Banner tone="warn" icon="warn" action={<Button size="sm" icon="refresh" onClick={() => void loadCapes()}>Retry</Button>}>
                  Could not load capes: {capesError()}
                </Banner>
              </Show>
              <Show when={capesLoading()}>
                <div class="capes-loading"><span class="spinner" style={{ width: '14px', height: '14px' }} /> Loading your capes…</div>
              </Show>
              <Show when={!capesLoading() && !capesError() && capes().length === 0}>
                <p class="panel-foot">This account has no capes. Show/hide the preview cape with the layer toggle above.</p>
              </Show>
              <Show when={capes().length > 0}>
                <div class="cape-list" role="radiogroup" aria-label="Account capes">
                  <button type="button" role="radio" aria-checked={selectedCape() === null} disabled={capeBusy()} class={`cape-option ${selectedCape() === null ? 'is-selected' : ''}`} onClick={() => void chooseCape(null)}>
                    <Icon name="eye-off" size={16} />
                    <span>No cape</span>
                  </button>
                  <For each={capes()}>
                    {(cape) => (
                      <button type="button" role="radio" aria-checked={selectedCape() === cape.id} disabled={capeBusy()} class={`cape-option ${selectedCape() === cape.id ? 'is-selected' : ''}`} onClick={() => void chooseCape(cape.id)}>
                        <Show when={capeSwatches()[cape.id]} fallback={<span class="cape-swatch cape-swatch-fallback" aria-hidden="true" />}>
                          <img class="cape-swatch" src={capeSwatches()[cape.id]} alt="" referrerpolicy="no-referrer" />
                        </Show>
                        <span>{cape.alias ?? cape.id}</span>
                        <Show when={cape.state === 'ACTIVE'}>
                          <Badge tone="green">Active</Badge>
                        </Show>
                      </button>
                    )}
                  </For>
                </div>
                <div class="cape-actions">
                  <Button variant="secondary" icon="check" loading={capeBusy()} disabled={capeApplied() || capeBusy() || capesLoading()} onClick={() => void saveCape()}>
                    {capeBusy() ? 'Saving cape…' : capeApplied() ? 'Cape is up to date' : 'Save cape selection'}
                  </Button>
                </div>
              </Show>
            </Show>
          </div>
        </section>
      </div>

      <Show when={currentSkinBytes() && !rendererReady() && !rendererError()}>
        <span class="visually-hidden">Skin texture loaded</span>
      </Show>

      <Modal
        open={renameTarget() !== null}
        title="Rename skin"
        size="sm"
        onClose={() => !savingName() && setRenameTarget(null)}
        dismissable={!savingName()}
        footer={
          <>
            <Button variant="ghost" disabled={savingName()} onClick={() => setRenameTarget(null)}>Cancel</Button>
            <Button variant="primary" loading={savingName()} disabled={!renameValue().trim() || savingName()} onClick={() => void saveRename()}>Save name</Button>
          </>
        }
      >
        <label class="rename-field">
          <span>Skin name</span>
          <TextInput
            value={renameValue()}
            maxLength={80}
            aria-label="Skin name"
            placeholder="e.g. Summer outfit"
            onInput={(e) => setRenameValue(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                void saveRename();
              }
            }}
          />
        </label>
        <Show when={renameError()}>
          <Banner tone="error" icon="error">{renameError()}</Banner>
        </Show>
      </Modal>

      <Modal
        open={tagTarget() !== null}
        title="Edit tags"
        size="sm"
        onClose={() => !savingTags() && setTagTarget(null)}
        dismissable={!savingTags()}
        footer={
          <>
            <Button variant="ghost" disabled={savingTags()} onClick={() => setTagTarget(null)}>Cancel</Button>
            <Button variant="primary" loading={savingTags()} disabled={savingTags()} onClick={() => void saveTags()}>Save tags</Button>
          </>
        }
      >
        <p class="panel-foot">Tags make skins easier to find in search. Use short labels like “winter”, “pvp” or “event”, and give each tag its own color.</p>
        <div class="tag-editor">
          <div class="tag-editor-list">
            <For each={tagDraft()}>
              {(tag) => (
                <span class="skin-tag is-editable" style={`--tag-color:${tag.color}`}>
                  <button type="button" class="skin-tag-color" title="Change tag color" aria-label={`Change color of tag ${tag.name}`} onClick={() => cycleTagColor(tag.name)}>
                    <span class="tag-color-dot" />
                  </button>
                  {tag.name}
                  <button type="button" class="skin-tag-remove" aria-label={`Remove tag ${tag.name}`} onClick={() => removeTag(tag.name)}>
                    <Icon name="x" size={11} />
                  </button>
                </span>
              )}
            </For>
            <Show when={tagDraft().length === 0}>
              <span class="tag-editor-empty">No tags yet — add one below.</span>
            </Show>
          </div>
          <div class="tag-editor-color-row">
            <span class="meta-dim">Color for new tags</span>
            <div class="tag-color-palette" role="group" aria-label="Tag color for new tags">
              <For each={SKIN_TAG_COLORS}>
                {(color) => (
                  <button
                    type="button"
                    class="tag-color-choice"
                    classList={{ 'is-active': tagColor() === color.value }}
                    style={`--tag-color:${color.value}`}
                    aria-label={`Use ${color.label} tag color`}
                    aria-pressed={tagColor() === color.value}
                    title={color.label}
                    onClick={() => setTagColor(color.value)}
                  />
                )}
              </For>
            </div>
          </div>
          <div class="tag-editor-add">
            <TextInput
              value={tagInput()}
              maxLength={24}
              aria-label="Add a tag"
              placeholder="Add a tag…"
              onInput={(e) => setTagInput(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ',') {
                  e.preventDefault();
                  addTag();
                }
              }}
            />
            <Button variant="secondary" icon="plus" disabled={!tagInput().trim()} onClick={() => addTag()}>Add</Button>
          </div>
          <span class="meta-dim">{tagDraft().length}/12 tags · click a tag’s dot to recolor it</span>
        </div>
        <Show when={tagError()}>
          <Banner tone="error" icon="error">{tagError()}</Banner>
        </Show>
      </Modal>
      <ImportLauncherModal open={importOpen()} kind="skins" onClose={() => setImportOpen(false)} />
    </div>
  );
};

export default SkinsPage;

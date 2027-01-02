import { For, Show, createResource, createSignal, onCleanup, onMount, type Component } from 'solid-js';
import { Portal } from 'solid-js/web';
import Icon from './Icon';
import { Banner, Button, EmptyState, Modal, Spinner } from './ui';
import { useApp } from '../lib/app';
import { errorMessage, screenshotSrc } from '../lib/bridge';
import { formatRelativeTime } from '../lib/format';
import { toast } from '../lib/toast';
import { useWorkspace } from '../lib/workspace';
import type { ScreenshotRecord } from '../lib/types';

function formatSize(bytes: number): string {
  if (!bytes) return '0 KB';
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatCaptureTime(ms: number): string {
  return new Date(ms).toLocaleString(undefined, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

const ScreenshotTile: Component<{
  shot: ScreenshotRecord;
  onOpen: () => void;
  onDelete: () => void;
}> = (props) => {
  const app = useApp();
  const [preview, setPreview] = createSignal<string | null>(null);
  const [failed, setFailed] = createSignal(false);
  const [fullSize, setFullSize] = createSignal(false);
  let tileRef: HTMLLIElement | undefined;

  onMount(() => {
    let cancelled = false;
    let observer: IntersectionObserver | null = null;
    const load = async () => {
      const b = app.bridge;
      if (!b.screenshot_thumbnail) {
        if (!cancelled) setPreview(screenshotSrc(props.shot.path));
        return;
      }
      try {
        const thumb = await b.screenshot_thumbnail(props.shot.instance_id, props.shot.filename);
        if (!cancelled) setPreview(screenshotSrc(thumb));
      } catch {
        if (!cancelled) setPreview(screenshotSrc(props.shot.path));
      }
    };
    if (typeof IntersectionObserver === 'undefined' || !tileRef) {
      void load();
    } else {
      observer = new IntersectionObserver(
        (entries) => {
          for (const entry of entries) {
            if (entry.isIntersecting) {
              if (!preview() && !failed()) void load();
            } else if (preview()) {
              // Release decoded thumbnails for tiles far outside the viewport.
              setPreview(null);
              setFullSize(false);
              setFailed(false);
            }
          }
        },
        { rootMargin: '300px' },
      );
      observer.observe(tileRef);
    }
    onCleanup(() => {
      cancelled = true;
      observer?.disconnect();
    });
  });

  function handleImageError() {
    if (!fullSize()) {
      setFullSize(true);
      setPreview(screenshotSrc(props.shot.path));
    } else {
      setFailed(true);
    }
  }

  const caption = () => `${props.shot.instance_name} · ${formatCaptureTime(props.shot.taken_at)}`;

  return (
    <li class="screenshot-tile" ref={tileRef}>
      <button
        type="button"
        class="screenshot-card"
        title={caption()}
        aria-label={`Open screenshot ${props.shot.filename} from ${props.shot.instance_name}`}
        onClick={props.onOpen}
      >
        <span class="screenshot-frame">
          <Show
            when={!failed()}
            fallback={<span class="screenshot-missing"><Icon name="warn" size={18} /> Preview unavailable</span>}
          >
            <Show
              when={preview()}
              fallback={
                <span class="screenshot-missing">
                  <Spinner size={16} />
                </span>
              }
            >
              {(src) => (
                <img
                  src={src()}
                  alt=""
                  loading="lazy"
                  decoding="async"
                  onError={handleImageError}
                />
              )}
            </Show>
          </Show>
        </span>
        <span class="screenshot-info">
          <strong>{props.shot.instance_name}</strong>
          <span class="meta-dim">
            {formatRelativeTime(props.shot.taken_at)} · {formatSize(props.shot.size)}
          </span>
        </span>
      </button>
      <button
        type="button"
        class="screenshot-delete"
        title="Delete screenshot"
        aria-label={`Delete screenshot ${props.shot.filename} from ${props.shot.instance_name}`}
        onClick={(event) => {
          event.stopPropagation();
          props.onDelete();
        }}
      >
        <Icon name="trash" size={15} />
      </button>
    </li>
  );
};

const ScreenshotGallery: Component<{ instanceId?: string | null }> = (props) => {
  const app = useApp();
  const ws = useWorkspace();
  const [lightbox, setLightbox] = createSignal<ScreenshotRecord | null>(null);
  const [deleteTarget, setDeleteTarget] = createSignal<ScreenshotRecord | null>(null);
  const [deleting, setDeleting] = createSignal(false);
  const [shots, { refetch }] = createResource(
    () => ({ instanceId: props.instanceId ?? null, instances: ws.instances().length, refresh: app.refresh() }),
    (request) => app.bridge.list_screenshots(request.instanceId),
  );

  onMount(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setLightbox(null);
    };
    window.addEventListener('keydown', onKey);
    onCleanup(() => window.removeEventListener('keydown', onKey));
  });

  async function confirmDelete() {
    const shot = deleteTarget();
    if (!shot) return;
    setDeleting(true);
    try {
      await app.bridge.delete_screenshot(shot.instance_id, shot.filename);
      if (lightbox()?.path === shot.path) setLightbox(null);
      setDeleteTarget(null);
      await refetch();
      toast.success('Screenshot deleted', shot.filename);
    } catch (err) {
      toast.error('Could not delete screenshot', errorMessage(err));
    } finally {
      setDeleting(false);
    }
  }

  return (
    <div class="screenshots-gallery">
      <div class="screenshots-toolbar">
        <div class="screenshots-toolbar-text">
          <strong>{props.instanceId ? 'Instance screenshots' : 'All screenshots'}</strong>
          <span class="meta-dim">
            <Show when={!shots.loading} fallback="Scanning game folders…">
              {shots()?.length ?? 0} capture{(shots()?.length ?? 0) === 1 ? '' : 's'}
            </Show>
          </span>
        </div>
        <Button size="sm" icon="refresh" loading={shots.loading} onClick={() => void refetch()}>
          Refresh
        </Button>
      </div>

      <Show when={shots.error}>
        <Banner tone="warn" icon="warn" action={<Button size="sm" icon="refresh" onClick={() => void refetch()}>Retry</Button>}>
          Could not read screenshots: {errorMessage(shots.error)}
        </Banner>
      </Show>

      <Show when={shots.loading && !shots()}>
        <div class="screenshots-loading"><Spinner size={18} /><span>Looking through .minecraft/screenshots…</span></div>
      </Show>

      <Show when={!shots.loading && !shots.error && (shots()?.length ?? 0) === 0}>
        <EmptyState
          icon="image"
          title="No screenshots yet"
          description="Press F2 in Minecraft to capture a screenshot. Tiles appear here automatically with the instance name and capture time."
        />
      </Show>

      <Show when={(shots()?.length ?? 0) > 0}>
        <ul class="screenshot-grid" aria-label="Screenshots">
          <For each={shots()}>
            {(shot) => (
              <ScreenshotTile
                shot={shot}
                onOpen={() => setLightbox(shot)}
                onDelete={() => setDeleteTarget(shot)}
              />
            )}
          </For>
        </ul>
      </Show>

      <Show when={lightbox()}>
        {(shot) => (
          <Portal>
            <div
              class="image-lightbox"
              role="dialog"
              aria-modal="true"
              aria-label={`Screenshot from ${shot().instance_name}`}
              onClick={(event) => {
                if (event.target === event.currentTarget) setLightbox(null);
              }}
            >
              <button type="button" class="image-lightbox-close" aria-label="Close screenshot" onClick={() => setLightbox(null)}>
                <Icon name="close" size={20} />
              </button>
              <img class="image-lightbox-img screenshot-lightbox-img" src={screenshotSrc(shot().path)} alt="" />
              <div class="image-lightbox-caption">
                <strong>{shot().instance_name}</strong> · {formatCaptureTime(shot().taken_at)} · {shot().filename}
              </div>
            </div>
          </Portal>
        )}
      </Show>

      <Modal
        open={deleteTarget() !== null}
        title="Delete screenshot?"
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
          <strong>{deleteTarget()?.filename}</strong> from {deleteTarget()?.instance_name} will be removed from the
          screenshots folder. This cannot be undone.
        </p>
      </Modal>
    </div>
  );
};

export default ScreenshotGallery;

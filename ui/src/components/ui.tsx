import { For, Show, createEffect, createMemo, createSignal, createUniqueId, onCleanup, onMount, splitProps, type Component, type JSX } from 'solid-js';
import { Portal } from 'solid-js/web';
import Icon, { type IconName } from './Icon';

// ── Buttons ───────────────────────────────────────────────────────────────

export const Button: Component<
  JSX.ButtonHTMLAttributes<HTMLButtonElement> & {
    variant?: 'primary' | 'secondary' | 'ghost' | 'danger' | 'outline';
    size?: 'sm' | 'md' | 'lg';
    icon?: IconName;
    loading?: boolean;
  }
> = (props) => {
  // splitProps keeps the remaining props reactive (Solid props are getters;
  // destructuring them directly would snapshot `disabled`, `onClick`, ...).
  const [local, rest] = splitProps(props, ['variant', 'size', 'icon', 'loading', 'class', 'children']);
  return (
    <button
      type="button"
      class={`btn btn-${local.variant ?? 'secondary'} btn-${local.size ?? 'md'} ${local.loading ? 'is-loading' : ''} ${local.class ?? ''}`}
      disabled={props.disabled || local.loading}
      {...rest}
    >
      <Show when={local.icon}>
        <Icon
          name={local.loading ? 'refresh' : local.icon!}
          size={local.size === 'sm' ? 14 : local.size === 'lg' ? 20 : 16}
          class={local.loading ? 'spin' : ''}
        />
      </Show>
      <Show when={local.children}>
        <span class="btn-label">{local.children}</span>
      </Show>
    </button>
  );
};

export const IconButton: Component<
  JSX.ButtonHTMLAttributes<HTMLButtonElement> & { icon: IconName; label: string; active?: boolean; size?: number }
> = (props) => {
  const [local, rest] = splitProps(props, ['icon', 'label', 'active', 'size', 'class']);
  return (
    <button
      type="button"
      class={`icon-btn ${local.active ? 'is-active' : ''} ${local.class ?? ''}`}
      aria-label={local.label}
      title={local.label}
      aria-pressed={local.active === undefined ? undefined : local.active}
      {...rest}
    >
      <Icon name={local.icon} size={local.size ?? 18} />
    </button>
  );
};

// ── Inputs ────────────────────────────────────────────────────────────────

export const TextInput: Component<
  JSX.InputHTMLAttributes<HTMLInputElement> & { icon?: IconName; clearable?: boolean; onClear?: () => void; label?: string }
> = (props) => {
  // splitProps keeps `value`, `onInput`, `disabled`, ... reactive.
  const [local, rest] = splitProps(props, ['icon', 'clearable', 'onClear', 'label', 'class']);
  return (
    <div class={`input-wrap ${local.class ?? ''}`}>
      <Show when={local.icon}>
        <Icon name={local.icon!} size={16} class="input-icon" />
      </Show>
      <input class={`input ${local.icon ? 'has-icon' : ''}`} aria-label={local.label} {...rest} />
      <Show when={local.clearable && (props.value as string)?.length}>
        <button
          type="button"
          class="input-clear"
          aria-label="Clear"
          onClick={() => {
            local.onClear?.();
            (rest.onInput as any)?.({ currentTarget: { value: '' } });
          }}
        >
          <Icon name="close" size={14} />
        </button>
      </Show>
    </div>
  );
};

export const TextArea: Component<JSX.TextareaHTMLAttributes<HTMLTextAreaElement>> = (props) => (
  <textarea class={`input textarea ${props.class ?? ''}`} {...props} />
);

export const Select: Component<
  JSX.SelectHTMLAttributes<HTMLSelectElement> & { options: { value: string; label: string; disabled?: boolean }[] }
> = (props) => {
  const { options, class: klass, ...rest } = props;
  let select!: HTMLSelectElement;
  createEffect(() => {
    if (props.value === undefined) return;
    const next = String(props.value ?? '');
    if (select.value !== next) select.value = next;
  });
  return (
    <div class={`select-wrap ${klass ?? ''}`}>
      <select ref={select} class="input select" {...rest}>
        <For each={options}>{(o) => <option value={o.value} disabled={o.disabled}>{o.label}</option>}</For>
      </select>
      <Icon name="chevron-down" size={14} class="select-chevron" />
    </div>
  );
};

export const Toggle: Component<{
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  label: string;
  size?: 'sm' | 'md';
}> = (props) => (
  <button
    type="button"
    role="switch"
    aria-checked={props.checked}
    aria-label={props.label}
    class={`toggle toggle-${props.size ?? 'md'} ${props.checked ? 'is-on' : ''}`}
    disabled={props.disabled}
    onClick={() => props.onChange(!props.checked)}
  >
    <span class="toggle-thumb" />
  </button>
);

export const Checkbox: Component<{ checked: boolean; onChange: (next: boolean) => void; label: string; disabled?: boolean }> = (props) => (
  <label class={`checkbox ${props.disabled ? 'is-disabled' : ''}`}>
    <input
      type="checkbox"
      checked={props.checked}
      disabled={props.disabled}
      onChange={(e) => props.onChange(e.currentTarget.checked)}
    />
    <span class="checkbox-box" aria-hidden="true">
      <Show when={props.checked}>
        <Icon name="check" size={12} />
      </Show>
    </span>
    <span>{props.label}</span>
  </label>
);

export const Field: Component<{ label: string; hint?: JSX.Element; error?: string | null; children: JSX.Element; forId?: string }> = (props) => (
  <div class="field">
    <label class="field-label" for={props.forId}>
      {props.label}
    </label>
    {props.children}
    <Show when={props.error}>
      <div class="field-error" role="alert">
        {props.error}
      </div>
    </Show>
    <Show when={props.hint && !props.error}>
      <div class="field-hint">{props.hint}</div>
    </Show>
  </div>
);

export const Segmented: Component<{
  value: string;
  options: { value: string; label: string; icon?: IconName; disabled?: boolean; title?: string }[];
  onChange: (value: string) => void;
  size?: 'sm' | 'md';
  ariaLabel: string;
}> = (props) => (
  <div class={`segmented segmented-${props.size ?? 'md'}`} role="tablist" aria-label={props.ariaLabel}>
    <For each={props.options}>
      {(o) => (
        <button
          type="button"
          role="tab"
          aria-selected={props.value === o.value}
          class={`segmented-item ${props.value === o.value ? 'is-active' : ''}`}
          disabled={o.disabled}
          title={o.title}
          onClick={() => props.onChange(o.value)}
        >
          <Show when={o.icon}>
            <Icon name={o.icon!} size={14} />
          </Show>
          {o.label}
        </button>
      )}
    </For>
  </div>
);

export const Badge: Component<{
  tone?: 'neutral' | 'green' | 'blue' | 'amber' | 'red' | 'purple';
  children: JSX.Element;
  icon?: IconName;
  title?: string;
  class?: string;
}> = (props) => (
  <span class={`badge badge-${props.tone ?? 'neutral'} ${props.class ?? ''}`} title={props.title}>
    <Show when={props.icon}>
      <Icon name={props.icon!} size={12} />
    </Show>
    {props.children}
  </span>
);

// ── Progress & states ─────────────────────────────────────────────────────

export const ProgressBar: Component<{ value: number; label?: string; indeterminate?: boolean }> = (props) => {
  const percent = () => (props.indeterminate || props.value < 0 ? null : Math.round(Math.max(0, Math.min(1, props.value)) * 100));
  return (
    <div
      class={`progress ${percent() === null ? 'is-indeterminate' : ''}`}
      role="progressbar"
      aria-label={props.label ?? 'Progress'}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent() ?? undefined}
    >
      <div class="progress-fill" style={percent() === null ? undefined : { transform: `scaleX(${(percent() ?? 0) / 100})` }} />
    </div>
  );
};

export const Spinner: Component<{ size?: number; label?: string }> = (props) => (
  <span class="spinner" style={{ width: `${props.size ?? 18}px`, height: `${props.size ?? 18}px` }} role="status" aria-label={props.label ?? 'Loading'} />
);

export const Skeleton: Component<{ width?: string; height?: string; radius?: string; class?: string }> = (props) => (
  <div class={`skeleton ${props.class ?? ''}`} style={{ width: props.width ?? '100%', height: props.height ?? '16px', 'border-radius': props.radius }} aria-hidden="true" />
);

export const EmptyState: Component<{ icon: IconName; title: string; description?: string; action?: JSX.Element; children?: JSX.Element }> = (props) => (
  <div class="empty-state">
    <div class="empty-icon">
      <Icon name={props.icon} size={30} />
    </div>
    <h3>{props.title}</h3>
    <Show when={props.description}>
      <p>{props.description}</p>
    </Show>
    <Show when={props.action}>
      <div class="empty-action">{props.action}</div>
    </Show>
    {props.children}
  </div>
);

export const Banner: Component<{ tone?: 'info' | 'warn' | 'error' | 'success'; icon?: IconName; children: JSX.Element; action?: JSX.Element; onDismiss?: () => void }> = (props) => (
  <div class={`banner banner-${props.tone ?? 'info'}`} role={props.tone === 'error' ? 'alert' : 'status'}>
    <Icon name={props.icon ?? (props.tone === 'error' ? 'error' : props.tone === 'warn' ? 'warn' : props.tone === 'success' ? 'check' : 'info')} size={16} class="banner-icon" />
    <div class="banner-body">{props.children}</div>
    <Show when={props.action}>{props.action}</Show>
    <Show when={props.onDismiss}>
      <IconButton icon="close" label="Dismiss" size={14} onClick={props.onDismiss} />
    </Show>
  </div>
);

// ── Modal (focus-managed, Esc closes, backdrop click closes) ──────────────

export const Modal: Component<{
  open: boolean;
  title: string;
  onClose: () => void;
  size?: 'sm' | 'md' | 'lg';
  children: JSX.Element;
  footer?: JSX.Element;
  dismissable?: boolean;
}> = (props) => {
  const titleId = createUniqueId();
  let previousFocus: HTMLElement | null = null;
  let panel: HTMLDivElement | undefined;

  createEffect(() => {
    if (typeof document === 'undefined') return;
    if (props.open) {
      previousFocus = document.activeElement as HTMLElement | null;
      queueMicrotask(() => {
        panel?.querySelector<HTMLElement>('[data-autofocus], input, select, textarea, button:not(.modal-close)')?.focus();
      });
    } else {
      previousFocus?.focus?.();
      previousFocus = null;
    }
  });

  const onKey = (e: KeyboardEvent) => {
    if (!props.open) return;
    if (e.key === 'Escape' && props.dismissable !== false) {
      e.stopPropagation();
      props.onClose();
    }
    if (e.key === 'Tab' && panel) {
      const nodes = Array.from(panel.querySelectorAll<HTMLElement>('a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])')).filter(
        (el) => el.offsetParent !== null,
      );
      if (nodes.length === 0) return;
      const first = nodes[0];
      const last = nodes[nodes.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  };

  onMount(() => {
    document.addEventListener('keydown', onKey, true);
    onCleanup(() => document.removeEventListener('keydown', onKey, true));
  });

  return (
    <Show when={props.open}>
      <Portal>
        <div class="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.dismissable !== false && props.onClose()}>
          <div ref={panel} class={`modal modal-${props.size ?? 'md'}`} role="dialog" aria-modal="true" aria-labelledby={titleId}>
            <div class="modal-header">
              <h2 id={titleId}>{props.title}</h2>
              <IconButton icon="close" label="Close dialog" class="modal-close" onClick={props.onClose} />
            </div>
            <div class="modal-body">{props.children}</div>
            <Show when={props.footer}>
              <div class="modal-footer">{props.footer}</div>
            </Show>
          </div>
        </div>
      </Portal>
    </Show>
  );
};

// ── Context menu (keyboard navigable, closes outside/Esc) ──────────────────

export interface MenuItem {
  label: string;
  icon?: IconName;
  danger?: boolean;
  disabled?: boolean;
  hint?: string;
  separatorBefore?: boolean;
  onSelect: () => void;
}

const openMenus = new Set<() => void>();
export function closeAllMenus() {
  for (const close of Array.from(openMenus)) close();
}

export const ContextMenu: Component<{
  open: boolean;
  x: number;
  y: number;
  items: MenuItem[];
  onClose: () => void;
  ariaLabel?: string;
}> = (props) => {
  let menu: HTMLDivElement | undefined;
  const [pos, setPos] = createSignal({ x: props.x, y: props.y });

  createEffect(() => {
    if (props.open) {
      // Clamp inside the viewport after measuring.
      const itemCount = props.items.length;
      const estH = itemCount * 36 + 16;
      const estW = 230;
      const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
      const vh = typeof window !== 'undefined' ? window.innerHeight : 800;
      setPos({ x: Math.min(props.x, vw - estW - 8), y: Math.min(props.y, vh - estH - 8) });
      const handler = (e: MouseEvent) => {
        if (menu && e.target instanceof Node && menu.contains(e.target)) return;
        props.onClose();
      };
      const key = (e: KeyboardEvent) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          props.onClose();
        }
      };
      queueMicrotask(() => {
        const first = menu?.querySelector<HTMLButtonElement>('button:not([disabled])');
        first?.focus();
      });
      document.addEventListener('mousedown', handler, true);
      document.addEventListener('keydown', key);
      const closeFn = props.onClose;
      openMenus.add(closeFn);
      onCleanup(() => {
        openMenus.delete(closeFn);
        document.removeEventListener('mousedown', handler, true);
        document.removeEventListener('keydown', key);
      });
    }
  });

  const move = (dir: 1 | -1) => {
    if (!menu) return;
    const buttons = Array.from(menu.querySelectorAll<HTMLButtonElement>('button:not([disabled])'));
    if (buttons.length === 0) return;
    const idx = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const next = buttons[(idx + dir + buttons.length) % buttons.length];
    next.focus();
  };

  return (
    <Show when={props.open}>
      <Portal>
        <div
          ref={menu}
          class="context-menu"
          role="menu"
          aria-label={props.ariaLabel ?? 'Actions'}
          style={{ left: `${pos().x}px`, top: `${pos().y}px` }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              move(1);
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              move(-1);
            }
          }}
        >
          <For each={props.items}>
            {(item) => (
              <>
                <Show when={item.separatorBefore}>
                  <div class="context-sep" role="separator" />
                </Show>
                <button
                  type="button"
                  role="menuitem"
                  class={`context-item ${item.danger ? 'is-danger' : ''}`}
                  disabled={item.disabled}
                  onClick={() => {
                    props.onClose();
                    item.onSelect();
                  }}
                >
                  <Show when={item.icon}>
                    <Icon name={item.icon!} size={15} />
                  </Show>
                  <span>{item.label}</span>
                  <Show when={item.hint}>
                    <kbd>{item.hint}</kbd>
                  </Show>
                </button>
              </>
            )}
          </For>
        </div>
      </Portal>
    </Show>
  );
};

export function useContextMenu() {
  const [state, setState] = createSignal<{ open: boolean; x: number; y: number; items: MenuItem[]; label?: string }>({
    open: false,
    x: 0,
    y: 0,
    items: [],
  });
  return {
    state,
    openAt(e: MouseEvent | KeyboardEvent, items: MenuItem[], label?: string) {
      if ('preventDefault' in e) e.preventDefault();
      let x = 0;
      let y = 0;
      if ('clientX' in e) {
        x = e.clientX;
        y = e.clientY;
      } else if (e.currentTarget instanceof HTMLElement) {
        const r = e.currentTarget.getBoundingClientRect();
        x = r.left;
        y = r.bottom;
      }
      setState({ open: true, x, y, items, label });
    },
    close() {
      setState((s) => ({ ...s, open: false }));
    },
    menu: () => (
      <ContextMenu open={state().open} x={state().x} y={state().y} items={state().items} ariaLabel={state().label} onClose={() => setState((s) => ({ ...s, open: false }))} />
    ),
  };
}

// ── Tooltip-free simple helpers ────────────────────────────────────────────

export const KeyValue: Component<{ label: string; children: JSX.Element }> = (props) => (
  <div class="kv">
    <div class="kv-label">{props.label}</div>
    <div class="kv-value">{props.children}</div>
  </div>
);

export const Avatar: Component<{ name: string; size?: number; tone?: string; src?: string | null }> = (props) => {
  const [failedSrc, setFailedSrc] = createSignal<string | null>(null);
  const showImage = () => !!props.src && failedSrc() !== props.src;
  const initial = createMemo(() => (props.name.trim().split(/\s+/).map((w) => w[0]?.toUpperCase() ?? '').slice(0, 2).join('') || '?'));
  return (
    <span class={`avatar ${props.tone ?? ''}`} style={{ width: `${props.size ?? 36}px`, height: `${props.size ?? 36}px`, 'font-size': `${Math.round((props.size ?? 36) * 0.38)}px` }} aria-hidden="true">
      <Show when={showImage()} fallback={initial()}>
        <img class="avatar-img" src={props.src!} alt="" draggable={false} onError={() => setFailedSrc(props.src ?? null)} />
      </Show>
    </span>
  );
};

import { createSignal } from 'solid-js';

export type ToastKind = 'info' | 'success' | 'error' | 'warning';

export interface ToastItem {
  id: number;
  kind: ToastKind;
  title: string;
  message?: string;
  /** ms, 0 = sticky */
  timeout: number;
}

const [toasts, setToasts] = createSignal<ToastItem[]>([]);
let nextId = 1;
const timers = new Map<number, ReturnType<typeof setTimeout>>();

export { toasts };

export function dismissToast(id: number) {
  const t = timers.get(id);
  if (t) {
    clearTimeout(t);
    timers.delete(id);
  }
  setToasts((list) => list.filter((x) => x.id !== id));
}

export function pushToast(kind: ToastKind, title: string, message?: string, timeout?: number): number {
  const id = nextId++;
  const ms = timeout ?? (kind === 'error' ? 7000 : 3800);
  // Keep at most 5 toasts on screen.
  setToasts((list) => [...list.slice(-4), { id, kind, title, message, timeout: ms }]);
  if (ms > 0) {
    timers.set(
      id,
      setTimeout(() => dismissToast(id), ms),
    );
  }
  return id;
}

export const toast = {
  info: (title: string, message?: string) => pushToast('info', title, message),
  success: (title: string, message?: string) => pushToast('success', title, message),
  error: (title: string, message?: string) => pushToast('error', title, message, 7500),
  warning: (title: string, message?: string) => pushToast('warning', title, message, 6000),
};

export function clearAllToasts() {
  for (const t of timers.values()) clearTimeout(t);
  timers.clear();
  setToasts([]);
}

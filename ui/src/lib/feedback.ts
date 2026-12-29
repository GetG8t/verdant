import { createSignal, onCleanup, onMount, type Accessor } from 'solid-js';

export interface ToastLike {
  kind?: string;
  title: string;
  message?: string;
}

/**
 * Visible-by-default helper for snackbar notifications. Components in this
 * folder pass optional `onNotify`/`toast` signals; the shell renders them.
 */
export function createNotice(): {
  notice: Accessor<ToastLike | null>;
  notify: (kind: ToastLike['kind'], title: string, message?: string) => void;
  clear: () => void;
} {
  const [notice, setNotice] = createSignal<ToastLike | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const notify = (kind: ToastLike['kind'], title: string, message?: string) => {
    setNotice({ kind, title, message });
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => setNotice(null), kind === 'error' ? 7000 : 3600);
  };
  onCleanup(() => timer && clearTimeout(timer));
  return { notice, notify, clear: () => setNotice(null) };
}

/** Extracts a human-readable message from unknown rejected IPC values. */
export function messageOf(err: unknown, fallback = 'Something went wrong'): string {
  if (err == null) return fallback;
  if (typeof err === 'string') return err;
  if (err instanceof Error) return err.message;
  if (typeof err === 'object' && 'message' in (err as object)) return String((err as { message: unknown }).message);
  return fallback;
}

/** Timer hook that cleans itself up. */
export function useInterval(fn: () => void, ms: number, immediate = false) {
  let timer: ReturnType<typeof setInterval> | undefined;
  onMount(() => {
    if (immediate) fn();
    timer = setInterval(fn, ms);
  });
  onCleanup(() => timer && clearInterval(timer));
}

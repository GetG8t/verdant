import { createContext, createSignal, onCleanup, onMount, useContext, type Accessor } from 'solid-js';
import type { Bridge } from './bridge';

export interface AppApi {
  bridge: Bridge;
  version: string;
  /** Incremented after mutations so lists can re-fetch lazily. */
  refresh: Accessor<number>;
  bump(): void;
  navigate(to: string): void;
  route: Accessor<string>;
}

export const AppContext = createContext<AppApi>();

export function useApp(): AppApi {
  const ctx = useContext(AppContext);
  if (!ctx) throw new Error('useApp must be used inside AppProvider');
  return ctx;
}

/** Tiny history-based router on top of the current AppContext. */
export function useRoute(): Accessor<string> {
  const app = useApp();
  return app.route;
}

// Route parsing helpers -----------------------------------------------------

export type ParsedRoute =
  | { name: 'library' }
  | { name: 'instance'; id: string; tab: string }
  | { name: 'browse'; kind?: string }
  | { name: 'screenshots' }
  | { name: 'skins' }
  | { name: 'accounts' }
  | { name: 'settings' };

export function parseRoute(path: string): ParsedRoute {
  const parts = path.replace(/^#/, '').split('?')[0].split('/').filter(Boolean);
  if (parts.length === 0) return { name: 'library' };
  const [head, a, b] = parts;
  if (head === 'instance' && a) return { name: 'instance', id: decodeURIComponent(a), tab: b ?? 'content' };
  if (head === 'browse') return { name: 'browse', kind: a };
  if (head === 'screenshots') return { name: 'screenshots' };
  if (head === 'skins') return { name: 'skins' };
  if (head === 'accounts') return { name: 'accounts' };
  if (head === 'settings') return { name: 'settings' };
  return { name: 'library' };
}

/** Reactive hash router with global history navigation support. */
export function createHashRouter(): { route: Accessor<string>; navigate: (to: string) => void } {
  const read = () => (typeof window === 'undefined' ? '/' : window.location.hash.replace(/^#/, '') || '/');
  const [route, setRoute] = createSignal(read());
  const onHash = () => setRoute(read());
  onMount(() => {
    window.addEventListener('hashchange', onHash);
    window.addEventListener('popstate', onHash);
    onCleanup(() => {
      window.removeEventListener('hashchange', onHash);
      window.removeEventListener('popstate', onHash);
    });
  });
  const navigate = (to: string) => {
    if (typeof window === 'undefined') {
      setRoute(to);
      return;
    }
    const target = to.startsWith('#') ? to : `#${to}`;
    if (read() === target.replace(/^#/, '')) return;
    // pushState keeps the hash URL without letting the browser perform native
    // fragment scrolling, which moves the launcher viewport on tab changes.
    window.history.pushState(null, '', target);
    setRoute(target.replace(/^#/, ''));
  };
  return { route, navigate };
}

/** Framework-free hook for components. */
export function useRouter(): { route: Accessor<string>; navigate: (to: string) => void } {
  const app = useApp();
  return { route: app.route, navigate: app.navigate };
}

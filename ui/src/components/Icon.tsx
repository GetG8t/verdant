import type { Component } from 'solid-js';
import { Dynamic } from 'solid-js/web';

/**
 * Icon set drawn in the Modrinth App spirit: thin 24px strokes on a currentColor
 * palette. Each icon costs only a few path strings and there is no icon package.
 */
export type IconName =
  | 'home' | 'compass' | 'shirt' | 'user' | 'settings' | 'search' | 'play' | 'pause' | 'stop'
  | 'more' | 'plus' | 'trash' | 'copy' | 'download' | 'upload' | 'close' | 'check' | 'x'
  | 'chevron-right' | 'chevron-down' | 'chevron-left' | 'refresh' | 'folder' | 'terminal' | 'bug'
  | 'info' | 'warn' | 'error' | 'sparkles' | 'sun' | 'moon' | 'monitor' | 'key' | 'package'
  | 'film' | 'image' | 'layers' | 'cube' | 'edit' | 'clock' | 'tag' | 'link' | 'external' | 'filter'
  | 'eye' | 'eye-off' | 'rotate' | 'walk' | 'sword' | 'globe' | 'rocket' | 'shield' | 'gamepad';

const P: Record<IconName, string> = {
  home: 'M3 10.5 12 3l9 7.5M5 9.5V21h14V9.5M9 21v-6h6v6',
  compass: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM15.5 8.5l-2 5-5 2 2-5 5-2Z',
  shirt: 'M8 3 4 6l2 4 2-1v12h8V9l2 1 2-4-4-3-2 2h-4L8 3Z',
  user: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8ZM4 21c.8-4 4-6 8-6s7.2 2 8 6',
  settings: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-2.9 1.2v.1a2 2 0 1 1-4 0v-.2a1.7 1.7 0 0 0-2.9-1.1l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0-1.2-2.9h-.1a2 2 0 1 1 0-4h.2a1.7 1.7 0 0 0 1.1-2.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 2.9-1.2v-.1a2 2 0 1 1 4 0v.2a1.7 1.7 0 0 0 2.9 1.1l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0 1.2 2.9h.1a2 2 0 1 1 0 4h-.2a1.7 1.7 0 0 0-1.6 1Z',
  search: 'M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16ZM21 21l-4.3-4.3',
  play: 'M7 4.5v15l12-7.5-12-7.5Z',
  pause: 'M8 5v14M16 5v14',
  stop: 'M6 6h12v12H6z',
  more: 'M5 12h.01M12 12h.01M19 12h.01',
  plus: 'M12 5v14M5 12h14',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6',
  copy: 'M9 9h11v11H9zM5 15H4V4h11v1',
  download: 'M12 4v11M7 10l5 5 5-5M5 20h14',
  upload: 'M12 16V5M7 10l5-5 5 5M5 20h14',
  close: 'M6 6l12 12M18 6 6 18',
  check: 'M4 12.5 9.5 18 20 6.5',
  x: 'M6 6l12 12M18 6 6 18',
  'chevron-right': 'M9 6l6 6-6 6',
  'chevron-down': 'M6 9l6 6 6-6',
  'chevron-left': 'M15 6l-6 6 6 6',
  refresh: 'M20 11A8 8 0 0 0 5.6 7.2L4 9M4 4v5h5M4 13a8 8 0 0 0 14.4 3.8L20 15M20 20v-5h-5',
  folder: 'M3 7a1 1 0 0 1 1-1h5l2 2h9a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V7Z',
  terminal: 'M4 6l5 5-5 5M12 18h8',
  bug: 'M8 8a4 4 0 0 1 8 0v5a4 4 0 0 1-8 0V8ZM8 11H4M20 11h-4M8 5 6 3M16 5l2-2M8 17l-2 2M16 17l2 2M12 8v9',
  info: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM12 11v6M12 7.5h.01',
  warn: 'M12 3 2.5 20h19L12 3ZM12 10v5M12 17.5h.01',
  error: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM9 9l6 6M15 9l-6 6',
  sparkles: 'M12 3l1.6 5L19 9.6l-5.4 1.6L12 16l-1.6-4.8L5 9.6 10.4 8 12 3ZM19 15l.7 2 2 .7-2 .7-.7 2-.7-2-2-.7 2-.7.7-2Z',
  sun: 'M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8ZM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4',
  moon: 'M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5Z',
  monitor: 'M4 5h16v11H4zM8 20h8M12 16v4',
  key: 'M15 7a4 4 0 1 1-3.8 5.2L4 19.4V21H3v-2.8l1.5-1.5L3 15.2l1.5-1.5 1.5 1.5 2.5-2.5A4 4 0 0 1 15 7ZM15.5 7.5h.01',
  package: 'M12 3 3 7.5v9L12 21l9-4.5v-9L12 3ZM3 7.5 12 12l9-4.5M12 12v9M7.5 5.2 16.5 9.8',
  film: 'M4 4h16v16H4zM4 9h16M4 15h16M9 4v16M15 4v16',
  image: 'M4 5h16v14H4zM4 15l4-4 4 4 3-3 5 5M15.5 9h.01',
  layers: 'M12 3 3 8l9 5 9-5-9-5ZM3 13l9 5 9-5',
  cube: 'M12 2.5 3.5 7v10L12 21.5 20.5 17V7L12 2.5ZM3.5 7 12 11.5 20.5 7M12 11.5v10',
  edit: 'M4 20h4L19 9l-4-4L4 16v4ZM13.5 6.5l4 4',
  clock: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM12 7v5l3 2',
  tag: 'M3 12V3h9l9 9-9 9-9-9ZM7.5 7.5h.01',
  link: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1',
  external: 'M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5',
  filter: 'M3 5h18l-7 8v6l-4-2v-4L3 5Z',
  eye: 'M2 12s3.6-6 10-6 10 6 10 6-3.6 6-10 6-10-6-10-6ZM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z',
  'eye-off': 'M3 3l18 18M10.6 6.2A9.8 9.8 0 0 1 12 6c6.4 0 10 6 10 6a17 17 0 0 1-3 3.6M6.3 7.9A17 17 0 0 0 2 12s3.6 6 10 6c1.2 0 2.4-.2 3.4-.6',
  rotate: 'M4 12a8 8 0 1 1 2.3 5.6M4 20v-6h6',
  walk: 'M13 5.5a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3ZM9 22l2-6-3-3 1-5 4 1 2 4 3 1M8 22l2-4M14 22l-1-4',
  sword: 'M14.5 17.5 3 6V3h3l11.5 11.5M13 19l6-6M16 16l4 4M19 21l2-2',
  globe: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18ZM3 12h18M12 3c2.5 2.5 2.5 15 0 18M12 3c-2.5 2.5-2.5 15 0 18',
  rocket: 'M12 15l-3-3c1.5-5 5-8.5 10-9 .5 5-2 8.5-7 10v2ZM9 12l-3 1-2 3 4 1M12 15l-1 3-3 2-1-4M15 8.5h.01',
  shield: 'M12 3 4 6v6c0 4.5 3.4 7.8 8 9 4.6-1.2 8-4.5 8-9V6l-8-3ZM9 12l2 2 4-4.5',
  gamepad: 'M6 8h12a4 4 0 0 1 4 4l-.6 4.2a2.5 2.5 0 0 1-4.4 1.3L15 16H9l-2 1.5a2.5 2.5 0 0 1-4.4-1.3L2 12a4 4 0 0 1 4-4ZM7 10v4M5 12h4M15.5 11h.01M17.5 13h.01',
};

export interface IconProps {
  name: IconName;
  size?: number;
  class?: string;
  'aria-hidden'?: boolean;
  'aria-label'?: string;
}

const Icon: Component<IconProps> = (props) => (
  <svg
    class={`icon ${props.class ?? ''}`}
    width={props.size ?? 18}
    height={props.size ?? 18}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.8"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden={props['aria-label'] ? undefined : (props['aria-hidden'] ?? true)}
    aria-label={props['aria-label']}
    role={props['aria-label'] ? 'img' : undefined}
  >
    <path d={P[props.name]} />
  </svg>
);

/** Dynamic variant for icon names resolved at runtime (menus, filters). */
export const DynIcon: Component<{ name: IconName; size?: number; class?: string }> = (props) => (
  <Dynamic component={Icon} name={props.name} size={props.size} class={props.class} />
);

export default Icon;

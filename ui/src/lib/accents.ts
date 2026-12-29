import type { ContentKind, Loader } from '../lib/types';

/** Accent palette per content kind, shared by cards, badges and tabs. */
export const KIND_ACCENT: Record<string, string> = {
  mod: '#1bd96a',
  modpack: '#c78bfa',
  resourcepack: '#4fb4f6',
  shader: '#f7a64a',
  datapack: '#f472b6',
  world: '#38bdf8',
  unknown: '#9aa3ad',
};

export const KIND_ICON_SLUG: Record<string, string> = {
  mod: 'mod',
  modpack: 'modpack',
  resourcepack: 'resourcepack',
  shader: 'shader',
  datapack: 'datapack',
  world: 'world',
  unknown: 'unknown',
};

export const LOADER_ACCENT: Record<Loader, string> = {
  vanilla: '#c8cdd3',
  fabric: '#dbb067',
  quilt: '#b99bf5',
  forge: '#5e9cf5',
  neoforge: '#ef8c53',
};

export function kindAccent(kind: ContentKind | string): string {
  return KIND_ACCENT[kind] ?? KIND_ACCENT.unknown;
}

export function loaderAccent(loader: string): string {
  return LOADER_ACCENT[loader as Loader] ?? LOADER_ACCENT.vanilla;
}

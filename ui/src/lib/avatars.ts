export interface AvatarPreset {
  id: string;
  label: string;
  url: string;
}

const COLOR_MAP: Record<string, string> = {
  k: '#132017',
  g: '#3fbf5b',
  d: '#1f7a36',
  l: '#8ff2ff',
  c: '#36c9e8',
  b: '#8a5a35',
  p: '#f39ab3',
  w: '#f7f3e8',
  r: '#d9534f',
  o: '#f0a33a',
  y: '#f2d84b',
};

function pixelToSvg(from: string, to: string, rows: string[]): string {
  const rects = rows
    .flatMap((row, y) => [...row].map((char, x) => {
      const color = COLOR_MAP[char];
      return color ? `<rect x="${x}" y="${y}" width="1" height="1" fill="${color}"/>` : '';
    }))
    .join('');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8" shape-rendering="crispEdges"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${from}"/><stop offset="1" stop-color="${to}"/></linearGradient></defs><rect width="8" height="8" fill="url(#g)"/>${rects}</svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

const PRESET_DEFS: { id: string; label: string; from: string; to: string; rows: string[] }[] = [
  {
    id: 'creeper',
    label: 'Creeper',
    from: '#173d2b',
    to: '#0d2b1d',
    rows: [
      '........',
      '.kk..kk.',
      '.kk..kk.',
      '...kk...',
      '..kkkk..',
      '..k..k..',
      '..kkkk..',
      '........',
    ],
  },
  {
    id: 'grass',
    label: 'Grass block',
    from: '#24351f',
    to: '#151e12',
    rows: [
      'gggggggg',
      'gglgglgg',
      'gggggggg',
      'dddddddd',
      'bbbbbbbb',
      'bbbbbbbb',
      'bbbbbbbb',
      'bbbbbbbb',
    ],
  },
  {
    id: 'diamond',
    label: 'Diamond',
    from: '#123347',
    to: '#0b1e2c',
    rows: [
      '........',
      '...ll...',
      '..lcc l..'.replace(' ', ''),
      '.lcccc c.'.replace(' ', ''),
      '.cccccc.',
      '..cccc..',
      '...cc...',
      '........',
    ],
  },
  {
    id: 'frog',
    label: 'Frog',
    from: '#1e3d21',
    to: '#102214',
    rows: [
      '.k....k.',
      '.gggggg.',
      'ggwkkwgg',
      'gggggggg',
      '.gg..gg.',
      '..gggg..',
      '........',
      '........',
    ],
  },
  {
    id: 'pig',
    label: 'Pig',
    from: '#4a2630',
    to: '#2b151b',
    rows: [
      '.pppppp.',
      'pppppppp',
      'pwwwwwwp',
      'pw.ww.wp',
      'pwwkkwwp',
      'pwwwwwwp',
      '.pppppp.',
      '........',
    ],
  },
  {
    id: 'cat',
    label: 'Cat',
    from: '#2d3038',
    to: '#17191d',
    rows: [
      'k..kk..k',
      'kkkkkkkk',
      'kwwwwwwk',
      'kwgwwgwk',
      'kwwppwwk',
      'kwwwwwwk',
      '.kkkkkk.',
      '........',
    ],
  },
  {
    id: 'chicken',
    label: 'Chicken',
    from: '#3c3327',
    to: '#211b14',
    rows: [
      '...rr...',
      '..rrrr..',
      '..wwww..',
      '..wyyw..',
      '..wwww..',
      '..wwww..',
      '...ww...',
      '........',
    ],
  },
  {
    id: 'tnt',
    label: 'TNT',
    from: '#482020',
    to: '#261010',
    rows: [
      'rrrrrrrr',
      'rwwwwwwr',
      'rwrwwrwr',
      'rwwwwwwr',
      'rwrwwrwr',
      'rwwwwwwr',
      'rrrrrrrr',
      '........',
    ],
  },
  {
    id: 'enderman',
    label: 'Enderman',
    from: '#1c1528',
    to: '#0c0912',
    rows: [
      '........',
      '.kk..kk.',
      '.kp..pk.',
      '........',
      '...kk...',
      '..k..k..',
      '........',
      '........',
    ],
  },
  {
    id: 'axolotl',
    label: 'Axolotl',
    from: '#402333',
    to: '#23121b',
    rows: [
      '..pp.pp.',
      '.pppppp.',
      'ppwppwpp',
      'pppppppp',
      '.ppkkpp.',
      '..pppp..',
      '........',
      '........',
    ],
  },
];

export const AVATAR_PRESETS: AvatarPreset[] = PRESET_DEFS.map((preset) => ({
  id: preset.id,
  label: preset.label,
  url: pixelToSvg(preset.from, preset.to, preset.rows),
}));

export function instanceIconUrl(icon: string | null | undefined): string | null {
  if (!icon) return null;
  if (icon.startsWith('preset:')) {
    const id = icon.slice('preset:'.length);
    return AVATAR_PRESETS.find((preset) => preset.id === id)?.url ?? null;
  }
  return icon;
}

export function presetIconValue(id: string): string {
  return `preset:${id}`;
}

export function randomPresetIcon(): string {
  const preset = AVATAR_PRESETS[Math.floor(Math.random() * AVATAR_PRESETS.length)] ?? AVATAR_PRESETS[0];
  return presetIconValue(preset.id);
}

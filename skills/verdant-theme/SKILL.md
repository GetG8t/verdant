---
name: verdant-theme
description: Create a custom Verdant Launcher color theme and deliver it as a ready-to-install ZIP archive. Use when the person asks for a theme for the Verdant Minecraft launcher (red, yellow, Discord-inspired, etc.).
---

# Creating a Verdant Launcher theme

Verdant 0.3.0+ installs custom themes from a data-only ZIP containing `theme.json`.
The deliverable is always a finished **`.zip` file** the person can install directly
from **Settings → Theme library → Install theme (.zip)**.

## Hard requirements

1. Produce a valid ZIP named `<id>-theme.zip` with `theme.json` at the archive root:
   ```text
   my-theme.zip
   └── theme.json
   ```
2. Validate the manifest with the script in "Validation and packaging" below before delivering.
3. Deliver the finished `.zip` as an attachment in the reply (Capy: `files` on `message_user`;
   never paste only the JSON). The person must not need to zip anything themselves.
4. Tell them the install path: Settings → Theme library → Install theme (.zip).

## `theme.json` schema

| Field | Required | Notes |
|---|---|---|
| `id` | yes | 1–40 chars, lowercase ASCII letters, digits, `-` or `_`; must not be a built-in id |
| `name` | yes | Display name, up to 64 characters |
| `author` | no | Shown on the theme card |
| `description` | no | Up to 240 characters |
| `base` | no | `dark` (default) or `light` — fallback palette |
| `colors` | yes | Map of allowed CSS variables to colour values; at least one entry |

Built-in ids to avoid: `dark`, `light`, `system`, `forest`, `ocean`, `ember`, `orchid`.

Allowed colour variables (keys may be written with or without `--`, case-insensitive):

`accent`, `accent-strong`, `accent-ink`, `accent-soft`, `accent-soft-strong`, `accent-ring`,
`bg`, `bg-raised`, `surface`, `surface-2`, `surface-3`, `surface-hover`, `border`, `border-strong`,
`text`, `text-2`, `text-3`, `text-inverse`, `blue`, `purple`, `amber`, `red`, `green`.

Allowed colour values: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb(...)`, `rgba(...)`,
`transparent`, `white`, `black`, `currentcolor`. Anything else (including `var(--accent)`)
is rejected. A complete theme should define all 23 variables for a consistent look.

## Palette design guide

Verdant's UI is token-driven, so every variable matters:

- `accent` / `accent-strong` — primary buttons, active nav item, highlights.
- `accent-ink` — text drawn on top of `accent` (use dark ink for bright accents, white for dark ones).
- `accent-soft` / `accent-soft-strong` — tinted chips and badge backgrounds (~0.12–0.22 alpha).
- `accent-ring` — focus outlines (~0.55 alpha).
- `bg` → `bg-raised` → `surface` → `surface-2` → `surface-3` — layered surfaces from darkest to lightest
  (sidebar, cards, inputs, menus). `surface-hover` sits between `surface` and `surface-2`.
- `border` / `border-strong` — thin dividers and stronger outlines.
- `text` / `text-2` / `text-3` — primary, secondary, muted text. Keep good contrast on all surfaces.
- `text-inverse` — text on inverted/light chips.
- `blue`, `purple`, `amber`, `red`, `green` — semantic status colours.

For a `dark` base, keep `bg` near-black with a hint of the theme hue and keep `text` near-white.
For brand-inspired themes (e.g. Discord), use the brand's real palette (blurple `#5865f2`,
chat-dark `#1e1f22` / `#2b2d31` / `#313338`, text `#f2f3f5`).

Example manifest (`theme.json`):

```json
{
  "id": "crimson",
  "name": "Crimson",
  "author": "Verdant",
  "description": "Deep red surfaces with a hot crimson accent for the whole launcher.",
  "base": "dark",
  "colors": {
    "accent": "#ff4d4d",
    "accent-strong": "#ff6e6e",
    "accent-ink": "#2a0505",
    "accent-soft": "rgba(255, 77, 77, 0.12)",
    "accent-soft-strong": "rgba(255, 77, 77, 0.22)",
    "accent-ring": "rgba(255, 77, 77, 0.55)",
    "bg": "#130707",
    "bg-raised": "#1a0a0a",
    "surface": "#221010",
    "surface-2": "#2c1414",
    "surface-3": "#381a1a",
    "surface-hover": "#291212",
    "border": "#4a2020",
    "border-strong": "#642e2e",
    "text": "#f8eaea",
    "text-2": "#dcb6b6",
    "text-3": "#a98080",
    "text-inverse": "#180505",
    "red": "#ff5c5c"
  }
}
```

## Validation and packaging

Write `theme.json` to a scratch folder (never inside the launcher folder), then run this from the
folder where the ZIP should be saved. It mirrors the launcher's own validator
(`crates/ui/src/themes.rs`) and writes the archive:

```bash
python - <<'EOF'
import json, re, zipfile, os

src = os.path.expanduser('~/.capy/work/my-theme/theme.json')  # adjust path
out = os.path.join(os.getcwd(), 'my-theme.zip')               # adjust name to <id>-theme.zip
data = json.load(open(src, encoding='utf-8'))

allowed = ['accent','accent-strong','accent-ink','accent-soft','accent-soft-strong','accent-ring',
           'bg','bg-raised','surface','surface-2','surface-3','surface-hover','border','border-strong',
           'text','text-2','text-3','text-inverse','blue','purple','amber','red','green']
builtin = ['dark','light','system','forest','ocean','ember','orchid']

def valid_color(v):
    v = v.strip().lower()
    if not v or len(v) > 96:
        return False
    if v in ('transparent', 'white', 'black', 'currentcolor'):
        return True
    if v.startswith('#'):
        h = v[1:]
        return len(h) in (3, 4, 6, 8) and all(c in '0123456789abcdef' for c in h)
    for p in ('rgb(', 'rgba('):
        if v.startswith(p) and v.endswith(')'):
            inner = v[len(p):-1]
            return bool(inner) and all(c.isdigit() or c in ' ,.%/' for c in inner)
    return False

assert re.fullmatch(r'[a-z0-9_-]{1,40}', data['id']) and data['id'] not in builtin
assert data['name'].strip() and len(data['name']) <= 64
assert len(data.get('description', '')) <= 240
assert data.get('base', 'dark') in ('dark', 'light')
for k, v in data['colors'].items():
    assert k.strip().lstrip('-').lower() in allowed, f'bad var {k}'
    assert valid_color(v), f'bad color {k}={v}'

with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
    z.write(src, 'theme.json')
print('OK', data['id'], len(data['colors']), 'colors ->', out)
EOF
```

Deliver the resulting `<id>-theme.zip` to the person via an attachment with a short note on what
palette they got and the install path.

## Troubleshooting

If the theme installs (the card appears and the setting saves) but colours do not change, the launcher
build is stale or applies the theme through an injected `<style>` element that Tauri's nonce-based CSP
blocks. In Verdant's UI, custom theme colours must be applied as CSS custom properties on
`document.documentElement` via CSSOM (`style.setProperty('--bg', value)`, etc.), not through a
runtime-created `<style>` tag. Rebuild `ui/` (`npm run build` in `ui/`) and `verdant-ui.exe`
(`cargo build --release -p verdant-ui`) after fixing `applyTheme` in `ui/src/App.tsx`.

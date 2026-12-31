# Verdant themes

Verdant 0.3.0 ships four extra dark palettes besides **Dark**, **Light**, and **System**:

| Theme | Accent | Character |
|---|---|---|
| Forest | mint green | deep green neutral surfaces |
| Ocean | sky blue | cool blue neutral surfaces |
| Ember | warm orange | dark coffee and amber surfaces |
| Orchid | violet | purple-tinted dark surfaces |

Pick them in **Settings → Theme library**. Custom themes install from a ZIP file in the same card.

## Creating a custom theme

A theme is a data-only ZIP archive. It must contain `theme.json` either at the archive root or inside a single top-level folder.

```text
my-theme.zip
└── theme.json
```

`theme.json` fields:

| Field | Required | Notes |
|---|---|---|
| `id` | yes | 1–40 lowercase ASCII letters, digits, `-` or `_`; must not be a built-in id |
| `name` | yes | Display name, up to 64 characters |
| `author` | no | Shown on the theme card |
| `description` | no | Up to 240 characters |
| `base` | no | `dark` (default) or `light` — controls the fallback palette |
| `colors` | yes | Map of CSS variable names to colour values; at least one entry |

Colours accept hex values (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`), `rgb(...)`, `rgba(...)`, `transparent`, `white`, `black`, or `currentcolor`. Arbitrary CSS is not accepted.

### Allowed colour variables

`accent`, `accent-strong`, `accent-ink`, `accent-soft`, `accent-soft-strong`, `accent-ring`, `bg`, `bg-raised`, `surface`, `surface-2`, `surface-3`, `surface-hover`, `border`, `border-strong`, `text`, `text-2`, `text-3`, `text-inverse`, `blue`, `purple`, `amber`, `red`, `green`.

Keys may be written with or without the leading `--` and are matched case-insensitively.

### Example

```json
{
  "id": "meadow",
  "name": "Meadow",
  "author": "Verdant",
  "description": "Soft daylight greens for long building sessions.",
  "base": "dark",
  "colors": {
    "accent": "#8fd16a",
    "accent-strong": "#a9e086",
    "accent-ink": "#10210a",
    "accent-soft": "rgba(143, 209, 106, 0.12)",
    "accent-soft-strong": "rgba(143, 209, 106, 0.2)",
    "accent-ring": "rgba(143, 209, 106, 0.55)",
    "bg": "#11170f",
    "bg-raised": "#161e14",
    "surface": "#1c2619",
    "surface-2": "#23301f",
    "surface-3": "#2b3a26",
    "surface-hover": "#273522",
    "border": "#33452d",
    "border-strong": "#435a3a",
    "text": "#edf3e8",
    "text-2": "#bfcbb6",
    "text-3": "#8c9984",
    "text-inverse": "#0c1309"
  }
}
```

A ready-to-install copy is provided at [docs/examples/verdant-meadow-theme.zip](examples/verdant-meadow-theme.zip).

## Installing and managing themes

1. Open **Settings → Theme library**.
2. Choose **Install theme (.zip)** and select your archive.
3. Verdant validates `theme.json`, stores the theme as `<data_dir>/themes/<id>.json`, and applies it immediately.
4. Custom themes appear next to the built-in palette cards. Use the trash button on a custom theme card to remove it. Removing the active custom theme returns Verdant to **Dark**.

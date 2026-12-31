# Theme & Scripting Guide

yub4-tify themes are single `.css` files that control colors, radii, spacing, fonts, wallpapers, panel arrangement, and optional sandboxed JavaScript reactivity. Themes work directly in the downloaded app with automatic hot-reload.

## How themes work in yub4-tify

yub4-tify has two built-in interface layouts:

- **Liquid Glass:** Translucent frosted-glass panels over a blurred album backdrop (plus optional **Moving background**, **Desktop behind the glass**, **Glass blur**, **Glass opacity**, and **Dynamic accent from cover art** right in **Settings → Appearance**). Uses the gallery's Liquid Glass themes and `custom.css`.
- **yub4-tify (flat layout):** Fast solid/layered panels with full custom theme support — including custom `.css` files, panel arrangement (`--player: top`, `--library: right`, `--player-cover: record`, etc.), and reactive `<script>` blocks.

### Priority order (lowest -> highest)

When multiple theme sources set the same variable, higher layers win:

1. Layout defaults (`Liquid Glass` or `yub4-tify`)
2. Selected gallery or custom `.css` theme file
3. That theme's `<script>` (`Mystify.theme.set(...)`)
4. Global `custom.css` (**Settings → Appearance → Custom CSS (hot-reload)**)
5. Extension `Mystify.theme.set(...)`
6. Native **Dynamic accent from cover art** toggle (overrides `--accent` while active) and Liquid Glass **Glass blur** / **Glass opacity** sliders

## Creating & editing a theme

### With code

1. Open **Settings → Appearance**, pick the **yub4-tify** layout, then select **Themes**.
2. Click **New theme** (starts from your current look) or pick any gallery theme and click **Change a copy**.
3. Edit the generated `.css` file and save — yub4-tify reloads it automatically within ~1 second.

Use **Edit code** to reopen the file, **Themes folder** to open `<data_dir>/themes`, and **Remove theme** to hide it (renamed to `.bak` so you can recover it anytime).

### Without code

Click **Change without code** below your theme to adjust **Colors**, **Shapes and sizes**, **Arrangement**, and **Font** interactively while yub4-tify writes the `.css` file for you.

## File structure & metadata

Every `.css` file in `<data_dir>/themes/` appears in the theme list:

```css
/*
 * @name Neon Night
 * @author You
 * @layout spotify
 * @about High-contrast city lights after dark.
 */

:root {
  --bg-top: #1b1140;
  --bg-bottom: #07050f;
  --panel: #120c26;
  --raised: #1f163d;
  --hover: #2e2158;
  --text: #f4efff;
  --muted: #b9add9;
  --faint: #7c6ea6;
  --accent: #3df5c4;

  --panel-radius: 14px;
  --card-radius: 12px;
  --button-radius: 8px;
  --cover-radius: 6px;
  --gap: 10px;

  --font: "Segoe UI";
  --wallpaper: url("city.jpg");
  --wallpaper-dim: 40%;
}
```

See the complete starter example: [neon-night.css](examples/neon-night.css), or browse all built-in themes in [`themes/`](../themes).

| Header tag | Purpose |
| --- | --- |
| `@name` | Display name in Settings (defaults to filename) |
| `@author` | Creator name |
| `@layout` | `spotify` for custom themes (`glass` is reserved for built-in Liquid Glass gallery presets) |
| `@about` | Short description shown on the gallery card |

## Complete CSS variable reference

Any omitted variable inherits a sensible default derived from your main palette. Color values accept `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, `hsla()`, and `var(--custom-var)`.

### Colors

| Variable | Controls |
| --- | --- |
| `--bg-top`, `--bg-bottom` | Top-to-bottom window background gradient |
| `--bg-glow` | Ambient background glow (`transparent` disables glow) |
| `--accent` | Active indicators, sliders, highlights, primary accents |
| `--text`, `--muted`, `--faint` | Primary, secondary, and subtle text hierarchy |
| `--ink` | Foreground text/icons drawn on top of bright accent fills |
| `--panel`, `--raised`, `--hover` | Base panel fill, elevated cards/inputs, and hovered card fill (yub4-tify layout) |
| `--panel-border` | Optional border stroke around yub4-tify layout panels |
| `--popup` | Context menus, popovers, and modal dialogs |
| `--button-bg`, `--button-hover-bg`, `--button-color`, `--button-border` | Default button background, hover fill, text/icon color, and border |
| `--button-active-bg`, `--button-active-color` | Selected / active toggle pills and chips |
| `--play-bg`, `--play-color` | Main play/pause button fill and glyph |
| `--icon-color`, `--icon-hover-bg` | Icon-only buttons and their hover capsule |
| `--surface-bg`, `--surface-border` | Cards and Settings sections |

### Shapes & sizes

Values outside the allowed range are automatically clamped so layouts never break:

| Variable | Controls | Range |
| --- | --- | --- |
| `--panel-radius` | Corner radius of panels | `0px` – `40px` |
| `--card-radius` | Corner radius of cards and Settings groups | `0px` – `30px` |
| `--button-radius` | Corner radius of buttons and pills | `0px` – `30px` |
| `--cover-radius` | Corner radius of album covers (scales down on small covers) | `0px` – `40px` |
| `--gap` | Gutter spacing between panels | `4px` – `28px` |
| `--row-height` | Track list row height | `38px` – `64px` |
| `--cover-size` | Card width on Home and shelves | `120px` – `260px` |

### Layout arrangement

First value listed is the default. Most arrangement variables apply to the yub4-tify (`@layout spotify`) layout:

| Variable | Values | Effect |
| --- | --- | --- |
| `--player` | `bottom`, `top` | Moves the player bar below the top bar when set to `top` |
| `--library` | `left`, `right` | Places the library sidebar on the right (auto-hide always opens from the left edge) |
| `--player-frame` | `off`, `on` | Wraps the player bar in its own framed panel |
| `--panel-titles` | `off`, `on` | Displays panel labels along the top border of each panel |
| `--lists` | `plain`, `lines`, `stripes` | Adds divider lines or alternating row shading in track tables |
| `--title-case` | `normal`, `upper`, `lower` | Transforms casing of page and section headings |
| `--player-cover` | `square`, `record` | Turns the player cover into a spinning vinyl record while playing |
| `--player-album` | `off`, `on` | Shows the album name under the artist in the player bar |
| `--backdrop` | `none`, `cover`, `moving` | Shows the blurred playing cover behind panels (`moving` gently drifts while playing) |
| `--page-tint` | `0%` – `100%` | Intensity of the cover color wash at the top of album/playlist/artist pages |
| `--portfolio` | `off`, `on` | The look of the Portfolio theme: a frosted card over the playing cover on Home, in the large player and at the sign-in, and words with thin lines instead of filled buttons |

### Glass & opacity

| Variable | Controls | Example |
| --- | --- | --- |
| `--blur` / `--glass-blur` | Glass backdrop blur radius | `28px` |
| `--glass-opacity` | Glass panel tint strength (`0` – `1`) | `0.24` |
| `--button-opacity` | Button background opacity (`0` – `1`) | `0.85` |
| `--surface-opacity` | Card/surface opacity (`0` – `1`) | `0.75` |
| `--wallpaper-opacity` | Wallpaper visibility (`0` – `1` or `%`) | `0.35` |

### Fonts & wallpaper (theme files only)

| Variable | Controls | Notes |
| --- | --- | --- |
| `--font` | Primary UI font family | Must be installed on your OS (e.g. `"Inter"`, `"JetBrains Mono"`) |
| `--title-font` | Display font for large page headings | Falls back to `--font` |
| `--wallpaper` | `url("image.jpg")` | `png`, `jpg`, or `webp` file inside `<data_dir>/themes/`, up to 16 MB |
| `--wallpaper-dim` | Darkening scrim over the wallpaper | Defaults to `45%` |

A **Custom background** chosen in **Settings → Appearance** takes precedence over a theme's `--wallpaper`.

### Light themes

Whenever `--bg-top` has high luminance (`luma > 0.5`), yub4-tify automatically switches into light-theme mode: borders, hover fills, dividers, and sliders invert to dark tones automatically. Just supply dark values for `--text`, `--muted`, and `--faint`, and verify contrast.

## Reactive theme scripts (`<script>`)

A theme `.css` file can include one `<script>...</script>` block after its CSS rules. The script runs inside a strict UI-only sandbox while the theme is active — it **cannot** control playback, read your library, touch files, or access the network, so users can install scripted themes safely without permission prompts.

```html
:root {
  --bg-top: #101418;
  --bg-bottom: #090c10;
  --panel: #151b22;
  --raised: #1e2630;
  --hover: #273240;
  --text: #eef4fa;
  --muted: #9eb0c2;
  --accent: #8fc7ff;
}

<script>
const { theme, Player, settings } = Mystify;

settings.define([
    { id: "soft", type: "toggle", label: "Soft saturation", default: false },
    { id: "tintPanels", type: "toggle", label: "Tint panels from cover", default: true },
]);

function paint() {
    const cover = Player.data?.item?.color;
    if (!cover) return theme.reset();
    const sat = settings.get("soft") ? 0.35 : 0.85;
    const accent = theme.readable(theme.shade(cover, 0.72, sat), "#151b22", 4.5);
    const next = { accent };
    if (settings.get("tintPanels")) {
        next.bgTop = theme.shade(cover, 0.14, 0.35);
        next.panel = theme.shade(cover, 0.18, 0.30);
    }
    theme.set(next);
}

Player.addEventListener("colorchange", paint);
settings.onChange(paint);
paint();
</script>
```

### Variable name mapping (`CSS` -> `theme.set`)

Drop the leading `--` and convert kebab-case to camelCase:

- `--bg-top` -> `bgTop`, `--bg-bottom` -> `bgBottom`, `--bg-glow` -> `bgGlow`
- `--panel-border` -> `panelBorder`, `--surface-bg` -> `surfaceBg`
- `--button-radius` -> `buttonRadius`, `--cover-radius` -> `coverRadius`, `--row-height` -> `rowHeight`
- `--player-cover` -> `playerCover`, `--panel-titles` -> `panelTitles`, `--page-tint` -> `pageTint`

Each `theme.set({...})` call replaces the previous script overrides; omitted keys fall back to the `.css` file, and color transitions animate smoothly. `--font`, `--title-font`, `--wallpaper`, and `--wallpaper-dim` cannot be modified from `<script>`.

### Script API reference

| API | Purpose |
| --- | --- |
| `theme.set(vars)`, `theme.reset()` | Apply dynamic variable overrides or revert to CSS file defaults |
| `theme.readable(color, bg, minContrast)` | Adjusts `color` lightness until contrast against `bg` meets `minContrast` (default `4.5`) |
| `theme.shade(color, lightness, maxSat)` | Keeps hue of `color` with target lightness (`0..1`) and capped saturation (`0..1`) |
| `theme.mix(a, b, t)` | Linear color blend (`t` in `0..1`) |
| `theme.hsl(hueDeg, sat, light)` | Build a `#rrggbb` color from HSL (`hueDeg` in `0..360`, `sat`/`light` in `0..1`) |
| `theme.contrast(a, b)` | WCAG contrast ratio (`1` to `21`) |
| `Player.data?.item?.color` | Extracted hex color (`#rrggbb`) of the current cover, or `null` |
| `Player.addEventListener(type, fn)` | Listen to `"colorchange"`, `"songchange"`, `"onplaypause"`, `"onprogress"` |
| `Player.getProgressPercent()` | Song progress fraction (`0..1`) |
| `settings.define(fields)`, `settings.get(id)`, `settings.onChange(fn)` | Native options displayed directly under your theme in Settings |
| `new Mystify.Topbar.Button(label, icon, fn)` | Optional quick-toggle button in the top bar (e.g. light/dark switch) |
| `setInterval(fn, ms)` | Periodic updates (e.g. clock-based day/night color drift) |

If your script throws an error, yub4-tify displays the error directly below the theme in **Settings → Appearance**.

## Sharing & submitting to the built-in gallery

- **Quick share (no wallpaper):** Click **Copy theme** in Settings and paste the text anywhere. Recipients copy the text and press **Ctrl+V** inside yub4-tify.
- **Share with wallpaper:** Send the `.css` file together with its image file; recipients drop the `.css` file onto yub4-tify (with the image in the same folder).
- **Add to the built-in gallery:**
  1. Include `@name`, `@author`, `@layout`, and `@about`.
  2. Define at least `--bg-top`, `--bg-bottom`, `--panel`, `--raised`, `--hover`, `--text`, `--muted`, and `--accent` (no `--wallpaper`, since binary wallpapers are not bundled).
  3. Add your file under [`themes/`](../themes) and register it in `FILES` inside [`crates/mystify/src/themes/gallery.rs`](../crates/mystify/src/themes/gallery.rs).
  4. Run `cargo test --locked -p mystify gallery` — this automatically checks readability/contrast on every surface.
  5. Open a pull request with a screenshot.

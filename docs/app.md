# App Architecture & Contributing Guide

yub4-tify is a native Rust desktop application rendered directly on the GPU with `wgpu` through the vendored `rust-glass` UI library — no Electron, no embedded browser, and no DOM.

## Workspace layout

The repository is a Cargo workspace with five crates plus a vendored UI toolkit:

| Crate / Folder | Responsibility |
| --- | --- |
| `crates/mystify` | Desktop application binary: UI layouts, pages, menus, settings, themes, JS extension host, tray, media keys, updater, crash reporting |
| `crates/mystify-core` | Spotify API client, OAuth/DPoP session management, Pathfinder GraphQL & SpClient requests, PlayPlay decryption, catalog/playlist loaders, multi-source lyrics, local files, casting |
| `crates/mystify-player` | Playback state machine: queue, shuffle modes (Random, Balanced, Fresh, Smart), repeat, autoplay, A-B repeat, transitions, track preloading |
| `crates/mystify-audio` | Audio DSP & output: Ogg/FLAC/local decoding, 6/12-band equalizer, audio effects, limiter, loudness normalization, crossfade mixer, FFT spectrum tap, WASAPI/PulseAudio/CoreAudio output |
| `crates/mystify-proto` | Endpoint constants and persisted Spotify GraphQL operation hashes |
| `vendor/rust-glass` | Immediate-mode GPU UI library: `wgpu` renderer, frosted glass shaders (`glass.wgsl`, `blur.wgsl`), text shaping, scroll areas, popups, drag-and-drop, accessibility |
| `themes/` | Built-in gallery themes bundled into the binary |
| `docs/` | Developer guides and ready-to-run extension/theme examples |

### Key modules inside `crates/mystify/src/`

| File / Folder | What lives there |
| --- | --- |
| `main.rs` | Entry point, Tokio runtime startup, window lifecycle, startup error handling |
| `shell.rs` | Liquid Glass main shell layout, global keyboard shortcuts (`keys`, `escape`), overlays, dynamic accent & glass overrides |
| `spotify.rs` | Flat yub4-tify layout (top bar, side panels, sticky headers, record cover animation) |
| `model.rs` | `Route`, `Page`, `Extras` (persisted `interface.json` settings), and `View` (transient UI state) |
| `session.rs` & `session/events.rs` | `Desk` initialization, navigation (`go`, `open`), background `Event` handling, playback sync |
| `worker.rs` | Background `Jobs` runner (page fetches, cover downloads, lyrics, offline downloads, connectivity checks) |
| `pages.rs` | Album, Playlist, Artist, Track, Show, Search, What's New (`Releases`), Cards, and interactive cover art lightbox (`artwork_view`) |
| `discover_weekly.rs` | Spotify-provided Discover Weekly choices, selection/reset requests, confirmed playlist refreshes, and retry state |
| `stage.rs` | Full-Screen / Expanded player, resizable cover/lyrics split, Details panel, Connect/Devices pane, quick stage EQ popover |
| `verse.rs` & `sung.rs` | Synced lyrics rendering, karaoke word/syllable timing, simultaneous overlapping vocal lines, per-song lyric offset |
| `equalizer.rs` | Full Settings EQ card, compact Full-Screen EQ editor, live FFT frequency bars, and ambient Full-Screen visualizer |
| `library.rs` & `sidebar.rs` | Library sidebar (list/grid/rail/auto-hide), drag-and-drop, right-side queue & recently played panels |
| `changes.rs` | Optimistic UI mutations (`Like`, `Add`, `Remove`, `Move`, `Lists`, etc.) with rollback on failure and 30-second undo |
| `menus/` | Context menus (`options.rs`, `submenu.rs`, `actions.rs`, `dialogs.rs`) |
| `settings.rs` & `everyday.rs` | Tabbed Settings pages, Ctrl+F settings search, everyday playback toggles, automatic theme schedule |
| `css.rs` & `themes/` | CSS variable parser, hot-reloading `CssWatcher`, theme gallery (`gallery.rs`), no-code editor (`editor.rs`), file I/O (`files.rs`) |
| `extensions/` | QuickJS sandbox (`engine.rs`), native API bridge (`bridge.rs`), Extensions gallery UI (`ui.rs`) |
| `crash.rs` & `debug_info.rs` | Global panic hook with backtrace & breadcrumbs (`logs/last-crash.log`), privacy-safe `Copy debug info` |
| `i18n/` | Localization loader (`mod.rs`) and 12 translation JSON catalogs (`de.json`, `es.json`, `fr.json`, `hi.json`, `id.json`, `it.json`, `ja.json`, `pl.json`, `pt.json`, `ru.json`, `tr.json`, `zh.json`) |

## How data flows

1. **UI frame (`Desk`)**: The main window thread never blocks on network or disk I/O. Clicking a link or control updates `View` / `Extras` immediately, sends a request via `self.jobs` (`worker.rs`) or `self.player` (`mystify-player`), and redraws on demand.
2. **Background jobs (`worker.rs`)**: Async tasks run on the Tokio runtime and send results back over an `mpsc` channel as `Event` values, processed in `session/events.rs`.
3. **Optimistic mutations (`changes.rs`)**: Likes, playlist edits, pins, and folder moves immediately preview on cached `Page` arcs via `Change::preview`, execute asynchronously via `Change::apply`, and roll back automatically if Spotify rejects the write.
4. **Audio pipeline (`mystify-player` -> `mystify-audio`)**: `PlayerCommand` drives `QueueModel` and track loading (`SpClient::stream_audio`), streaming decrypted Ogg/FLAC audio through the equalizer, effects, loudness normalizer, and crossfade mixer. A lock-free ring buffer (`spectrum.rs`) feeds live FFT bars without allocating on the audio thread.
5. **Theming (`css.rs`)**: Active styles resolve in layers: built-in layout defaults -> chosen preset/file -> theme `<script>` -> `custom.css` -> extension `Mystify.theme` -> `Dynamic accent from cover art` -> Liquid Glass blur/opacity sliders. Always use `text_color()`, `muted_color()`, `accent_color()`, `ink_color()`, and `tone()` so new UI stays readable in both dark and light themes.

## Building & running locally

### Prerequisites

- **Rust** (stable toolchain via [rustup.rs](https://rustup.rs/))
- **Windows:** Visual Studio Build Tools with the *Desktop development with C++* workload (MSVC linker + Windows SDK).
- **Linux:** `pkg-config`, ALSA/PulseAudio, OpenSSL, D-Bus, and Wayland/X11 development headers:
  ```bash
  # Ubuntu / Debian
  sudo apt install build-essential pkg-config libasound2-dev libpulse-dev libssl-dev libdbus-1-dev libxkbcommon-dev libwayland-dev libx11-dev libxcb1-dev
  ```

### Run & test commands

```bash
# Run in debug mode
cargo run -p mystify

# Run in release mode (much faster UI & audio)
cargo run --release -p mystify

# Run the full workspace test suite
cargo test --locked --workspace

# Run rust-glass UI toolkit tests (including doctests)
cargo test --locked --manifest-path vendor/rust-glass/Cargo.toml

# Run targeted tests quickly while iterating
cargo test --locked -p mystify sung::tests
cargo test --locked -p mystify gallery
cargo test --locked -p mystify i18n
```

## Common contributor workflows

Discover Weekly row dismissals live in the account- and playlist-scoped preferences in
hidden_tracks.rs. Spotify's playlist format metadata identifies Discover Weekly independently
of its translated title. Hiding filters both the displayed order and playlist playback, including
the active player's upcoming tracks. Original playlist data, likes and offline snapshots remain
available for restoration. The restore control stays available when every song is hidden.
This is a local preference; it does not remove songs from Spotify or submit recommendation feedback.

### Adding a persistent setting

1. Add the field to `Extras` in `crates/mystify/src/model.rs` (or `everyday::Preferences` in `crates/mystify/src/everyday.rs`) with `#[serde(default)]` so existing `interface.json` files stay backward-compatible.
2. Render the control in `crates/mystify/src/settings.rs`, `themes.rs`, or `everyday.rs`, call `self.save()` on change, and apply any runtime state to `self.player` / `ctx`.
3. Add a unit test verifying default value and JSON round-trip serialization.

### Adding or updating UI translations

1. Wrap user-visible English strings in `tr("...")` or formatted templates in `tf("Hello {name}", &[("name", name)])`.
2. Edit all 12 JSON files in `crates/mystify/src/i18n/` (`de.json`, `es.json`, `fr.json`, `hi.json`, `id.json`, `it.json`, `ja.json`, `pl.json`, `pt.json`, `ru.json`, `tr.json`, `zh.json`). Keep `{placeholder}` names identical to the English key.
3. Run `cargo test --locked -p mystify i18n` — `every_language_has_translations` verifies that all 12 catalogs have matching keys, non-empty values, and matching placeholders.

You can also fix existing translations directly on GitHub with the pencil button without installing Rust.

### Debugging crashes and runtime errors

- Any panic writes a timestamped crash report (panic message, `file:line:col`, thread name, recent sanitized breadcrumbs/errors, and full backtrace) to `<data_dir>/logs/last-crash.log`.
- Open **Settings → System → About** to click **Copy debug info** (includes recent sanitized errors and a summary of `last-crash.log` without leaking paths, usernames, or tokens) or **Open logs folder**.
- For playback or API failures during development, run `cargo run -p mystify` from a terminal to see live stderr output alongside `crash::record_error` entries.

## Pull request checklist

1. Fork the repository and create a focused branch (for example `feat/my-feature` or `fix/my-bug`).
2. Keep each PR focused on one change so it is easy to review.
3. Verify your UI in both **Liquid Glass** and **yub4-tify** layouts, and check light themes if you add custom colors (`tone()`, `text_color()`, `muted_color()`).
4. Run both test commands (`cargo test --locked --workspace` and `cargo test --locked --manifest-path vendor/rust-glass/Cargo.toml`) before opening the PR.
5. Describe what changes for listeners and include a screenshot for visual changes.
6. Leave `LICENSE` and `NOTICE.md` attributions intact.

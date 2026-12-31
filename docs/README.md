# Build for yub4-tify

yub4-tify can be extended, restyled, or modified at three levels depending on what you want to change.

| Goal | What you write | Needs Rust build? | Guide |
| --- | --- | --- | --- |
| Add automation, buttons, menus, shortcuts, or external API hooks | One `.js` file | No (works in the downloaded app) | [Extension Developer Guide](extensions.md) |
| Change colors, corners, spacing, layout placement, fonts, wallpaper, or reactive visuals | One `.css` file (with optional `<script>`) | No (works in the downloaded app) | [Theme & Scripting Guide](themes.md) |
| Change core playback, UI pages, audio DSP, lyrics, casting, or translations | Rust crates or `i18n/*.json` | Yes (except GitHub translation edits) | [App Architecture & Contributing Guide](app.md) |

## Where yub4-tify stores local files

| Platform | App data folder (`<data_dir>`) |
| --- | --- |
| Windows | `%LOCALAPPDATA%\yub4-tify` |
| Linux | `~/.local/share/yub4-tify` (or `$XDG_DATA_HOME/yub4-tify`) |
| macOS | `~/Library/Application Support/yub4-tify` |

Inside `<data_dir>`:

| Path | Purpose |
| --- | --- |
| `extensions/` | Installed `.js` extensions (auto-reloaded on save) |
| `extension-data/` | Per-extension persistent storage and `<file>.log` output |
| `themes/` | Custom `.css` themes and bundled theme wallpapers |
| `custom.css` | Global CSS overrides applied on top of any active theme |
| `logs/` | Crash reports (`last-crash.log` and timestamped `crash-*.log`) |
| `interface.json` | Saved UI, theme, EQ, and playback preferences |

## Extension starter ideas

All of these can be built today with the sandboxed JavaScript API:

| Idea | APIs & permissions |
| --- | --- |
| Lower volume automatically at night | `setInterval`, `Player.setVolume` (`none`) |
| Pause after a chosen number of tracks | `songchange`, `Player.pause`, `settings.define` (`none`) |
| Auto-skip specific artists or short skits | `Player.data.item.artists`, `Player.getDuration`, `Player.next` (`none`) |
| Show BPM and musical key for the playing song | `Mystify.catalog.getTempos`, `showNotification` (`library`) |
| Find duplicate songs in a playlist | `Mystify.playlists.get`, `Mystify.ui.showModal` (`library`) |
| Create a playlist seeded from the current track | `Mystify.playlists.create`, `Mystify.playlists.add` (`playlists`) |
| Scrobble or sync playback to a webhook/service | `fetch`, `songchange` (`network`) |

Extensions cannot add full custom pages, play separate audio streams, read arbitrary local files, or access your Spotify credentials. If your idea needs a new native capability, open a feature request on [GitHub Issues](https://github.com/yub4-arema/yub4-tify/issues).

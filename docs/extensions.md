# Extension Developer Guide

An extension in yub4-tify is a single JavaScript (`.js`) file running inside an isolated QuickJS sandbox. Extensions work with the downloaded yub4-tify app — no Rust toolchain or build step required.

## Quick start

1. Open **Settings → Extensions** in yub4-tify and click **Open folder** (this opens `<data_dir>/extensions`).
2. Create `hello.js`:

   ```js
   // @name Hello
   // @description Shows a notification whenever a new song starts.
   // @version 1.0.0
   // @author You
   // @icon Sparkles
   // @category Playback
   // @permission none

   Mystify.Player.addEventListener("songchange", () => {
       const song = Mystify.Player.data?.item;
       if (song) {
           Mystify.showNotification(`Now playing: ${song.name}`);
       }
   });
   ```

3. Open **Extensions** in yub4-tify, find **Hello**, and toggle it on.
4. Skip to another track — yub4-tify displays the notification.

Saving the `.js` file automatically restarts the extension with your updated code. You can also drag and drop any `.js` file onto the yub4-tify window or use **Add extension…** to install it.

## Header metadata

Header comments at the top of the file populate the card and detail page inside the **Extensions** tab:

| Tag | Required? | Purpose |
| --- | --- | --- |
| `// @name` | Recommended | Display name (defaults to filename) |
| `// @description` | Recommended | Short one-line summary shown in the list/grid |
| `// @about` | Optional | Longer description on the detail page (repeat for multiple paragraphs) |
| `// @version` | Optional | Version label (e.g. `1.2.0`) |
| `// @author` | Optional | Author name or GitHub handle |
| `// @homepage` | Optional | Public `https://` link to your repo or page |
| `// @icon` | Optional | Native icon name (e.g. `Sparkles`, `Heart`, `Clock`, `SkipForward`, `Palette`, `Music`) |
| `// @category` / `@tags` | Optional | Comma-separated badges (e.g. `Playback, Automation`) |
| `// @image` / `@screenshot` | Optional | Preview image filename in `extensions/` or public `https://` image URL |
| `// @example` / `@usage` | Optional | Usage tip shown on the detail page (`Title: details` or plain text; repeatable) |
| `// @permission` | Recommended | Explicit permission list (`none`, `library`, `playlists`, `network`) |

## Permissions & sandbox limits

Controlling playback, adding buttons/menus/shortcuts, storing local data, showing modals, and changing theme colors require **no permissions** (`// @permission none`). Request elevated access explicitly at the top of your file:

| Permission | Grants access to |
| --- | --- |
| `// @permission none` | Player controls, queue viewing/adding, notifications, modals, settings, buttons, menus, shortcuts, local storage, theme colors |
| `// @permission library` | Reading playlists, folders, Liked Songs, catalog tracks/albums/artists, search, track tempos (BPM/key), profile info, and library change events |
| `// @permission playlists` | Creating, editing, moving, and deleting playlists/folders; adding/removing/reordering tracks; liking/unliking songs (automatically includes `library`) |
| `// @permission network` | `fetch()` and `CosmosAsync` requests to public `https://` endpoints |

Combine multiple permissions on one line:

```js
// @permission library, playlists, network
```

If you omit `@permission`, yub4-tify infers permissions from your source code. Explicit declarations are best because users review requested permissions before enabling an extension. If you add a new permission while developing, toggle the extension off and back on to grant it.

### Sandbox boundaries

- Each extension runs in its own isolated QuickJS runtime with a **128 MB** memory cap and **8 MB** persistent storage limit.
- Synchronous code executing for more than **2 seconds** in one tick is interrupted so the app never freezes.
- Extensions cannot access the filesystem, launch external processes, read Spotify OAuth tokens, or reach localhost/private LAN IP ranges via `fetch`.
- The player `...` menu displays up to the first **10** extension buttons.

## Complete API reference

`Mystify` and `Spicetify` point to the same API object. Items marked **`Mystify`-only** are native yub4-tify extensions beyond Spicetify compatibility.

### 1. Player & playback (`Mystify.Player`)

| Method / Property | Description |
| --- | --- |
| `Player.data` | Current playback snapshot (`null` when nothing is loaded): `{ item: { uri, name, artists, album, duration, isLocal, isExplicit, color }, context, nextItems, isPaused, shuffle, repeat }`. Always guard with `Player.data?.item`. |
| `Player.addEventListener(type, fn)` | Subscribe to `"songchange"`, `"colorchange"` (cover color resolved or changed), `"onplaypause"`, or `"onprogress"` (`event.data` is position in ms). |
| `Player.removeEventListener(type, fn)` | Unsubscribe a previously registered listener. |
| `Player.play()`, `pause()`, `togglePlay()` | Control playback state. |
| `Player.next()`, `back()`, `isPlaying()` | Track navigation and status. |
| `Player.seek(to)` | Values `<= 1` seek by fraction (`0.5` = 50%); values `> 1` seek to milliseconds. Also `skipForward(ms)` and `skipBack(ms)`. |
| `Player.getProgress()`, `getProgressPercent()`, `getDuration()`, `formatTime(ms)` | Read progress/duration and format `mm:ss`. |
| `Player.getVolume()`, `setVolume(0..1)`, `toggleMute()`, `getMute()`, `setMute(on)` | Volume and mute controls. |
| `Player.getShuffle()`, `setShuffle(on)` | Read/set shuffle. |
| `Player.getRepeat()`, `setRepeat(0 \| 1 \| 2)` | `0` = off, `1` = context, `2` = single track. |
| `Player.getHeart()`, `setHeart(on)`, `toggleHeart()` | Read/toggle Liked Songs state for the current track. |
| `Player.playUri(uri)` | Play a track, album, playlist, artist, or episode URI. |

### 2. Queue

| Method / Property | Description |
| --- | --- |
| `Mystify.Queue` | Next 50 upcoming tracks in the queue. |
| `Mystify.addToQueue([{ uri }])` | Append one or more tracks to the user queue. |
| `Mystify.playNext(uris)` *(`Mystify`-only)* | Insert URI(s) to play immediately after the current track. |

### 3. Native extension settings (`Mystify.settings`, `Mystify`-only)

Define structured settings that yub4-tify renders natively on your extension's detail page and persists automatically:

```js
Mystify.settings.define([
    { id: "hdr", type: "section", label: "Rules" },
    { id: "enabled", type: "toggle", label: "Auto-skip intros", default: true },
    { id: "minSec", type: "number", label: "Minimum length (seconds)", min: 5, max: 180, step: 5, default: 45 },
    { id: "mode", type: "select", label: "Action", options: ["Skip", "Notify only"], default: "Skip" },
    { id: "blocked", type: "text", label: "Blocked keywords", placeholder: "skit, interlude", default: "" },
    { id: "apiKey", type: "secret", label: "API token", placeholder: "Masked input" },
    { id: "target", type: "playlist", label: "Destination playlist" },
    { id: "status", type: "info", text: "Ready" },
    { id: "run", type: "button", label: "Run now" },
]);

const minSec = Mystify.settings.get("minSec");
Mystify.settings.onChange((id, value) => {
    console.log("Setting changed:", id, value);
});
Mystify.settings.onAction((id) => {
    if (id === "run") Mystify.settings.setInfo("status", "Ran just now!");
});
```

Available methods: `define(fields)`, `get(id)`, `getAll()`, `set(id, value)`, `setInfo(id, text)`, `onChange(fn)`, `onAction(fn)`.

### 4. UI: Notifications, modals, buttons, menus & shortcuts

| API | Description |
| --- | --- |
| `Mystify.showNotification(text, isError)` | Show a toast message (`isError = true` styles it as a warning). |
| `Mystify.ui.showModal(opts)` *(`Mystify`-only)* / `PopupModal.display(opts)` / `PopupModal.hide()` | Open a native dialog with `title`, `text` or `content`, optional `sections: [{ heading, text, items }]`, optional `progress` (`0..1`), and `buttons: [{ id, label, primary, danger, onClick }]`. |
| `new Mystify.Topbar.Button(label, icon, onClick, disabled)` | Adds a button to the player menu (and the top bar in the yub4-tify layout). |
| `new Mystify.Playbar.Button(label, icon, onClick, disabled, active)` | Adds a toggleable button to the player menu. |
| `new Mystify.Menu.Item(name, checked, onClick, icon).register()` | Adds a checkable menu entry with `.setState(checked)` and `.setName(name)`. |
| `new Mystify.ContextMenu.Item(name, onClick, shouldAdd, icon).register()` | Adds an item to track, album, artist, and playlist right-click menus (`onClick(uris)`, `shouldAdd(uris) -> boolean`). |
| `Mystify.Keyboard.registerShortcut("ctrl+shift+k", fn)` / `Mousetrap.bind(...)` | Registers a keyboard shortcut (built-in app shortcuts take precedence). |
| `Mystify.Platform.History` | `push("/album/...")`, `goBack()`, `goForward()`, `listen(fn)`. |
| `Mystify.Platform.ClipboardAPI.copy(text)` | Copies text to the system clipboard. |
| `Mystify.URI` | Helpers such as `URI.fromString(uri)`, `URI.isTrack(uri)`, `URI.isAlbum(uri)`, `URI.isPlaylistV1OrV2(uri)`. |

### 5. Playlists, Library & Catalog (requires `library` or `playlists`)

Wrap async calls in `try / catch` so network or API errors display cleanly:

```js
// @permission library, playlists
async function saveCurrentTo(playlistUri) {
    const uri = Mystify.Player.data?.item?.uri;
    if (!uri) return;
    try {
        await Mystify.playlists.add(playlistUri, [uri]);
        Mystify.showNotification("Saved to playlist");
    } catch (err) {
        Mystify.showNotification(err.message, true);
    }
}
```

- **`Mystify.playlists`** *(`Mystify`-only)*: `list()`, `tree()`, `get(uri, opts)`, `getMetadata(uri)`, `create(name, opts)`, `createFolder(name, opts)`, `renameFolder(uri, name)`, `delete(uri)`, `add(uri, uris, opts)`, `remove(uri, items)`, `move(uri, uids, opts)`, `update(uri, details)`, `resync(uri)`, `onChange(fn)`.
- **`Mystify.library`** *(`Mystify`-only)*: `getTracks(opts)`, `contains(uris)`, `like(uris)`, `unlike(uris)`, `onChange(fn)`.
- **`Mystify.catalog`** *(`Mystify`-only, requires `library`)*: `getTracks(uris)`, `getAlbum(uri)` (includes `label`, `year`), `getArtist(uri)` (includes `bio`, `topCities`, `editorialPlaylists`), `search(query, opts)`, `getTempos(uris)` (BPM & musical key), `getProfile()`.
- **Spicetify-compatible platform APIs**: `Platform.RootlistAPI`, `Platform.PlaylistAPI`, `Platform.LibraryAPI`, and `Platform.CurationAPI` are mapped to the same native bridge.

### 6. Dynamic theme colors (`Mystify.theme`, `Mystify`-only)

Extensions can adjust any theme variable dynamically on top of the active theme and `custom.css`:

```js
Mystify.theme.set({ accent: "#3df5c4", buttonRadius: "8px" });
Mystify.theme.reset();
```

Color helpers: `theme.readable(color, bg, minContrast)`, `theme.shade(color, lightness, maxSat)`, `theme.mix(a, b, t)`, `theme.hsl(hue, sat, light)`, `theme.contrast(a, b)`.

### 7. Storage, networking & standard globals

- **Storage:** `Mystify.LocalStorage.get(k)` / `set(k, v)` / `remove(k)` / `clear()`, or standard `localStorage`.
- **Network** *(requires `// @permission network`)*: `fetch(url, { method, headers, body, signal })` and `CosmosAsync.get(url)`.
- **Standard JS globals:** `URL`, `URLSearchParams`, `AbortController`, `structuredClone`, `DOMException`, `atob`/`btoa`, `setTimeout`, `setInterval`, `console`, `Promise`, `async`/`await`.

## Spicetify compatibility

Because `Spicetify` aliases `Mystify`, many Spicetify extensions that work with playback, queues, playlists, Liked Songs, context menus, or keyboard shortcuts run with minimal or zero changes. Extensions that rely on browser DOM (`document`, `window`, HTML injection, React/webpack internals) will not run because yub4-tify renders natively on the GPU — port those UI pieces to `Mystify.settings`, `Mystify.ui.showModal`, and `Mystify.theme`.

## Complete example extensions

Download any of these, drop the file onto yub4-tify, and enable it:

| Example | Demonstrates |
| --- | --- |
| [skip-short-songs.js](examples/skip-short-songs.js) | Listening to `songchange` + reading a numeric setting |
| [copy-link.js](examples/copy-link.js) | Adding context-menu actions across songs, albums, artists, and playlists |
| [save-to-playlist.js](examples/save-to-playlist.js) | Adding a button, playlist picker setting, and writing to playlists |
| [skip-explicit.js](../crates/mystify/src/extensions/examples/skip-explicit.js) | Filtering explicit tracks automatically |
| [bookmarks.js](../crates/mystify/src/extensions/examples/bookmarks.js) | Persisting timestamps per track in `LocalStorage` + modal UI |
| [cover-accent.js](../crates/mystify/src/extensions/examples/cover-accent.js) | Reacting to `colorchange` to update theme colors |

## Troubleshooting

- **Logs:** Open your extension in **Extensions** and click **View log** (stored in `<data_dir>/extension-data/<file>.log`). All `console.log` calls and uncaught exceptions appear there.
- **`Player.data` is `null`:** Always use optional chaining (`Mystify.Player.data?.item`) when no song is loaded yet.
- **Permission denied error:** Add the needed `// @permission ...` header and toggle the extension off and back on.
- **Stopped for taking too long:** Break heavy loops into async chunks (`setTimeout(..., 0)`) so no single turn exceeds the 2-second CPU budget.

## Sharing your extension

Publish your `.js` file in a GitHub repository or Gist with `@name`, `@description`, `@version`, `@author`, and `@homepage` filled in so users can drop it straight onto yub4-tify.

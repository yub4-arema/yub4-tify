//! The library: the column that is always there, its cover grid, track tables, local files and settings.
use super::*;
use menus::Menu;
use rust_glass::widgets::scroll::{scroll_offset, scroll_to, set_scroll_offset};
use std::rc::Rc;

/// Library filters. At most four choices; none selected means everything.
pub const KINDS: [&str; 6] = ["Playlists", "Albums", "Artists", "Podcasts", "Audiobooks", "Folders"];

/// Payload carried when dragging one or more songs onto a sidebar playlist, queue, or within
/// the listener's own custom-ordered playlist to rearrange rows.
#[derive(Clone)]
pub struct DraggedSongs {
    pub tracks: Vec<Track>,
    pub reorder: Option<(String, String)>,
}

/// Payload carried when dragging a playlist or folder in the library sidebar to rearrange it.
#[derive(Clone)]
pub struct DraggedLibraryItem {
    pub uri: String,
    pub name: String,
    pub kind: LibraryKind,
    pub art: ImageSet,
}

/// Payload carried when dragging a track-list column header horizontally to reorder columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraggedTrackColumn(pub TrackColumn);

fn track_header_hit(
    ui: &mut Ui,
    key: impl std::hash::Hash,
    area: Rect,
    label: &str,
    direction: Option<bool>,
    draggable: bool,
) -> Response {
    let hint = format!("{}: {label}", tr("Sort by"));
    let (r, _) = hit_with(ui, key, area, |n| {
        n.label(&hint);
        if let Some(desc) = direction {
            n.value(tr(if desc { "Descending" } else { "Ascending" }));
        }
    });
    if r.hovered {
        let hint = if draggable { format!("{hint} · {}", tr("Drag to reorder")) } else { hint };
        tooltip(ui.ctx, r.id, area, &hint);
    }
    r
}

/// A drag release can also be reported as a click. Use the drag state captured before any
/// drop target consumes it, and ignore releases that moved past the drag threshold.
fn header_sort_clicked(ctx: &Context, r: &Response, dragging: bool) -> bool {
    r.clicked() && !dragging
        && (!r.released || ctx.input.pointer.is_some_and(|p| (p - ctx.input.press_origin).length() <= 5.))
}

fn track_sort_arrow(ui: &mut Ui, area: Rect, desc: bool) {
    ui.painter().icon(area.center(), 12., if desc { Icon::ArrowDown } else { Icon::ArrowUp }, accent_color());
}

/// Real Spotify tracks and local audio files can be dragged into playlists (or queue).
pub fn can_drag_track(t: &Track) -> bool {
    t.uri.starts_with("spotify:track:") || local_files::is_local_uri(&t.uri)
}

/// Whether a sidebar library item accepts dropped songs.
fn can_accept_song_drop(i: &LibraryItem) -> bool {
    matches!(i.kind, LibraryKind::LikedSongs | LibraryKind::Playlist)
}

/// Whether a sidebar library item can be dragged to reorder or place in a folder.
fn can_drag_library_item(i: &LibraryItem) -> bool {
    matches!(i.kind, LibraryKind::Playlist | LibraryKind::Folder)
}

/// Horizontal insertion line drawn while dragging a row or sidebar item to reorder it.
fn draw_drop_line(ui: &mut Ui, b: Rect, after: bool) {
    let y = if after { b.bottom() - 1.5 } else { b.top() + 0.5 };
    let line = rect(b.left() + 8., y, (b.width() - 16.).max(12.), 2.5);
    ui.painter().fill(line, 1.25, accent_color());
    ui.painter().fill(
        Rect::from_center_size(vec2(line.left(), line.center().y), Vec2::splat(7.)),
        Corner::Capsule,
        accent_color(),
    );
}

/// Map an original row into the full playback order, keeping repeated URIs distinct.
fn playback_index(order: Option<&[usize]>, source: usize) -> Option<usize> {
    match order {
        Some(order) => order.iter().position(|&i| i == source),
        None => Some(source),
    }
}

/// Project a complete track sort onto the allowed source indices of a filtered list.
pub(crate) fn sorted_subset<'a>(full: &'a [usize], subset: Option<&'a [usize]>) -> std::borrow::Cow<'a, [usize]> {
    use std::borrow::Cow;
    let Some(subset) = subset else { return Cow::Borrowed(full) };
    if std::ptr::eq(subset, full) {
        return Cow::Borrowed(full);
    }
    let mut allowed = vec![false; full.len()];
    for &source in subset {
        if let Some(slot) = allowed.get_mut(source) {
            *slot = true;
        }
    }
    Cow::Owned(full.iter().copied().filter(|&source| allowed.get(source).copied().unwrap_or(false)).collect())
}

#[test]
fn filtered_row_starts_in_the_full_sorted_context() {
    let sorted = [3, 1, 0, 2];
    let filtered = [1, 2];
    assert_eq!(playback_index(Some(&sorted), filtered[1]), Some(3));
    assert_eq!(playback_index(None, filtered[0]), Some(1));
    assert_eq!(playback_index(Some(&sorted), 4), None);
}
#[test]
fn sorted_subsets_keep_only_allowed_rows_in_the_full_order() {
    let full = [3, 1, 0, 2];
    assert_eq!(sorted_subset(&full, Some(&[2, 1])).as_ref(), &[1, 2]);
    assert_eq!(sorted_subset(&full, Some(&[0, 1, 2, 3])).as_ref(), &full);
    let unfiltered = sorted_subset(&full, None);
    assert!(matches!(&unfiltered, std::borrow::Cow::Borrowed(_)));
    assert!(std::ptr::eq(unfiltered.as_ref(), full.as_slice()));
    let unchanged = sorted_subset(&full, Some(&full));
    assert!(matches!(&unchanged, std::borrow::Cow::Borrowed(_)));
    assert!(std::ptr::eq(unchanged.as_ref(), full.as_slice()));
    assert!(sorted_subset(&full, Some(&[])).is_empty());
    assert!(sorted_subset(&[], None).is_empty());
    assert!(sorted_subset(&[], Some(&[0])).is_empty());
}
#[test]
fn sorted_subsets_preserve_distinct_instances_of_the_same_track() {
    let tracks = [
        Track { uri: "spotify:track:repeat".into(), title: "Alpha".into(), ..Default::default() },
        Track { uri: "spotify:track:other".into(), title: "Beta".into(), ..Default::default() },
        Track { uri: "spotify:track:repeat".into(), title: "Alpha".into(), ..Default::default() },
    ];
    let full = playlist_sort_order(&tracks, PlaylistSortSetting { key: PlaylistSort::Title, desc: true });
    let subset = sorted_subset(&full, Some(&[2, 0]));
    assert_eq!(subset.as_ref(), &[0, 2]);
    assert_eq!(playback_index(Some(&full), subset[0]), Some(1));
    assert_eq!(playback_index(Some(&full), subset[1]), Some(2));
}
#[test]
fn sorted_display_and_playback_subsets_keep_their_own_membership() {
    let full = [3, 1, 0, 2];
    let display = sorted_subset(&full, Some(&[2, 1]));
    let playback = sorted_subset(&full, Some(&[0, 1, 2]));
    assert_eq!(display.as_ref(), &[1, 2]);
    assert_eq!(playback.as_ref(), &[1, 0, 2]);
    assert_eq!(playback_index(Some(&playback), display[1]), Some(2));
    assert_eq!(playback_index(Some(&playback), 3), None);
}
#[test]
fn track_header_sorts_once_on_pointer_release() {
    use rust_glass::input::Event::*;
    let mut ctx = Context::new();
    let mut clicks = 0;
    let area = rect(20., 20., 180., 26.);
    for frame in 0..6 {
        let events = match frame {
            1 => vec![PointerMoved(vec2(60., 30.))],
            2 => vec![PointerDown],
            4 => vec![PointerUp],
            _ => vec![],
        };
        ctx.begin_frame(vec2(400., 200.), 1., frame as f64 / 60., &events);
        region(&mut ctx, "headers", area, |ui| {
            let r = track_header_hit(ui, "title", area, "Title", None, false);
            let clicked = header_sort_clicked(ui.ctx, &r, false);
            assert_eq!(clicked, frame == 4);
            clicks += usize::from(clicked);
        });
        ctx.end_frame();
    }
    assert_eq!(clicks, 1);
}
#[test]
fn track_header_drag_stays_suppressed_after_its_drop_is_consumed() {
    use rust_glass::input::Event::*;
    let mut ctx = Context::new();
    let mut clicks = 0;
    let mut drops = 0;
    let area = rect(20., 20., 180., 26.);
    for frame in 0..7 {
        let events = match frame {
            1 | 4 => vec![PointerMoved(vec2(60., 30.))],
            2 => vec![PointerDown],
            3 => vec![PointerMoved(vec2(80., 30.))],
            5 => vec![PointerUp],
            _ => vec![],
        };
        ctx.begin_frame(vec2(400., 200.), 1., frame as f64 / 60., &events);
        region(&mut ctx, "headers", area, |ui| {
            let dragging = ui.ctx.dragged::<DraggedTrackColumn>().is_some();
            if ui.ctx.input.released && dragging {
                let dropped = ui.ctx.take_drop::<DraggedTrackColumn>(area);
                assert_eq!(dropped, Some(DraggedTrackColumn(TrackColumn::Album)));
                assert!(ui.ctx.dragged_id().is_none());
                drops += 1;
            }
            let r = track_header_hit(ui, "album", area, "Album", None, true);
            if frame == 3 {
                assert!(r.held);
                assert!((ui.ctx.input.pointer.unwrap() - ui.ctx.input.press_origin).length() > 5.);
                ui.ctx.start_drag(r.id, Box::new(DraggedTrackColumn(TrackColumn::Album)), Vec2::ZERO, vec2(80., 28.));
            }
            if frame == 5 {
                assert!(r.clicked(), "the header also receives a click after dragging back to its origin");
                assert!(header_sort_clicked(ui.ctx, &r, false), "the captured drag state must suppress this click");
            }
            clicks += usize::from(header_sort_clicked(ui.ctx, &r, dragging));
        });
        ctx.end_frame();
    }
    assert_eq!(drops, 1);
    assert_eq!(clicks, 0);
}
#[test]
fn column_divider_release_does_not_sort_the_overlapping_header() {
    use rust_glass::input::Event::*;
    let mut ctx = Context::new();
    let mut clicks = 0;
    let mut divider_releases = 0;
    let area = rect(20., 20., 180., 26.);
    let divider = rect(190., 20., 12., 26.);
    for frame in 0..6 {
        let events = match frame {
            1 => vec![PointerMoved(vec2(195., 30.))],
            2 => vec![PointerDown],
            3 => vec![PointerMoved(vec2(198., 30.))],
            4 => vec![PointerUp],
            _ => vec![],
        };
        ctx.begin_frame(vec2(400., 200.), 1., frame as f64 / 60., &events);
        region(&mut ctx, "headers", rect(0., 0., 400., 200.), |ui| {
            let r = track_header_hit(ui, "album", area, "Album", None, true);
            clicks += usize::from(header_sort_clicked(ui.ctx, &r, false));
            let id = ui.make_id("divider");
            let divider = ui.interact(id, divider, Sense::Drag);
            divider_releases += usize::from(divider.released);
        });
        ctx.end_frame();
    }
    assert_eq!(divider_releases, 1);
    assert_eq!(clicks, 0);
}
#[test]
fn track_header_supports_keyboard_and_screen_reader_activation() {
    use rust_glass::accessibility::{Action, Role};
    use rust_glass::input::{Event, Key};
    let mut ctx = Context::new();
    ctx.set_accessibility(true);
    let mut clicks = 0;
    let mut header_id = None;
    let area = rect(20., 20., 180., 26.);
    for frame in 0..7 {
        let events = match frame {
            1 => vec![Event::Key(Key::Tab)],
            2 => vec![Event::Key(Key::Enter)],
            4 => vec![Event::Key(Key::Space)],
            5 => vec![Event::Access(header_id.unwrap(), Action::Click)],
            _ => vec![],
        };
        ctx.begin_frame(vec2(400., 200.), 1., frame as f64 / 60., &events);
        region(&mut ctx, "headers", area, |ui| {
            let r = track_header_hit(ui, "title", area, "Title", Some(true), false);
            header_id = Some(r.id);
            let clicked = header_sort_clicked(ui.ctx, &r, false);
            assert_eq!(clicked, matches!(frame, 2 | 4 | 5));
            clicks += usize::from(clicked);
            let node = ui.ctx.access_nodes().iter().find(|n| n.id == r.id).unwrap();
            assert_eq!(node.role, Role::Button);
            assert_eq!(node.label, format!("{}: Title", tr("Sort by")));
            assert_eq!(node.value.as_deref(), Some(tr("Descending")));
            assert!(node.focusable);
        });
        ctx.end_frame();
    }
    assert_eq!(clicks, 3);
}
/// Height of an entry in the column: with its cover, as a line of text, and as a cover in the rail.
const ITEM: f32 = 46.;
const LINE: f32 = 30.;
const RAIL_ITEM: f32 = 54.;
/// Widths that covers in the column come close to, with a name below them and without.
const COVER: f32 = 124.;
const SMALL_COVER: f32 = 80.;

/// A filtered and sorted library, kept until something it is made of changes.
pub struct Found {
    page: Arc<Page>,
    /// How many pages there were for a search. The folders it looks into are among them.
    pages: usize,
    kind: Option<usize>,
    owner: Option<PlaylistOwnerFilter>,
    downloaded: bool,
    sort: LibrarySort,
    q: String,
    items: Rc<Vec<LibraryItem>>,
}
pub(crate) struct LocalAlbum {
    pub album: String,
    pub artist: String,
    pub album_lower: String,
    pub artist_lower: String,
    pub art: ImageSet,
}
pub(crate) struct LocalArtist {
    pub artist: String,
    pub artist_lower: String,
    pub art: ImageSet,
    pub song_count: usize,
}
pub(crate) struct LocalCollectionData {
    pub albums: Vec<LocalAlbum>,
    pub artists: Vec<LocalArtist>,
}
/// Cached album/artist index for a track slice, rebuilt only when the underlying tracks change.
pub struct LocalCollectionIndex {
    ptr: usize,
    len: usize,
    first_uri: String,
    last_uri: String,
    data: Rc<LocalCollectionData>,
}

impl LocalCollectionIndex {
    /// Returns the cached album/artist grouping for `ts`, rebuilding only when the slice changes.
    pub(crate) fn get_or_build(slot: &mut Option<Self>, ts: &[Track]) -> Rc<LocalCollectionData> {
        let ptr = ts.as_ptr() as usize;
        let len = ts.len();
        let first_uri = ts.first().map(|t| t.uri.as_str()).unwrap_or("");
        let last_uri = ts.last().map(|t| t.uri.as_str()).unwrap_or("");
        if let Some(c) = slot.as_ref().filter(|c| {
            c.ptr == ptr && c.len == len && c.first_uri == first_uri && c.last_uri == last_uri
        }) {
            return c.data.clone();
        }
        let mut albums_map: HashMap<(String, String), usize> = HashMap::new();
        let mut albums: Vec<LocalAlbum> = Vec::new();
        let mut artists_map: HashMap<String, usize> = HashMap::new();
        let mut artists: Vec<LocalArtist> = Vec::new();
        for t in ts {
            let artist_trim = t.artist_names.trim();
            let artist_name = if artist_trim.is_empty() {
                "Unknown artist"
            } else {
                artist_trim
            };
            let album_name = t
                .album
                .as_ref()
                .map(|a| a.name.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("Local Files");
            let artist_lower = artist_name.to_lowercase();
            let album_lower = album_name.to_lowercase();
            let akey = (album_lower.clone(), artist_lower.clone());
            if !albums_map.contains_key(&akey) {
                let pos = albums.len();
                albums_map.insert(akey, pos);
                albums.push(LocalAlbum {
                    album: album_name.to_string(),
                    artist: artist_name.to_string(),
                    album_lower,
                    artist_lower: artist_lower.clone(),
                    art: t.art.clone(),
                });
            }
            if let Some(&pos) = artists_map.get(&artist_lower) {
                artists[pos].song_count += 1;
            } else {
                let pos = artists.len();
                artists_map.insert(artist_lower.clone(), pos);
                artists.push(LocalArtist {
                    artist: artist_name.to_string(),
                    artist_lower,
                    art: t.art.clone(),
                    song_count: 1,
                });
            }
        }
        albums.sort_by(|a, b| a.album_lower.cmp(&b.album_lower));
        artists.sort_by(|a, b| a.artist_lower.cmp(&b.artist_lower));
        let data = Rc::new(LocalCollectionData { albums, artists });
        *slot = Some(LocalCollectionIndex {
            ptr,
            len,
            first_uri: first_uri.to_string(),
            last_uri: last_uri.to_string(),
            data: data.clone(),
        });
        data
    }
}
/// How an entry is drawn: a line of text, a cover next to two lines, or just a cover this large.
#[derive(Clone, Copy)]
enum Shape {
    Line,
    Row,
    Cover(f32),
}
/// A track table.
pub struct Rows<'a> {
    pub name: &'a str,
    pub uri: &'a str,
    pub tracks: &'a [Track],
    /// Row order into `tracks`, when the listener sorted the list.
    pub order: Option<&'a [usize]>,
    /// Set for the listener's own playlist: its rows can be moved and removed from the menu.
    pub own: Option<&'a PlaylistPage>,
    pub limit: usize,
    /// Album pages leave covers out, they would all be the same.
    pub art: bool,
}
pub fn item_route(i: &LibraryItem) -> Option<Route> {
    match i.kind {
        LibraryKind::YourEpisodes => Some(Route::item(&format!("spotify:playlist:{YOUR_EPISODES_PLAYLIST_ID}"))),
        LibraryKind::Folder => Some(Route::Library(i.uri.clone())),
        _ => Route::link(&i.uri),
    }
}
/// "Album, Vera Lund": the kind first, then whatever is known.
pub fn item_line(i: &LibraryItem) -> String {
    if i.uri == mystify_core::cloud_import::CLOUD_LOCAL_FILES_PLAYLIST_URI {
        let sep = if css::spotify() { " • " } else { ", " };
        return format!("{}{sep}Spotify", tr("Imported"));
    }
    use LibraryKind::*;
    let raw_kind = match i.kind {
        Playlist => "Playlist",
        Album => "Album",
        Artist => "Artist",
        Show | YourEpisodes | Episode => "Podcast",
        Audiobook => "Audiobook",
        Folder => "Folder",
        LikedSongs | Other => "",
    };
    let kind = tr(raw_kind);
    let count = i.count.filter(|_| i.kind == LikedSongs && i.subtitle.is_empty()).map(|n| {
        let count = n.to_string();
        if n == 1 {
            tf("{count} song", &[("count", &count)])
        } else {
            tf("{count} songs", &[("count", &count)])
        }
    });
    let more = count.as_deref().unwrap_or(&i.subtitle);
    // Spotify repeats the kind for artists, in English whichever language Mystify speaks.
    let more = if more == kind || more == raw_kind || !readable(more) { "" } else { i18n::label(more) };
    [kind, more].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(if css::spotify() { " • " } else { ", " })
}
/// Owners who never chose a name come as a generated id, which tells a reader nothing.
pub fn readable(name: &str) -> bool {
    let generated = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    !(name.len() >= 20 && name.bytes().all(generated) && name.bytes().any(|b| b.is_ascii_digit()))
}
fn item_icon(i: &LibraryItem) -> Icon {
    match i.kind {
        LibraryKind::LikedSongs => Icon::Heart,
        LibraryKind::Folder => Icon::Folder,
        LibraryKind::Artist => Icon::User,
        LibraryKind::Show | LibraryKind::YourEpisodes | LibraryKind::Episode => Icon::Mic,
        _ => Icon::Music,
    }
}
fn item_card(i: &LibraryItem) -> Card {
    let round = i.kind == LibraryKind::Artist;
    let uri = item_route(i).map_or_else(|| i.uri.clone(), |r| r.uri().to_owned());
    let title = item_title(&i.uri, &i.name).to_owned();
    Card { uri, kind: if round { EntityKind::Artist } else { EntityKind::Other }, title, subtitle: item_line(i), art: i.art.clone(), color: i.color, round, track: None }
}
/// Whether an entry belongs under `kind`, an index into [`KINDS`]. Folders hold playlists, so
/// they are under both.
fn fits(i: &LibraryItem, kind: usize) -> bool {
    use LibraryKind::*;
    match kind {
        0 => matches!(i.kind, Playlist | LikedSongs | Folder),
        1 => i.kind == Album,
        2 => i.kind == Artist,
        3 => matches!(i.kind, Show | YourEpisodes | Episode),
        4 => i.kind == Audiobook,
        _ => i.kind == Folder,
    }
}
/// The later of the days an entry was played and saved.
fn used(i: &LibraryItem) -> &str {
    if i.played_at > i.added_at { &i.played_at } else { &i.added_at }
}
/// Sorts by creator: what is yours, then everybody else by name, then what has no creator.
fn creator(i: &LibraryItem) -> (u8, String, String) {
    let by = match i.kind {
        LibraryKind::LikedSongs | LibraryKind::YourEpisodes => "You",
        LibraryKind::Artist => &i.name,
        LibraryKind::Folder => "",
        _ => Some(&*i.subtitle).filter(|s| readable(s)).unwrap_or_default(),
    };
    (if by == "You" { 0 } else if by.is_empty() { 2 } else { 1 }, by.to_lowercase(), i.name.to_lowercase())
}
/// Whether a library entry matches the playlist owner sub-filter (`By you` or `By Spotify`).
fn fits_owner(i: &LibraryItem, owner: PlaylistOwnerFilter) -> bool {
    match owner {
        PlaylistOwnerFilter::ByYou => {
            i.kind == LibraryKind::LikedSongs
                || (i.kind == LibraryKind::Playlist && i.subtitle.eq_ignore_ascii_case("You"))
        }
        PlaylistOwnerFilter::BySpotify => {
            i.kind == LibraryKind::Playlist && i.subtitle.eq_ignore_ascii_case("Spotify")
        }
    }
}
/// Entries of one kind that match `q`, sorted, pinned ones first.
fn filter<'a>(
    all: impl Iterator<Item = &'a LibraryItem>,
    kind: Option<usize>,
    owner: Option<PlaylistOwnerFilter>,
    downloads: Option<&mystify_core::downloads::OfflineManifest>,
    q: &str,
    sort: LibrarySort,
) -> Vec<LibraryItem> {
    let q = q.trim().to_lowercase();
    let mut seen = HashSet::new();
    let owner = owner.filter(|_| kind == Some(0));
    let dedup = !q.is_empty() || downloads.is_some();
    let mut out: Vec<_> = all
        .filter(|i| {
            // Every artist has the subtitle "Artist", so it says nothing about a match.
            kind.is_none_or(|k| fits(i, k))
                && owner.is_none_or(|o| fits_owner(i, o))
                && downloads.is_none_or(|d| d.get(&i.uri).is_some())
                && (q.is_empty() || i.name.to_lowercase().contains(&q) || i.kind != LibraryKind::Artist && i.subtitle.to_lowercase().contains(&q))
        })
        .filter(|i| !dedup || seen.insert(&i.uri))
        .cloned()
        .collect();
    // All of these are stable: what has no date keeps the order Spotify sent.
    match sort {
        LibrarySort::Recents => out.sort_by(|a, b| used(b).cmp(used(a))),
        LibrarySort::Added => out.sort_by(|a, b| b.added_at.cmp(&a.added_at)),
        LibrarySort::Name => out.sort_by_cached_key(|i| i.name.to_lowercase()),
        LibrarySort::Creator => out.sort_by_cached_key(creator),
        LibrarySort::Custom => {}
    }
    // Liked Songs, cloud Local Files, and Your Episodes were never saved on a day, and would end up last for it.
    let undated = |i: &LibraryItem| {
        (matches!(i.kind, LibraryKind::LikedSongs | LibraryKind::YourEpisodes)
            || (i.uri.starts_with("spotify:playlist:37i9dQZE")
                && i.name.eq_ignore_ascii_case("Local Files")))
            && match sort {
                LibrarySort::Recents => used(i).is_empty(),
                LibrarySort::Added => i.added_at.is_empty(),
                _ => false,
            }
    };
    out.sort_by_key(|i| (!i.pinned, !undated(i)));
    out
}

impl Desk {
    /// What the column and the library page show, or the `whole` library for the rail.
    pub fn found(&mut self, whole: bool) -> Option<Rc<Vec<LibraryItem>>> {
        // Folded, the field of the library is gone, and so is what it filtered.
        let q = if whole { "" } else { self.library_filter() }.to_owned();
        let kind = self.v.kind.filter(|_| !whole);
        let owner = self.v.playlist_owner.filter(|_| !whole && kind == Some(0));
        let downloaded = self.v.library_downloaded && !whole;
        self.sorted(whole as usize, &Route::library(), kind, owner, downloaded, q)
    }
    /// What the library is searched for. The field on top of the Spotify version leaves it alone.
    fn library_filter(&self) -> &str {
        if self.v.library_search && !self.v.rail {
            &self.v.library_query
        } else {
            ""
        }
    }
    fn sorted(
        &mut self,
        slot: usize,
        route: &Route,
        kind: Option<usize>,
        owner: Option<PlaylistOwnerFilter>,
        downloaded: bool,
        q: String,
    ) -> Option<Rc<Vec<LibraryItem>>> {
        let page = self.pages.get(route)?.clone();
        let sort = self.extra.library_sort;
        let expand_folders = !q.trim().is_empty() || downloaded;
        let pages = if expand_folders { self.pages.len() } else { 0 };
        if let Some(f) = self.v.found[slot].as_ref().filter(|f| {
            Arc::ptr_eq(&f.page, &page)
                && (f.pages, f.kind, f.owner, f.downloaded, f.sort) == (pages, kind, owner, downloaded, sort)
                && f.q == q
        }) {
            return Some(f.items.clone());
        }
        // A search or Downloaded filter looks into folders too. Those that are not loaded yet join in when they arrive.
        let (mut lists, mut n, mut seen) = (vec![page.clone()], 0, HashSet::new());
        while expand_folders && n < lists.len() {
            if let Page::Library(l) = &*lists[n].clone() {
                for i in l.items.iter().filter(|i| i.kind == LibraryKind::Folder && seen.insert(i.uri.clone())) {
                    let folder = Route::Library(i.uri.clone());
                    if self.errors.contains_key(&folder) && !self.loading.contains_key(&folder) {
                        self.errors.remove(&folder);
                        self.reload(folder.clone());
                    } else {
                        self.ensure(&folder);
                    }
                    lists.extend(self.pages.get(&folder).cloned())
                }
            }
            n += 1
        }
        let cloud_local = (*route == Route::library())
            .then(|| self.extra.cloud_local_playlist.as_ref())
            .flatten()
            .filter(|cloud| {
                !lists.iter().any(|p| match &**p {
                    Page::Library(l) => l.items.iter().any(|i| i.uri == cloud.uri),
                    _ => false,
                })
            });
        let all = lists
            .iter()
            .flat_map(|p| match &**p {
                Page::Library(l) => &l.items[..],
                _ => &[],
            })
            .chain(cloud_local);
        let items = Rc::new(filter(all, kind, owner, downloaded.then_some(&self.downloads), &q, sort));
        self.v.found[slot] = Some(Found { page, pages, kind, owner, downloaded, sort, q, items: items.clone() });
        Some(items)
    }
    fn places(&self) -> [(Icon, &'static str, Route, bool); 3] {
        [
            (Icon::Home, "Home", Route::home(), matches!(self.route, Route::Home(_))),
            (Icon::Clock, "History", Route::Listening, self.route == Route::Listening),
            (Icon::Folder, "Local files", Route::Files, self.route == Route::Files),
        ]
    }
    pub fn visit(&mut self, route: Route) {
        let index = sidebar_index(&route).unwrap_or_default();
        self.navigate_side(route, index)
    }
    pub fn fold_library(&mut self, fold: bool) {
        if self.v.library_narrow {
            self.v.library_open = !fold;
        }
        if fold {
            self.v.searching = false;
        }
        if self.extra.compact != fold {
            self.extra.compact = fold;
            self.save()
        }
    }
    /// Toggles auto-hide (hover-to-reveal) mode for the library sidebar.
    pub fn toggle_auto_hide_sidebar(&mut self) {
        self.extra.auto_hide_sidebar = !self.extra.auto_hide_sidebar;
        // Keep it open while the pointer is still over the button so it hides smoothly on leave.
        self.v.sidebar_hover_open = self.extra.auto_hide_sidebar;
        self.v.sidebar_leave_at = None;
        self.save();
    }
    /// The library column: search, places, and everything saved.
    pub fn shelf(&mut self, ui: &mut Ui) {
        let a = ui.available();
        let w = a.width() - 32.;
        self.history_buttons(ui, sub(a, 8., 12., 68., 36.));
        let dj = self.dj_access == Some(true);
        let mut rx = a.width() - 90.;
        self.dj_button(sub(a, rx, 13., 34., 34.));
        if dj {
            rx -= 34.;
        }
        if self.can_mini_player() {
            if icon(
                ui,
                "mini",
                sub(a, rx, 13., 34., 34.),
                Icon::ArrowsIn,
                tr("Mini player"),
                false,
            ) {
                self.v.mini_requested = true;
            }
            rx -= 34.;
        }
        if icon(
            ui,
            "extensions-tab",
            sub(a, rx, 13., 34., 34.),
            Icon::Layers,
            tr("Extensions"),
            matches!(self.route, Route::Extensions(_)),
        ) {
            self.visit(Route::extensions());
        }
        rx -= 34.;
        if rx >= 74. {
            let releases_rect = sub(a, rx, 13., 34., 34.);
            if icon(
                ui,
                "whats-new-tab",
                releases_rect,
                Icon::Sparkles,
                tr("What's New"),
                self.route == Route::Releases,
            ) {
                self.visit(Route::Releases);
            }
            if self.v.own.has_unseen() && self.route != Route::Releases {
                let dot = Rect::from_center_size(vec2(releases_rect.right() - 7., releases_rect.top() + 7.), Vec2::splat(7.));
                ui.painter().fill(dot, Corner::Capsule, accent_color());
            }
            rx -= 34.;
        }
        if rx >= 74. {
            let tip = if self.extra.auto_hide_sidebar {
                tr("Pin sidebar")
            } else {
                tr("Auto-hide sidebar")
            };
            if icon(
                ui,
                "auto-hide-sidebar",
                sub(a, rx, 13., 34., 34.),
                Icon::Pin,
                tip,
                self.extra.auto_hide_sidebar,
            ) {
                self.toggle_auto_hide_sidebar();
            }
        }
        self.me(ui, sub(a, a.width() - 46., 15., 30., 30.));
        let b = sub(a, 16., 60., w, 48.);
        let cell = (w - 8.) / 3.;
        for (n, (i, label, route, on)) in self.places().into_iter().enumerate() {
            let c = sub(b, n as f32 * (cell + 4.), 0., cell, 48.);
            let (r, h) = hit(ui, label, c, tr(label));
            let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SNAP);
            let color = muted_color().lerp(text_color(), h.max(t));
            ui.painter().fill(c, 14., tone(0.13 * t + 0.07 * h * (1. - t)));
            ui.painter().icon(vec2(c.center().x, c.top() + 17.), 18., i, color);
            center(ui, sub(c, 0., 27., cell, 16.), tr(label), 12., Weight::Medium, color);
            if r.clicked() {
                self.visit(route)
            }
        }
        let b = sub(a, 16., 124., w, 28.);
        let library = tr("Library");
        let name = ui.ctx.measure(library, 17., Weight::Bold).x;
        text(ui, sub(b, 0., 0., name + 4., 28.), library, 17., Weight::Bold, WHITE);
        let r = side_button(ui, "fold", sub(b, name + 8., -2., 40., 32.), Icon::Sidebar, tr("Show covers only"));
        if r.hovered {
            tooltip(ui.ctx, r.id, r.rect, tr("Show covers only"))
        }
        if r.clicked() {
            self.fold_library(true)
        }
        let show_grid_btn = w - name - 48. >= 128.;
        let search_x = if show_grid_btn { w - 124. } else { w - 92. };
        if icon(ui, "search", sub(b, search_x, 0., 28., 28.), Icon::Search, tr("Search in Library"), self.v.library_search) {
            self.search_library(ui.ctx, !self.v.library_search)
        }
        if show_grid_btn {
            let is_grid = self.extra.library_view.is_grid();
            let view_icon = if is_grid { Icon::List } else { Icon::Grid };
            let view_tip = if is_grid { tr("Switch to list view") } else { tr("Switch to grid view") };
            if icon(ui, "toggle-grid", sub(b, w - 92., 0., 28., 28.), view_icon, view_tip, is_grid) {
                self.extra.library_view = self.extra.library_view.toggle_grid();
                self.save();
            }
        }
        self.sort_button(ui, sub(b, w - 60., 0., 28., 28.), tr("Sort and view"));
        if icon(ui, "create", sub(b, w - 28., 0., 28., 28.), Icon::Plus, tr("Create playlist or folder"), false) {
            self.popup(ui.ctx, Menu::Create)
        }
        let mut y = 160.;
        y += self.offline_banner(ui, a, y - 4.);
        if self.v.library_search {
            self.library_field(ui, sub(a, 16., y, w, 36.));
            y += 46.
        }
        let kinds = self.kinds(ui, sub(a, 16., y, w, 28.));
        let bottom = self.update_banner(ui, a);
        self.items(
            ui,
            Rect {
                min: vec2(a.left(), a.top() + y + 8. + kinds),
                max: vec2(a.max.x, a.max.y - bottom),
            },
            false,
        )
    }
    /// Dismissible update button pinned to the bottom of the library sidebar.
    pub fn update_banner(&mut self, ui: &mut Ui, a: Rect) -> f32 {
        let Some(version) = self
            .updater
            .banner_version(&self.extra.dismissed_update)
            .map(str::to_owned)
        else {
            return 0.;
        };
        let card = sub(a, 14., a.height() - 52., (a.width() - 28.).max(80.), 40.);
        let close_rect = Rect::from_center_size(vec2(card.right() - 18., card.center().y), Vec2::splat(26.));
        let main_rect = Rect {
            min: card.min,
            max: vec2((close_rect.left() - 2.).max(card.left() + 40.), card.max.y),
        };
        let label = tf("Update to {version}", &[("version", &version)]);
        let (r, h) = hit(ui, "sidebar-update", main_rect, &label);
        let (cr, ch) = hit(ui, "sidebar-update-dismiss", close_rect, tr("Dismiss"));
        let mut p = ui.painter();
        p.fill(card, 12., accent_color().fade(0.14 + 0.08 * h));
        p.stroke(card, 12., 1., accent_color().fade(0.32 + 0.18 * h));
        p.icon(vec2(card.left() + 18., card.center().y), 16., Icon::Download, accent_color());
        if ch > 0.01 {
            p.fill(close_rect, 8., tone(0.12 * ch));
        }
        p.icon(close_rect.center(), 13., Icon::Close, muted_color().lerp(text_color(), ch));
        drop(p);
        text(
            ui,
            rect(card.left() + 34., card.top(), (main_rect.width() - 36.).max(20.), card.height()),
            &label,
            13.,
            Weight::Semibold,
            WHITE,
        );
        if cr.clicked() {
            self.extra.dismissed_update = version;
            self.save();
            ui.ctx.request_repaint();
        } else if r.clicked() {
            self.updater.check_now();
            ui.ctx.toast(Some(Icon::Download), tr("Checking for updates…"));
            ui.ctx.request_repaint();
        }
        58.
    }
    /// The search field of the library alone.
    pub fn library_field(&mut self, ui: &mut Ui, a: Rect) {
        let r = ui.in_rect("library-find", a, |ui| ui.add(TextEdit::new(&mut self.v.library_query).search().hint(tr("Name or creator")).width(a.width())));
        ui.ctx.access_label(r.id, tr("Library search"));
        if std::mem::take(&mut self.v.library_focus) {
            ui.ctx.set_focus(Some(r.id))
        }
        self.v.library_typing = r.focused;
        self.v.editing |= r.focused
    }
    /// Opens or closes the search of the library alone. It leaves the page next to it as it is.
    pub fn search_library(&mut self, ctx: &mut Context, on: bool) {
        self.v.library_search = on;
        self.v.library_focus = on;
        // It looks into folders, and gets another chance with those that did not load.
        self.errors.retain(|r, _| !matches!(r, Route::Library(u) if !u.is_empty()));
        self.v.library_query.clear();
        self.v.found = Default::default();
        if !on && std::mem::take(&mut self.v.library_typing) {
            ctx.set_focus(None)
        }
    }
    pub fn sort_id() -> Id {
        Id::new("library-sort")
    }
    pub fn rail_menu_id() -> Id {
        Id::new("rail-more")
    }
    pub fn sort_button(&mut self, ui: &mut Ui, a: Rect, label: &str) {
        self.v.library_sort = a;
        let on = ui.ctx.popup_open(Self::sort_id());
        if icon(ui, "sort", a, Icon::Sort, label, on) {
            ui.ctx.toggle_popup(Self::sort_id())
        }
    }
    /// Sort orders, and views of the column. It stays open, so they can be tried one after another.
    pub fn library_menu(&mut self, ctx: &mut Context) {
        let anchor = std::mem::take(&mut self.v.library_sort);
        if anchor.width() < 1. && ctx.popup_open(Self::sort_id()) {
            ctx.set_popup(Self::sort_id(), false)
        }
        // Next to the column, or it would cover what it sorts.
        let at = (!self.v.rail).then(|| vec2(self.v.library_edge.right(), anchor.top()));
        rust_glass::widgets::popup::popup_at(ctx, Self::sort_id(), anchor, at, 208., |ui| {
            let title = |ui: &mut Ui, s: &str| {
                let a = row(ui, 28.);
                text(ui, sub(a, 12., 2., a.width() - 24., 26.), s, 12.5, Weight::Semibold, MUTED)
            };
            let before = (self.extra.library_sort, self.extra.library_view);
            title(ui, tr("Sort by"));
            for (sort, label) in LibrarySort::ALL {
                if ui.add(MenuItem::new(tr(label)).checked(sort == before.0)).clicked() {
                    self.extra.library_sort = sort
                }
            }
            // The page of the library is always a grid.
            if !self.v.rail {
                title(ui, tr("View as"));
                for (view, label, i) in LibraryView::ALL {
                    if ui.add(MenuItem::new(tr(label)).icon(i).checked(view == before.1)).clicked() {
                        self.extra.library_view = view
                    }
                }
            }
            if before != (self.extra.library_sort, self.extra.library_view) {
                self.save()
            }
        })
    }
    /// Secondary navigation and sidebar actions tucked behind `⋯` on the folded rail.
    pub fn rail_menu(&mut self, ctx: &mut Context) {
        let id = Self::rail_menu_id();
        let anchor = std::mem::take(&mut self.v.rail_more);
        if anchor.width() < 1. && ctx.popup_open(id) {
            ctx.set_popup(id, false)
        }
        let at = Some(vec2(anchor.right() + 19., anchor.top()));
        let interactive = ctx.popup_open(id);
        let mut close = false;
        rust_glass::widgets::popup::popup_at(ctx, id, anchor, at, 208., |ui| {
            ui.enabled &= interactive;
            if ui
                .add(
                    MenuItem::new(tr("Library"))
                        .icon(Icon::Library)
                        .checked(matches!(self.route, Route::Library(_))),
                )
                .clicked()
            {
                self.visit(Route::library());
                close = true;
            }
            if ui
                .add(
                    MenuItem::new(tr("History"))
                        .icon(Icon::Clock)
                        .checked(self.route == Route::Listening),
                )
                .clicked()
            {
                self.visit(Route::Listening);
                close = true;
            }
            if ui
                .add(
                    MenuItem::new(tr("Local files"))
                        .icon(Icon::Folder)
                        .checked(self.route == Route::Files),
                )
                .clicked()
            {
                self.visit(Route::Files);
                close = true;
            }
            if ui
                .add(
                    MenuItem::new(tr("Extensions"))
                        .icon(Icon::Layers)
                        .checked(matches!(self.route, Route::Extensions(_))),
                )
                .clicked()
            {
                self.visit(Route::extensions());
                close = true;
            }
            if self.dj_access == Some(true)
                && ui
                    .add(
                        MenuItem::new(tr("DJ X"))
                            .icon(Icon::Sparkles)
                            .checked(self.dj.open),
                    )
                    .clicked()
            {
                self.open_dj();
                close = true;
            }
            let sep = row(ui, 9.);
            ui.painter().fill(
                sub(sep, 10., 4., (sep.width() - 20.).max(1.), 1.),
                0.5,
                tone(0.10),
            );
            if !self.v.library_stuck
                && ui
                    .add(MenuItem::new(tr("Open library")).icon(Icon::Sidebar))
                    .clicked()
            {
                self.fold_library(false);
                close = true;
            }
            let pin_label = if self.extra.auto_hide_sidebar {
                tr("Pin sidebar")
            } else {
                tr("Auto-hide sidebar")
            };
            if ui
                .add(
                    MenuItem::new(pin_label)
                        .icon(Icon::Pin)
                        .checked(self.extra.auto_hide_sidebar),
                )
                .clicked()
            {
                self.toggle_auto_hide_sidebar();
                close = true;
            }
        });
        if close {
            ctx.set_popup(id, false);
        }
    }
    /// The collapsed filter control of the Portfolio library. It names the active filter when
    /// there is one; opening it reveals the same chips the other layouts show all the time.
    pub fn library_filter_button(&mut self, ui: &mut Ui, a: Rect) {
        let owner = match self.v.playlist_owner {
            Some(PlaylistOwnerFilter::ByYou) => Some(tr("By you")),
            Some(PlaylistOwnerFilter::BySpotify) => Some(tr("By Spotify")),
            None => None,
        };
        let label = if let Some(owner) = owner {
            owner.to_string()
        } else if let Some(kind) = self.v.kind {
            tr(KINDS[kind]).to_string()
        } else if self.v.library_downloaded {
            tr("Downloaded").to_string()
        } else {
            tr("Filter").to_string()
        };
        let active = self.v.kind.is_some() || self.v.playlist_owner.is_some() || self.v.library_downloaded;
        let open = self.v.library_filters_open;
        let (r, h) = hit_with(ui, "library-filters", a, |n| {
            n.label(&label).expanded(open);
        });
        ui.painter().fill(a, 8., tone(0.05 * h));
        let c = if active || open { text_color() } else { muted_color().lerp(text_color(), h) };
        text(ui, sub(a, 2., 0., a.width() - 26., a.height()), &label, 12.5, Weight::Semibold, c);
        ui.painter().icon(
            vec2(a.right() - 15., a.center().y),
            15.,
            if open { Icon::ChevronUp } else { Icon::ChevronDown },
            c,
        );
        if active || open {
            ui.painter().fill(rect(a.left() + 2., a.bottom() - 1., a.width() - 4., 1.), 0., accent_color().fade(0.7));
        }
        if r.clicked() {
            self.v.library_filters_open = !open;
        }
    }
    /// Filters for the kinds the library has, in as many lines as they need. Returns their height.
    pub fn kinds(&mut self, ui: &mut Ui, a: Rect) -> f32 {
        let size = 12.5;
        let all = self.library();
        let show_downloaded = self.v.library_downloaded || !self.downloads.is_empty();
        // When Playlists is active, expose "By you", "By Spotify" and "Downloaded" sub-filters right beside it.
        if self.v.kind == Some(0) {
            let mut choices: Vec<(u8, &str, bool)> = vec![(0, tr(KINDS[0]), true)];
            let has_you = self.v.playlist_owner == Some(PlaylistOwnerFilter::ByYou)
                || all.iter().any(|i| fits_owner(i, PlaylistOwnerFilter::ByYou));
            let has_spotify = self.v.playlist_owner == Some(PlaylistOwnerFilter::BySpotify)
                || all.iter().any(|i| fits_owner(i, PlaylistOwnerFilter::BySpotify));
            if has_you {
                choices.push((1, tr("By you"), self.v.playlist_owner == Some(PlaylistOwnerFilter::ByYou)));
            }
            if has_spotify {
                choices.push((2, tr("By Spotify"), self.v.playlist_owner == Some(PlaylistOwnerFilter::BySpotify)));
            }
            if show_downloaded {
                choices.push((3, tr("Downloaded"), self.v.library_downloaded));
            }
            let words: Vec<f32> = choices.iter().map(|(_, label, _)| ui.ctx.measure(label, size, Weight::Semibold).x).collect();
            let spare = (a.width() + 4. - words.iter().map(|w| w + 4.).sum::<f32>()) / words.len().max(1) as f32;
            let pad = if portfolio::on() { 14. } else if spare < 14. { 22. } else { spare.min(28.) };
            let widths: Vec<f32> = words.iter().map(|w| w + pad).collect();
            let at = flow(&widths, 4., a.width() + if portfolio::on() { pad } else { 0. });
            for (n, (tag, label, on)) in choices.into_iter().enumerate() {
                if chip(ui, ("kind-sub", tag), sub(a, at[n].0, at[n].1 as f32 * 32., widths[n], 28.), label, size, on) {
                    match tag {
                        0 => {
                            self.v.kind = None;
                            self.v.playlist_owner = None;
                        }
                        1 => {
                            self.v.playlist_owner = (!on).then_some(PlaylistOwnerFilter::ByYou);
                        }
                        2 => {
                            self.v.playlist_owner = (!on).then_some(PlaylistOwnerFilter::BySpotify);
                        }
                        _ => {
                            self.v.library_downloaded = !on;
                        }
                    }
                }
            }
            return 28. + 32. * at.last().map_or(0, |p| p.1) as f32;
        }
        // The chosen one stays even when nothing is left of its kind, so it can be turned off.
        let mut choices: Vec<(Option<usize>, &str, bool)> = (0..KINDS.len())
            .filter(|k| self.v.kind == Some(*k) || all.iter().any(|i| fits(i, *k)))
            .map(|k| (Some(k), tr(KINDS[k]), self.v.kind == Some(k)))
            .collect();
        if show_downloaded {
            choices.push((None, tr("Downloaded"), self.v.library_downloaded));
        }
        let words: Vec<f32> = choices.iter().map(|(_, label, _)| ui.ctx.measure(label, size, Weight::Semibold).x).collect();
        let spare = (a.width() + 4. - words.iter().map(|w| w + 4.).sum::<f32>()) / words.len().max(1) as f32;
        let pad = if portfolio::on() { 14. } else if spare < 14. { 22. } else { spare.min(28.) };
        let widths: Vec<f32> = words.iter().map(|w| w + pad).collect();
        let at = flow(&widths, 4., a.width() + if portfolio::on() { pad } else { 0. });
        for (n, (kind, label, on)) in choices.into_iter().enumerate() {
            let chip_id = match kind {
                Some(i) => ("kind", i),
                None => ("kind", KINDS.len()),
            };
            if chip(ui, chip_id, sub(a, at[n].0, at[n].1 as f32 * 32., widths[n], 28.), label, size, on) {
                if let Some(i) = kind {
                    self.v.kind = (!on).then_some(i);
                    self.v.playlist_owner = None;
                } else {
                    self.v.library_downloaded = !on;
                }
            }
        }
        28. + 32. * at.last().map_or(0, |p| p.1) as f32
    }
    pub fn items(&mut self, ui: &mut Ui, a: Rect, rail: bool) {
        let route = Route::library();
        let line = sub(a, 16., 4., a.width() - 32., 36.);
        let Some(items) = self.found(rail) else {
            if self.errors.contains_key(&route) {
                if !rail {
                    text(ui, line, tr("Couldn’t load your library"), 13., Weight::Regular, MUTED);
                }
                if icon(ui, "again", sub(a, a.width() * 0.5 - 18., 40., 36., 36.), Icon::Repeat, tr("Try again"), false) {
                    self.reload(route)
                }
            } else {
                ui.in_rect("wait", a.shrink2(vec2(16., 4.)), |ui| {
                    spinner(ui, sub(a, 16., 18., 22., 22.).center(), 1.)
                });
            }
            return;
        };
        if items.is_empty() {
            let q = self.library_filter().trim();
            let what = match (self.v.kind, self.v.library_downloaded) {
                (None, false) => tr("Nothing").to_string(),
                (None, true) => tr("No downloaded items").to_string(),
                (Some(k), false) => {
                    let kind = tr(KINDS[k]);
                    let kind = if i18n::current() == Language::English { kind.to_lowercase() } else { kind.to_string() };
                    tf("No {kind}", &[("kind", &kind)])
                }
                (Some(k), true) => {
                    let kind = tr(KINDS[k]);
                    let kind = if i18n::current() == Language::English { kind.to_lowercase() } else { kind.to_string() };
                    tf("No downloaded {kind}", &[("kind", &kind)])
                }
            };
            let s = if q.is_empty() {
                tf("{what} in your library yet", &[("what", &what)])
            } else {
                tf("{what} in your library for “{q}”", &[("what", &what), ("q", q)])
            };
            text(ui, line, &s, 13., Weight::Regular, MUTED);
            return;
        }
        let (sort, view) = (self.extra.library_sort, self.extra.library_view);
        let (item, rail_item) = if css::spotify() { (64., 64.) } else { (ITEM, RAIL_ITEM) };
        let (shape, h, cols) = match view {
            _ if rail => (Shape::Cover(rail_item - if css::spotify() { 16. } else { 8. }), rail_item, 1),
            LibraryView::CompactList => (Shape::Line, LINE, 1),
            LibraryView::CompactGrid => {
                let w = a.width() - 24.;
                let cols = (w / (SMALL_COVER + 8.)).round().max(2.) as usize;
                (Shape::Cover(w / cols as f32 - 8.), w / cols as f32, cols)
            }
            _ => (Shape::Row, item, 1),
        };
        self.v.shelf_row = self.v.shelf_row.min(items.len() - 1);
        let mut moved = None;
        ui.in_rect("list", a, |ui| {
            ui.spacing = 0.;
            let grid = !rail && view == LibraryView::Grid;
            let key = ui.make_id("filter");
            let now = if rail {
                Id::new(sort)
            } else {
                Id::new((self.v.kind, self.v.playlist_owner, self.v.library_downloaded, &self.v.query, &self.v.library_query, sort, view))
            };
            if ui.ctx.try_get::<Id>(key) != Some(now) {
                ui.ctx.set(key, now);
                set_scroll_offset(ui, if grid { "covers" } else { "items" }, Vec2::ZERO);
                self.v.shelf_row = 0
            }
            if grid {
                // The filter stays, so several matches can be opened in a row.
                let q = self.v.query.clone();
                ScrollArea::new().id("covers").content_width(a.width() - 32.).fade(8., 24.).insets(6., 16.).show(ui, |ui| self.covers(ui, &items, COVER));
                self.v.query = q;
                return;
            }
            ScrollArea::new().id("items").fade(8., 24.).insets(0., 12.).show_rows(ui, h, items.len().div_ceil(cols), |ui, range| {
                for line in range {
                    let b = row(ui, h);
                    for n in line * cols..((line + 1) * cols).min(items.len()) {
                        let c = if cols > 1 { sub(b, 12. + (n % cols) as f32 * h, 0., h, h) } else { b.shrink2(vec2(8., 0.)) };
                        if let Some(step) = self.item(ui, c, &items[n], n, shape, cols) {
                            let next = n.saturating_add_signed(step).min(items.len() - 1);
                            self.v.shelf_row = next;
                            ui.ctx.set_focus(Some(ui.make_id(("item", &items[next].uri))));
                            moved = Some((next / cols) as f32 * h)
                        }
                    }
                }
            });
            if let Some(y) = moved {
                let at = scroll_offset(ui, "items").y;
                let lo = (y + h * 2. - a.height()).max(0.).min(y);
                scroll_to(ui, "items", vec2(0., at.clamp(lo, y)))
            }
        })
    }
    /// One library entry in `c`, with `cols` of them in a line. Returns a step when the arrow keys
    /// leave it.
    fn item(&mut self, ui: &mut Ui, c: Rect, i: &LibraryItem, n: usize, shape: Shape, cols: usize) -> Option<isize> {
        let id = ui.make_id(("item", &i.uri));
        let display = item_title(&i.uri, &i.name);
        self.v.right_targets.push((c, Menu::library_item(i)));
        let r = ui.interact(id, c, Sense::Click);
        if let Some(node) = ui.access(id, rust_glass::accessibility::Role::Button, c) {
            node.label(display);
        }
        if n == self.v.shelf_row {
            ui.ctx.focusable(id)
        }
        let h = ui.ctx.animate_bool(id.with("hover"), r.hovered, Tuning::SNAP);
        let route = item_route(i);
        if r.hovered {
            self.foresee(ui.ctx, route.clone())
        }
        let open = route.as_ref().is_some_and(|x| x.uri() == self.route.uri());
        let t = ui.ctx.animate_bool(id.with("on"), open, Tuning::SNAP);
        let plays = self.audio.is_context_active(route.as_ref().map_or(&i.uri, |r| r.uri()));
        let flat = css::spotify();
        let radius = if flat { 6. } else { 12. };
        if can_drag_library_item(i) && ui.ctx.input.down && ui.ctx.is_active(id) && ui.ctx.dragged_id().is_none()
            && ui.ctx.input.pointer.is_some_and(|p| (p - ui.ctx.input.press_origin).length() > 6.)
        {
            ui.ctx.start_drag(
                id,
                Box::new(DraggedLibraryItem {
                    uri: i.uri.clone(),
                    name: display.to_owned(),
                    kind: i.kind,
                    art: i.art.clone(),
                }),
                vec2(22., 22.),
                vec2(224., 42.),
            );
        }
        let dragging_songs = ui.ctx.dragged::<DraggedSongs>().is_some_and(|_| can_accept_song_drop(i));
        let dragged_lib = ui.ctx.dragged::<DraggedLibraryItem>();
        let can_drop_lib = dragged_lib
            .as_ref()
            .is_some_and(|d| d.uri != i.uri && can_drag_library_item(i));
        let drop_rect = c.intersect(ui.clip);
        let drop_valid = drop_rect.width() > 0. && drop_rect.height() > 0.;
        let drop_over_songs = dragging_songs && drop_valid && ui.ctx.drag_over::<DraggedSongs>(drop_rect);
        let drop_over_lib = can_drop_lib && drop_valid && ui.ctx.drag_over::<DraggedLibraryItem>(drop_rect);
        let into_folder = drop_over_lib
            && i.kind == LibraryKind::Folder
            && dragged_lib.as_ref().is_some_and(|d| d.kind == LibraryKind::Playlist)
            && ui.ctx.input.pointer.is_some_and(|p| {
                let band = c.height() * 0.25;
                p.y >= c.top() + band && p.y <= c.bottom() - band
            });
        if drop_over_songs || into_folder {
            ui.painter().fill(c, radius, accent_color().fade(0.26));
            ui.painter().stroke(c, radius, 1.5, accent_color().fade(0.85));
        } else if dragging_songs {
            ui.painter().fill(c, radius, accent_color().fade(0.08).lerp(tone(0.14), t));
        } else {
            if portfolio::on() {
                ui.painter().fill(c, 0., tone(0.05 * h.max(t)));
                ui.painter().fill(sub(c, 0., 0., 3., c.height()), 0., accent_color().fade(t));
            } else {
                ui.painter().fill(c, radius, tone(0.14 * t + 0.07 * h * (1. - t)))
            }
        }
        if drop_over_lib && !into_folder {
            let after = ui.ctx.input.pointer.is_some_and(|p| p.y >= c.center().y);
            draw_drop_line(ui, c, after);
        }
        if dragging_songs {
            if let Some(dragged) = ui.ctx.take_drop::<DraggedSongs>(drop_rect) {
                self.drop_songs_on_library_item(ui.ctx, i, dragged.tracks);
            }
        }
        if can_drop_lib {
            if let Some(dragged) = ui.ctx.take_drop::<DraggedLibraryItem>(drop_rect) {
                let pos = if into_folder {
                    i.uri
                        .rsplit_once(":folder:")
                        .map(|(_, hash)| actions::RootlistPosition::BeforeUri(format!("spotify:end-group:{hash}")))
                } else {
                    let after = ui.ctx.input.pointer.is_some_and(|p| p.y >= c.center().y);
                    Some(if after {
                        actions::RootlistPosition::AfterUri(i.uri.clone())
                    } else {
                        actions::RootlistPosition::BeforeUri(i.uri.clone())
                    })
                };
                if let Some(pos) = pos {
                    if !into_folder && self.extra.library_sort != LibrarySort::Custom {
                        self.extra.library_sort = LibrarySort::Custom;
                        self.save();
                    }
                    self.change(ui.ctx, changes::Change::Place(dragged.uri, pos));
                }
            }
        }
        let color = if plays { accent_color() } else { text_color() };
        let line = if i.kind == LibraryKind::LikedSongs {
            if let Some(Page::List(liked)) = self.pages.get(&Route::item(LIKED)).map(AsRef::as_ref) {
                let mut adjusted = i.clone();
                adjusted.count = Some(liked.tracks.len() as u64);
                item_line(&adjusted)
            } else {
                item_line(i)
            }
        } else {
            item_line(i)
        };
        match shape {
            Shape::Cover(z) => {
                let art = Rect::from_center_size(c.center(), Vec2::splat(z));
                self.item_art(ui, art, i);
                if plays {
                    let m = Rect::from_center_size(art.max - vec2(9., 9.), vec2(20., 20.));
                    ui.painter().fill(m, 6., ink_color().fade(0.9));
                    bars(ui, m.center(), 11., self.audio.is_playing())
                }
                if r.hovered && cols > 1 {
                    tooltip(ui.ctx, id, c, display)
                } else if r.hovered {
                    beside(ui, id, c, display)
                }
            }
            Shape::Row => {
                let (z, x, name, weight, small) = if flat { (48., 68., 16., Weight::Regular, 14.) } else { (36., 54., 14.5, Weight::Semibold, 12.5) };
                let mid = c.height() * 0.5;
                self.item_art(ui, sub(c, 8., mid - z * 0.5, z, z), i);
                let w = c.width() - x - if plays { 32. } else { 8. };
                let downloaded = self.is_downloaded(&i.uri);
                let mut lead = 0.;
                if i.pinned {
                    lead += 16.;
                }
                if downloaded {
                    lead += 16.;
                }
                // Without a second line the name sits in the middle.
                let y = if line.is_empty() && lead == 0. { mid - 11. } else { mid - 19. };
                text(ui, sub(c, x, y, w, 21.), display, name, weight, color);
                let mut icon_x = x;
                if i.pinned {
                    ui.painter().icon(vec2(c.left() + icon_x + 6., c.top() + mid + 10.), 13., Icon::Pin, accent_color());
                    icon_x += 16.;
                }
                if downloaded {
                    ui.painter().icon(vec2(c.left() + icon_x + 6., c.top() + mid + 10.), 12., Icon::Download, accent_color());
                }
                text(ui, sub(c, x + lead, mid + 1., w - lead, 18.), &line, small, Weight::Regular, MUTED)
            }
            Shape::Line => {
                let downloaded = self.is_downloaded(&i.uri);
                let right_icons = if plays {
                    24.
                } else {
                    (if i.pinned { 20. } else { 0. }) + (if downloaded { 20. } else { 0. })
                };
                let w = c.width() - 16. - right_icons;
                let name = ui.ctx.measure(display, 14., Weight::Semibold).x + 10.;
                text(ui, sub(c, 8., 0., w, c.height()), display, 14., Weight::Semibold, color);
                // Less than this holds no word.
                if w - name > 40. {
                    text(ui, sub(c, 8. + name, 0.5, w - name, c.height()), &line, 12.5, Weight::Regular, MUTED)
                }
                if !plays {
                    let mut rx = c.right() - 16.;
                    if i.pinned {
                        ui.painter().icon(vec2(rx, c.center().y), 13., Icon::Pin, accent_color());
                        rx -= 18.;
                    }
                    if downloaded {
                        ui.painter().icon(vec2(rx, c.center().y), 12., Icon::Download, accent_color());
                    }
                }
            }
        }
        if plays && !matches!(shape, Shape::Cover(_)) {
            bars(ui, vec2(c.right() - 18., c.center().y), 14., self.audio.is_playing())
        }
        ui.focus_ring(id, c.shrink(3.), 10.);
        if r.hovered {
            ui.ctx.cursor = rust_glass::context::Cursor::Pointer
        }
        if r.clicked()
            && ui.ctx.dragged::<DraggedSongs>().is_none()
            && ui.ctx.dragged::<DraggedLibraryItem>().is_none()
        {
            self.v.shelf_row = n;
            match route {
                Some(route) => {
                    // The filter stays, so several matches can be opened in a row.
                    let q = self.v.query.clone();
                    self.navigate_side(route, 5 + n);
                    self.v.query = q
                }
                None => self.open(ui.ctx, &i.uri),
            }
        } else if r.secondary_clicked {
            self.popup(ui.ctx, Menu::library_item(i))
        }
        if !r.focused {
            return None;
        }
        let line = cols as isize;
        let keys = [(Key::Down, line), (Key::Up, -line), (Key::Right, 1), (Key::Left, -1)];
        let keys = &keys[..if cols > 1 { 4 } else { 2 }];
        keys.iter().find(|(k, _)| ui.ctx.input.take_key(*k)).map(|(_, step)| *step)
    }
    fn item_art(&mut self, ui: &mut Ui, a: Rect, i: &LibraryItem) {
        if i.kind == LibraryKind::Folder {
            folder_art(ui, a)
        } else {
            self.cover(ui, a, &i.art, i.kind == LibraryKind::Artist, item_icon(i))
        }
    }
    /// The library folded to covers. A button at the top, or a press on its edge, opens it again.
    pub fn rail(&mut self, ui: &mut Ui, history: bool) {
        let a = ui.available();
        let mut y = 12.;
        self.me(ui, sub(a, a.width() * 0.5 - 15., y, 30., 30.));
        if history {
            self.history_buttons(ui, sub(a, a.width() * 0.5 - 28., y + 34., 56., 28.));
            y += 66.;
        } else {
            y += 38.;
            let open = sub(a, a.width() * 0.5 - 22., y, 44., 32.);
            let r = side_button(ui, "unfold", open, Icon::Sidebar, tr("Open library"));
            if r.hovered {
                beside(ui, r.id, open, tr("Open library"))
            }
            if r.clicked() {
                self.fold_library(false)
            }
            y += 40.;
        }
        let home_on = matches!(self.route, Route::Home(_));
        let home = sub(a, a.width() * 0.5 - 22., y, 44., 32.);
        let (r, h) = hit(ui, "Home", home, tr("Home"));
        let t = ui.ctx.animate_bool(r.id.with("on"), home_on, Tuning::SNAP);
        ui.painter().fill(home, 12., tone(0.14 * t + 0.07 * h * (1. - t)));
        ui.painter().icon(home.center(), 19., Icon::Home, muted_color().lerp(text_color(), h.max(t)));
        if r.hovered {
            beside(ui, r.id, home, tr("Home"))
        }
        if r.clicked() {
            self.visit(Route::home())
        }
        y += 36.;

        let more = sub(a, a.width() * 0.5 - 22., y, 44., 32.);
        self.v.rail_more = more;
        let menu_open = ui.ctx.popup_open(Self::rail_menu_id());
        let more_on = menu_open
            || matches!(
                self.route,
                Route::Library(_) | Route::Listening | Route::Files | Route::Extensions(_)
            );
        let (mr, mh) = hit(ui, "rail-more-btn", more, tr("More"));
        let mt = ui.ctx.animate_bool(mr.id.with("on"), more_on, Tuning::SNAP);
        ui.painter().fill(more, 12., tone(0.14 * mt + 0.07 * mh * (1. - mt)));
        ui.painter().icon(
            more.center(),
            19.,
            Icon::Ellipsis,
            muted_color().lerp(text_color(), mh.max(mt)),
        );
        if mr.hovered && !menu_open {
            beside(ui, mr.id, more, tr("More"))
        }
        if mr.clicked() {
            ui.ctx.toggle_popup(Self::rail_menu_id())
        }
        y += 38.;

        ui.painter().fill(
            rect(a.center().x - 13., a.top() + y, 26., 1.),
            0.5,
            tone(0.10),
        );
        y += 6.;
        y += self.offline_rail_badge(ui, a, y);
        self.dj_button(rect(-99., -99., 32., 32.));
        self.items(ui, Rect { min: vec2(a.left(), a.top() + y), max: a.max }, true)
    }
    /// The library as covers, for people who search by eye. It follows the filters of the column.
    pub fn library_page(&mut self, ui: &mut Ui, route: &Route) {
        ui.spacing = 0.;
        let root = route.uri().is_empty();
        let name = self.library().iter().find(|i| i.uri == route.uri()).map_or_else(|| tr("Library").to_string(), |i| item_title(&i.uri, &i.name).to_string());
        page_title(ui, &name);
        ui.space(12.);
        if root && self.v.rail {
            let a = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), 32.));
            let kinds = self.kinds(ui, sub(a, 0., 0., (a.width() - 80.).min(480.), 28.));
            row(ui, kinds);
            self.sort_button(ui, sub(a, a.width() - 68., -2., 32., 32.), tr("Sort"));
            if icon(ui, "create", sub(a, a.width() - 32., -2., 32., 32.), Icon::Plus, tr("Create playlist or folder"), false) {
                self.popup(ui.ctx, Menu::Create)
            }
            ui.space(16.);
        }
        let items = if root { self.found(false) } else { self.sorted(2, route, None, None, false, String::new()) }.unwrap_or_default();
        if items.is_empty() {
            let (title, hint) = if root {
                (tr("Nothing here"), tr("Choose another filter, or clear the search"))
            } else {
                (tr("This folder is empty"), tr("Move playlists here from their menu"))
            };
            state(ui, if root { Icon::Library } else { Icon::Folder }, title, hint, None);
            return;
        }
        self.covers(ui, &items, self.look.card)
    }
    /// Covers about `wish` wide with their names below, as many in a line as fit.
    fn covers(&mut self, ui: &mut Ui, items: &[LibraryItem], wish: f32) {
        let w = ui.available_width();
        let gap = self.look.space;
        let cols = ((w + gap) / (wish + gap)).round().max(2.) as usize;
        let z = (w + gap) / cols as f32 - gap;
        for (n, b) in cells(ui, items.len(), cols, vec2(gap, gap + 2.), z + 46.) {
            let i = &items[n];
            if i.kind != LibraryKind::Folder {
                self.tile(ui, ("tile", &i.uri), b, &item_card(i), Menu::library_item(i));
                continue;
            }
            let title = item_title(&i.uri, &i.name);
            let (r, h) = hit(ui, ("tile", &i.uri), b, title);
            self.v.right_targets.push((b, Menu::library_item(i)));
            folder_art(ui, sub(b, 0., 0., z, z));
            text(ui, sub(b, 1., z + 7., z - 2., 21.), title, 14.5, Weight::Semibold, text_color().lerp(accent_color(), h));
            text(ui, sub(b, 1., z + 27., z - 2., 19.), &item_line(i), 13., Weight::Regular, MUTED);
            if r.clicked() {
                self.go(Route::Library(i.uri.clone()))
            } else if r.secondary_clicked {
                self.popup(ui.ctx, Menu::library_item(i))
            }
        }
    }
    pub fn current(&self, u: &str) -> bool {
        self.audio.now_playing.as_ref().is_some_and(|t| {
            t.uri == u || (local_files::is_local_uri(u) && local_files::same_track_uri(u, t))
        })
    }
    pub fn playing(&self, u: &str) -> bool {
        self.audio.is_playing() && (self.current(u) || self.audio.is_context_active(u))
    }
    /// Pressing this row pauses or resumes instead of starting over.
    fn is_here(&self, u: &str, t: &Track, _idx: usize) -> bool {
        self.current(&t.uri) && self.audio.context_uri == u
    }
    pub fn play_index(&mut self, name: &str, u: &str, ts: &[Track], idx: usize, now: f64) {
        if ts.get(idx).is_none_or(|t| !t.is_playable() || self.track_blocked(t)) {
            return;
        }
        if self.is_here(u, &ts[idx], idx) {
            if self.v.recent_start.as_ref().is_some_and(|(uri, at)| uri == &ts[idx].uri && now - *at < 0.45) {
                return;
            }
            self.toggle()
        } else {
            self.v.recent_start = Some((ts[idx].uri.clone(), now));
            self.start(name, u, ts, idx)
        }
    }
    pub fn selected_tracks_in(&self, list: &Rows) -> Vec<Track> {
        if self.v.selected_tracks.is_empty() {
            return Vec::new();
        }
        let len = list.order.map_or(list.tracks.len(), |o| o.len().min(list.tracks.len()));
        let mut out = Vec::new();
        for i in 0..len {
            let src = list.order.map_or(i, |o| o.get(i).copied().unwrap_or(i));
            if let Some(t) = list.tracks.get(src) {
                if self.v.selected_tracks.contains(&t.uri) {
                    out.push(t.clone());
                }
            }
        }
        out
    }

    fn clear_track_selection(&mut self) {
        self.v.selecting = false;
        self.v.selected_tracks.clear();
        self.v.selection_uri.clear();
        self.v.selection_anchor = None;
    }

    /// Starts carrying one or more tracks once a pointer press drags past the slop threshold.
    pub fn maybe_start_song_drag(
        &self,
        ctx: &mut Context,
        id: Id,
        tracks: impl FnOnce() -> Vec<Track>,
    ) {
        self.maybe_start_song_drag_with_reorder(ctx, id, None, tracks);
    }

    /// Like [`Self::maybe_start_song_drag`], optionally carrying source playlist `(uri, uid)`
    /// so dropping onto another row in the same custom-ordered playlist reorders it directly.
    fn maybe_start_song_drag_with_reorder(
        &self,
        ctx: &mut Context,
        id: Id,
        reorder: Option<(String, String)>,
        tracks: impl FnOnce() -> Vec<Track>,
    ) {
        if ctx.input.down
            && ctx.is_active(id)
            && ctx.dragged_id().is_none()
            && ctx.input.pointer.is_some_and(|p| (p - ctx.input.press_origin).length() > 6.)
        {
            let tracks: Vec<Track> = tracks().into_iter().filter(can_drag_track).collect();
            if !tracks.is_empty() {
                let reorder = (tracks.len() == 1).then_some(reorder).flatten();
                ctx.start_drag(
                    id,
                    Box::new(DraggedSongs { tracks, reorder }),
                    vec2(22., 22.),
                    vec2(236., 44.),
                );
            }
        }
    }

    /// Adds dragged song(s) to the sidebar playlist or Liked Songs entry they were dropped onto.
    pub fn drop_songs_on_library_item(
        &mut self,
        ctx: &mut Context,
        item: &LibraryItem,
        tracks: Vec<Track>,
    ) {
        let mut tracks: Vec<Track> = tracks.into_iter().filter(can_drag_track).collect();
        if tracks.is_empty() {
            return;
        }
        if item.kind == LibraryKind::LikedSongs {
            tracks.retain(|t| !self.saved(&t.uri));
            if tracks.is_empty() {
                ctx.toast(Some(Icon::Info), tr("Already in Liked Songs"));
            } else if tracks.len() == 1 {
                self.like(ctx, &tracks[0]);
            } else {
                self.change(ctx, changes::Change::LikeMany(tracks));
                self.clear_track_selection();
            }
            return;
        }
        if item.kind != LibraryKind::Playlist {
            return;
        }
        let route = Route::item(&item.uri);
        let existing: Vec<String> = self
            .pages
            .get(&route)
            .and_then(|p| match p.as_ref() {
                Page::List(l) => Some(l.tracks.iter().map(|t| t.uri.clone()).collect()),
                _ => None,
            })
            .unwrap_or_default();
        if tracks.len() == 1 {
            let track = tracks.into_iter().next().unwrap();
            if existing.iter().any(|u| local_files::same_track_uri(u, &track)) {
                self.popup(
                    ctx,
                    Menu::PlaylistAdd(item.clone(), Box::new(track), menus::AddCheck::Duplicate),
                );
            } else {
                self.change(
                    ctx,
                    changes::Change::Add(item.uri.clone(), track, item.name.clone()),
                );
            }
            return;
        }
        if !existing.is_empty() {
            tracks.retain(|t| !existing.iter().any(|u| local_files::same_track_uri(u, t)));
        }
        if tracks.is_empty() {
            ctx.toast(Some(Icon::Info), tr("Already in playlist"));
        } else {
            self.change(
                ctx,
                changes::Change::AddMany(item.uri.clone(), tracks, item.name.clone()),
            );
            self.clear_track_selection();
        }
    }

    /// Floating preview chip drawn under the pointer while dragging songs, library items, or columns.
    pub fn draw_song_drag_preview(&mut self, ctx: &mut Context) {
        if let (Some(DraggedTrackColumn(col)), Some(b)) = (ctx.dragged::<DraggedTrackColumn>(), ctx.drag_rect()) {
            Panel::new(("track-col-drag-preview", col), b)
                .order(Order::Tooltip)
                .padding(0.)
                .corner(10.)
                .show(ctx, |ui| {
                    ui.painter().stroke(b, 10., 1.2, accent_color().fade(0.75));
                    center(ui, b, tr(col.label()), 12.5, Weight::Semibold, text_color());
                });
            return;
        }
        if let (Some(dragged), Some(b)) = (ctx.dragged::<DraggedLibraryItem>(), ctx.drag_rect()) {
            let layer = ctx.layer(Id::new("library-drag-preview"), Order::Tooltip);
            let mut ui = Ui::new(ctx, layer, Id::new("library-drag-preview"), b);
            ui.clip = Rect::EVERYTHING;
            let bg = Color::rgba(0.11, 0.11, 0.14, 0.94);
            ui.painter().fill(b, 12., bg);
            ui.painter().stroke(b, 12., 1.2, accent_color().fade(0.75));
            let art = sub(b, 7., 6., 30., 30.);
            if dragged.kind == LibraryKind::Folder {
                folder_art(&mut ui, art);
            } else {
                self.cover(&mut ui, art, &dragged.art, false, Icon::Music);
            }
            let text_w = (b.width() - 56.).max(20.);
            text(&mut ui, sub(b, 44., 0., text_w, b.height()), &dragged.name, 13., Weight::Semibold, WHITE);
            return;
        }
        let (Some(dragged), Some(b)) = (ctx.dragged::<DraggedSongs>(), ctx.drag_rect()) else {
            return;
        };
        let Some(first) = dragged.tracks.first() else {
            return;
        };
        let count = dragged.tracks.len();
        let layer = ctx.layer(Id::new("song-drag-preview"), Order::Tooltip);
        let mut ui = Ui::new(ctx, layer, Id::new("song-drag-preview"), b);
        ui.clip = Rect::EVERYTHING;
        let bg = Color::rgba(0.11, 0.11, 0.14, 0.94);
        ui.painter().fill(b, 12., bg);
        ui.painter().stroke(b, 12., 1.2, accent_color().fade(0.75));
        self.cover(&mut ui, sub(b, 7., 7., 30., 30.), &first.art, false, Icon::Music);
        let title = if count > 1 {
            tf("{count} songs", &[("count", &count.to_string())])
        } else {
            item_title(&first.uri, &first.title).to_owned()
        };
        let subtitle = if count > 1 {
            item_title(&first.uri, &first.title).to_owned()
        } else {
            first.artist_names.clone()
        };
        let text_w = (b.width() - 72.).max(20.);
        if subtitle.is_empty() {
            text(&mut ui, sub(b, 44., 0., text_w, b.height()), &title, 13., Weight::Semibold, WHITE);
        } else {
            text(&mut ui, sub(b, 44., 5., text_w, 18.), &title, 13., Weight::Semibold, WHITE);
            text(&mut ui, sub(b, 44., 22., text_w, 16.), &subtitle, 11.5, Weight::Regular, MUTED);
        }
        ui.painter().icon(vec2(b.right() - 18., b.center().y), 16., Icon::Plus, accent_color());
    }

    fn click_track_row_selection(&mut self, ui: &mut Ui, list: &Rows, display_index: usize, shift: bool) {
        let key = canonical_uri(list.uri);
        if !self.v.selecting || self.v.selection_uri != key {
            self.v.selecting = true;
            self.v.selection_uri = key;
            self.v.selected_tracks.clear();
            self.v.selection_anchor = None;
        }
        let len = list.order.map_or(list.tracks.len(), |o| o.len().min(list.tracks.len()));
        let idx_at = |i: usize| list.order.map_or(i, |o| o.get(i).copied().unwrap_or(i));
        let at = |i: usize| list.tracks.get(idx_at(i));
        if shift {
            if let Some(anchor) = self.v.selection_anchor {
                let (a, b) = if anchor <= display_index {
                    (anchor, display_index)
                } else {
                    (display_index, anchor)
                };
                for i in a..=b.min(len.saturating_sub(1)) {
                    if let Some(t) = at(i) {
                        if offline::can_download(t) {
                            self.v.selected_tracks.insert(t.uri.clone());
                        }
                    }
                }
                self.v.selection_anchor = Some(display_index);
                ui.ctx.request_repaint();
                return;
            }
        }
        if let Some(t) = at(display_index) {
            if offline::can_download(t) {
                if !self.v.selected_tracks.remove(&t.uri) {
                    self.v.selected_tracks.insert(t.uri.clone());
                }
                self.v.selection_anchor = Some(display_index);
                ui.ctx.request_repaint();
            }
        }
    }

    fn track_selection_bar(&mut self, ui: &mut Ui, list: &Rows) {
        let a = row(ui, 44.);
        ui.painter().fill(a, 8., tone(0.06));
        let tracks = self.selected_tracks_in(list);
        let count = self.v.selected_tracks.len();
        let label = if count == 0 {
            tr("Select tracks").to_string()
        } else {
            tf("{count} selected", &[("count", &count.to_string())])
        };
        let room = (a.width() - 340.).max(110.);
        let l = clamp(ui, &label, 13.5, Weight::Semibold, room, 1);
        ui.painter().text(vec2(a.left() + 14., a.center().y - l.size.y * 0.5), &l, text_color());
        let can = !tracks.is_empty();
        let mut x = a.right() - 8.;
        let cancel_w = 32.;
        let cancel = rect(x - cancel_w, a.top() + 6., cancel_w, 32.);
        let clear = icon(ui, "select-cancel", cancel, Icon::Close, tr("Cancel"), false);
        x -= cancel_w + 8.;
        let dl = tr("Download");
        let dl_w = (ui.ctx.measure(dl, 13.5, Weight::Semibold).x + 44.).max(94.);
        let dl_rect = rect(x - dl_w, a.top() + 6., dl_w, 32.);
        let old = ui.enabled;
        ui.enabled = old && can;
        let download = pill(ui, "select-download", dl_rect, dl, Some(Icon::Download), false);
        ui.enabled = old;
        x -= dl_w + 8.;
        let to_label = tr("Download to…");
        let to_w = (ui.ctx.measure(to_label, 13.5, Weight::Semibold).x + 44.).max(112.);
        let mut to_folder = false;
        if x - to_w > a.left() + 90. {
            let to_rect = rect(x - to_w, a.top() + 6., to_w, 32.);
            ui.enabled = old && can;
            to_folder = pill(ui, "select-download-to", to_rect, to_label, Some(Icon::Folder), false);
            ui.enabled = old;
        }
        if clear {
            self.clear_track_selection();
            ui.ctx.request_repaint();
        } else if can && download {
            let source = list.uri.to_string();
            self.clear_track_selection();
            self.start_export(ui.ctx, tracks, source, None);
        } else if can && to_folder {
            let source = list.uri.to_string();
            self.clear_track_selection();
            self.pick_download_folder(ui.ctx, Some(offline::ExportPick { tracks, source }));
        }
    }

    pub fn rows(&mut self, ui: &mut Ui, list: Rows) {
        let order = list.order;
        self.rows_with_order(ui, list, order);
    }

    pub fn rows_with_order(&mut self, ui: &mut Ui, list: Rows, playback: Option<&[usize]>) {
        let liked_page = pages::is_liked(list.uri) || list.uri.starts_with(moods::CONTEXT) || list.uri.starts_with(LIKED_BY);
        let sort = self.playlist_sort_for(list.uri, liked_page);
        let sorted = (sort.key != PlaylistSort::Custom)
            .then(|| self.cached_list_order(list.tracks, sort, list.uri));
        // A table may show an artist, album, mood, or search subset of its backing tracks.
        // Keep that membership, and keep playback's full context separate from visible matches.
        let display_order = sorted.as_ref().map(|full| sorted_subset(full, list.order));
        let playback_order = sorted.as_ref().map(|full| sorted_subset(full, playback));
        let list = Rows { order: display_order.as_deref().or(list.order), ..list };
        let playback = playback_order.as_deref().or(playback);
        let (w, h) = (ui.available_width(), self.look.row);
        let dismissible = self.can_dismiss_tracks(list.uri);
        let ts = list.tracks;
        let len = list.order.map_or(ts.len(), |o| o.len().min(ts.len()));
        // Artist likes share the backing collection, but only the matching songs inform the columns.
        // Check the whole context so sorting sparse metadata cannot make its column disappear.
        let context_tracks = || (0..ts.len()).map_while(|i| ts.get(match playback {
            Some(order) => *order.get(i)?,
            None => i,
        }));
        let has_album = !list.uri.starts_with("spotify:album:")
            && context_tracks().any(|t| t.album.as_ref().is_some_and(|a| !a.name.is_empty()));
        let mix = self.mixes(list.uri);
        if mix {
            self.want_tempos(list.uri, ts.len(), ts.iter().map(|t| t.uri.as_str()))
        }
        let has_plays = !mix && context_tracks().any(|t| t.playcount.is_some());
        let flat = css::spotify();
        if self.v.selecting && canonical_uri(list.uri) == self.v.selection_uri {
            self.track_selection_bar(ui, &list);
        }
        let choosing = self.v.selecting && canonical_uri(list.uri) == self.v.selection_uri;
        let is_collaborative = list.uri.starts_with("spotify:playlist:")
            && (self
                .pages
                .get(&Route::item(list.uri))
                .is_some_and(|p| matches!(p.as_ref(), Page::List(l) if l.collaborative))
                || {
                    let mut adders: HashSet<&str> = HashSet::new();
                    for t in context_tracks() {
                        if let Some(ab) = t.added_by.as_ref() {
                            let key = if !ab.uri.is_empty() { ab.uri.as_str() } else { ab.name.as_str() };
                            if !key.is_empty() {
                                adders.insert(key);
                                if adders.len() > 1 { break; }
                            }
                        }
                    }
                    adders.len() > 1
                });
        let has_added = liked_page || is_collaborative || context_tracks().any(|t| !t.added_at.is_empty());
        let can_reorder = list.own.is_some()
            && self.playlist_sort_for(list.uri, liked_page).key == PlaylistSort::Custom
            && self.list_query().is_none();
        let text_x = if list.art { 46. + h } else { 46. };
        let cols = compute_track_columns(
            w - if dismissible { 34. } else { 0. },
            text_x,
            mix,
            has_album,
            has_added,
            has_plays,
            self.extra.track_columns,
        );
        let cols = if dismissible { cols.with_dismiss_action() } else { cols };
        // Every track table keeps its sortable header, including artist tracks and tables
        // with all optional columns hidden. The columns button can bring them back.
        {
            let a = row(ui, if flat { 34. } else { 26. });
            let size = if flat { 12.5 } else { 12. };
            let a = sub(a, 0., 0., w, if flat { 32. } else { 26. });
            if flat {
                center(ui, sub(a, 0., 0., 42., 26.), "#", size, Weight::Regular, muted_color());
                ui.painter().fill(sub(a, 0., 31., w, 1.), 0., tone(0.1))
            }
            // Snapshot before processing any drop targets: a drop can consume the drag payload.
            let active_drag = ui.ctx.dragged::<DraggedTrackColumn>().map(|d| d.0);
            let mut picked_sort = None;
            let title_x = if flat { 46. } else { text_x };
            let title_rect = sub(a, title_x, 0., text_x + cols.title_w - title_x, 26.);
            let title_direction = (sort.key == PlaylistSort::Title).then_some(sort.desc);
            let title_r = track_header_hit(ui, ("track-title-hdr", list.uri), title_rect, tr("Title"), title_direction, false);
            if header_sort_clicked(ui.ctx, &title_r, active_drag.is_some()) {
                picked_sort = Some(PlaylistSort::Title);
            }
            text(
                ui,
                sub(title_rect, 0., 0., (title_rect.width() - 18.).max(0.).min(120.), 26.),
                tr("Title"),
                size,
                Weight::Medium,
                if title_direction.is_some() { accent_color() } else if title_r.hovered { text_color() } else { muted_color() },
            );
            if let Some(desc) = title_direction {
                let label_w = ui.ctx.measure(tr("Title"), size, Weight::Medium).x;
                track_sort_arrow(ui, sub(title_rect, label_w.min((title_rect.width() - 18.).max(0.)) + 2., 0., 14., 26.), desc);
            }
            if cols.tempo_w > 0. {
                text(ui, sub(a, cols.tempo_x, 0., 60., 26.), tr("BPM"), size, Weight::Medium, muted_color());
                text(ui, sub(a, cols.tempo_x + 76., 0., 70., 26.), tr("Key"), size, Weight::Medium, muted_color())
            }
            for (col, col_x, col_w) in cols.visible_slots() {
                let slot_rect = sub(a, col_x, 0., col_w, 26.);
                let pill_rect = rect(
                    (slot_rect.left() - 2.).max(a.left()),
                    slot_rect.top() + 2.,
                    (slot_rect.width() + 4.).min(a.right() - (slot_rect.left() - 2.).max(a.left())),
                    22.,
                );
                let direction = (sort.key == col.sort_key()).then_some(sort.desc);
                let col_r = track_header_hit(ui, ("track-col-hdr", list.uri, col), slot_rect, tr(col.label()), direction, true);
                let col_id = col_r.id;
                if header_sort_clicked(ui.ctx, &col_r, active_drag.is_some()) {
                    picked_sort = Some(col.sort_key());
                }
                if ui.ctx.input.down
                    && ui.ctx.is_active(col_id)
                    && ui.ctx.dragged_id().is_none()
                    && ui.ctx.input.pointer.is_some_and(|p| (p - ui.ctx.input.press_origin).length() > 5.)
                {
                    let label_w = ui.ctx.measure(tr(col.label()), 12.5, Weight::Semibold).x;
                    let pill_w = (label_w + 28.).max(64.);
                    ui.ctx.start_drag(
                        col_id,
                        Box::new(DraggedTrackColumn(col)),
                        vec2(pill_w * 0.5, 14.),
                        vec2(pill_w, 28.),
                    );
                }
                let mut opacity_mul = 1.;
                if let Some(dragged) = active_drag {
                    if dragged == col {
                        opacity_mul = 0.4;
                    } else {
                        let drop_rect = slot_rect.intersect(ui.clip);
                        if drop_rect.width() > 0. && drop_rect.height() > 0. {
                            if ui.ctx.drag_over::<DraggedTrackColumn>(drop_rect) {
                                let after = ui.ctx.input.pointer.is_some_and(|p| p.x >= slot_rect.center().x);
                                ui.painter().fill(pill_rect, 8., accent_color().fade(0.14));
                                let line_x = if after { slot_rect.right() + 6. } else { slot_rect.left() - 8.5 };
                                let line = rect(line_x, slot_rect.top() + 4., 2.5, 18.);
                                ui.painter().fill(line, 1.25, accent_color());
                                ui.painter().fill(
                                    Rect::from_center_size(vec2(line.center().x, line.top()), Vec2::splat(6.)),
                                    Corner::Capsule,
                                    accent_color(),
                                );
                            }
                            if let Some(DraggedTrackColumn(src)) = ui.ctx.take_drop::<DraggedTrackColumn>(drop_rect) {
                                let after = ui.ctx.input.pointer.is_some_and(|p| p.x >= slot_rect.center().x);
                                if self.extra.track_columns.move_column(src, col, after) {
                                    self.save();
                                }
                            }
                        }
                    }
                } else {
                    let hv = ui.ctx.animate_bool(col_id.with("hv"), col_r.hovered, Tuning::SNAP);
                    if hv > 0.01 {
                        ui.painter().fill(pill_rect, 8., tone(0.08 * hv));
                    }
                }
                let old_op = ui.opacity;
                ui.opacity *= opacity_mul;
                let color = if direction.is_some() {
                    accent_color()
                } else if active_drag.is_none() && col_r.hovered {
                    text_color()
                } else {
                    muted_color()
                };
                let label_rect = sub(slot_rect, 0., 0., (col_w - if direction.is_some() { 18. } else { 0. }).max(0.), 26.);
                match col {
                    TrackColumn::Album => {
                        text(ui, sub(label_rect, 0., 0., label_rect.width().min(120.), 26.), tr("Album"), size, Weight::Medium, color);
                    }
                    TrackColumn::Added => {
                        text(ui, label_rect, tr("Date added"), size, Weight::Medium, color);
                    }
                    TrackColumn::Plays => {
                        right(ui, label_rect, tr("Plays"), size, Weight::Medium, color);
                    }
                    TrackColumn::Time => {
                        if flat {
                            ui.painter().icon(vec2(label_rect.right() - 8., label_rect.center().y), 17., Icon::Clock, color);
                        } else {
                            right(ui, label_rect, tr("Time"), size, Weight::Medium, color);
                        }
                    }
                }
                if let Some(desc) = direction {
                    let arrow_x = if matches!(col, TrackColumn::Album | TrackColumn::Added) {
                        let label_w = ui.ctx.measure(tr(col.label()), size, Weight::Medium).x;
                        label_w.min(label_rect.width()) + 2.
                    } else {
                        col_w - 14.
                    };
                    track_sort_arrow(ui, sub(slot_rect, arrow_x, 0., 14., 26.), desc);
                }
                ui.opacity = old_op;
            }
            if active_drag.is_none() {
                let bar_hovered = self.over(ui, a);
                let slots: Vec<_> = cols.visible_slots().collect();
                let time_is_last = slots.last().is_some_and(|(c, _, _)| *c == TrackColumn::Time);
                for (idx, &(col, col_x, _)) in slots.iter().enumerate() {
                    let div_x = if idx + 1 == slots.len() && time_is_last && col == TrackColumn::Time {
                        col_x - 6.
                    } else {
                        col_x - TrackColumnLayout::GAP * 0.5
                    };
                    let div_rect = sub(a, div_x - 6., 0., 12., 26.);
                    let div_id = ui.make_id(("track-col-div", list.uri, idx, col));
                    let div_r = ui.interact(div_id, div_rect, Sense::Drag);
                    if div_r.hovered || div_r.held {
                        ui.ctx.cursor = rust_glass::context::Cursor::ResizeHorizontal;
                    }
                    if div_r.hovered && !div_r.held {
                        tooltip(ui.ctx, div_id, div_rect, tr("Drag to resize · Double-click to reset"));
                    }
                    if ui.ctx.input.double_clicked && div_r.hovered {
                        self.extra.track_columns.reset_widths();
                        self.v.col_resize_accum = 0.;
                        self.save();
                    } else {
                        if div_r.pressed {
                            self.v.col_resize_accum = 0.;
                        }
                        if div_r.held && div_r.delta.x != 0. {
                            self.v.col_resize_accum += div_r.delta.x;
                            let step = self.v.col_resize_accum.trunc();
                            if step != 0. {
                                if apply_column_resize(&mut self.extra.track_columns, &cols, idx, step) {
                                    self.v.col_resize_accum -= step;
                                } else {
                                    self.v.col_resize_accum = 0.;
                                }
                            }
                        }
                        if div_r.released {
                            self.v.col_resize_accum = 0.;
                            self.save();
                        }
                    }
                    if div_r.held {
                        let line = Rect::from_center_size(div_rect.center(), vec2(2.5, 20.));
                        ui.painter().fill(line, 1.25, accent_color());
                    } else if div_r.hovered {
                        let line = Rect::from_center_size(div_rect.center(), vec2(2., 16.));
                        ui.painter().fill(line, 1., text_color().fade(0.55));
                    } else if bar_hovered {
                        let line = Rect::from_center_size(div_rect.center(), vec2(1., 12.));
                        ui.painter().fill(line, 0.5, tone(0.14));
                    }
                }
            }
            let btn_rect = sub(a, w - 34., 0., 26., 26.);
            let menu_open = matches!(self.v.menu, Some(Menu::TrackColumns));
            if icon(
                ui,
                ("track-cols-btn", list.uri),
                btn_rect,
                Icon::Sliders,
                tr("Customize columns"),
                menu_open,
            ) {
                self.popup(ui.ctx, Menu::TrackColumns);
            }
            if let Some(key) = picked_sort {
                self.set_playlist_sort(list.uri, sort.click_header(key, PlaylistSortSetting::original(liked_page)));
                ui.ctx.request_repaint();
            }
        }
        let found = playback.and_then(|_| self.found_context(list.name, list.uri));
        // A search shows what it plays.
        let (label, context, playback) = match &found {
            Some((name, context)) => (name.as_str(), context.as_str(), list.order),
            None => (list.name, list.uri, playback),
        };
        let n = list.limit.min(len);
        // Between two songs there is their transition.
        let step = h + if mix { mixer::GAP } else { 0. };
        let area = row(ui, step * n as f32);
        self.locate_song(ui, ts, list.order, n, area.top(), step);
        // Only rows in view are laid out, so three thousand cost the same as twenty.
        let first = ((ui.clip.top() - area.top()) / step).floor().max(0.) as usize;
        let last = (((ui.clip.bottom() - area.top()) / step).ceil().max(0.) as usize).min(n);
        for i in first..last {
            let src = list.order.map_or(i, |o| o.get(i).copied().unwrap_or(i));
            let Some(t) = ts.get(src) else { continue };
            let b = sub(area, 0., step * i as f32, w, if flat { h } else { h - 2. });
            let mid = |x: f32, w: f32| sub(b, x, 0., w, b.height());
            let id = ui.make_id(("row", list.limit, i, &t.uri));
            let source = list.own.and_then(|l| l.uids.get(src).filter(|x| !x.is_empty()).map(|x| (list.uri.to_owned(), x.clone())));
            self.v.right_targets.push((b, Menu::track(t.clone(), source.clone())));
            let name = if t.title.is_empty() {
                tr("Untitled")
            } else {
                item_title(&t.uri, &t.title)
            };
            let r = row_hit(ui, id, b, name);
            let available = t.is_playable();
            if can_drag_track(t) && !choosing {
                let reorder = can_reorder.then(|| source.clone()).flatten();
                self.maybe_start_song_drag_with_reorder(ui.ctx, r.id, reorder, || {
                    if !self.v.selected_tracks.is_empty() && self.v.selected_tracks.contains(&t.uri) {
                        self.selected_tracks_in(&list)
                    } else {
                        vec![t.clone()]
                    }
                });
            }
            if can_reorder {
                if let Some((ref target_uri, ref target_uid)) = source {
                    let reorder_match = ui.ctx.dragged::<DraggedSongs>().and_then(|d| d.reorder.clone());
                    if let Some((drag_uri, drag_uid)) = reorder_match {
                        if drag_uri == *target_uri && drag_uid != *target_uid {
                            let drop_rect = b.intersect(ui.clip);
                            if drop_rect.width() > 0. && drop_rect.height() > 0. {
                                if ui.ctx.drag_over::<DraggedSongs>(drop_rect) {
                                    let after = ui.ctx.input.pointer.is_some_and(|p| p.y >= b.center().y);
                                    draw_drop_line(ui, b, after);
                                }
                                if ui.ctx.take_drop::<DraggedSongs>(drop_rect).is_some() {
                                    let after = ui.ctx.input.pointer.is_some_and(|p| p.y >= b.center().y);
                                    let pos = if after {
                                        actions::PlaylistPosition::AfterUid(target_uid.clone())
                                    } else {
                                        actions::PlaylistPosition::BeforeUid(target_uid.clone())
                                    };
                                    self.change(ui.ctx, changes::Change::Move(drag_uri, drag_uid, pos));
                                }
                            }
                        }
                    }
                }
            }
            let menu_open = matches!(&self.v.menu, Some(Menu::Song(song, _)) if song.uri == t.uri);
            let inside = r.hovered || self.over(ui, b) || menu_open
                || dismissible && ui.ctx.shows_focus(ui.make_id(id.with("dismiss")));
            let hover = self.extra.row_hover(ui.ctx, id, inside);
            let play_hover = if available { hover } else { 0. };
            let on = available && self.current(&t.uri);
            let pickable = offline::can_download(t);
            let picked = choosing && pickable && self.v.selected_tracks.contains(&t.uri);
            match css::active().parts.get(css::Part::Lists) {
                1 => ui.painter().fill(rect(b.left(), b.bottom() - 1., b.width(), 1.), 0., muted_color().fade(0.18)),
                2 if i % 2 == 0 => ui.painter().fill(b, if flat { 4. } else { h * 0.24 }, text_color().fade(0.045)),
                _ => (),
            }
            if flat {
                let base = tone(0.1 * play_hover);
                ui.painter().fill(b, 4., base.lerp(accent_color().fade(0.2), if picked { 1. } else { 0. }));
            } else {
                let base = tone(0.075 * play_hover).lerp(accent_color().fade(0.13), if on { 1. } else { 0. });
                ui.painter().fill(b, h * 0.24, base.lerp(accent_color().fade(0.16), if picked { 1. } else { 0. }));
            }
            self.highlight_song(ui, t, i, b);
            let row_opacity = ui.opacity;
            if !available {
                ui.opacity *= 0.42;
            }
            let index = mid(0., 42.);
            if choosing && pickable {
                let c = index.center();
                if picked {
                    ui.painter().icon(c, 19., Icon::CheckCircle, accent_color());
                } else {
                    let ring = Rect::from_center_size(c, Vec2::splat(18.));
                    ui.painter().stroke(ring, Corner::Capsule, 1.6, text_color().fade(0.4 + 0.35 * hover));
                }
            } else if play_hover > 0.01 {
                let glyph = if self.audio.is_playing() && self.is_here(context, t, i) { Icon::Pause } else { Icon::Play };
                ui.painter().icon(index.center(), 15., glyph, text_color().fade(play_hover));
            }
            if on && play_hover < 0.99 && !(choosing && pickable) {
                let old = ui.opacity;
                ui.opacity *= 1. - play_hover;
                bars(ui, index.center(), 15., self.audio.is_playing());
                ui.opacity = old;
            } else if play_hover < 0.99 && !(choosing && pickable) {
                center(ui, index, &(i + 1).to_string(), if flat { 14.5 } else { 13. }, Weight::Regular, muted_color().fade(1. - play_hover));
            }
            if list.art {
                let z = if flat { (h - 6.).min(40.) } else { h - 10. };
                self.cover(ui, sub(b, if flat { 46. } else { 42. }, (b.height() - z) * 0.5, z, z), &t.art, false, Icon::Music);
            }
            let artists = !t.artist_names.is_empty();
            let y = b.height() * 0.5;
            let title = sub(b, text_x, if artists { y - 20. } else { y - 11. }, cols.title_w, 22.);
            let (size, weight) = if flat { (14.5, Weight::Regular) } else { (14.5, Weight::Semibold) };
            let title_color = if !available { MUTED } else if on { accent_color() } else { text_color() };
            text(ui, title, name, size, weight, title_color);
            let mut on_artist = false;
            if artists {
                let mut artists_x = text_x;
                if self.downloads.contains_track(&t.uri) {
                    let badge = sub(b, artists_x, y, 14., 18.);
                    ui.painter().icon(badge.center(), 12., Icon::Download, accent_color());
                    artists_x += 17.;
                }
                if t.explicit {
                    artists_x += explicit_badge(ui, sub(b, artists_x, y, 14., 18.));
                }
                let artists_w = (cols.title_w - (artists_x - text_x)).max(10.);
                on_artist = self.artist_line(ui, id.with("by"), sub(b, artists_x, y, artists_w, 18.), t, 12.2);
            }
            if let Some(tempo) = self.tempo(&t.uri).filter(|_| cols.tempo_w > 0.).cloned() {
                text(ui, mid(cols.tempo_x, 60.), &format!("{:.0}", tempo.bpm), 12.5, Weight::Regular, MUTED);
                mixer::key_chip(ui, mid(cols.tempo_x + 76., 60.), &tempo)
            }
            // The player passes over what it cannot play.
            let later = (i + 1..n).filter(|_| mix && t.is_playable()).filter_map(|n| ts.get(list.order.map_or(n, |o| o[n])));
            if let Some(next) = later.into_iter().find(|t| t.is_playable() && !self.track_blocked(t)) {
                self.transition_chip(ui, id.with("transition"), sub(area, if flat { 46. } else { 42. }, step * i as f32 + h, w - 46., mixer::GAP), list.uri, [t, next])
            }
            if let Some(al) = t.album.as_ref().filter(|_| cols.show_album) {
                let a = mid(cols.album_x, cols.album_w);
                if link_text_ex(ui, id.with("album"), a, &al.name, 12.2, Weight::Regular, MUTED).0 && !al.uri.is_empty() {
                    self.open(ui.ctx, &al.uri)
                }
            }
            if cols.show_added {
                let mut date_rect = mid(cols.date_x, cols.date_w);
                if is_collaborative {
                    if let Some(adder) = t.added_by.as_ref() {
                        let av_z = 22.;
                        let av = rect(date_rect.left(), b.center().y - av_z * 0.5, av_z, av_z);
                        self.cover(ui, av, &adder.art, true, Icon::User);
                        let tip = if adder.name.is_empty() {
                            tr("Collaborator").to_owned()
                        } else {
                            tf("Added by {name}", &[("name", &adder.name)])
                        };
                        let av_r = ui.interact(id.with("added-by"), av, Sense::Click);
                        if av_r.hovered {
                            tooltip(ui.ctx, av_r.id, av, &tip);
                        }
                        if av_r.clicked() && adder.uri.starts_with("spotify:user:") {
                            self.open(ui.ctx, &adder.uri);
                        }
                        date_rect = rect(av.right() + 7., date_rect.top(), (date_rect.width() - av_z - 7.).max(0.), date_rect.height());
                    }
                }
                let when = format_added_at(&t.added_at);
                if !when.is_empty() && date_rect.width() > 20. {
                    text(ui, date_rect, &when, 12.2, Weight::Regular, MUTED);
                } else if is_collaborative && date_rect.width() > 24. {
                    if let Some(adder) = t.added_by.as_ref().filter(|a| !a.name.is_empty()) {
                        text(ui, date_rect, &adder.name, 12.2, Weight::Regular, MUTED);
                    }
                }
            } else if is_collaborative {
                if let Some(adder) = t.added_by.as_ref() {
                    let av_z = 20.;
                    let av = rect(b.left() + cols.heart_x - av_z - 6., b.center().y - av_z * 0.5, av_z, av_z);
                    self.cover(ui, av, &adder.art, true, Icon::User);
                    let tip = if adder.name.is_empty() {
                        tr("Collaborator").to_owned()
                    } else {
                        tf("Added by {name}", &[("name", &adder.name)])
                    };
                    let av_r = ui.interact(id.with("added-by"), av, Sense::Click);
                    if av_r.hovered {
                        tooltip(ui.ctx, av_r.id, av, &tip);
                    }
                    if av_r.clicked() && adder.uri.starts_with("spotify:user:") {
                        self.open(ui.ctx, &adder.uri);
                    }
                }
            }
            if let Some(n) = t.playcount.filter(|_| cols.show_plays) {
                right(ui, mid(cols.plays_x, cols.plays_w), &format_count(n), 12.2, Weight::Regular, MUTED);
            }
            if cols.show_time {
                let time = if t.duration_ms == 0 {
                    "–".into()
                } else if flat && mix {
                    format_ms(t.duration_ms.saturating_add(500))
                } else {
                    format_ms(t.duration_ms)
                };
                right(ui, mid(cols.time_x, cols.time_w), &time, 12.2, Weight::Regular, MUTED);
            }
            ui.opacity = row_opacity;
            // Keep row actions visible on hover so users can clean up unavailable tracks.
            self.heart(ui, id.with("like"), sub(b, cols.heart_x, y - 17., 34., 34.), t, hover);
            let old = ui.opacity;
            ui.opacity *= hover;
            let dismiss = dismissible && icon(ui, id.with("dismiss"), sub(b, cols.heart_x + 34., y - 17., 34., 34.), Icon::Close, tr("Hide song in this playlist"), false);
            let dots = icon(ui, id.with("dots"), sub(b, w - 38., y - 17., 34., 34.), Icon::Ellipsis, tr("Song options"), false);
            ui.opacity = old;
            if !available && r.hovered {
                tooltip(ui.ctx, id.with("unavailable"), title, tr("Song unavailable"));
            }
            if dismiss {
                self.dismiss_track(ui.ctx, list.uri, t);
                continue;
            }
            if dots || r.secondary_clicked && !on_artist {
                self.popup(ui.ctx, Menu::track(t.clone(), source))
            } else if r.clicked() && ui.ctx.dragged::<DraggedSongs>().is_none() {
                let mods = ui.ctx.input.modifiers;
                if choosing {
                    if pickable {
                        self.click_track_row_selection(ui, &list, i, mods.shift);
                    }
                } else if (mods.command || mods.ctrl || mods.shift) && pickable {
                    self.click_track_row_selection(ui, &list, i, mods.shift);
                    ui.ctx.request_repaint();
                } else if !available {
                    ui.ctx.toast(Some(Icon::Info), tr("This song is not available."));
                } else if self.track_blocked(t) {
                    ui.ctx.toast(Some(Icon::Warning), tr("This artist is blocked."))
                } else {
                    if let Route::Search(q) = &self.route {
                        let q = q.clone();
                        self.extra.remember(&q);
                        self.remember_history(recent_item_from_track(t));
                        if self.current(&t.uri) {
                            if self.v.recent_start.as_ref().is_some_and(|(uri, at)| uri == &t.uri && ui.ctx.time - *at < 0.45) {
                                continue;
                            }
                            self.toggle();
                        } else {
                            self.v.recent_start = Some((t.uri.clone(), ui.ctx.time));
                            self.single(t);
                        }
                        continue;
                    }
                    let ordered: Vec<Track>;
                    let Some(start) = playback_index(playback, src) else { continue };
                    let play_ts: &[Track] = if let Some(o) = playback {
                        ordered = o.iter().filter_map(|&j| ts.get(j).cloned()).collect();
                        &ordered
                    } else {
                        ts
                    };
                    self.play_index(label, context, play_ts, start, ui.ctx.time)
                }
            }
        }
    }
    pub fn files(&mut self, ui: &mut Ui, ts: &[Track]) {
        ui.spacing = 0.;
        let folders = self.prefs.local_folders.clone();
        if folders.is_empty() && ts.is_empty() {
            page_title(ui, tr("Local files"));
            if state(ui, Icon::Folder, tr("No music folders yet"), tr("Add one or drop it here: MP3, M4A, AAC, FLAC, Ogg, WAV"), Some((tr("Add folder"), Icon::Plus))) {
                self.jobs.pick_folder()
            }
            return;
        }

        self.fixer_popups(ui, ts);
        let index = self.local_collection_index(0, ts);

        // Header: title + stats summary.
        page_title(ui, tr("Local files"));
        let summary = format!(
            "{} · {} · {} · {}",
            tr("On this device"),
            tf("{count} songs", &[("count", &ts.len().to_string())]),
            tf("{count} albums", &[("count", &index.albums.len().to_string())]),
            tf("{count} artists", &[("count", &index.artists.len().to_string())]),
        );
        let sub_row = row(ui, 20.);
        text(ui, sub_row, &summary, 13., Weight::Medium, MUTED);
        ui.space(12.);

        // Action bar: Add folder, Rescan, Folders toggle, Search filter.
        let a = row(ui, 36.);
        let add = button_width(ui, tr("Add folder"), 14., 51., 126.);
        let rescan_label = if self.v.scanning { tr("Scanning…") } else { tr("Rescan") };
        let rescan = button_width(ui, rescan_label, 14., 51., 118.);
        let folder_count = folders.len() + usize::from(!self.prefs.local_files.is_empty());
        let folders_lbl = format!("{} ({})", tr("Folders"), folder_count);
        let folders_w = button_width(ui, &folders_lbl, 13.5, 44., 110.);
        let show_words = a.width() >= add + rescan + folders_w + 168.;
        let rescan_w = if show_words { rescan } else { 36. };
        let folders_btn_w = if show_words { folders_w } else { 36. };

        if pill(ui, "add", sub(a, 0., 0., add, 36.), tr("Add folder"), Some(Icon::Plus), false) {
            self.jobs.pick_folder()
        }
        let b = sub(a, add + 8., 0., rescan_w, 36.);
        if if show_words { pill(ui, "rescan", b, rescan_label, Some(Icon::Repeat), false) } else { icon(ui, "rescan", b, Icon::Repeat, rescan_label, false) } {
            self.scan()
        }
        let fbtn = sub(a, add + 8. + rescan_w + 8., 0., folders_btn_w, 36.);
        if if show_words {
            pill(ui, "toggle-folders", fbtn, &folders_lbl, Some(Icon::Folder), self.v.local_folders_open)
        } else {
            icon(ui, "toggle-folders", fbtn, Icon::Folder, &folders_lbl, self.v.local_folders_open)
        } {
            self.v.local_folders_open ^= true;
        }
        let left_used = add + 8. + rescan_w + 8. + folders_btn_w + 12.;
        let filter_w = (a.width() - left_used).clamp(120., 320.);
        self.v.editing |= ui.in_rect("local-filter", sub(a, a.width() - filter_w, 0., filter_w, 36.), |ui| {
            ui.add(TextEdit::new(&mut self.v.local_filter).search().hint(tr("Filter")).width(filter_w)).focused
        });

        // Collapsible folder list so local music stays front and center.
        if self.v.local_folders_open || ts.is_empty() {
            ui.space(10.);
            for (i, path) in folders.iter().enumerate() {
                let fa = row(ui, 36.);
                let (_, h) = hit(ui, ("folder", i), fa, path);
                ui.painter().fill(fa, 10., tone(0.05 * h));
                ui.painter().icon(vec2(fa.left() + 14., fa.center().y), 17., Icon::Folder, muted_color());
                text(ui, sub(fa, 34., 0., fa.width() - 76., 36.), path, 14., Weight::Regular, muted_color().lerp(text_color(), h));
                if !self.v.scanning && icon(ui, ("remove", i), sub(fa, fa.width() - 34., 1., 34., 34.), Icon::Close, tr("Remove folder"), false) {
                    self.forget_folder(path)
                }
            }
            let separate_files = self.prefs.local_files.len();
            if separate_files > 0 {
                let fa = row(ui, 36.);
                let label = tf("Separate files: {count}", &[("count", &separate_files.to_string())]);
                ui.painter().icon(vec2(fa.left() + 14., fa.center().y), 17., Icon::Music, muted_color());
                text(ui, sub(fa, 34., 0., fa.width() - 76., 36.), &label, 14., Weight::Regular, muted_color());
                if !self.v.scanning && icon(ui, "remove-files", sub(fa, fa.width() - 34., 1., 34., 34.), Icon::Close, tr("Remove these files from the list"), false) {
                    self.forget_files()
                }
            }
        }

        ui.space(12.);
        let q = self.v.local_filter.trim().to_lowercase();
        self.render_music_collection(ui, tr("Local files"), LOCAL, ts, None, &q, false);
    }

    /// Returns the cached album/artist grouping for `ts`, rebuilding only when the slice changes.
    fn local_collection_index(&mut self, slot: usize, ts: &[Track]) -> Rc<LocalCollectionData> {
        LocalCollectionIndex::get_or_build(&mut self.v.collection_index[slot], ts)
    }

    /// Shared Overview / Songs / Albums / Artists browser used by both
    /// on-disk `Local files` and Spotify's cloud `Local Files` playlist.
    pub(crate) fn render_music_collection(
        &mut self,
        ui: &mut Ui,
        context_name: &str,
        context_uri: &str,
        ts: &[Track],
        own: Option<&PlaylistPage>,
        q: &str,
        is_cloud: bool,
    ) {
        let index = self.local_collection_index(usize::from(is_cloud), ts);
        let albums = &index.albums;
        let artists = &index.artists;

        let id_ns = if is_cloud { "cloud-local" } else { "local" };

        // Navigation tabs (Overview / Songs / Albums / Artists) + optional Play button.
        let tab_bar = row(ui, 36.);
        let active_tab = if is_cloud { self.v.cloud_local_tab } else { self.v.local_tab };
        let mut tab_idx = match active_tab {
            LocalMusicTab::Overview => 0,
            LocalMusicTab::Songs => 1,
            LocalMusicTab::Albums => 2,
            LocalMusicTab::Artists => 3,
            LocalMusicTab::ForYou => if is_cloud { 0 } else { 4 },
        };
        let cloud_labels = [tr("Overview"), tr("Songs"), tr("Albums"), tr("Artists")];
        let local_labels = [tr("Overview"), tr("Songs"), tr("Albums"), tr("Artists"), tr("For you")];
        let tab_labels: &[&str] = if is_cloud { &cloud_labels } else { &local_labels };
        let seg_w = if is_cloud {
            tab_bar.width().clamp(240., 380.)
        } else {
            (tab_bar.width() - 120.).clamp(300., 470.)
        };
        if ui.in_rect((id_ns, "tabs"), sub(tab_bar, 0., 1., seg_w, 34.), |ui| {
            ui.add(Segmented::new(&mut tab_idx, tab_labels).width(seg_w))
        }).changed() {
            let next = match tab_idx {
                0 => LocalMusicTab::Overview,
                1 => LocalMusicTab::Songs,
                2 => LocalMusicTab::Albums,
                3 => LocalMusicTab::Artists,
                _ => LocalMusicTab::ForYou,
            };
            if is_cloud {
                self.v.cloud_local_tab = next;
                self.v.cloud_local_focus = LocalMusicFocus::All;
            } else {
                self.v.local_tab = next;
                self.v.local_focus = LocalMusicFocus::All;
            }
        }
        if !is_cloud && !ts.is_empty() && tab_bar.width() >= seg_w + 104. {
            let play_w = button_width(ui, tr("Play"), 13.5, 42., 92.);
            if pill(ui, (id_ns, "play-all"), sub(tab_bar, tab_bar.width() - play_w, 1., play_w, 34.), tr("Play"), Some(Icon::Play), true) {
                let order = self.cached_list_order(ts, self.playlist_sort_for(context_uri, false), context_uri);
                let tracks: Vec<_> = order.iter().filter_map(|&i| ts.get(i).cloned()).collect();
                self.play_index(context_name, context_uri, &tracks, 0, ui.ctx.time);
            }
            if tab_bar.width() >= seg_w + play_w + 52. && icon(ui, "local-fix-missing", sub(tab_bar, tab_bar.width() - play_w - 42., 1., 34., 34.), Icon::Pencil, tr("Fix missing info"), false) {
                self.fixer_missing();
            }
        }
        ui.space(14.);

        if ts.is_empty() {
            state(
                ui,
                Icon::Music,
                if is_cloud { tr("No imported songs yet") } else { tr("No songs in these folders") },
                if is_cloud { tr("Upload an audio file to add it to Spotify") } else { tr("Add another one, or rescan after copying music here") },
                None,
            );
            return;
        }

        let current_focus = if is_cloud {
            self.v.cloud_local_focus.clone()
        } else {
            self.v.local_focus.clone()
        };

        // Drill-down detail view for a clicked Album or Artist.
        if !matches!(current_focus, LocalMusicFocus::All) {
            let (focus_title, focus_sub, focus_art, focus_round, indices): (String, String, ImageSet, bool, Vec<usize>) =
                match current_focus {
                    LocalMusicFocus::Album { album, artist } => {
                        let matching: Vec<usize> = ts
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| {
                                let al = t.album.as_ref().map(|a| a.name.trim()).filter(|s| !s.is_empty()).unwrap_or("Local Files");
                                let ar = if t.artist_names.trim().is_empty() { "Unknown artist" } else { t.artist_names.trim() };
                                al.eq_ignore_ascii_case(&album)
                                    && ar.eq_ignore_ascii_case(&artist)
                                    && (q.is_empty() || pages::track_matches_filter(t, q))
                            })
                            .map(|(i, _)| i)
                            .collect();
                        let art = matching.first().and_then(|&i| ts.get(i)).map(|t| t.art.clone()).unwrap_or_default();
                        (album, artist, art, false, matching)
                    }
                    LocalMusicFocus::Artist(artist) => {
                        let matching: Vec<usize> = ts
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| {
                                let ar = if t.artist_names.trim().is_empty() { "Unknown artist" } else { t.artist_names.trim() };
                                ar.eq_ignore_ascii_case(&artist)
                                    && (q.is_empty() || pages::track_matches_filter(t, q))
                            })
                            .map(|(i, _)| i)
                            .collect();
                        let art = matching.first().and_then(|&i| ts.get(i)).map(|t| t.art.clone()).unwrap_or_default();
                        let sub_txt = tf("{count} songs", &[("count", &matching.len().to_string())]);
                        (artist, sub_txt, art, true, matching)
                    }
                    LocalMusicFocus::Mix(name) => {
                        let matching = self.local_mix_songs(&name, ts);
                        let art = matching.first().and_then(|&i| ts.get(i)).map(|t| t.art.clone()).unwrap_or_default();
                        let sub_txt = tf("{count} songs", &[("count", &matching.len().to_string())]);
                        (name, sub_txt, art, false, matching)
                    }
                    LocalMusicFocus::All => unreachable!(),
                };
            let full = self.cached_list_order(ts, self.playlist_sort_for(LOCAL, false), LOCAL);
            let indices = sorted_subset(&full, Some(&indices));

            let back_row = row(ui, 34.);
            let back_lbl = tr("Back");
            let back_w = button_width(ui, back_lbl, 13.5, 42., 92.);
            if pill(ui, (id_ns, "focus-back"), sub(back_row, 0., 0., back_w, 32.), back_lbl, Some(Icon::ChevronLeft), false) {
                if is_cloud {
                    self.v.cloud_local_focus = LocalMusicFocus::All;
                } else {
                    self.v.local_focus = LocalMusicFocus::All;
                }
                ui.ctx.request_repaint();
                return;
            }
            ui.space(10.);

            let artist_focus = match &self.v.local_focus {
                LocalMusicFocus::Artist(name) => Some(name.clone()),
                _ => None,
            };
            let hero = row(ui, 92.);
            self.cover(ui, sub(hero, 0., 0., 92., 92.), &focus_art, focus_round, if focus_round { Icon::User } else { Icon::Music });
            text(ui, sub(hero, 108., 8., hero.width() - 220., 30.), &focus_title, 22., Weight::Bold, WHITE);
            text(ui, sub(hero, 108., 40., hero.width() - 220., 22.), &focus_sub, 14., Weight::Medium, MUTED);
            if !indices.is_empty() {
                let play_w = button_width(ui, tr("Play"), 13.5, 42., 92.);
                if pill(ui, (id_ns, "focus-play"), sub(hero, hero.width() - play_w, 29., play_w, 34.), tr("Play"), Some(Icon::Play), true) {
                    let ordered: Vec<Track> = indices.iter().filter_map(|&i| ts.get(i).cloned()).collect();
                    self.play_index(&focus_title, context_uri, &ordered, 0, ui.ctx.time);
                }
                if let Some(name) = &artist_focus {
                    if icon(ui, "local-fix-artist", sub(hero, hero.width() - play_w - 42., 29., 34., 34.), Icon::Pencil, tr("Fix artist info"), false) {
                        self.fixer_artist(name, ts);
                    }
                }
            }
            ui.space(14.);
            if indices.is_empty() {
                state(ui, Icon::Music, tr("No songs match the filter"), tr("Try part of a title or an artist"), None);
            } else {
                self.rows_with_order(ui, Rows { name: &focus_title, uri: context_uri, tracks: ts, order: Some(&indices), own, limit: usize::MAX, art: ui.available_width() >= pages::TIGHT }, Some(&indices));
            }
            return;
        }

        let filtered_albums: Vec<&LocalAlbum> = albums
            .iter()
            .filter(|a| q.is_empty() || a.album_lower.contains(q) || a.artist_lower.contains(q))
            .collect();
        let filtered_artists: Vec<&LocalArtist> = artists
            .iter()
            .filter(|a| q.is_empty() || a.artist_lower.contains(q))
            .collect();

        let current_tab = if is_cloud { self.v.cloud_local_tab } else { self.v.local_tab };
        match current_tab {
            LocalMusicTab::Overview => {
                if !filtered_albums.is_empty() {
                    let sh = row(ui, 30.);
                    text(ui, sub(sh, 0., 0., sh.width() - 90., 28.), tr("Albums"), 18., Weight::Bold, WHITE);
                    if filtered_albums.len() > 10 {
                        let all_w = (ui.ctx.measure(&show_all(), 13., Weight::Semibold).x + 12.).max(64.);
                        if link_text_ex(ui, (id_ns, "all-albums"), sub(sh, sh.width() - all_w, 4., all_w, 24.), &show_all(), 13., Weight::Semibold, MUTED).0 {
                            if is_cloud { self.v.cloud_local_tab = LocalMusicTab::Albums; } else { self.v.local_tab = LocalMusicTab::Albums; }
                        }
                    }
                    ui.space(8.);
                    let w = ui.available_width();
                    let cols = ((w + 14.) / 172.).floor().max(2.) as usize;
                    let card_w = ((w - 14. * (cols - 1) as f32) / cols as f32).floor();
                    let shown = filtered_albums.len().min(cols * 2);
                    let mut chosen: Option<(String, String)> = None;
                    for chunk in filtered_albums[..shown].chunks(cols) {
                        let r = row(ui, card_w + 54.);
                        for (c_idx, al) in chunk.iter().enumerate() {
                            let cr = sub(r, c_idx as f32 * (card_w + 14.), 0., card_w, card_w + 48.);
                            let (hr, h) = hit(ui, (id_ns, "ov-al", &al.album, &al.artist), cr, &al.album);
                            ui.painter().fill(cr, 12., tone(0.06 * h));
                            let art_r = sub(cr, 6., 6., card_w - 12., card_w - 12.);
                            self.cover(ui, art_r, &al.art, false, Icon::Music);
                            text(ui, sub(cr, 8., card_w - 2., card_w - 16., 20.), &al.album, 13.5, Weight::Semibold, WHITE);
                            text(ui, sub(cr, 8., card_w + 18., card_w - 16., 18.), &al.artist, 12., Weight::Regular, MUTED);
                            if hr.clicked() {
                                chosen = Some((al.album.clone(), al.artist.clone()));
                            }
                        }
                        ui.space(10.);
                    }
                    if let Some((album, artist)) = chosen {
                        let next = LocalMusicFocus::Album { album, artist };
                        if is_cloud { self.v.cloud_local_focus = next; } else { self.v.local_focus = next; }
                        ui.ctx.request_repaint();
                        return;
                    }
                }

                if !filtered_artists.is_empty() {
                    ui.space(6.);
                    let sh = row(ui, 30.);
                    text(ui, sub(sh, 0., 0., sh.width() - 90., 28.), tr("Artists"), 18., Weight::Bold, WHITE);
                    if filtered_artists.len() > 10 {
                        let all_w = (ui.ctx.measure(&show_all(), 13., Weight::Semibold).x + 12.).max(64.);
                        if link_text_ex(ui, (id_ns, "all-artists"), sub(sh, sh.width() - all_w, 4., all_w, 24.), &show_all(), 13., Weight::Semibold, MUTED).0 {
                            if is_cloud { self.v.cloud_local_tab = LocalMusicTab::Artists; } else { self.v.local_tab = LocalMusicTab::Artists; }
                        }
                    }
                    ui.space(8.);
                    let w = ui.available_width();
                    let cols = ((w + 14.) / 158.).floor().max(2.) as usize;
                    let card_w = ((w - 14. * (cols - 1) as f32) / cols as f32).floor();
                    let shown = filtered_artists.len().min(cols * 2);
                    let mut chosen: Option<String> = None;
                    for chunk in filtered_artists[..shown].chunks(cols) {
                        let r = row(ui, card_w + 52.);
                        for (c_idx, ar) in chunk.iter().enumerate() {
                            let cr = sub(r, c_idx as f32 * (card_w + 14.), 0., card_w, card_w + 46.);
                            let (hr, h) = hit(ui, (id_ns, "ov-ar", &ar.artist), cr, &ar.artist);
                            ui.painter().fill(cr, 12., tone(0.06 * h));
                            let art_r = sub(cr, 10., 6., card_w - 20., card_w - 20.);
                            self.cover(ui, art_r, &ar.art, true, Icon::User);
                            center(ui, sub(cr, 6., card_w - 8., card_w - 12., 20.), &ar.artist, 13.5, Weight::Semibold, WHITE);
                            let sc = tf("{count} songs", &[("count", &ar.song_count.to_string())]);
                            center(ui, sub(cr, 6., card_w + 12., card_w - 12., 18.), &sc, 11.5, Weight::Regular, MUTED);
                            if hr.clicked() {
                                chosen = Some(ar.artist.clone());
                            }
                        }
                        ui.space(10.);
                    }
                    if let Some(artist) = chosen {
                        let next = LocalMusicFocus::Artist(artist);
                        if is_cloud { self.v.cloud_local_focus = next; } else { self.v.local_focus = next; }
                        ui.ctx.request_repaint();
                        return;
                    }
                }

                ui.space(6.);
                let sh = row(ui, 30.);
                text(ui, sub(sh, 0., 0., sh.width() - 90., 28.), tr("Songs"), 18., Weight::Bold, WHITE);
                if ts.len() > 25 {
                    let all_w = (ui.ctx.measure(&show_all(), 13., Weight::Semibold).x + 12.).max(64.);
                    if link_text_ex(ui, (id_ns, "all-songs"), sub(sh, sh.width() - all_w, 4., all_w, 24.), &show_all(), 13., Weight::Semibold, MUTED).0 {
                        if is_cloud { self.v.cloud_local_tab = LocalMusicTab::Songs; } else { self.v.local_tab = LocalMusicTab::Songs; }
                    }
                }
                ui.space(6.);
                let filter = (!q.is_empty()).then(|| {
                    ts.iter()
                        .enumerate()
                        .filter(|(_, t)| pages::track_matches_filter(t, q))
                        .map(|(i, _)| i)
                        .collect::<Vec<_>>()
                });
                if filter.as_ref().map_or(ts.is_empty(), Vec::is_empty) {
                    state(ui, Icon::Music, tr("No songs match the filter"), tr("Try part of a title or an artist"), None);
                } else {
                    self.rows_with_order(ui, Rows { name: context_name, uri: context_uri, tracks: ts, order: filter.as_deref(), own, limit: if q.is_empty() { 25 } else { usize::MAX }, art: ui.available_width() >= pages::TIGHT }, None);
                }
            }
            LocalMusicTab::Songs => {
                let filter = (!q.is_empty()).then(|| {
                    ts.iter()
                        .enumerate()
                        .filter(|(_, t)| pages::track_matches_filter(t, q))
                        .map(|(i, _)| i)
                        .collect::<Vec<_>>()
                });
                if filter.as_ref().map_or(ts.is_empty(), Vec::is_empty) {
                    state(ui, Icon::Music, tr("No songs match the filter"), tr("Try part of a title or an artist"), None);
                } else {
                    self.rows_with_order(ui, Rows { name: context_name, uri: context_uri, tracks: ts, order: filter.as_deref(), own, limit: usize::MAX, art: ui.available_width() >= pages::TIGHT }, None);
                }
            }
            LocalMusicTab::ForYou => self.local_for_you(ui, ts),
            LocalMusicTab::Albums => {
                if filtered_albums.is_empty() {
                    state(ui, Icon::Music, tr("No songs match the filter"), tr("Try part of a title or an artist"), None);
                    return;
                }
                let w = ui.available_width();
                let cols = ((w + 14.) / 172.).floor().max(2.) as usize;
                let card_w = ((w - 14. * (cols - 1) as f32) / cols as f32).floor();
                let mut chosen: Option<(String, String)> = None;
                for chunk in filtered_albums.chunks(cols) {
                    let r = row(ui, card_w + 54.);
                    for (c_idx, al) in chunk.iter().enumerate() {
                        let cr = sub(r, c_idx as f32 * (card_w + 14.), 0., card_w, card_w + 48.);
                        let (hr, h) = hit(ui, (id_ns, "al", &al.album, &al.artist), cr, &al.album);
                        ui.painter().fill(cr, 12., tone(0.06 * h));
                        let art_r = sub(cr, 6., 6., card_w - 12., card_w - 12.);
                        self.cover(ui, art_r, &al.art, false, Icon::Music);
                        text(ui, sub(cr, 8., card_w - 2., card_w - 16., 20.), &al.album, 13.5, Weight::Semibold, WHITE);
                        text(ui, sub(cr, 8., card_w + 18., card_w - 16., 18.), &al.artist, 12., Weight::Regular, MUTED);
                        if hr.clicked() {
                            chosen = Some((al.album.clone(), al.artist.clone()));
                        }
                    }
                    ui.space(10.);
                }
                if let Some((album, artist)) = chosen {
                    let next = LocalMusicFocus::Album { album, artist };
                    if is_cloud { self.v.cloud_local_focus = next; } else { self.v.local_focus = next; }
                    ui.ctx.request_repaint();
                }
            }
            LocalMusicTab::Artists => {
                if filtered_artists.is_empty() {
                    state(ui, Icon::Music, tr("No songs match the filter"), tr("Try part of a title or an artist"), None);
                    return;
                }
                let w = ui.available_width();
                let cols = ((w + 14.) / 158.).floor().max(2.) as usize;
                let card_w = ((w - 14. * (cols - 1) as f32) / cols as f32).floor();
                let mut chosen: Option<String> = None;
                for chunk in filtered_artists.chunks(cols) {
                    let r = row(ui, card_w + 52.);
                    for (c_idx, ar) in chunk.iter().enumerate() {
                        let cr = sub(r, c_idx as f32 * (card_w + 14.), 0., card_w, card_w + 46.);
                        let (hr, h) = hit(ui, (id_ns, "ar", &ar.artist), cr, &ar.artist);
                        ui.painter().fill(cr, 12., tone(0.06 * h));
                        let art_r = sub(cr, 10., 6., card_w - 20., card_w - 20.);
                        self.cover(ui, art_r, &ar.art, true, Icon::User);
                        center(ui, sub(cr, 6., card_w - 8., card_w - 12., 20.), &ar.artist, 13.5, Weight::Semibold, WHITE);
                        let sc = tf("{count} songs", &[("count", &ar.song_count.to_string())]);
                        center(ui, sub(cr, 6., card_w + 12., card_w - 12., 18.), &sc, 11.5, Weight::Regular, MUTED);
                        if hr.clicked() {
                            chosen = Some(ar.artist.clone());
                        }
                    }
                    ui.space(10.);
                }
                if let Some(artist) = chosen {
                    let next = LocalMusicFocus::Artist(artist);
                    if is_cloud { self.v.cloud_local_focus = next; } else { self.v.local_focus = next; }
                    ui.ctx.request_repaint();
                }
            }
        }
    }
    fn forget_folder(&mut self, path: &str) {
        self.prefs.local_folders.retain(|p| p != path);
        self.forget(vec![path.into()])
    }
    fn forget_files(&mut self) {
        let files = std::mem::take(&mut self.prefs.local_files);
        self.forget(files.into_iter().map(PathBuf::from).collect())
    }
    /// Takes what is in `gone` from the list, except for what another entry still covers.
    fn forget(&mut self, gone: Vec<PathBuf>) {
        self.save();
        let jobs = self.jobs.clone();
        self.v.scanning = true;
        let keep: Vec<_> = self.prefs.local_folders.iter().chain(&self.prefs.local_files).map(PathBuf::from).collect();
        tokio::task::spawn_blocking(move || {
            let mut files = local_files::load_registry();
            files.retain(|f| {
                !gone.iter().any(|g| local_files::path_within(&f.path, g))
                    || keep.iter().any(|k| local_files::path_within(&f.path, k))
            });
            jobs.send(Event::Scanned(local_files::save_registry(&files).is_ok()))
        });
    }
    pub fn setting(&self, ui: &mut Ui, label: &str) -> Rect {
        // Three choices next to each other need the lower limit. The label wraps then.
        let size = (ui.available_width() * 0.47).clamp(190., 266.);
        self.setting_with(ui, label, size)
    }
    /// A line with a control of width `size` at its end. A label without enough room wraps.
    pub fn setting_with(&self, ui: &mut Ui, label: &str, size: f32) -> Rect {
        let w = ui.available_width();
        let l = ui.layout_text(label, &TextStyle::new(15.).weight(Weight::Medium).wrap(w - size - 35.));
        let a = row(ui, (l.size.y + 24.).max(48.).round());
        let mut p = ui.painter();
        let theme = css::active();
        let bg = theme.surface_bg.unwrap_or_else(|| tone(0.052));
        let border = theme.surface_border.unwrap_or_else(|| tone(0.07));
        let fg = theme.text.unwrap_or(WHITE);
        let radius = theme.card_radius.unwrap_or(12.);
        let own = portfolio::on();
        if own {
            p.fill(rect(a.left(), a.bottom() + 3., w, 1.), 0., tone(0.12))
        } else {
            p.fill(a, radius, bg.fade(theme.surface_opacity.unwrap_or(1.0)));
            p.stroke(a, radius, 1., border)
        }
        p.text(vec2(a.left() + if own { 0. } else { 15. }, (a.center().y - l.size.y * 0.5).round()), &l, fg);
        self.v.settings_find.mark(ui, a, label);
        sub(a, w - size - if own { 0. } else { 14. }, (a.height() * 0.5 - 17.).round(), size, 34.)
    }
    pub fn setting_switch(&self, ui: &mut Ui, label: &str, value: bool) -> bool {
        self.keyed_switch(ui, label, label, value)
    }
    /// For labels that are not unique.
    pub fn keyed_switch(&self, ui: &mut Ui, key: &str, label: &str, mut value: bool) -> bool {
        let a = self.setting_with(ui, label, 52.);
        let r = ui.in_rect(key, sub(a, if portfolio::on() { 14. } else { 0. }, 3., 52., 32.), |ui| ui.add(Toggle::new(&mut value).scale(0.86).tint(accent_color())));
        ui.ctx.access_label(r.id, label);
        r.changed()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_lines_say_each_thing_once_and_hide_generated_names() {
        let line = |kind, subtitle: &str| item_line(&LibraryItem { kind, subtitle: subtitle.into(), ..Default::default() });
        assert_eq!(line(LibraryKind::Artist, "Artist"), "Artist");
        assert_eq!(line(LibraryKind::Playlist, "31abcdefghijklmnopqrstuvw0xy"), "Playlist");
        assert_eq!(line(LibraryKind::Playlist, "Loop Collective"), "Playlist, Loop Collective");
        assert_eq!(line(LibraryKind::Album, "Vera Lund"), "Album, Vera Lund");
        let counted = |kind| item_line(&LibraryItem { kind, count: Some(4), ..Default::default() });
        assert_eq!(counted(LibraryKind::LikedSongs), "4 songs");
        assert_eq!(counted(LibraryKind::Folder), "Folder");
    }
    #[test]
    fn filters_by_kind_and_text_and_keeps_pins_on_top() {
        let item = |name: &str, kind, pinned| LibraryItem { name: name.into(), uri: name.into(), kind, pinned, ..Default::default() };
        let all = [item("Ochre", LibraryKind::Album, false), item("Road", LibraryKind::Playlist, false), item("Дорога", LibraryKind::Playlist, true)];
        let names = |kind, q| filter(all.iter(), kind, None, None, q, LibrarySort::Recents).into_iter().map(|i| i.name).collect::<Vec<_>>();
        assert_eq!(names(None, ""), ["Дорога", "Ochre", "Road"], "without dates the order stays as it came");
        assert_eq!(names(Some(0), ""), ["Дорога", "Road"]);
        assert_eq!(names(None, " дОРо "), ["Дорога"]);
        assert!(names(Some(2), "").is_empty());
        let vera = LibraryItem { subtitle: "Artist".into(), ..item("Vera", LibraryKind::Artist, false) };
        assert!(filter([vera].iter(), None, None, None, "artist", LibrarySort::Name).is_empty(), "every artist is an Artist");
        let twice = [item("Road", LibraryKind::Playlist, false), item("Road", LibraryKind::Playlist, false)];
        assert_eq!(filter(twice.iter(), None, None, None, "road", LibrarySort::Name).len(), 1, "a list and its folder both have it");
    }
    #[test]
    fn sorts_the_library_five_ways_and_filters_playlist_owners() {
        let item = |uri: &str, name: &str, kind, by: &str, added: &str, played: &str| LibraryItem {
            uri: uri.into(),
            name: name.into(),
            kind,
            subtitle: by.into(),
            added_at: added.into(),
            played_at: played.into(),
            ..Default::default()
        };
        let all = [
            item("spotify:playlist:mix", "Mix", LibraryKind::Playlist, "You", "2026-01-05T00:00:00Z", ""),
            item("spotify:user:me:folder:1", "Trips", LibraryKind::Folder, "", "", ""),
            item("spotify:album:ember", "ember", LibraryKind::Album, "Vera Lund", "2026-01-01T00:00:00Z", "2026-02-01T00:00:00Z"),
            item("spotify:artist:nf", "Night Ferry", LibraryKind::Artist, "Artist", "2026-01-09T00:00:00Z", ""),
            item(LIKED, "Liked Songs", LibraryKind::LikedSongs, "", "", ""),
            item("spotify:playlist:dw", "Discover Weekly", LibraryKind::Playlist, "Spotify", "2026-01-02T00:00:00Z", ""),
            item("spotify:playlist:coast", "Coast", LibraryKind::Playlist, "31abcdefghijklmnopqrstuvw0xy", "2026-01-03T00:00:00Z", "2025-12-01T00:00:00Z"),
        ];
        let names = |sort| filter(all.iter(), None, None, None, "", sort).into_iter().map(|i| i.name).collect::<Vec<_>>();
        assert_eq!(names(LibrarySort::Recents), ["Liked Songs", "ember", "Night Ferry", "Mix", "Coast", "Discover Weekly", "Trips"]);
        assert_eq!(names(LibrarySort::Added), ["Liked Songs", "Night Ferry", "Mix", "Coast", "Discover Weekly", "ember", "Trips"]);
        assert_eq!(names(LibrarySort::Name), ["Coast", "Discover Weekly", "ember", "Liked Songs", "Mix", "Night Ferry", "Trips"]);
        assert_eq!(names(LibrarySort::Creator), ["Liked Songs", "Mix", "Night Ferry", "Discover Weekly", "ember", "Coast", "Trips"], "a generated name is no creator");
        assert_eq!(names(LibrarySort::Custom), ["Mix", "Trips", "ember", "Night Ferry", "Liked Songs", "Discover Weekly", "Coast"], "custom preserves rootlist order");
        let by_you: Vec<_> = filter(all.iter(), Some(0), Some(PlaylistOwnerFilter::ByYou), None, "", LibrarySort::Custom)
            .into_iter().map(|i| i.name).collect();
        assert_eq!(by_you, ["Mix", "Liked Songs"]);
        let by_spotify: Vec<_> = filter(all.iter(), Some(0), Some(PlaylistOwnerFilter::BySpotify), None, "", LibrarySort::Custom)
            .into_iter().map(|i| i.name).collect();
        assert_eq!(by_spotify, ["Discover Weekly"]);

        let mut downloads = mystify_core::downloads::OfflineManifest::default();
        downloads.insert(mystify_core::downloads::OfflinePlaylist {
            uri: "spotify:playlist:mix".into(),
            title: "Mix".into(),
            ..Default::default()
        });
        downloads.insert(mystify_core::downloads::OfflinePlaylist {
            uri: "spotify:playlist:dw".into(),
            title: "Discover Weekly".into(),
            ..Default::default()
        });
        let only_downloaded: Vec<_> = filter(all.iter(), None, None, Some(&downloads), "", LibrarySort::Custom)
            .into_iter().map(|i| i.name).collect();
        assert_eq!(only_downloaded, ["Mix", "Discover Weekly"]);
        let downloaded_by_you: Vec<_> = filter(all.iter(), Some(0), Some(PlaylistOwnerFilter::ByYou), Some(&downloads), "", LibrarySort::Custom)
            .into_iter().map(|i| i.name).collect();
        assert_eq!(downloaded_by_you, ["Mix"]);
    }
    #[test]
    fn track_columns_protect_title_and_never_overlap() {
        let all = TrackColumns::default();
        let text_x = 98.;
        // Ultra-narrow: drops optional columns including time to keep title readable.
        let narrow = compute_track_columns(360., text_x, false, true, true, true, all);
        assert!(!narrow.show_album && !narrow.show_added && !narrow.show_plays && !narrow.show_time);
        assert!(narrow.title_w >= 170.);
        // Medium narrow: keeps time, hides album/date/plays so title stays >= MIN_TITLE.
        let small = compute_track_columns(560., text_x, false, true, true, true, all);
        assert!(small.show_time && !small.show_album && !small.show_added && !small.show_plays);
        assert!(small.title_w >= TrackColumnLayout::MIN_TITLE);
        // Medium: adds album first, before date added and plays.
        let med = compute_track_columns(720., text_x, false, true, true, true, all);
        assert!(med.show_album && med.show_time);
        assert!(!med.show_added && !med.show_plays);
        assert!(med.title_w >= TrackColumnLayout::MIN_TITLE);
        assert!(med.album_x + med.album_w <= med.plays_x);
        // Wide: shows all columns with zero overlap between title, album, plays, date, heart, time.
        let wide = compute_track_columns(1200., text_x, false, true, true, true, all);
        assert!(wide.show_album && wide.show_added && wide.show_plays && wide.show_time);
        assert!(text_x + wide.title_w < wide.album_x);
        assert!(wide.album_x + wide.album_w <= wide.plays_x);
        assert!(wide.plays_x + wide.plays_w <= wide.date_x);
        assert!(wide.date_x + wide.date_w <= wide.heart_x);
        assert!(wide.heart_x + 34. <= wide.time_x);
        // User toggles hide specific columns cleanly and reclaim width.
        let hidden = TrackColumns { hide_album: true, hide_added: true, hide_plays: true, hide_time: true, ..Default::default() };
        let minimal = compute_track_columns(1200., text_x, false, true, true, true, hidden);
        assert!(!minimal.show_album && !minimal.show_added && !minimal.show_plays && !minimal.show_time);
        assert!(minimal.title_w > 980.);
    }
    #[test]
    fn track_columns_order_persistence_and_helpers() {
        // Backwards-compatible deserialization when `order` is absent in old settings files.
        let old: TrackColumns = serde_json::from_str(
            r#"{"hide_album":false,"hide_added":true,"hide_plays":false,"hide_time":true}"#,
        )
        .unwrap();
        assert_eq!(old.ordered(), TrackColumn::DEFAULT_ORDER);
        assert!(!old.hide_album && old.hide_added && !old.hide_plays && old.hide_time);

        // Deduplicates corrupt/partial orders cleanly.
        let mut corrupt = TrackColumns {
            order: [TrackColumn::Time, TrackColumn::Time, TrackColumn::Added, TrackColumn::Time],
            ..Default::default()
        };
        assert_eq!(
            corrupt.ordered(),
            [TrackColumn::Time, TrackColumn::Added, TrackColumn::Album, TrackColumn::Plays]
        );
        corrupt.reset();
        assert!(corrupt.is_default());

        // Toggle, move_column (before/after), move_step (with boundary clamping), and reset.
        let mut prefs = TrackColumns::default();
        assert!(prefs.is_visible(TrackColumn::Plays));
        prefs.toggle(TrackColumn::Plays);
        assert!(prefs.is_hidden(TrackColumn::Plays));
        prefs.toggle(TrackColumn::Plays);
        assert!(prefs.is_visible(TrackColumn::Plays));

        // Move Time before Album -> [Time, Album, Plays, Added]
        assert!(prefs.move_column(TrackColumn::Time, TrackColumn::Album, false));
        assert_eq!(
            prefs.ordered(),
            [TrackColumn::Time, TrackColumn::Album, TrackColumn::Plays, TrackColumn::Added]
        );
        // No-op move
        assert!(!prefs.move_column(TrackColumn::Time, TrackColumn::Album, false));
        // Move Time after Plays -> [Album, Plays, Time, Added]
        assert!(prefs.move_column(TrackColumn::Time, TrackColumn::Plays, true));
        assert_eq!(
            prefs.ordered(),
            [TrackColumn::Album, TrackColumn::Plays, TrackColumn::Time, TrackColumn::Added]
        );
        // Step right/left and clamp at boundaries
        assert!(prefs.move_step(TrackColumn::Added, -1));
        assert_eq!(
            prefs.ordered(),
            [TrackColumn::Album, TrackColumn::Plays, TrackColumn::Added, TrackColumn::Time]
        );
        assert!(!prefs.move_step(TrackColumn::Album, -1));
        assert!(!prefs.move_step(TrackColumn::Time, 1));
        assert!(prefs.is_default());
    }
    #[test]
    fn track_columns_custom_orders_never_overlap() {
        let text_x = 98.;
        let orders = [
            [TrackColumn::Time, TrackColumn::Album, TrackColumn::Plays, TrackColumn::Added],
            [TrackColumn::Added, TrackColumn::Plays, TrackColumn::Time, TrackColumn::Album],
            [TrackColumn::Plays, TrackColumn::Added, TrackColumn::Album, TrackColumn::Time],
            [TrackColumn::Album, TrackColumn::Time, TrackColumn::Added, TrackColumn::Plays],
        ];
        for order in orders {
            let prefs = TrackColumns { order, ..Default::default() };
            for mix in [false, true] {
                for w in [560., 760., 1200., 1600.] {
                    let layout = compute_track_columns(w, text_x, mix, true, true, true, prefs);
                    let slots: Vec<_> = layout.visible_slots().collect();
                    let mut prev_end = text_x + layout.title_w + if layout.tempo_w > 0. { 18. + layout.tempo_w } else { 0. };
                    let mut last_rank = None;
                    for (col, x, cw) in &slots {
                        assert!(*x >= prev_end - 0.01, "overlap at w={w} mix={mix} order={order:?} col={col:?}: {x} < {prev_end}");
                        let rank = order.iter().position(|c| c == col).unwrap();
                        if let Some(prev_rank) = last_rank {
                            assert!(rank > prev_rank, "order mismatch at w={w} order={order:?}");
                        }
                        last_rank = Some(rank);
                        prev_end = x + cw;
                    }
                    // When Time is not last, heart sits after all body columns; when Time is last, heart sits before Time.
                    if let Some((TrackColumn::Time, tx, _)) = slots.last() {
                        assert!(layout.heart_x + 34. <= *tx + 0.01);
                    } else {
                        assert!(prev_end <= layout.heart_x + 0.01, "heart overlap at w={w} order={order:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn dismissible_track_columns_leave_space_for_row_actions() {
        let orders = [
            TrackColumn::DEFAULT_ORDER,
            [TrackColumn::Time, TrackColumn::Album, TrackColumn::Plays, TrackColumn::Added],
            [TrackColumn::Added, TrackColumn::Plays, TrackColumn::Time, TrackColumn::Album],
            [TrackColumn::Album, TrackColumn::Time, TrackColumn::Added, TrackColumn::Plays],
        ];
        for order in orders {
            for hidden in 0..16 {
                for custom in [false, true] {
                    let prefs = TrackColumns {
                        order, hide_album: hidden & 1 != 0, hide_added: hidden & 2 != 0,
                        hide_plays: hidden & 4 != 0, hide_time: hidden & 8 != 0,
                        ..if custom {
                            TrackColumns { title_pct: 700, plays_w: 150, added_w: 220, time_w: 95, ..Default::default() }
                        } else {
                            TrackColumns::default()
                        }
                    };
                    for text_x in [46., 98.] {
                        for mix in [false, true] {
                            for w in [360., 560., 760., 1200., 1600.] {
                                let layout = compute_track_columns(w - 34., text_x, mix, true, true, true, prefs).with_dismiss_action();
                                let mut spans = vec![
                                    (text_x, text_x + layout.title_w),
                                    (layout.heart_x, layout.heart_x + 34.),
                                    (layout.heart_x + 34., layout.heart_x + 68.), // Dismiss beside Like.
                                    (w - 38., w - 4.), // Options.
                                ];
                                if layout.tempo_w > 0. {
                                    spans.push((layout.tempo_x, layout.tempo_x + layout.tempo_w));
                                }
                                spans.extend(layout.visible_slots().map(|(_, x, width)| (x, x + width)));
                                spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                                for pair in spans.windows(2) {
                                    assert!(pair[0].1 <= pair[1].0 + 0.01,
                                        "dismiss action overlaps a column: w={w} text_x={text_x} mix={mix} custom={custom} hidden={hidden} order={order:?} spans={spans:?}");
                                }
                                assert!(spans.last().unwrap().1 <= w);
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn track_columns_resize_dividers_adjust_widths_without_overlap() {
        let text_x = 98.;
        let w = 1200.;
        // Legacy JSON without width fields deserializes with 0 (auto defaults).
        let old: TrackColumns = serde_json::from_str(
            r#"{"hide_album":false,"hide_added":false,"hide_plays":false,"hide_time":false}"#,
        )
        .unwrap();
        assert_eq!((old.title_pct, old.plays_w, old.added_w, old.time_w), (0, 0, 0, 0));
        assert!(old.is_default());

        // Dragging Title | Album divider left grows Album and shrinks Title cleanly.
        let mut prefs = TrackColumns::default();
        let before = compute_track_columns(w, text_x, false, true, true, true, prefs);
        assert!(apply_column_resize(&mut prefs, &before, 0, -80.));
        assert!(!prefs.is_default());
        let after = compute_track_columns(w, text_x, false, true, true, true, prefs);
        assert!(after.album_w > before.album_w + 70.);
        assert!(after.title_w < before.title_w - 70.);
        assert!(text_x + after.title_w < after.album_x);

        // Dragging Album | Plays divider right grows Album, shrinks Plays (cascading into Date added),
        // and keeps Title width anchored steady.
        let mut prefs2 = TrackColumns::default();
        let b2 = compute_track_columns(w, text_x, false, true, true, true, prefs2);
        assert!(apply_column_resize(&mut prefs2, &b2, 1, 70.));
        let a2 = compute_track_columns(w, text_x, false, true, true, true, prefs2);
        assert!(a2.album_w > b2.album_w + 60.);
        assert!(a2.plays_w < b2.plays_w);
        assert!(a2.date_w < b2.date_w);
        assert!((a2.title_w - b2.title_w).abs() <= 2.);

        // Dragging Plays | Date added divider right widens Plays and shifts Date added right.
        let mut prefs3 = TrackColumns::default();
        let b3 = compute_track_columns(w, text_x, false, true, true, true, prefs3);
        assert!(apply_column_resize(&mut prefs3, &b3, 2, 30.));
        let a3 = compute_track_columns(w, text_x, false, true, true, true, prefs3);
        assert!(a3.plays_w > b3.plays_w + 25.);
        assert!(a3.date_w < b3.date_w - 25.);
        assert!(a3.date_x > b3.date_x + 25.);
        assert!(a3.plays_x + a3.plays_w <= a3.date_x);

        // Custom order [Plays, Album, Added, Time]: resize Plays | Album divider right.
        let mut prefs4 = TrackColumns {
            order: [TrackColumn::Plays, TrackColumn::Album, TrackColumn::Added, TrackColumn::Time],
            ..Default::default()
        };
        let b4 = compute_track_columns(w, text_x, false, true, true, true, prefs4);
        assert!(apply_column_resize(&mut prefs4, &b4, 1, 28.));
        let a4 = compute_track_columns(w, text_x, false, true, true, true, prefs4);
        assert!(a4.plays_w > b4.plays_w + 20.);
        assert!(a4.album_w < b4.album_w - 20.);
        assert!((a4.title_w - b4.title_w).abs() <= 2.);

        // Hidden Album: resize Title | Plays divider left widens Plays, right shrinks Plays & cascades.
        let mut prefs5 = TrackColumns { hide_album: true, ..Default::default() };
        let b5 = compute_track_columns(w, text_x, false, true, true, true, prefs5);
        assert!(apply_column_resize(&mut prefs5, &b5, 0, -24.));
        let a5 = compute_track_columns(w, text_x, false, true, true, true, prefs5);
        assert!(a5.plays_w > b5.plays_w + 20.);
        assert!(a5.title_w < b5.title_w - 20.);
        assert!(apply_column_resize(&mut prefs5, &a5, 0, 50.));
        let a5b = compute_track_columns(w, text_x, false, true, true, true, prefs5);
        assert!(a5b.plays_w < a5.plays_w);

        // reset_widths clears custom widths while preserving visibility and custom order.
        let mut custom = TrackColumns {
            hide_added: true,
            order: [TrackColumn::Time, TrackColumn::Album, TrackColumn::Plays, TrackColumn::Added],
            title_pct: 400,
            plays_w: 120,
            added_w: 160,
            time_w: 72,
            ..Default::default()
        };
        custom.reset_widths();
        assert!(custom.hide_added);
        assert_eq!(custom.order, [TrackColumn::Time, TrackColumn::Album, TrackColumn::Plays, TrackColumn::Added]);
        assert_eq!((custom.title_pct, custom.plays_w, custom.added_w, custom.time_w), (0, 0, 0, 0));

        // Medium width: widening Plays via dragging Album | Plays left must not push columns over
        // the auto visibility cutoff and make them vanish mid-drag.
        let med_w = 870.;
        let mut med_prefs = TrackColumns::default();
        let med_before = compute_track_columns(med_w, text_x, false, true, true, true, med_prefs);
        assert!(med_before.show_album && med_before.show_plays && med_before.show_added && med_before.show_time);
        assert!(apply_column_resize(&mut med_prefs, &med_before, 1, -40.));
        let med_after = compute_track_columns(med_w, text_x, false, true, true, true, med_prefs);
        assert!(
            med_after.show_album && med_after.show_plays && med_after.show_added && med_after.show_time,
            "columns vanished mid-drag at w={med_w}: {med_after:?}"
        );
        assert!(med_after.plays_w > med_before.plays_w);
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TrackColumnLayout {
    pub show_album: bool,
    pub show_added: bool,
    pub show_plays: bool,
    pub show_time: bool,
    pub tempo_w: f32,
    pub title_w: f32,
    pub tempo_x: f32,
    pub album_x: f32,
    pub album_w: f32,
    pub plays_x: f32,
    pub plays_w: f32,
    pub date_x: f32,
    pub date_w: f32,
    pub heart_x: f32,
    pub time_x: f32,
    pub time_w: f32,
    pub slots: [Option<(TrackColumn, f32, f32)>; 4],
}

impl TrackColumnLayout {
    pub const MIN_TITLE: f32 = 220.;
    pub const MIN_TITLE_RESIZE: f32 = 140.;
    pub const MIN_ALBUM_RESIZE: f32 = 100.;
    pub const GAP: f32 = 16.;

    pub fn visible_slots(&self) -> impl Iterator<Item = (TrackColumn, f32, f32)> + '_ {
        self.slots.iter().copied().flatten()
    }

    /// The caller reserves 34 points before computing columns. Keep dismissal beside Like,
    /// then move a trailing Time column into that space so it stays beside the options.
    fn with_dismiss_action(mut self) -> Self {
        if let Some((TrackColumn::Time, x, _)) = self.slots.iter_mut().flatten().last() {
            *x += 34.;
            self.time_x = *x;
        }
        self
    }
}

pub(crate) fn compute_track_columns(
    w: f32,
    text_x: f32,
    mix: bool,
    has_album: bool,
    has_added: bool,
    has_plays: bool,
    prefs: TrackColumns,
) -> TrackColumnLayout {
    const MIN_ALBUM: f32 = 140.;
    const TEMPO_W: f32 = 150.;

    let eff_plays_w = prefs.plays_width();
    let eff_date_w = prefs.added_width();
    let eff_time_w = prefs.time_width();

    let order = prefs.ordered();
    let want_album = has_album && !prefs.hide_album;
    let want_added = has_added && !prefs.hide_added;
    let want_plays = has_plays && !prefs.hide_plays;
    let want_time = !prefs.hide_time;
    let wants = |col: TrackColumn| match col {
        TrackColumn::Album => want_album,
        TrackColumn::Added => want_added,
        TrackColumn::Plays => want_plays,
        TrackColumn::Time => want_time,
    };

    let custom_w = prefs.has_custom_widths();
    let min_title_vis = if custom_w {
        TrackColumnLayout::MIN_TITLE_RESIZE
    } else {
        TrackColumnLayout::MIN_TITLE
    };
    let min_album_vis = if custom_w {
        TrackColumnLayout::MIN_ALBUM_RESIZE
    } else {
        MIN_ALBUM
    };

    let time_reserve = 82. + eff_time_w;
    let show_time = want_time && (w - time_reserve - text_x) >= min_title_vis;
    let time_pos = order.iter().position(|&c| c == TrackColumn::Time).unwrap_or(3);
    let time_could_be_interior = show_time
        && order[time_pos + 1..].iter().any(|&c| wants(c));
    let budget_right = if time_could_be_interior {
        w - 82. - (eff_time_w + TrackColumnLayout::GAP)
    } else if show_time {
        w - time_reserve
    } else {
        (w - 82.).max(text_x + 80.)
    };

    let avail = (budget_right - text_x).max(60.);
    let tempo_w = if mix && avail >= min_title_vis + TEMPO_W + 18. {
        TEMPO_W
    } else {
        0.
    };
    let tempo_span = if tempo_w > 0. { 18. + tempo_w } else { 0. };
    let mut extra = (avail - tempo_span - min_title_vis).max(0.);

    // Keep Album longest; drop Plays first, then Date added, then Album as window shrinks.
    let mut show_album = want_album && extra >= min_album_vis + TrackColumnLayout::GAP;
    if show_album {
        extra -= min_album_vis + TrackColumnLayout::GAP;
    }
    let can_added = !want_album || show_album;
    let show_added = can_added && want_added && extra >= eff_date_w + TrackColumnLayout::GAP;
    if show_added {
        extra -= eff_date_w + TrackColumnLayout::GAP;
    }
    let can_plays = can_added && (!want_added || show_added);
    let show_plays = can_plays && want_plays && extra >= eff_plays_w + TrackColumnLayout::GAP;

    let mut visible = [TrackColumn::Album; 4];
    let mut vis_len = 0;
    for col in order {
        let on = match col {
            TrackColumn::Album => show_album,
            TrackColumn::Added => show_added,
            TrackColumn::Plays => show_plays,
            TrackColumn::Time => show_time,
        };
        if on {
            visible[vis_len] = col;
            vis_len += 1;
        }
    }

    let time_is_last = vis_len > 0 && visible[vis_len - 1] == TrackColumn::Time;
    let (mut time_x, heart_x, cols_right, body_len) = if time_is_last {
        let tx = w - 42. - eff_time_w;
        let hx = tx - 34.;
        (tx, hx, hx - 6., vis_len - 1)
    } else {
        let hx = w - 76.;
        (w, hx, (hx - 6.).max(text_x + 80.), vis_len)
    };

    let fixed_span: f32 = visible[..body_len]
        .iter()
        .filter_map(|col| match col {
            TrackColumn::Album => None,
            TrackColumn::Plays => Some(TrackColumnLayout::GAP + eff_plays_w),
            TrackColumn::Added => Some(TrackColumnLayout::GAP + eff_date_w),
            TrackColumn::Time => Some(TrackColumnLayout::GAP + eff_time_w),
        })
        .sum();

    let flex_pool = (cols_right - text_x - tempo_span - fixed_span).max(60.);
    let (title_w, album_w) = if show_album {
        let avail_flex = (flex_pool - TrackColumnLayout::GAP).max(60.);
        let share = prefs.title_share();
        let t_w = (avail_flex * share)
            .max(min_title_vis)
            .min((avail_flex - min_album_vis).max(min_title_vis.min(avail_flex)));
        let aw = (avail_flex - t_w).max(0.);
        if aw < min_album_vis.min(120.) {
            show_album = false;
            (flex_pool, 0.)
        } else {
            (t_w, aw)
        }
    } else {
        (flex_pool, 0.)
    };

    let tempo_x = text_x + title_w + 18.;
    let mut album_x = cols_right;
    let mut plays_x = cols_right;
    let mut date_x = cols_right;
    let mut slots = [None; 4];
    let mut slot_len = 0;
    let mut cursor = text_x + title_w + tempo_span;
    for &col in &visible[..body_len] {
        if col == TrackColumn::Album && !show_album {
            continue;
        }
        cursor += TrackColumnLayout::GAP;
        let cw = match col {
            TrackColumn::Album => {
                album_x = cursor;
                album_w
            }
            TrackColumn::Plays => {
                plays_x = cursor;
                eff_plays_w
            }
            TrackColumn::Added => {
                date_x = cursor;
                eff_date_w
            }
            TrackColumn::Time => {
                time_x = cursor;
                eff_time_w
            }
        };
        slots[slot_len] = Some((col, cursor, cw));
        slot_len += 1;
        cursor += cw;
    }
    if time_is_last {
        slots[slot_len] = Some((TrackColumn::Time, time_x, eff_time_w));
    }

    TrackColumnLayout {
        show_album,
        show_added,
        show_plays,
        show_time,
        tempo_w,
        title_w,
        tempo_x,
        album_x,
        album_w,
        plays_x,
        plays_w: eff_plays_w,
        date_x,
        date_w: eff_date_w,
        heart_x,
        time_x,
        time_w: eff_time_w,
        slots,
    }
}

/// Applies a horizontal resize drag (`dx`) to the divider immediately left of visible slot `divider_idx`.
pub(crate) fn apply_column_resize(
    prefs: &mut TrackColumns,
    layout: &TrackColumnLayout,
    divider_idx: usize,
    dx: f32,
) -> bool {
    let slots: Vec<_> = layout.visible_slots().collect();
    if divider_idx >= slots.len() || dx == 0. {
        return false;
    }
    let before = *prefs;
    let left = if divider_idx == 0 { None } else { Some(slots[divider_idx - 1].0) };
    let right = slots[divider_idx].0;
    let avail_flex = (layout.title_w + layout.album_w).max(1.);

    let fixed_bounds = |col: TrackColumn| -> Option<(f32, f32)> {
        match col {
            TrackColumn::Album => None,
            TrackColumn::Plays => Some((TrackColumns::MIN_PLAYS_W, TrackColumns::MAX_PLAYS_W)),
            TrackColumn::Added => Some((TrackColumns::MIN_ADDED_W, TrackColumns::MAX_ADDED_W)),
            TrackColumn::Time => Some((TrackColumns::MIN_TIME_W, TrackColumns::MAX_TIME_W)),
        }
    };
    let cur_fixed = |p: &TrackColumns, col: TrackColumn| -> f32 {
        match col {
            TrackColumn::Album => 0.,
            TrackColumn::Plays => p.plays_width(),
            TrackColumn::Added => p.added_width(),
            TrackColumn::Time => p.time_width(),
        }
    };
    let set_fixed = |p: &mut TrackColumns, col: TrackColumn, w: f32| {
        let val = w.round().clamp(1., u16::MAX as f32) as u16;
        match col {
            TrackColumn::Album => {}
            TrackColumn::Plays => p.plays_w = val,
            TrackColumn::Added => p.added_w = val,
            TrackColumn::Time => p.time_w = val,
        }
    };
    let shrink_fixed = |p: &mut TrackColumns, col: TrackColumn, need: f32| -> f32 {
        let Some((min_w, _)) = fixed_bounds(col) else { return 0. };
        let cur = cur_fixed(p, col);
        let d = need.min((cur - min_w).max(0.));
        if d > 0. {
            set_fixed(p, col, cur - d);
        }
        d
    };
    let grow_fixed = |p: &mut TrackColumns, col: TrackColumn, need: f32| -> f32 {
        let Some((_, max_w)) = fixed_bounds(col) else { return 0. };
        let cur = cur_fixed(p, col);
        let d = need.min((max_w - cur).max(0.));
        if d > 0. {
            set_fixed(p, col, cur + d);
        }
        d
    };
    let shrink_cascade = |p: &mut TrackColumns, tail: &[(TrackColumn, f32, f32)], mut need: f32| -> f32 {
        let mut total = 0.;
        for &(col, _, _) in tail {
            if need <= 0. {
                break;
            }
            let d = shrink_fixed(p, col, need);
            total += d;
            need -= d;
        }
        total
    };
    let set_title_pct = |p: &mut TrackColumns, new_title_w: f32, new_avail_flex: f32| {
        let pct = (new_title_w / new_avail_flex.max(1.) * 1000.).round();
        p.title_pct = pct.clamp(
            f32::from(TrackColumns::MIN_TITLE_PCT),
            f32::from(TrackColumns::MAX_TITLE_PCT),
        ) as u16;
    };

    match (left, right) {
        (None, TrackColumn::Album) => {
            let min_t = TrackColumnLayout::MIN_TITLE_RESIZE.min(avail_flex);
            let max_t = (avail_flex - TrackColumnLayout::MIN_ALBUM_RESIZE).max(min_t);
            let new_t = (layout.title_w + dx).clamp(min_t, max_t);
            set_title_pct(prefs, new_t, avail_flex);
        }
        (Some(TrackColumn::Album), rcol) => {
            if dx > 0. {
                let delta = shrink_cascade(prefs, &slots[divider_idx..], dx);
                if delta > 0. {
                    set_title_pct(prefs, layout.title_w, avail_flex + delta);
                }
            } else {
                let room = (layout.album_w - TrackColumnLayout::MIN_ALBUM_RESIZE).max(0.);
                let delta = grow_fixed(prefs, rcol, (-dx).min(room));
                if delta > 0. {
                    set_title_pct(prefs, layout.title_w, (avail_flex - delta).max(1.));
                }
            }
        }
        (Some(lcol), TrackColumn::Album) => {
            if dx > 0. {
                let room = (layout.album_w - TrackColumnLayout::MIN_ALBUM_RESIZE).max(0.);
                let delta = grow_fixed(prefs, lcol, dx.min(room));
                if delta > 0. {
                    set_title_pct(prefs, layout.title_w, (avail_flex - delta).max(1.));
                }
            } else {
                let delta = shrink_fixed(prefs, lcol, -dx);
                if delta > 0. {
                    set_title_pct(prefs, layout.title_w, avail_flex + delta);
                }
            }
        }
        (None, rcol) => {
            if layout.show_album {
                let min_t = TrackColumnLayout::MIN_TITLE_RESIZE.min(avail_flex);
                let max_t = (avail_flex - TrackColumnLayout::MIN_ALBUM_RESIZE).max(min_t);
                let new_t = (layout.title_w + dx).clamp(min_t, max_t);
                set_title_pct(prefs, new_t, avail_flex);
            } else if dx > 0. {
                shrink_cascade(prefs, &slots[divider_idx..], dx);
            } else {
                let room = (layout.title_w - TrackColumnLayout::MIN_TITLE_RESIZE).max(0.);
                grow_fixed(prefs, rcol, (-dx).min(room));
            }
        }
        (Some(lcol), rcol) => {
            if dx > 0. {
                if let Some((_, max_w)) = fixed_bounds(lcol) {
                    let max_grow = (max_w - cur_fixed(prefs, lcol)).max(0.);
                    let shrunk = shrink_cascade(prefs, &slots[divider_idx..], dx.min(max_grow));
                    if shrunk > 0. {
                        grow_fixed(prefs, lcol, shrunk);
                    }
                }
            } else if let Some((_, max_w)) = fixed_bounds(rcol) {
                let max_grow = (max_w - cur_fixed(prefs, rcol)).max(0.);
                let shrunk = shrink_fixed(prefs, lcol, (-dx).min(max_grow));
                if shrunk > 0. {
                    grow_fixed(prefs, rcol, shrunk);
                }
            }
        }
    }

    *prefs != before
}

#[cfg(test)]
mod local_collection_index_tests {
    use super::*;
    use mystify_core::catalog::AlbumRef;

    fn track(uri: &str, artist: &str, album: Option<&str>) -> Track {
        Track {
            uri: uri.to_string(),
            artist_names: artist.to_string(),
            album: album.map(|name| AlbumRef {
                uri: String::new(),
                name: name.to_string(),
            }),
            ..Track::default()
        }
    }

    #[test]
    fn reuses_cached_rc_for_same_slice() {
        let tracks = vec![
            track("spotify:local:::a:1", "Artist A", Some("Album 1")),
            track("spotify:local:::b:2", "Artist B", Some("Album 2")),
        ];
        let mut slot = None;
        let first = LocalCollectionIndex::get_or_build(&mut slot, &tracks);
        let second = LocalCollectionIndex::get_or_build(&mut slot, &tracks);
        assert!(Rc::ptr_eq(&first, &second));
    }

    #[test]
    fn invalidates_on_length_or_boundary_uri_change() {
        let mut tracks = vec![
            track("spotify:local:::a:1", "Artist A", Some("Album 1")),
            track("spotify:local:::b:2", "Artist B", Some("Album 2")),
        ];
        let mut slot = None;
        let initial = LocalCollectionIndex::get_or_build(&mut slot, &tracks);

        // Mutate last URI in place (same ptr & len) -> must rebuild.
        tracks[1].uri = "spotify:local:::c:3".to_string();
        tracks[1].artist_names = "Artist C".to_string();
        let after_boundary = LocalCollectionIndex::get_or_build(&mut slot, &tracks);
        assert!(!Rc::ptr_eq(&initial, &after_boundary));
        assert_eq!(after_boundary.artists[1].artist, "Artist C");

        // Change length -> must rebuild.
        tracks.push(track("spotify:local:::d:4", "Artist D", Some("Album 3")));
        let after_push = LocalCollectionIndex::get_or_build(&mut slot, &tracks);
        assert!(!Rc::ptr_eq(&after_boundary, &after_push));
        assert_eq!(after_push.artists.len(), 3);
        assert_eq!(after_push.albums.len(), 3);
    }

    #[test]
    fn groups_deduplicates_falls_back_and_sorts_case_insensitively() {
        let tracks = vec![
            track("u1", "  ", Some("  ")),
            track("u2", "zoe", None),
            track("u3", "ZOE", Some("Alpha")),
            track("u4", "beta", Some("alpha")),
            track("u5", "Zoe", Some("ALPHA")),
        ];
        let mut slot = None;
        let data = LocalCollectionIndex::get_or_build(&mut slot, &tracks);

        // Artists sorted by lowercase: beta (1), Unknown artist (1), zoe (3)
        assert_eq!(data.artists.len(), 3);
        assert_eq!(data.artists[0].artist_lower, "beta");
        assert_eq!(data.artists[0].song_count, 1);
        assert_eq!(data.artists[1].artist, "Unknown artist");
        assert_eq!(data.artists[1].song_count, 1);
        assert_eq!(data.artists[2].artist_lower, "zoe");
        assert_eq!(data.artists[2].song_count, 3);

        // Albums: (alpha, beta), (alpha, zoe), (local files, unknown artist), (local files, zoe)
        assert_eq!(data.albums.len(), 4);
        let album_keys: Vec<(&str, &str)> = data
            .albums
            .iter()
            .map(|a| (a.album_lower.as_str(), a.artist_lower.as_str()))
            .collect();
        assert!(album_keys.contains(&("alpha", "beta")));
        assert!(album_keys.contains(&("alpha", "zoe")));
        assert!(album_keys.contains(&("local files", "unknown artist")));
        assert!(album_keys.contains(&("local files", "zoe")));
        // Verify sorted by album_lower
        assert!(data.albums.windows(2).all(|w| w[0].album_lower <= w[1].album_lower));
    }

    #[test]
    fn handles_empty_slice_and_caches_it() {
        let mut slot = None;
        let first = LocalCollectionIndex::get_or_build(&mut slot, &[]);
        assert!(first.albums.is_empty());
        assert!(first.artists.is_empty());
        let second = LocalCollectionIndex::get_or_build(&mut slot, &[]);
        assert!(Rc::ptr_eq(&first, &second));
    }
}

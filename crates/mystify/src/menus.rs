use super::*;
use mystify_core::actions::{PlaylistPosition as Position, RootlistPosition as Root};
use changes::Change;
use dialogs::{add_dialog, sign_out_dialog};
use rust_glass::geometry::smoothstep;

mod actions;
mod dialogs;
mod options;
mod submenu;

pub struct MenuExit {
    at: f64,
    confirmed: bool,
}

#[derive(Clone, Debug)]
pub struct ImportDraft {
    pub path: std::path::PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub description: String,
    pub duration_ms: u64,
    pub is_explicit: bool,
    pub cover_bytes: Option<Arc<Vec<u8>>>,
    pub cover_art: ImageSet,
}

#[derive(Clone)]
pub enum Menu {
    ShuffleStyle,
    TrackColumns,
    /// Secondary navigation grouped behind one button in the Portfolio top bar.
    Navigate,
    Lyric {
        line: String,
        full: String,
    },
    Create,
    Edit {
        uri: String,
        name: String,
        desc: String,
        folder: bool,
    },
    Delete(String, String),
    RemoveDownload(String, String),
    PlaylistAdd(LibraryItem, Box<Track>, AddCheck),
    /// Something an extension has to say, optionally with sections, progress, and action buttons.
    Message {
        run: Option<u64>,
        title: String,
        from: String,
        body: String,
        sections: Vec<extensions::ModalSection>,
        buttons: Vec<extensions::ModalButton>,
        progress: Option<f32>,
    },
    Logout,
    Clear,
    Song(Box<Track>, Option<(String, String)>),
    Artist {
        uri: String,
        name: String,
    },
    Library(LibraryItem),
    Details(String, String, bool),
    Move(String),
    /// The menu of a profile: its gear/settings and the "more" button.
    Profile { username: String, own: bool },
    /// Editing the listener's display name.
    ProfileEdit {
        username: String,
        name: String,
        original: String,
        avatar: ImageSet,
        saving: bool,
        error: bool,
    },
    /// Official-style modal for importing up to 10 local audio files to Spotify's cloud.
    ImportModal {
        items: Vec<ImportDraft>,
        index: usize,
    },
}
impl Menu {
    pub fn track(t: Track, src: Option<(String, String)>) -> Self {
        Self::Song(Box::new(t), src)
    }
    pub fn artist(artist: ArtistRef) -> Self {
        Self::Artist {
            uri: artist.uri,
            name: artist.name,
        }
    }
    pub fn library_item(item: &LibraryItem) -> Self {
        if item.kind == LibraryKind::Artist {
            Self::artist(ArtistRef {
                uri: item.uri.clone(),
                name: item.name.clone(),
            })
        } else {
            Self::Library(item.clone())
        }
    }
    /// A box in the middle of the window, in place of a list of actions. Signing out has its own.
    fn is_dialog(&self) -> bool {
        matches!(self, Edit { .. } | Delete(..) | RemoveDownload(..) | PlaylistAdd(..) | Clear | ProfileEdit { .. } | ImportModal { .. } | Message { .. })
    }
    fn key(&self) -> String {
        match self {
            Song(t, src) => format!(
                "song:{}|{}",
                t.uri,
                src.as_ref()
                    .map(|(u, id)| format!("{u}:{id}"))
                    .unwrap_or_default()
            ),
            Artist { uri, .. } => format!("artist:{uri}"),
            Library(i) => format!("library:{}", i.uri),
            Details(u, ..) => format!("details:{u}"),
            ShuffleStyle => "shuffle-style".into(),
            TrackColumns => "track-columns".into(),
            Navigate => "navigate".into(),
            Lyric { .. } => "lyric".into(),
            Create => "create".into(),
            Edit { uri, folder, .. } => format!("edit:{uri}:{folder}"),
            Delete(u, _) => format!("delete:{u}"),
            RemoveDownload(u, _) => format!("remove-download:{u}"),
            PlaylistAdd(item, track, _) => format!("add:{}:{}", item.uri, track.uri),
            Message { from, title, .. } => format!("message:{from}:{title}"),
            Move(u) => format!("move:{u}"),
            Logout => "logout".into(),
            Clear => "clear".into(),
            Profile { username, .. } => format!("profile:{username}"),
            ProfileEdit { username, .. } => format!("profile-edit:{username}"),
            ImportModal { .. } => "import-modal".into(),
        }
    }
    pub fn same_target(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

#[derive(Debug, Clone, Copy)]
pub enum SleepChoice {
    Minutes(u64),
    EndOfTrack,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddCheck {
    Checking,
    Duplicate,
    Incomplete,
    Ready,
}

fn check_add(list: &PlaylistPage, track: &Track) -> AddCheck {
    if list
        .tracks
        .iter()
        .any(|t| local_files::same_track_uri(&t.uri, track))
    {
        AddCheck::Duplicate
    } else if list.total_tracks > list.tracks.len() as u64 {
        AddCheck::Incomplete
    } else {
        AddCheck::Ready
    }
}

#[test]
fn duplicate_check_does_not_assume_an_incomplete_playlist_is_safe() {
    let mut list = PlaylistPage {
        tracks: vec![Track { uri: "a".into(), ..Default::default() }],
        total_tracks: 2,
        ..Default::default()
    };
    let track = |uri: &str| Track { uri: uri.into(), ..Default::default() };
    assert_eq!(check_add(&list, &track("a")), AddCheck::Duplicate);
    assert_eq!(check_add(&list, &track("b")), AddCheck::Incomplete);
    list.total_tracks = 1;
    assert_eq!(check_add(&list, &track("b")), AddCheck::Ready);

    let local_list = PlaylistPage {
        tracks: vec![Track {
            uri: "spotify:local:Daft+Punk:RAM:Instant+Crush:337".into(),
            ..Default::default()
        }],
        total_tracks: 1,
        ..Default::default()
    };
    let mystify_local = Track {
        uri: "spotify:local:Daft%20Punk:RAM:Instant%20Crush:337400".into(),
        title: "Instant Crush".into(),
        artist_names: "Daft Punk".into(),
        album: Some(AlbumRef {
            uri: String::new(),
            name: "RAM".into(),
        }),
        duration_ms: 337_400,
        ..Default::default()
    };
    assert_eq!(check_add(&local_list, &mystify_local), AddCheck::Duplicate);
}

pub struct PickState {
    pub track: Track,
    pub query: String,
    pub folder: Option<LibraryItem>,
    pub items: Option<Vec<LibraryItem>>,
    pub loading: bool,
    pub request: u64,
    pub focus: bool,
    pub error: Option<&'static str>,
}
impl PickState {
    fn new(track: Track) -> Self {
        Self {
            track,
            query: String::new(),
            folder: None,
            items: None,
            loading: false,
            request: 0,
            focus: true,
            error: None,
        }
    }
}

pub enum Submenu {
    Sleep,
    Snooze,
    Artists(Vec<ArtistRef>),
    Pick(Box<PickState>),
}

#[derive(Clone)]
enum SubKind {
    Sleep,
    Snooze,
    Artists(Vec<ArtistRef>),
    Pick(Box<Track>),
}

struct Entry {
    icon: Icon,
    label: String,
    action: Option<Do>,
    submenu: Option<SubKind>,
    hint: Option<String>,
    divider: bool,
    danger: bool,
}
impl Entry {
    fn new(icon: Icon, label: impl Into<String>, action: Do) -> Self {
        Self {
            icon,
            label: label.into(),
            action: Some(action),
            submenu: None,
            hint: None,
            divider: false,
            danger: false,
        }
    }
    fn submenu(icon: Icon, label: impl Into<String>, kind: SubKind) -> Self {
        Self {
            icon,
            label: label.into(),
            action: None,
            submenu: Some(kind),
            hint: None,
            divider: false,
            danger: false,
        }
    }
    fn divider(mut self) -> Self {
        self.divider = true;
        self
    }
    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

enum Do {
    Open(Route),
    /// Sidebar-style navigation, with the same index and transition as pressing its button.
    Visit(Route),
    Play(Route),
    QueueCollection(Route),
    Change(Change),
    Copy(String),
    CopyText {
        text: String,
        toast: &'static str,
    },
    Share(String),
    OpenUrl(String),
    Next(Menu),
    PlayTrack,
    PlayOnce,
    ShuffleMode(mystify_player::ShuffleMode),
    Snooze(u64),
    FavoriteArtist(String, String),
    Queue(bool),
    /// Look the local song up, then write what is found into the file.
    FixLocal(Box<Track>),
    Edit(String),
    Pin(String, bool),
    Sleep(SleepChoice),
    Radio {
        label: String,
        context: String,
        seed: String,
    },
    Discover(discover::Seed),
    BlockArtist {
        uri: String,
        name: String,
        blocked: bool,
    },
    Credits(Box<Track>),
    Cover(String),
    CoverReset(String),
    Download(String),
    DownloadCancel(String),
    DownloadRemove(String),
    Export {
        tracks: Vec<Track>,
        source: String,
        pick: bool,
    },
    ExportCancel,
    PickImportAudio,
    ImportLocal(Track),
    DeleteImported(String, String),
    SelectTracks(String),
    EditProfile(String),
    CopyProfile(String),
    /// An item of an extension: its run and its id.
    Extension(u64, u64),
}
use Menu::*;

pub fn copy(ctx: &mut Context, uri: &str) {
    let link = uri.strip_prefix("spotify:").map_or_else(
        || uri.to_owned(),
        |s| format!("https://open.spotify.com/{}", s.replace(':', "/")),
    );
    ctx.copy_text(link);
    ctx.toast(Some(Icon::Copy), tr("Link copied"))
}

/// Public link of a profile, with the share id Spotify adds when copying it.
fn profile_link(username: &str) -> String {
    let user = username.strip_prefix("spotify:user:").unwrap_or(username);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let si = nanos ^ (user.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    format!("https://open.spotify.com/user/{user}?si={si:016x}")
}

const ROW_H: f32 = 38.;
const DIVIDER_H: f32 = 9.;
const MENU_PAD: f32 = 10.;
const DIALOG_PAD: f32 = 22.;
const PICK_W: f32 = 300.;

enum PickAction {
    Back,
    OpenFolder(LibraryItem),
    Add(LibraryItem, Track),
    Create(Track),
}

impl Desk {
    pub fn popup(&mut self, ctx: &mut Context, menu: Menu) {
        if matches!(&menu, Menu::Song(t, _) if t.narration.is_some()) {
            self.open_dj();
            return;
        }
        self.v.menu_focus = matches!(menu, Edit { .. } | ProfileEdit { .. });
        self.v.menu = Some(menu);
        self.v.menu_exit = None;
        self.v.menu_time = ctx.time;
        self.v.menu_pos = ctx.pointer_or(ctx.screen.center());
        self.v.submenu = None;
        self.v.submenu_time = ctx.time;
        ctx.set_focus(None);
        ctx.request_repaint()
    }

    /// Opens the profile details dialog for the listener's own profile.
    pub fn open_profile_edit(&mut self, ctx: &mut Context, username: &str) {
        let mut data = None;
        for page in self.pages.values() {
            match page.as_ref() {
                Page::User(u) if u.is_current_user || u.username == username => {
                    data = Some((u.display_name.clone(), u.image.clone()));
                    break;
                }
                Page::Profile(u) if u.username == username || u.username.is_empty() => {
                    data = Some((u.display_name.clone(), u.avatar.clone()));
                    break;
                }
                _ => {}
            }
        }
        let (display, avatar) = data.unwrap_or_default();
        let name = if display.is_empty() { username.to_string() } else { display };
        self.popup(
            ctx,
            ProfileEdit {
                username: username.strip_prefix("spotify:user:").unwrap_or(username).to_string(),
                name: name.clone(),
                original: name,
                avatar,
                saving: false,
                error: false,
            },
        );
    }
    fn dismiss_menu(&mut self, ctx: &mut Context, menu: Menu, confirmed: bool) {
        if matches!(menu, Edit { .. }) {
            self.v.create_add_track = None;
        }
        ctx.set_focus(None);
        ctx.request_repaint();
        if ctx.theme.reduce_motion {
            self.v.logout = confirmed && matches!(menu, Logout);
        } else {
            self.v.menu_exit = Some(MenuExit {
                at: ctx.time,
                confirmed,
            });
            self.v.menu = Some(menu);
        }
    }

    /// Dialogs sit in the middle of the window, menus where they were opened.
    fn menu_area(&self, ctx: &mut Context, m: &Menu, entries: &[Entry]) -> Rect {
        let size = Self::menu_size(ctx, m, entries);
        if m.is_dialog() || matches!(m, Logout) {
            Rect::from_center_size(ctx.screen.center(), size)
        } else {
            Rect::from_min_size(self.v.menu_pos, size).clamp_inside(ctx.screen.shrink(12.))
        }
    }
    fn menu_size(ctx: &mut Context, m: &Menu, entries: &[Entry]) -> Vec2 {
        let dialog = m.is_dialog();
        let w = if matches!(m, ImportModal { .. }) {
            580.
        } else if matches!(m, ProfileEdit { .. }) {
            448.
        } else if matches!(m, Message { sections, buttons, .. } if !sections.is_empty() || !buttons.is_empty()) {
            520.
        } else if dialog {
            428.
        } else if matches!(m, ShuffleStyle) {
            let max_w = (ctx.screen.width() - 24.).clamp(278., 380.);
            entries
                .iter()
                .map(|e| {
                    let lw = ctx.measure(&e.label, 14.5, Weight::Medium).x;
                    let hw = e
                        .hint
                        .as_deref()
                        .map_or(0., |h| ctx.measure(h, 12.5, Weight::Medium).x + 20.);
                    lw + hw + MENU_PAD * 2. + 66.
                })
                .fold(278_f32, f32::max)
                .min(max_w)
        } else if matches!(m, Song(..)) || matches!(m, Artist { .. }) || matches!(m, TrackColumns) {
            286.
        } else {
            278.
        };
        let content: f32 = entries
            .iter()
            .enumerate()
            .map(|(i, e)| ROW_H + if i > 0 && e.divider { DIVIDER_H } else { 0. })
            .sum();
        let h = match m {
            Edit { uri, folder, .. } if !uri.is_empty() && !*folder => 300.,
            Edit { .. } => 200.,
            ProfileEdit { .. } => 330.,
            ImportModal { items, .. } => if items.is_empty() { 340. } else { 446. },
            Delete(..) | RemoveDownload(..) | PlaylistAdd(..) | Clear => 206.,
            TrackColumns => 252.,
            // About as much as the text needs. The rest scrolls.
            Message { body, sections, progress, .. } => {
                let mut lines: usize = body.lines().map(|l| l.chars().count().div_ceil(48).max(1)).sum();
                for s in sections {
                    if !s.heading.is_empty() {
                        lines += 2;
                    }
                    if !s.text.is_empty() {
                        lines += s.text.lines().map(|l| l.chars().count().div_ceil(48).max(1)).sum::<usize>();
                    }
                    lines += s.items.len();
                }
                let bar = if progress.is_some() { 26. } else { 0. };
                (lines as f32 * 22. + 156. + bar).clamp(200., 540.).min((ctx.screen.height() - 24.).max(200.))
            }
            _ => (content + MENU_PAD * 2. + 2.).clamp(62., (ctx.screen.height() - 24.).max(62.)),
        };
        vec2(w, h)
    }

    pub fn menu(&mut self, ctx: &mut Context) {
        let Some(mut m) = self.v.menu.take() else {
            self.extensions.close_menu();
            return;
        };
        let mut entries = self.entries(&m, ctx);
        if ctx.input.secondary_clicked && ctx.time > self.v.menu_time && self.v.menu_exit.is_none()
        {
            let pointer = ctx.input.pointer.unwrap_or(self.v.menu_pos);
            let covered = self.v.floating.iter().any(|f| f.contains(pointer));
            let target = self.v.right_targets[if covered { self.v.page_targets } else { 0 }..]
                .iter()
                .rev()
                .find(|(rect, _)| rect.contains(pointer))
                .map(|(_, menu)| menu.clone());
            let area = self.menu_area(ctx, &m, &entries);
            let sub_rect = self.v.submenu.as_ref().map(|sub| self.submenu_area(ctx, sub));
            let inside = area.contains(pointer) || sub_rect.is_some_and(|r| r.contains(pointer));
            if inside {
                // Right-clicks inside the open dialog/menu belong to its fields.
            } else if let Some(target_menu) = target {
                if target_menu.same_target(&m) {
                    self.dismiss_menu(ctx, m.clone(), false);
                    if self.v.menu_exit.is_none() {
                        return;
                    }
                } else {
                    self.v.menu = Some(target_menu.clone());
                    self.v.menu_exit = None;
                    self.v.menu_time = ctx.time;
                    self.v.menu_pos = pointer;
                    self.v.submenu = None;
                    self.v.submenu_time = ctx.time;
                    ctx.set_focus(None);
                    ctx.request_repaint();
                    m = target_menu;
                    entries = self.entries(&m, ctx);
                }
            } else {
                self.dismiss_menu(ctx, m.clone(), false);
                if self.v.menu_exit.is_none() {
                    return;
                }
            }
        }
        let closing = self.v.menu_exit.is_some();
        let entered = |now: f64| ((now - self.v.menu_time) / 0.18).clamp(0., 1.) as f32;
        let appear = |t: f32| 1. - (1. - t).powi(3);
        let (t, presence) = if let Some(exit) = &self.v.menu_exit {
            let progress = ((ctx.time - exit.at) / 0.15) as f32;
            if progress >= 1. || ctx.theme.reduce_motion {
                self.v.logout = exit.confirmed && matches!(m, Logout);
                self.v.menu_exit = None;
                self.v.submenu = None;
                ctx.set_focus(None);
                ctx.request_repaint();
                return;
            }
            let from = entered(exit.at);
            let fade = 1. - smoothstep(0., 1., progress);
            (from * (1. - progress), appear(from) * fade)
        } else if ctx.theme.reduce_motion {
            (1., 1.)
        } else {
            let t = entered(ctx.time);
            (t, appear(t))
        };
        if t < 1. || closing {
            ctx.request_repaint();
        }
        let mut escape = ctx.input.take_key(Key::Escape);
        if matches!(m, Logout) {
            match sign_out_dialog(ctx, self.v.menu_time, t, presence, closing, escape) {
                Some(confirmed) if !closing => self.dismiss_menu(ctx, m, confirmed),
                _ => self.v.menu = Some(m),
            }
            return;
        }
        if !closing && escape && self.v.submenu.is_some() {
            self.v.submenu = None;
            self.v.submenu_time = ctx.time;
            escape = false;
            ctx.set_focus(None);
            ctx.request_repaint();
        }
        let dialog = m.is_dialog();
        let area = self.menu_area(ctx, &m, &entries);
        let block = ctx.layer(Id::new("scrim"), Order::Modal);
        ctx.interact(
            Id::new("block"),
            ctx.screen,
            ctx.screen,
            block,
            Sense::Click,
        );
        let s = ctx.screen;
        ctx.painter(block, s).fill(
            s,
            0.,
            Color::black(if dialog { 0.52 * t } else { 0.14 * t }),
        );
        let mut submenu = self.v.submenu.take();
        let sub_rect_now = submenu.as_ref().map(|sub| self.submenu_area(ctx, sub));
        let mut close = escape;
        if ctx.input.pressed {
            if let Some(p) = ctx.input.pointer {
                if !area.contains(p) && !sub_rect_now.is_some_and(|r| r.contains(p)) {
                    close = true;
                }
            }
        }
        let mut selected: Option<Do> = None;
        let mut pick_action: Option<PickAction> = None;
        let mut rows = Rows::default();
        let offset = 1. - presence;
        let panel_rect = area.scale_from_center(1. - 0.08 * offset, 1. - 0.12 * offset);
        if dialog {
            ctx.clear_focus_list();
        }
        Panel::new(("options", self.v.menu_time.to_bits()), panel_rect)
            .presence(1. - offset)
            .order(Order::Popup)
            .padding(if dialog { DIALOG_PAD } else { MENU_PAD })
            .corner(if dialog { 24. } else { 22. })
            .show(ctx, |ui| {
                if closing || close {
                    freeze_menu(ui);
                }
                let a = ui.available();
                match &mut m {
                    Edit { uri, name, desc, folder } => {
                        selected = self.edit_dialog(ui, a, uri, name, desc, *folder, &mut close);
                    }
                    Message { .. } => self.message_dialog(ui, a, &m, &mut close),
                    PlaylistAdd(item, track, status) => {
                        selected = add_dialog(ui, a, item, track, *status, &mut close);
                    }
                    Delete(..) | RemoveDownload(..) | Clear => selected = self.confirm_dialog(ui, a, &m, &mut close),
                    ProfileEdit { .. } => self.profile_dialog(ui, &mut m, &mut close),
                    ImportModal { .. } => self.import_dialog(ui, &mut m, &mut close),
                    TrackColumns => self.track_columns_menu(ui),
                    _ => rows = menu_rows(ui, entries),
                }
            });
        selected = selected.or(rows.chosen);
        if let Some((kind, anchor)) = rows.open {
            if !submenu
                .as_ref()
                .is_some_and(|sub| Self::same_submenu(sub, &kind))
            {
                let sub = match kind {
                    SubKind::Sleep => Submenu::Sleep,
                    SubKind::Snooze => Submenu::Snooze,
                    SubKind::Artists(a) => Submenu::Artists(a),
                    SubKind::Pick(t) => Submenu::Pick(Box::new(PickState::new(*t))),
                };
                let size = self.submenu_size(ctx, &sub);
                self.v.submenu_pos = Self::submenu_pos(ctx, anchor, size);
                self.v.submenu_time = ctx.time;
                submenu = Some(sub);
                ctx.request_repaint();
            }
        } else if rows.on_plain {
            submenu = None;
        }
        if let Some(mut sub) = submenu {
            let rect = self.submenu_area(ctx, &sub);
            self.v.submenu_pos = rect.min;
            let sub_presence = if closing {
                presence
            } else if ctx.theme.reduce_motion {
                1.
            } else {
                appear(((ctx.time - self.v.submenu_time) / 0.14).clamp(0., 1.) as f32)
            };
            if sub_presence < 1. || closing {
                ctx.request_repaint();
            }
            if sub_presence > 0.001 {
                Panel::new(("submenu", self.v.submenu_time.to_bits()), rect)
                    .presence(sub_presence)
                    .order(Order::Popup)
                    .padding(MENU_PAD)
                    .corner(22.)
                    .show(ctx, |ui| {
                        if closing || close {
                            freeze_menu(ui);
                        }
                        ui.opacity *= sub_presence;
                        match self.draw_submenu(ui, &mut sub) {
                            Some(SubAction::Do(d)) => selected = Some(d),
                            Some(SubAction::Pick(p)) => pick_action = Some(p),
                            None => {}
                        }
                    });
            }
            let stays = matches!(pick_action, None | Some(PickAction::Back | PickAction::OpenFolder(_)));
            if !closing && selected.is_none() && !close && stays {
                self.v.submenu = Some(sub);
            }
        }
        if closing {
            self.v.menu = Some(m);
        } else if let Some(action) = pick_action {
            self.pick(ctx, m, action);
        } else if let Some(d) = selected {
            self.v.submenu = None;
            ctx.set_focus(None);
            let song = if let Song(t, _) = m { Some(t) } else { None };
            self.perform(ctx, d, song.as_deref());
        } else if close {
            self.v.submenu = None;
            self.dismiss_menu(ctx, m, false);
        } else {
            self.v.menu = Some(m);
        }
    }

    fn track_columns_menu(&mut self, ui: &mut Ui) {
        ui.spacing = 0.;
        let head = row(ui, 28.);
        let title = tr("Columns");
        let hint = tr("Drag headers");
        let tw = ui.ctx.measure(title, 12.5, Weight::Semibold).x;
        let hw = ui.ctx.measure(hint, 11.5, Weight::Regular).x;
        text(
            ui,
            sub(head, 12., 0., (head.width() - 24.).min(tw + 2.), 24.),
            title,
            12.5,
            Weight::Semibold,
            muted_color(),
        );
        if tw + hw + 34. <= head.width() {
            right(
                ui,
                sub(head, head.width() - 12. - hw - 2., 0., hw + 2., 24.),
                hint,
                11.5,
                Weight::Regular,
                faint_color(),
            );
        }
        let order = self.extra.track_columns.ordered();
        for (idx, col) in order.into_iter().enumerate() {
            let b = row(ui, ROW_H);
            let visible = self.extra.track_columns.is_visible(col);
            let left_btn = sub(b, b.width() - 56., (b.height() - 24.) * 0.5, 24., 24.);
            let right_btn = sub(b, b.width() - 28., (b.height() - 24.) * 0.5, 24., 24.);
            let toggle_w = (left_btn.left() - 6. - b.left()).max(80.);
            let toggle_rect = rect(b.left(), b.top(), toggle_w, b.height());
            let (r, hv) = hit(ui, ("col-toggle", col), toggle_rect, tr(col.label()));
            let down = press(ui, &r);
            let item = toggle_rect.shrink(down * 1.5);
            let mut p = ui.painter();
            p.fill(item, 12., tone(0.105 * hv));
            p.stroke(item, 12., 1., tone(0.075 * hv));
            let c = vec2(item.left() + 20., item.center().y);
            if visible {
                p.icon(c, 18., Icon::CheckCircle, accent_color());
            } else {
                p.stroke(
                    Rect::from_center_size(c, Vec2::splat(16.5)),
                    Corner::Capsule,
                    1.5,
                    muted_color().fade(0.45 + 0.3 * hv),
                );
            }
            drop(p);
            let label_color = if visible {
                text_color()
            } else {
                muted_color().lerp(text_color(), hv * 0.4)
            };
            text(
                ui,
                rect(
                    item.left() + 42.,
                    item.top(),
                    (item.right() - item.left() - 48.).max(20.),
                    item.height(),
                ),
                tr(col.label()),
                14.5,
                Weight::Medium,
                label_color,
            );
            if r.clicked() {
                self.extra.track_columns.toggle(col);
                self.save();
            }
            if idx > 0 {
                let (lr, lhv) = hit(ui, ("col-left", col), left_btn, tr("Move left"));
                ui.painter().fill(left_btn, Corner::Capsule, tone(0.12 * lhv));
                ui.painter().icon(
                    left_btn.center(),
                    14.,
                    Icon::ChevronLeft,
                    muted_color().lerp(text_color(), lhv),
                );
                if lr.hovered {
                    tooltip(ui.ctx, lr.id, left_btn, tr("Move left"));
                }
                if lr.clicked() && self.extra.track_columns.move_step(col, -1) {
                    self.save();
                }
            } else {
                ui.painter().icon(
                    left_btn.center(),
                    14.,
                    Icon::ChevronLeft,
                    muted_color().fade(0.25),
                );
            }
            if idx < 3 {
                let (rr, rhv) = hit(ui, ("col-right", col), right_btn, tr("Move right"));
                ui.painter().fill(right_btn, Corner::Capsule, tone(0.12 * rhv));
                ui.painter().icon(
                    right_btn.center(),
                    14.,
                    Icon::ChevronRight,
                    muted_color().lerp(text_color(), rhv),
                );
                if rr.hovered {
                    tooltip(ui.ctx, rr.id, right_btn, tr("Move right"));
                }
                if rr.clicked() && self.extra.track_columns.move_step(col, 1) {
                    self.save();
                }
            } else {
                ui.painter().icon(
                    right_btn.center(),
                    14.,
                    Icon::ChevronRight,
                    muted_color().fade(0.25),
                );
            }
        }
        let sp = row(ui, DIVIDER_H);
        ui.painter().fill(
            rect(sp.left() + 11., sp.center().y, sp.width() - 22., 1.),
            0.,
            tone(0.09),
        );
        let b = row(ui, ROW_H);
        let can_reset = !self.extra.track_columns.is_default();
        if can_reset {
            let (r, hv) = hit(ui, "col-reset", b, tr("Reset columns"));
            let down = press(ui, &r);
            let item = b.shrink(down * 1.5);
            let mut p = ui.painter();
            p.fill(item, 12., tone(0.105 * hv));
            p.stroke(item, 12., 1., tone(0.075 * hv));
            p.icon(
                vec2(item.left() + 20., item.center().y),
                17.,
                Icon::Undo,
                muted_color().lerp(text_color(), hv),
            );
            drop(p);
            text(
                ui,
                rect(
                    item.left() + 42.,
                    item.top(),
                    (item.width() - 56.).max(20.),
                    ROW_H,
                ),
                tr("Reset columns"),
                14.5,
                Weight::Medium,
                text_color().lerp(muted_color(), 0.08 * (1. - hv)),
            );
            if r.clicked() {
                self.extra.track_columns.reset();
                self.save();
            }
        } else {
            let old = ui.opacity;
            ui.opacity *= 0.4;
            ui.painter().icon(
                vec2(b.left() + 20., b.center().y),
                17.,
                Icon::Undo,
                muted_color(),
            );
            text(
                ui,
                rect(b.left() + 42., b.top(), (b.width() - 56.).max(20.), ROW_H),
                tr("Reset columns"),
                14.5,
                Weight::Medium,
                faint_color(),
            );
            ui.opacity = old;
        }
    }
}

enum SubAction {
    Do(Do),
    Pick(PickAction),
}

struct SubRow {
    clicked: bool,
}

fn freeze_menu(ui: &mut Ui) {
    ui.enabled = false;
    // Cancel rust-glass's disabled tint; the panel already fades its contents.
    ui.opacity /= 0.4;
}

/// What the pointer did in the entries of a menu.
#[derive(Default)]
struct Rows {
    chosen: Option<Do>,
    /// The entry whose submenu opens.
    open: Option<(SubKind, Rect)>,
    /// The pointer is on an entry without a submenu.
    on_plain: bool,
}

fn menu_rows(ui: &mut Ui, entries: Vec<Entry>) -> Rows {
    let mut rows = Rows::default();
    if entries.is_empty() {
        para(ui, tr("No editable playlists. Create one in Your Library."));
    }
    ScrollArea::new().show(ui, |ui| {
        ui.spacing = 0.;
        for (n, entry) in entries.into_iter().enumerate() {
            if n > 0 && entry.divider {
                let sp = row(ui, DIVIDER_H);
                ui.painter().fill(
                    rect(sp.left() + 11., sp.center().y, sp.width() - 22., 1.),
                    0.,
                    tone(0.09),
                );
            }
            let b = row(ui, ROW_H);
            if !ui.clip.intersects(&b) {
                continue;
            }
            let (r, hv) = hit(ui, ("menu-item", n), b, &entry.label);
            let down = press(ui, &r);
            let item = b.shrink(down * 1.5);
            let danger = entry.danger;
            let icon_color = if danger || entry.icon == Icon::Heart {
                danger_color()
            } else {
                muted_color().lerp(text_color(), hv)
            };
            let label_color = if danger {
                danger_color()
            } else {
                text_color().lerp(muted_color(), 0.08 * (1. - hv))
            };
            let mut p = ui.painter();
            p.fill(item, 12., tone(0.105 * hv));
            p.stroke(item, 12., 1., tone(0.075 * hv));
            p.icon(
                vec2(item.left() + 20., item.center().y),
                18.,
                entry.icon,
                icon_color,
            );
            drop(p);
            let mut label_right = item.right() - 14.;
            if entry.submenu.is_some() {
                ui.painter().icon(
                    vec2(item.right() - 17., item.center().y),
                    15.,
                    Icon::ChevronRight,
                    muted_color().lerp(text_color(), hv),
                );
                label_right -= 22.;
            }
            if let Some(hint) = &entry.hint {
                let tw = ui.ctx.measure(hint, 12.5, Weight::Medium).x;
                text(
                    ui,
                    rect(
                        label_right - tw - 4.,
                        item.top(),
                        tw + 4.,
                        ROW_H,
                    ),
                    hint,
                    12.5,
                    Weight::Medium,
                    faint_color().lerp(muted_color(), hv),
                );
                label_right -= tw + 10.;
            }
            text(
                ui,
                rect(
                    item.left() + 42.,
                    item.top(),
                    (label_right - item.left() - 42.).max(20.),
                    ROW_H,
                ),
                &entry.label,
                14.5,
                Weight::Medium,
                label_color,
            );
            if r.hovered {
                if let Some(kind) = entry.submenu.clone() {
                    rows.open = Some((kind, b));
                } else if entry.action.is_some() {
                    rows.on_plain = true;
                }
            }
            if r.clicked() {
                if let Some(action) = entry.action {
                    rows.chosen = Some(action);
                } else if let Some(kind) = entry.submenu.clone() {
                    rows.open = Some((kind, b));
                }
            }
        }
    });
    rows
}

//! The menu bar of macOS: File, Edit, View, Playback, Window and Help, as Spotify has them.
use super::*;
use crate::i18n::tr;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSButton, NSEventModifierFlags, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use rust_glass::input::Modifiers;
use std::cell::OnceCell;
use std::sync::Mutex;

/// Tags of our items start here, so the ones of the system stay apart.
const TAG: isize = 1000;
const HELP: &str = "https://github.com/yub4-arema/yub4-tify";

macro_rules! commands {
    ($($name:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Command { $($name),* }
        const ALL: &[Command] = &[$(Command::$name),*];
    };
}
commands!(
    // Playback. These also work while the window is hidden.
    Toggle, Next, Previous, SeekForward, SeekBack, Shuffle, RepeatOff, RepeatAll, RepeatOne, VolumeUp, VolumeDown,
    Mute, Like, Sleep15, Sleep30, Sleep45, Sleep60, SleepEnd, SleepOff,
    // The rest needs a frame.
    Jump, Settings, Updates, NewPlaylist, SignOut, Undo, Cut, Copy, Paste, SelectAll, Search, Find, Home, Liked,
    Library, Files, History, Back, Forward, Queue, Lyrics, Details, Devices, Friends, ZoomIn, ZoomOut, ZoomReset,
    MiniPlayer, FullScreen, Shortcuts, News, Help,
);
use Command as C;

impl Command {
    fn playback(self) -> bool {
        self as isize <= C::SleepOff as isize
    }
    /// The shortcut the page already knows, for what it does itself with the text field or zoom.
    fn key(self) -> Option<Key> {
        Some(Key::Char(match self {
            C::Undo => 'z',
            C::Cut => 'x',
            C::Copy => 'c',
            C::SelectAll => 'a',
            C::Search => 'k',
            C::Find => 'f',
            C::ZoomIn => '+',
            C::ZoomOut => '-',
            C::ZoomReset => '0',
            _ => return None,
        }))
    }
    fn text(self) -> bool {
        matches!(self, C::Undo | C::Cut | C::Copy | C::Paste | C::SelectAll)
    }
}

/// What the items show, kept up to date by the page and read when a menu opens.
#[derive(Clone, Copy, Default)]
struct State {
    signed_in: bool,
    song: bool,
    playing: bool,
    shuffle: bool,
    repeat: Option<RepeatMode>,
    liked: bool,
    sleep: bool,
    dj: bool,
}

impl State {
    fn enabled(&self, c: Command) -> bool {
        match c {
            C::Cut | C::Copy | C::Paste | C::SelectAll | C::ZoomIn | C::ZoomOut | C::ZoomReset | C::Help => true,
            C::Next | C::Previous | C::SeekForward | C::SeekBack | C::Like | C::Jump | C::SleepEnd => self.song,
            // The DJ decides the order of its set.
            C::Shuffle | C::RepeatOff | C::RepeatAll | C::RepeatOne => self.signed_in && !self.dj,
            C::SleepOff => self.sleep,
            _ => self.signed_in,
        }
    }
    fn checked(&self, c: Command) -> bool {
        match c {
            C::Shuffle => self.shuffle,
            C::RepeatOff => self.repeat == Some(RepeatMode::Off),
            C::RepeatAll => self.repeat == Some(RepeatMode::Context),
            C::RepeatOne => self.repeat == Some(RepeatMode::Track),
            C::Like => self.liked,
            _ => false,
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static QUEUE: Mutex<Vec<Command>> = Mutex::new(Vec::new());

fn state() -> State {
    STATE.lock().ok().and_then(|s| *s).unwrap_or_default()
}

fn command(tag: isize) -> Option<Command> {
    ALL.get(usize::try_from(tag - TAG).ok()?).copied()
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(mystifyCommand:))]
        fn run(&self, sender: &AnyObject) {
            // Items and buttons both have a tag.
            let tag: isize = unsafe { msg_send![sender, tag] };
            if let (Some(c), Ok(mut queue)) = (command(tag), QUEUE.lock()) {
                queue.push(c);
            }
            tray::wake();
        }
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: &NSMenuItem) -> Bool {
            let Some(c) = command(item.tag()) else {
                return Bool::YES;
            };
            let state = state();
            if c == C::Toggle {
                item.setTitle(&NSString::from_str(if state.playing { tr("Pause") } else { tr("Play") }));
            }
            let _: () = unsafe { msg_send![item, setState: state.checked(c) as isize] };
            Bool::new(state.enabled(c))
        }
    }
);

thread_local! {
    static TARGET: OnceCell<Retained<Target>> = const { OnceCell::new() };
}

fn target(mtm: MainThreadMarker) -> Retained<Target> {
    TARGET.with(|t| t.get_or_init(|| unsafe { msg_send![Target::alloc(mtm), init] }).clone())
}

/// An item for `c`. A capital letter in `key` asks for Shift as well.
fn item(mtm: MainThreadMarker, c: Command, title: &str, key: &str) -> Retained<NSMenuItem> {
    let i = NSMenuItem::new(mtm);
    i.setTitle(&NSString::from_str(title));
    i.setTag(TAG + c as isize);
    let shift = key.chars().any(char::is_uppercase);
    i.setKeyEquivalent(&NSString::from_str(&key.to_lowercase()));
    let command = NSEventModifierFlags::Command;
    i.setKeyEquivalentModifierMask(if shift { command | NSEventModifierFlags::Shift } else { command });
    unsafe {
        // The item does not keep its target, `TARGET` does.
        i.setTarget(Some(&target(mtm)));
        i.setAction(Some(sel!(mystifyCommand:)));
    }
    i
}

/// Lets a button outside the menus carry out `c`.
pub fn connect(mtm: MainThreadMarker, button: &NSButton, c: Command) {
    button.setTag(TAG + c as isize);
    unsafe {
        button.setTarget(Some(&target(mtm)));
        button.setAction(Some(sel!(mystifyCommand:)));
    }
}

/// An item the window answers itself.
fn native(mtm: MainThreadMarker, title: &str, action: Sel, key: &str) -> Retained<NSMenuItem> {
    let i = NSMenuItem::new(mtm);
    i.setTitle(&NSString::from_str(title));
    i.setKeyEquivalent(&NSString::from_str(key));
    unsafe { i.setAction(Some(action)) };
    i
}

/// A menu of commands, with a line for each `None`.
fn menu(mtm: MainThreadMarker, title: &str, items: &[Option<(Command, &str, &str)>]) -> Retained<NSMenu> {
    let m = NSMenu::new(mtm);
    m.setTitle(&NSString::from_str(title));
    for i in items {
        let i = match i {
            Some((c, title, key)) => item(mtm, *c, title, key),
            None => NSMenuItem::separatorItem(mtm),
        };
        m.addItem(&i);
    }
    m
}

fn attach(mtm: MainThreadMarker, to: &NSMenu, sub: &NSMenu, at: Option<isize>) {
    let holder = NSMenuItem::new(mtm);
    holder.setTitle(&sub.title());
    holder.setSubmenu(Some(sub));
    match at {
        Some(at) => to.insertItem_atIndex(&holder, at),
        None => to.addItem(&holder),
    }
}

/// The Playback menu, also shown by the icon at the right of the menu bar.
pub fn playback(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let m = menu(mtm, tr("Playback"), &[
        Some((C::Toggle, tr("Play"), "")),
        Some((C::Next, tr("Next track"), "")),
        Some((C::Previous, tr("Previous track"), "")),
        Some((C::SeekForward, tr("Seek forward"), "")),
        Some((C::SeekBack, tr("Seek backward"), "")),
        None,
        Some((C::Shuffle, tr("Shuffle"), "s")),
        None,
        Some((C::VolumeUp, tr("Volume up"), "")),
        Some((C::VolumeDown, tr("Volume down"), "")),
        Some((C::Mute, tr("Mute"), "")),
        None,
        Some((C::Like, tr("Like"), "")),
        Some((C::Jump, tr("Jump to current song"), "j")),
    ]);
    let repeat = menu(mtm, tr("Repeat"), &[
        Some((C::RepeatOff, tr("Off"), "")),
        Some((C::RepeatAll, tr("Repeat"), "")),
        Some((C::RepeatOne, tr("Repeat this song"), "")),
    ]);
    attach(mtm, &m, &repeat, Some(7));
    let sleep = menu(mtm, tr("Sleep timer"), &[
        Some((C::Sleep15, tr("15 minutes"), "")),
        Some((C::Sleep30, tr("30 minutes"), "")),
        Some((C::Sleep45, tr("45 minutes"), "")),
        Some((C::Sleep60, tr("1 hour"), "")),
        Some((C::SleepEnd, tr("End of track"), "")),
        None,
        Some((C::SleepOff, tr("Turn off timer"), "")),
    ]);
    attach(mtm, &m, &sleep, None);
    m
}

/// Builds the menus after the one of the app, again when the language changes.
pub fn init() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(bar) = app.mainMenu() else {
        return;
    };
    while bar.numberOfItems() > 1 {
        bar.removeItemAtIndex(1);
    }
    if let Some(own) = bar.itemAtIndex(0).and_then(|i| i.submenu()) {
        for (n, (c, title, key)) in [(C::Settings, "Settings", ","), (C::Updates, "Check for updates", "")].into_iter().enumerate() {
            let old = own.indexOfItemWithTag(TAG + c as isize);
            if old >= 0 {
                own.removeItemAtIndex(old);
            }
            own.insertItem_atIndex(&item(mtm, c, tr(title), key), 1 + n as isize);
        }
    }
    let file = menu(mtm, tr("File"), &[Some((C::NewPlaylist, tr("New playlist"), "n")), None]);
    file.addItem(&native(mtm, tr("Close window"), sel!(performClose:), "w"));
    file.addItem(&NSMenuItem::separatorItem(mtm));
    file.addItem(&item(mtm, C::SignOut, tr("Sign out"), ""));
    let edit = menu(mtm, tr("Edit"), &[
        Some((C::Undo, tr("Undo"), "z")),
        None,
        Some((C::Cut, tr("Cut text"), "x")),
        Some((C::Copy, tr("Copy"), "c")),
        Some((C::Paste, tr("Paste"), "v")),
        Some((C::SelectAll, tr("Select all"), "a")),
        None,
        Some((C::Search, tr("Search"), "k")),
        Some((C::Find, tr("Filter"), "f")),
    ]);
    let view = menu(mtm, tr("View"), &[
        Some((C::Home, tr("Home"), "")),
        Some((C::Library, tr("Your Library"), "")),
        Some((C::Liked, tr("Liked Songs"), "")),
        Some((C::Files, tr("Local files"), "")),
        Some((C::History, tr("Listening history"), "")),
        None,
        Some((C::Back, tr("Back"), "[")),
        Some((C::Forward, tr("Forward"), "]")),
        None,
        Some((C::Queue, tr("Queue"), "")),
        Some((C::Lyrics, tr("Lyrics"), "")),
        Some((C::Details, tr("Song details"), "")),
        Some((C::Devices, tr("Devices"), "")),
        Some((C::Friends, tr("Listening activity"), "")),
        None,
        Some((C::ZoomIn, tr("Zoom in"), "+")),
        Some((C::ZoomOut, tr("Zoom out"), "-")),
        Some((C::ZoomReset, tr("Default size"), "0")),
        None,
        Some((C::MiniPlayer, tr("Mini player"), "M")),
        Some((C::FullScreen, tr("Full screen"), "")),
    ]);
    let window = menu(mtm, tr("Window"), &[]);
    window.addItem(&native(mtm, tr("Minimize window"), sel!(performMiniaturize:), "m"));
    window.addItem(&native(mtm, tr("Maximize window"), sel!(performZoom:), ""));
    let help = menu(mtm, tr("Help"), &[
        Some((C::Shortcuts, tr("Keyboard shortcuts"), "")),
        Some((C::News, tr("What’s new"), "")),
        Some((C::Help, "yub4-tify — GitHub", "")),
    ]);
    for m in [&file, &edit, &view, &playback(mtm), &window, &help] {
        attach(mtm, &bar, m, None);
    }
    app.setWindowsMenu(Some(&window));
    app.setHelpMenu(Some(&help));
}

/// The commands chosen since the last call. Between frames only those of playback.
pub fn take(frame: bool) -> Vec<Command> {
    let Ok(mut queue) = QUEUE.lock() else {
        return Vec::new();
    };
    let (now, later) = queue.drain(..).partition(|c: &Command| frame || c.playback());
    *queue = later;
    now
}

pub fn waiting() -> bool {
    QUEUE.lock().is_ok_and(|q| !q.is_empty())
}

pub fn sync(desk: Option<&Desk>) {
    let next = desk.map(|d| State {
        signed_in: true,
        song: d.audio.now_playing.is_some(),
        playing: d.audio.is_playing(),
        shuffle: d.audio.shuffle,
        repeat: Some(d.audio.repeat),
        liked: d.audio.now_playing.as_ref().is_some_and(|t| d.saved(&t.uri)),
        sleep: d.v.sleep.is_some(),
        dj: d.audio.context_uri == mystify_core::dj::URI,
    });
    if let Ok(mut state) = STATE.lock() {
        *state = next;
    }
}

/// Carries out a command. `desk` is `None` until the listener is signed in.
pub fn run(desk: Option<&mut Desk>, ctx: &mut Context, c: Command) {
    let command = Modifiers { command: true, ..Default::default() };
    if let Some(key) = c.key() {
        return ctx.input.keys.push((key, command));
    }
    match c {
        C::Paste => {
            let text = NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString });
            if let Some(text) = text {
                ctx.input.text.push_str(&text.to_string());
            }
            return;
        }
        C::Help => return ctx.host_commands.push(HostCommand::OpenUrl(HELP.into())),
        _ => {}
    }
    let Some(d) = desk else { return };
    match c {
        C::Toggle => d.toggle(),
        C::Next => d.skip(1),
        C::Previous => d.skip(-1),
        C::SeekForward => d.seek_by(ctx, 5000),
        C::SeekBack => d.seek_by(ctx, -5000),
        C::Shuffle => d.toggle_shuffle_active(),
        C::RepeatOff => d.set_repeat_active(RepeatMode::Off),
        C::RepeatAll => d.set_repeat_active(RepeatMode::Context),
        C::RepeatOne => d.set_repeat_active(RepeatMode::Track),
        C::VolumeUp => d.set_volume_active((d.audio.volume + 0.05).min(1.)),
        C::VolumeDown => d.set_volume_active((d.audio.volume - 0.05).max(0.)),
        C::Mute => d.mute(),
        C::Like => {
            if let Some(t) = d.audio.now_playing.clone() {
                d.like(ctx, &t)
            }
        }
        C::Sleep15 => d.set_sleep_minutes(ctx, 15),
        C::Sleep30 => d.set_sleep_minutes(ctx, 30),
        C::Sleep45 => d.set_sleep_minutes(ctx, 45),
        C::Sleep60 => d.set_sleep_minutes(ctx, 60),
        C::SleepEnd => d.set_sleep_end_of_track(ctx),
        C::SleepOff => d.clear_sleep(Some(ctx)),
        C::Jump => d.jump_to_playing(ctx),
        C::Settings => d.go(Route::Settings),
        C::Shortcuts => {
            d.v.settings_tab = settings::SettingsTab::Controls;
            d.go(Route::Settings)
        }
        C::Updates => {
            d.v.settings_tab = settings::SettingsTab::System;
            d.go(Route::Settings);
            d.updater.check_now()
        }
        C::News => d.news = Some(updater::News::open_now(ctx.time)),
        C::NewPlaylist => d.popup(ctx, menus::Menu::Create),
        C::SignOut => d.popup(ctx, menus::Menu::Logout),
        C::Home => d.go(Route::home()),
        C::Library => d.go(Route::library()),
        C::Liked => d.go(Route::item(LIKED)),
        C::Files => d.go(Route::Files),
        C::History => d.go(Route::Listening),
        C::Back => d.history_back(),
        C::Forward => d.history_forward(),
        C::Queue => d.flip(Pane::Queue),
        C::Lyrics => d.flip(Pane::Lyrics),
        C::Details => d.flip(Pane::Details),
        C::Devices => d.flip(Pane::Connect),
        C::Friends => d.flip(Pane::Friends),
        C::MiniPlayer => d.v.mini_requested = d.can_mini_player(),
        C::FullScreen => d.full_screen(),
        C::Undo | C::Cut | C::Copy | C::Paste | C::SelectAll | C::Search | C::Find | C::ZoomIn | C::ZoomOut
        | C::ZoomReset | C::Help => {}
    }
    ctx.request_repaint();
}

/// Whether the mini player makes room for the full window first.
pub fn leaves_mini(c: Command) -> bool {
    !c.playback() && !c.text() && c != C::Help
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_lead_back_to_their_command() {
        for (n, c) in ALL.iter().enumerate() {
            assert_eq!(*c as usize, n);
        }
    }

    #[test]
    fn only_playback_runs_between_frames() {
        *QUEUE.lock().unwrap() = vec![C::Next, C::Home, C::SleepOff, C::Jump];
        assert_eq!(take(false), [C::Next, C::SleepOff]);
        assert!(waiting());
        assert_eq!(take(true), [C::Home, C::Jump]);
        assert!(!waiting());
    }

    #[test]
    fn items_follow_what_plays() {
        let out = State::default();
        assert!(out.enabled(C::Copy) && !out.enabled(C::Home) && !out.enabled(C::Next));
        let on = State { signed_in: true, song: true, repeat: Some(RepeatMode::Track), ..Default::default() };
        assert!(on.enabled(C::Next) && on.enabled(C::Shuffle) && !on.enabled(C::SleepOff));
        assert!(on.checked(C::RepeatOne) && !on.checked(C::RepeatOff));
        assert!(!State { dj: true, ..on }.enabled(C::Shuffle));
    }
}

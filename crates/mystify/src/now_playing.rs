//! The song outside the window on macOS: its cover and name in the menu bar with a card to open,
//! and, when asked for, the same card growing out of the notch.
//!
//! The window may be covered or hidden, and gets no frames then. So the page only hands over what
//! plays, and a timer moves the time and the lyrics while a card is open.
use super::*;
use crate::i18n::tr;
use crate::menubar::Command as C;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAnimationContext, NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSApplication, NSBackingStoreType, NSButton,
    NSColor, NSEvent, NSEventMask, NSFont, NSImage, NSImageScaling, NSImageView, NSLineBreakMode, NSPanel, NSPopover,
    NSPopoverBehavior, NSScreen, NSSlider, NSStatusBarButton, NSTextAlignment, NSTextField, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSViewController, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSData, NSObjectProtocol, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSTimer};
use std::cell::{Cell, RefCell};
use std::sync::Mutex;

const CARD: NSSize = NSSize::new(300., 570.);
/// Below the notch.
const ISLAND: NSSize = NSSize::new(400., 186.);
/// The cover left of the closed notch. Nothing at the right, where the icons of other apps are.
const WING: f64 = 36.;
/// The corners of the open island.
const ROUND: f64 = 22.;
/// Just above the menu bar and its icons.
const LEVEL: isize = 26;
/// A long name would push the icons of other apps behind the notch.
const TITLE_CHARS: usize = 28;

#[derive(Default)]
struct Now {
    uri: String,
    title: String,
    artist: String,
    playing: bool,
    liked: bool,
    duration_ms: u64,
    /// The position as the player last told it, and when that was.
    position: Option<(u64, Instant)>,
    offset: i64,
    cover: Option<Retained<NSImage>>,
    lyrics: Option<Arc<Page>>,
    /// The song whose lyrics were asked for, and whether the answer is still to come.
    asked: String,
    loading: bool,
    /// Shows without movement.
    still: bool,
}

impl Now {
    fn ms(&self) -> u64 {
        let Some((ms, at)) = self.position else { return 0 };
        let gone = if self.playing { at.elapsed().as_millis() as u64 } else { 0 };
        (ms + gone).min(self.duration_ms.max(ms))
    }
}

struct Card {
    view: Retained<NSView>,
    cover: Retained<NSImageView>,
    title: Retained<NSTextField>,
    artist: Retained<NSTextField>,
    toggle: Retained<NSButton>,
    like: Retained<NSButton>,
    seek: Retained<NSSlider>,
    elapsed: Retained<NSTextField>,
    total: Retained<NSTextField>,
    lines: Vec<Retained<NSTextField>>,
}

struct Island {
    panel: Retained<NSPanel>,
    notch: NSRect,
    /// The black shape, which grows inside the window.
    body: Retained<NSView>,
    small: Retained<NSView>,
    small_cover: Retained<NSImageView>,
    card: Card,
    open: bool,
}

thread_local! {
    static NOW: RefCell<Now> = RefCell::default();
    static POPOVER: RefCell<Option<(Retained<NSPopover>, Card)>> = const { RefCell::new(None) };
    static NOTCH: RefCell<Option<Island>> = const { RefCell::new(None) };
    static TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
    /// The coming look at where the pointer is.
    static HOVER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
    static LOOKED: Cell<Option<Instant>> = const { Cell::new(None) };
}
type Answer<T> = Mutex<Option<(String, Option<T>)>>;
static COVER: Answer<Vec<u8>> = Mutex::new(None);
static LYRICS: Answer<Arc<Page>> = Mutex::new(None);
static SEEK: Mutex<Option<u64>> = Mutex::new(None);

define_class!(
    /// The ground of a card. The one of the island opens under the pointer.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct Ground;

    unsafe impl NSObjectProtocol for Ground {}

    impl Ground {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _event: &NSEvent) {
            hover(0.06)
        }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event: &NSEvent) {
            hover(0.18)
        }
        #[unsafe(method(mystifySeek:))]
        fn seek(&self, slider: &NSSlider) {
            let ms = NOW.with_borrow_mut(|now| {
                let ms = (slider.doubleValue().clamp(0., 1.) * now.duration_ms as f64) as u64;
                now.position = Some((ms, Instant::now()));
                ms
            });
            if let Ok(mut seek) = SEEK.lock() {
                *seek = Some(ms)
            }
            tray::wake()
        }
        #[unsafe(method(mystifyShow:))]
        fn show(&self, _sender: Option<&AnyObject>) {
            close_popover();
            tray::show();
            #[allow(deprecated)]
            NSApplication::sharedApplication(self.mtm()).activateIgnoringOtherApps(true);
        }
    }
);

fn ground(mtm: MainThreadMarker, frame: NSRect) -> Retained<Ground> {
    let this = Ground::alloc(mtm).set_ivars(());
    unsafe { msg_send![super(this), initWithFrame: frame] }
}

fn at(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn label(mtm: MainThreadMarker, to: &NSView, frame: NSRect, size: f64, bold: bool, middle: bool) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::new(), mtm);
    l.setFrame(frame);
    let font = if bold { NSFont::boldSystemFontOfSize(size) } else { NSFont::systemFontOfSize(size) };
    l.setFont(Some(&font));
    l.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    if middle {
        l.setAlignment(NSTextAlignment::Center)
    }
    to.addSubview(&l);
    l
}

/// Cuts what `v` shows to round corners.
fn rounded(v: &NSView, radius: f64) {
    v.setWantsLayer(true);
    unsafe {
        let layer: *mut AnyObject = msg_send![v, layer];
        let _: () = msg_send![layer, setCornerRadius: radius];
        let _: () = msg_send![layer, setMasksToBounds: true];
    }
}

fn picture(mtm: MainThreadMarker, to: &NSView, frame: NSRect, radius: f64) -> Retained<NSImageView> {
    let v = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
    v.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    rounded(&v, radius);
    to.addSubview(&v);
    v
}

fn symbol(name: &str, label: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), Some(&NSString::from_str(label)))
}

fn face(button: &NSButton, name: &str, label: &str) {
    button.setImage(symbol(name, label).as_deref());
    button.setToolTip(Some(&NSString::from_str(label)));
}

fn button(mtm: MainThreadMarker, to: &NSView, frame: NSRect, name: &str, label: &str) -> Retained<NSButton> {
    let b = NSButton::initWithFrame(NSButton::alloc(mtm), frame);
    b.setBordered(false);
    b.setTitle(&NSString::new());
    face(&b, name, label);
    to.addSubview(&b);
    b
}

impl Card {
    /// The tall card of the menu bar, or the wide one of the island.
    fn new(mtm: MainThreadMarker, wide: bool) -> Self {
        let size = if wide { ISLAND } else { CARD };
        let view = ground(mtm, NSRect::new(NSPoint::new(0., 0.), size));
        let (cover, x, y, w) = if wide { (92., 128., 8., size.width - 148.) } else { (268., 16., 294., 268.) };
        let cover = picture(mtm, &view, if wide { at(20., 8., cover, cover) } else { at(16., 16., cover, cover) }, 10.);
        let title = label(mtm, &view, at(x, y, w, 20.), 14., true, false);
        let artist = label(mtm, &view, at(x, y + 20., w, 17.), 12., false, false);
        artist.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let seek = NSSlider::initWithFrame(NSSlider::alloc(mtm), at(x, y + 39., w, 18.));
        seek.setMaxValue(1.);
        seek.setContinuous(false);
        unsafe {
            let _: () = msg_send![&*seek, setAccessibilityLabel: &*NSString::from_str(tr("Seek"))];
            seek.setTarget(Some(&view));
            seek.setAction(Some(sel!(mystifySeek:)));
        }
        view.addSubview(&seek);
        let elapsed = label(mtm, &view, at(x, y + 57., 50., 14.), 10., false, false);
        let total = label(mtm, &view, at(x + w - 50., y + 57., 50., 14.), 10., false, false);
        total.setAlignment(NSTextAlignment::Right);
        for l in [&elapsed, &total] {
            l.setTextColor(Some(&NSColor::secondaryLabelColor()))
        }
        let row = if wide { y + 66. } else { y + 76. };
        let step = if wide { 40. } else { 52. };
        let place = |n: f64| at(x + w * 0.5 + n * step - 16., row, 32., 32.);
        let like = button(mtm, &view, place(-2.), "heart", tr("Like"));
        let previous = button(mtm, &view, place(-1.), "backward.fill", tr("Previous track"));
        let toggle = button(mtm, &view, place(0.), "play.fill", tr("Play"));
        let next = button(mtm, &view, place(1.), "forward.fill", tr("Next track"));
        let show = button(mtm, &view, place(2.), "macwindow", tr("Show yub4-tify"));
        for (b, c) in [(&like, C::Like), (&previous, C::Previous), (&toggle, C::Toggle), (&next, C::Next)] {
            menubar::connect(mtm, b, c)
        }
        unsafe {
            show.setTarget(Some(&view));
            show.setAction(Some(sel!(mystifyShow:)));
        }
        let (top, count, height) = if wide { (112., 3, 21.) } else { (row + 44., 5, 28.) };
        let lines = (0..count)
            .map(|n| label(mtm, &view, at(16., top + n as f64 * height, size.width - 32., height), if n == count / 2 { 14. } else { 12. }, n == count / 2, true))
            .collect();
        Self { view: Retained::into_super(view), cover, title, artist, toggle, like, seek, elapsed, total, lines }
    }

    fn song(&self, now: &Now) {
        self.cover.setImage(now.cover.as_deref().or(symbol("music.note", "").as_deref()));
        self.title.setStringValue(&NSString::from_str(&now.title));
        self.artist.setStringValue(&NSString::from_str(&now.artist));
        let (name, text) = if now.playing { ("pause.fill", tr("Pause")) } else { ("play.fill", tr("Play")) };
        face(&self.toggle, name, text);
        face(&self.like, if now.liked { "heart.fill" } else { "heart" }, tr("Like"));
        self.time(now)
    }

    fn time(&self, now: &Now) {
        let ms = now.ms();
        self.seek.setEnabled(now.duration_ms > 0);
        self.seek.setDoubleValue(ms as f64 / now.duration_ms.max(1) as f64);
        self.elapsed.setStringValue(&NSString::from_str(&clock(ms)));
        self.total.setStringValue(&NSString::from_str(&clock(now.duration_ms)));
        let found = match now.lyrics.as_deref() {
            Some(Page::Lyrics(l)) => around(l, ms.saturating_add_signed(now.offset), now.duration_ms, self.lines.len()),
            _ => None,
        };
        let middle = self.lines.len() / 2;
        let (words, sung) = found.unwrap_or_else(|| {
            let mut words = vec![String::new(); self.lines.len()];
            words[middle] = if now.loading { tr("Loading lyrics…") } else { tr("No lyrics found for this track.") }.into();
            (words, false)
        });
        for (n, (l, words)) in self.lines.iter().zip(&words).enumerate() {
            l.setStringValue(&NSString::from_str(words));
            let color = if n == middle && sung { NSColor::labelColor() } else { NSColor::secondaryLabelColor() };
            l.setTextColor(Some(&color))
        }
    }
}

fn clock(ms: u64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// `count` lines with the one sung at `ms` in the middle, and whether that one is known. Lyrics
/// without times go along with the song.
fn around(l: &lyrics::Lyrics, ms: u64, duration_ms: u64, count: usize) -> Option<(Vec<String>, bool)> {
    if l.lines.is_empty() {
        return None;
    }
    let timed = l.sync_type != "UNSYNCED";
    let now = if timed {
        playback::active_line(l, ms).map_or(-1, |n| n as isize)
    } else {
        (l.lines.len() as u64 * ms / duration_ms.max(1)).min(l.lines.len() as u64 - 1) as isize
    };
    let first = now - (count / 2) as isize;
    let line = |n: isize| usize::try_from(n).ok().and_then(|n| l.lines.get(n)).map_or(String::new(), |l| l.words.trim().to_owned());
    Some(((first..first + count as isize).map(line).collect(), timed && now >= 0))
}

/// The name of the song for the menu bar.
fn short(title: &str) -> String {
    if title.chars().count() <= TITLE_CHARS {
        return title.into();
    }
    let cut: String = title.chars().take(TITLE_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The notch, from the free areas of the menu bar at its sides.
fn notch_of(screen: NSRect, top: f64, left: NSRect, right: NSRect) -> Option<NSRect> {
    let (from, to) = (left.origin.x + left.size.width, right.origin.x);
    (top > 0. && to > from).then(|| at(from, screen.origin.y + screen.size.height - top, to - from, top))
}

fn find_notch(mtm: MainThreadMarker) -> Option<NSRect> {
    NSScreen::screens(mtm).iter().find_map(|s| {
        // These came with macOS 12.
        if !s.respondsToSelector(sel!(auxiliaryTopLeftArea)) {
            return None;
        }
        notch_of(s.frame(), s.safeAreaInsets().top, s.auxiliaryTopLeftArea(), s.auxiliaryTopRightArea())
    })
}

/// Whether a display with a notch is there now.
pub fn has_notch() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| find_notch(mtm).is_some())
}

/// Where the island lies around `notch`.
fn island_frame(notch: NSRect, open: bool) -> NSRect {
    if !open {
        return at(notch.origin.x - WING, notch.origin.y, notch.size.width + WING, notch.size.height);
    }
    at(notch.origin.x + (notch.size.width - ISLAND.width) * 0.5, notch.origin.y - ISLAND.height, ISLAND.width, notch.size.height + ISLAND.height)
}

impl Island {
    fn new(mtm: MainThreadMarker, notch: NSRect) -> Self {
        let frame = island_frame(notch, false);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setLevel(LEVEL);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);
        panel.setHidesOnDeactivate(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setAppearance(NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }).as_deref());
        let root = ground(mtm, NSRect::new(NSPoint::new(0., 0.), frame.size));
        root.setWantsLayer(true);
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                root.bounds(),
                NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect,
                Some(&root),
                None,
            )
        };
        root.addTrackingArea(&area);
        let body = Retained::into_super(ground(mtm, root.bounds()));
        rounded(&body, 10.);
        unsafe {
            let layer: *mut AnyObject = msg_send![&*body, layer];
            // Held until the layer has it.
            let black = NSColor::blackColor().CGColor();
            let color: *const AnyObject = std::ptr::from_ref(&*black).cast();
            let _: () = msg_send![layer, performSelector: sel!(setBackgroundColor:), withObject: color];
        }
        root.addSubview(&body);
        let small = Retained::into_super(ground(mtm, root.bounds()));
        let small_cover = picture(mtm, &small, at((WING - 20.) * 0.5 + 3., (frame.size.height - 20.) * 0.5, 20., 20.), 5.);
        body.addSubview(&small);
        let card = Card::new(mtm, true);
        card.view.setHidden(true);
        card.view.setAlphaValue(0.);
        body.addSubview(&card.view);
        panel.setContentView(Some(&root));
        let island = Self { panel, notch, body, small, small_cover, card, open: false };
        island.lay(false);
        island
    }

    /// Gives the shape its closed or open size, wherever the window ends. What it holds stays in
    /// place on the screen and is only uncovered.
    fn lay(&self, open: bool) {
        let (to, window) = (island_frame(self.notch, open), self.panel.frame());
        let from_left = |f: NSRect| f.origin.x - to.origin.x;
        // The round corners at the top lie outside.
        self.body.setFrame(at(to.origin.x - window.origin.x, -ROUND, to.size.width, to.size.height + ROUND));
        rounded(&self.body, if open { ROUND } else { 10. });
        self.small.setFrameOrigin(NSPoint::new(from_left(island_frame(self.notch, false)), ROUND));
        self.small.setAlphaValue(if open { 0. } else { 1. });
        self.card.view.setFrameOrigin(NSPoint::new(from_left(island_frame(self.notch, true)), ROUND + self.notch.size.height));
        self.card.view.setAlphaValue(if open { 1. } else { 0. });
    }

    /// Fits the window to the shape, so that it takes no clicks beside it.
    fn fit(&self, open: bool) {
        self.panel.setFrame_display(island_frame(self.notch, open), false);
        self.lay(false);
        // Else the movement would start where the shape was in the old window.
        let _: () = unsafe { msg_send![objc2::class!(CATransaction), flush] };
    }

    fn song(&self, now: &Now) {
        self.small_cover.setImage(now.cover.as_deref().or(symbol("music.note", "").as_deref()));
        if self.open {
            self.card.song(now)
        }
    }
}

/// Whether the pointer is on the island. The very top of the screen counts, unlike for AppKit.
fn pointed(frame: NSRect) -> bool {
    let p = NSEvent::mouseLocation();
    let (x, y) = (p.x - frame.origin.x, p.y - frame.origin.y);
    x >= 0. && x <= frame.size.width && y >= 0. && y <= frame.size.height
}

/// Opens or closes the island once the pointer has stayed in or out for a moment, so that one
/// that only passes by does nothing.
fn hover(wait: f64) {
    let look = block2::RcBlock::new(|_: std::ptr::NonNull<NSTimer>| {
        HOVER.set(None);
        let Some(frame) = NOTCH.with_borrow(|i| i.as_ref().map(|i| island_frame(i.notch, i.open))) else { return };
        let on = pointed(frame);
        // A held button is dragging the time.
        if on || NSEvent::pressedMouseButtons() == 0 {
            open_island(on)
        }
    });
    let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(wait, false, &look) };
    if let Some(old) = HOVER.replace(Some(timer)) {
        old.invalidate()
    }
}

fn open_island(open: bool) {
    let changed = NOTCH.with_borrow_mut(|i| i.as_mut().is_some_and(|i| std::mem::replace(&mut i.open, open) != open));
    if !changed {
        return;
    }
    // Everything is in place before the movement, which then runs without this thread.
    show_song();
    NOTCH.with_borrow(|i| {
        let Some(i) = i else { return };
        if open && i.card.view.isHidden() {
            i.card.view.setHidden(false);
            i.fit(true)
        }
    });
    let seconds = match (NOW.with_borrow(|n| n.still), open) {
        (true, _) => 0.,
        (_, true) => 0.34,
        (_, false) => 0.24,
    };
    let change = block2::RcBlock::new(move |ctx: std::ptr::NonNull<NSAnimationContext>| {
        let ctx = unsafe { ctx.as_ref() };
        ctx.setDuration(seconds);
        ctx.setAllowsImplicitAnimation(true);
        unsafe {
            let curve: *mut AnyObject = msg_send![objc2::class!(CAMediaTimingFunction), functionWithName: &*NSString::from_str("easeOut")];
            let _: () = msg_send![ctx, setTimingFunction: curve];
        }
        NOTCH.with_borrow(|i| if let Some(i) = i { i.lay(open) })
    });
    let done = block2::RcBlock::new(|| {
        NOTCH.with_borrow(|i| {
            if let Some(i) = i.as_ref().filter(|i| !i.open) {
                i.card.view.setHidden(true);
                i.fit(false)
            }
        })
    });
    NSAnimationContext::runAnimationGroup_completionHandler(&change, Some(&done));
    watch();
    // The lyrics are only asked for when they can be seen.
    tray::wake()
}

/// Opens or closes the card below the icon in the menu bar. False when nothing plays.
pub fn toggle_popover(button: &NSStatusBarButton) -> bool {
    if NOW.with_borrow(|n| n.uri.is_empty()) {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else { return false };
    if popover_open() {
        close_popover();
        return true;
    }
    // Made anew, so that it speaks the language of today.
    let card = Card::new(mtm, false);
    let popover = NSPopover::new(mtm);
    let holder = NSViewController::new(mtm);
    holder.setView(&card.view);
    popover.setContentViewController(Some(&holder));
    popover.setContentSize(CARD);
    popover.setBehavior(NSPopoverBehavior::Transient);
    POPOVER.set(Some((popover.clone(), card)));
    show_song();
    popover.showRelativeToRect_ofView_preferredEdge(button.bounds(), button, NSRectEdge::MinY);
    // Transient popovers of an app in the background miss clicks into other apps.
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let handler = block2::RcBlock::new(|_: std::ptr::NonNull<NSEvent>| close_popover());
        // Stays for the life of the app.
        std::mem::forget(NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown, &handler));
    });
    watch();
    tray::wake();
    true
}

fn popover_open() -> bool {
    POPOVER.with_borrow(|p| p.as_ref().is_some_and(|(p, _)| p.isShown()))
}

fn close_popover() {
    if let Some(p) = POPOVER.with_borrow(|p| p.as_ref().map(|(p, _)| p.clone())) {
        unsafe { p.performClose(None) }
    }
}

fn seen() -> bool {
    popover_open() || NOTCH.with_borrow(|i| i.as_ref().is_some_and(|i| i.open))
}

/// Moves the time and the lyrics while a card can be seen.
fn watch() {
    TIMER.with_borrow_mut(|timer| {
        if timer.is_some() {
            return;
        }
        let tick = block2::RcBlock::new(|t: std::ptr::NonNull<NSTimer>| {
            if !seen() {
                unsafe { t.as_ref() }.invalidate();
                TIMER.set(None);
                return;
            }
            NOW.with_borrow(|now| {
                POPOVER.with_borrow(|p| if let Some((_, c)) = p { c.time(now) });
                NOTCH.with_borrow(|i| if let Some(i) = i.as_ref().filter(|i| i.open) { i.card.time(now) });
            });
            // AppKit does not always tell that the pointer left.
            let left = NOTCH.with_borrow(|i| i.as_ref().is_some_and(|i| i.open && !pointed(island_frame(i.notch, true))));
            if left && HOVER.with_borrow(|h| h.is_none()) {
                hover(0.18)
            }
        });
        *timer = Some(unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.2, true, &tick) });
    })
}

fn show_song() {
    NOW.with_borrow(|now| {
        POPOVER.with_borrow(|p| if let Some((_, c)) = p { c.song(now) });
        NOTCH.with_borrow(|i| if let Some(i) = i { i.song(now) });
    })
}

/// Builds the island again, in the language of today.
pub fn refresh_language() {
    if let Some(i) = NOTCH.take() {
        i.panel.orderOut(None)
    }
    LOOKED.set(None)
}

fn place_island(wanted: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let there = NOTCH.with_borrow(|i| i.is_some());
    // Displays come and go, but not every frame.
    if there == wanted && LOOKED.get().is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
        return;
    }
    LOOKED.set(Some(Instant::now()));
    let notch = if wanted { find_notch(mtm) } else { None };
    if NOTCH.with_borrow(|i| i.as_ref().map(|i| i.notch)) == notch {
        return;
    }
    if let Some(old) = NOTCH.take() {
        old.panel.orderOut(None)
    }
    if let Some(notch) = notch {
        let island = Island::new(mtm, notch);
        NOW.with_borrow(|now| island.song(now));
        let panel = island.panel.clone();
        NOTCH.set(Some(island));
        panel.orderFrontRegardless()
    }
}

/// Takes over what plays. Runs with every frame, and without one when the player reports something.
pub fn sync(desk: Option<&mut Desk>) {
    let Some(d) = desk else {
        if NOW.with_borrow(|n| !n.uri.is_empty()) {
            NOW.set(Now::default());
            tray::song(None);
            close_popover()
        }
        return place_island(false);
    };
    if let Some(ms) = SEEK.lock().ok().and_then(|mut s| s.take()) {
        d.seek_active(ms)
    }
    // Without frames `audio` is old, but the player here knows better.
    let a = if d.v.connect_remote.is_empty() { d.apply_upnp_display(&d.player.snapshot()) } else { d.audio.clone() };
    let song = a.now_playing.as_ref().filter(|_| a.playing || a.paused || a.audio_loading);
    let uri = song.map_or("", |t| t.uri.as_str());
    let playing = a.is_playing();
    let liked = song.is_some_and(|t| d.saved(&t.uri));
    let new = NOW.with_borrow(|n| n.uri != uri);
    let mut changed = new;
    NOW.with_borrow_mut(|now| {
        if new {
            *now = Now { uri: uri.into(), ..Default::default() };
            if let Some(t) = song {
                now.title = t.title.clone();
                now.artist = t.artist_names.clone();
                load_cover(t)
            }
        }
        changed |= now.playing != playing || now.liked != liked;
        if now.playing != playing || now.position.is_none_or(|(ms, _)| ms != a.position_ms) {
            now.position = Some((a.position_ms, Instant::now()))
        }
        now.playing = playing;
        now.liked = liked;
        now.duration_ms = a.duration_ms.max(song.map_or(0, |t| t.duration_ms));
        now.offset = d.extra.effective_lyric_offset(uri);
        now.still = d.extra.reduce;
        if let Some((_, bytes)) = COVER.lock().ok().and_then(|mut c| c.take()).filter(|(of, _)| of == uri) {
            now.cover = bytes.and_then(|b| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&b)));
            changed = true
        }
        if let Some((_, page)) = LYRICS.lock().ok().and_then(|mut l| l.take()).filter(|(of, _)| of == uri) {
            now.lyrics = page;
            now.loading = false;
            changed = true
        }
    });
    // Ahead of the pointer at the notch, which opens the lyrics at once.
    if let Some(t) = song.filter(|_| d.extra.notch || seen()) {
        ask_lyrics(d, t)
    }
    let name = song.filter(|_| !d.extra.hide_menu_song).map(|t| short(&t.title));
    if changed || SHOWN.with_borrow(|s| *s != name) {
        let cover = NOW.with_borrow(|n| n.cover.clone());
        // shortcut: a name without room is tried again with the next song, not when room comes free.
        if new || SHOWN.with_borrow(|s| *s != name) {
            ROOM.set((true, Instant::now()))
        }
        tray::song(name.as_deref().map(|n| (if ROOM.get().0 { n } else { "" }, cover)));
        SHOWN.set(name);
        show_song()
    } else if name.is_some() && ROOM.get().0 && ROOM.get().1.elapsed() > Duration::from_secs(1) && tray::crowded_out() {
        // macOS hides an icon that is too wide for the menu bar, so only the cover stays.
        ROOM.set((false, Instant::now()));
        tray::song(Some(("", NOW.with_borrow(|n| n.cover.clone()))))
    }
    if uri.is_empty() {
        close_popover()
    }
    place_island(d.extra.notch && !uri.is_empty())
}
thread_local! {
    static SHOWN: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Whether the name fits into the menu bar, and since when that is tried.
    static ROOM: Cell<(bool, Instant)> = Cell::new((true, Instant::now()));
}

fn load_cover(t: &Track) {
    let (uri, art) = (t.uri.clone(), t.art.pick(300));
    std::thread::spawn(move || {
        let bytes = match local_files::path_for_uri(&uri).filter(|_| local_files::is_local_uri(&uri)) {
            Some(path) => local_files::cover_art_for_path(&path),
            None => art.and_then(|a| media::cover_bytes(&a)),
        };
        if let Ok(mut cover) = COVER.lock() {
            *cover = Some((uri, bytes))
        }
        tray::wake()
    });
}

/// Loads the lyrics apart from the pages, whose answers wait for a frame.
fn ask_lyrics(d: &Desk, t: &Track) {
    if NOW.with_borrow(|n| n.asked == t.uri) {
        return;
    }
    let route = Route::Lyrics(t.uri.clone());
    let known = d.pages.get(&route).cloned();
    let load = known.is_none() && (t.uri.starts_with("spotify:track:") || local_files::is_local_uri(&t.uri));
    NOW.with_borrow_mut(|n| {
        n.asked = t.uri.clone();
        n.lyrics = known;
        n.loading = load
    });
    if load {
        if let Ok(mut tracks) = d.jobs.tracks.lock() {
            tracks.entry(t.uri.clone()).or_insert_with(|| t.clone());
        }
        let (jobs, uri) = (d.jobs.clone(), t.uri.clone());
        tokio::spawn(async move {
            let page = jobs.fetch(&route).await.ok().map(Arc::new);
            if let Ok(mut lyrics) = LYRICS.lock() {
                *lyrics = Some((uri, page))
            }
            tray::wake()
        });
    }
    show_song()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lyrics(sync: &str) -> lyrics::Lyrics {
        let lines = ["one", "two", "three", "four"].iter().enumerate();
        let lines = lines.map(|(n, w)| lyrics::LyricLine { start_ms: 1000 * (n as u64 + 1), words: (*w).into(), ..Default::default() }).collect();
        lyrics::Lyrics { sync_type: sync.into(), lines, ..Default::default() }
    }

    #[test]
    fn the_sung_line_is_in_the_middle() {
        let l = lyrics("LINE_SYNCED");
        let of = |ms| around(&l, ms, 8000, 3).unwrap();
        assert_eq!(of(0), (vec!["".into(), "".into(), "one".into()], false));
        assert_eq!(of(1500), (vec!["".into(), "one".into(), "two".into()], true));
        assert_eq!(of(9000), (vec!["three".into(), "four".into(), "".into()], true));
        // Without times the middle follows the song, but is not marked as sung.
        let l = lyrics("UNSYNCED");
        assert_eq!(around(&l, 4000, 8000, 3).unwrap(), (vec!["two".into(), "three".into(), "four".into()], false));
        assert_eq!(around(&l, 9000, 0, 1).unwrap().0, ["four"]);
        assert!(around(&lyrics::Lyrics::default(), 0, 0, 3).is_none());
    }

    #[test]
    fn long_names_are_cut_by_letters() {
        assert_eq!(short("Titanium"), "Titanium");
        let long = short(&"è".repeat(40));
        assert_eq!(long.chars().count(), TITLE_CHARS);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn the_island_hangs_from_the_top_around_the_notch() {
        let screen = at(0., 0., 1512., 982.);
        let notch = notch_of(screen, 38., at(0., 944., 663., 38.), at(849., 944., 663., 38.)).unwrap();
        assert_eq!(notch, at(663., 944., 186., 38.));
        for open in [false, true] {
            let f = island_frame(notch, open);
            assert_eq!(f.origin.y + f.size.height, 982.);
        }
        let open = island_frame(notch, true);
        assert_eq!(open.origin.x + open.size.width * 0.5, 756.);
        // The icons at the right of the notch stay free.
        let closed = island_frame(notch, false);
        assert_eq!(closed.origin.x + closed.size.width, 849.);
        assert!(notch_of(screen, 0., NSRect::ZERO, NSRect::ZERO).is_none());
    }
}

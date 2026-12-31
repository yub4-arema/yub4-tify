#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod artist_modal;
#[cfg(windows)]
mod autostart;
mod casting;
mod upnp_cast;
mod chrome;
mod connect;
mod cover_cache;
mod crash;
mod credits;
mod css;
mod collection_tools;
mod everyday;
mod device_profiles;
mod listening;
mod debug_info;
mod desktop;
mod discord;
mod discover;
mod discover_weekly;
mod display;
mod dj;
mod equalizer;
mod extensions;
mod friends_panel;
mod home;
mod hidden_tracks;
mod hotkeys;
mod i18n;
mod instance;
#[cfg(feature = "lab")]
mod lab;
mod media;
mod mini;
mod mixer;
mod mix_ui;
mod found;
mod moods;
mod model;
mod stage;
mod sung;
mod verse;
use rust_glass::winit::{
    dpi::PhysicalPosition,
    monitor::MonitorHandle,
    window::{Fullscreen, Window},
};
#[cfg(any(not(windows), test))]
mod canvas_codec;
mod changes;
mod jam;
mod library;
mod local_fixer;
mod local_foryou;
#[cfg(target_os = "macos")]
mod menubar;
mod menus;
mod native;
#[cfg(target_os = "macos")]
mod now_playing;
mod offline;
mod own_sections;
mod pages;
mod playback;
mod portfolio;
mod proxy;
mod save_menu;
mod session;
#[cfg(windows)]
mod setup;
mod settings;
mod shell;
mod sidebar;
mod skin;
#[cfg(test)]
mod smoke;
mod spotify;
mod themes;
mod tray;
mod page_cache;
mod ui_kit;
mod updater;
mod worker;

use i18n::{format_count, format_duration_long, tf, tr};
use model::*;
use rust_glass::{context::HostCommand, input::Key, prelude::*};
use mystify_core::{
    actions, canvas,
    catalog::*,
    downloads::{canonical_uri, OfflineManifest, OfflinePlaylist},
    local_files, login, lyrics,
    podcast::{self, ShowPage},
    user_data::{self, Preferences},
    ApiClient, AudioCache, AuthSession, Pathfinder, SpClient, SpotifyError,
};
use mystify_player::{Player, PlayerCommand, PlayerState, RepeatMode, EQ_BANDS, EQ_MAX_DB};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use ui_kit::*;
use worker::{DownloadOutcome, Event, Jobs};

enum Auth {
    Checking,
    Start(&'static str),
    Waiting {
        code: String,
        url: String,
        base: String,
        end: Instant,
    },
    Ready(AuthSession),
    Preloaded(Box<session::PreloadedDesk>),
    /// Spotify has ended the login that was used so far.
    Ended,
    Approved(login::StoredSession),
}
struct Mystify {
    #[cfg(windows)]
    start_minimized: bool,
    window: Option<Arc<Window>>,
    auth: Auth,
    /// Whether the last connect attempt started the browser device flow.
    auth_device: bool,
    rx: mpsc::Receiver<Auth>,
    task: Option<tokio::task::JoinHandle<()>>,
    desk: Option<Desk>,
    /// The saved login did not work, so it takes a real check to connect.
    ended: bool,
    glow: Option<ImageId>,
    login_since: Option<f64>,
    /// The proxy form of the sign-in screen, while it is open.
    proxy: Option<proxy::Form>,
    css: css::CssWatcher,
    /// See [`display_scale`]. `None` until there was a monitor to measure.
    display: Option<f32>,
    /// Saved interface settings used before the account session is ready.
    stored_zoom: u16,
    stored_graphics: Graphics,
    stored_reduce: bool,
    stored_skin: Option<Skin>,
    stored_theme: css::Base,
    stored_window: Option<WindowBounds>,
    stored_startup_monitor: Option<String>,
    monitors: Vec<(String, String)>,
    mini: mini::MiniWindow,
    idle_trimmed: bool,
}
/// The smallest window the layout is made for, in points.
const MIN_SIZE: (f32, f32) = (760., 540.);
/// The interface at 100 %, compared to the points its layout is counted in.
const USUAL: f32 = 1.07;
/// How much larger that is on a monitor with `points` along its short side. Monitors grow with
/// their resolution, but only about half as fast: 1.15 for QHD and 1.41 for 4K without scaling.
fn display_scale(points: f32) -> f32 {
    (points / 1080.).sqrt().clamp(1., 1.5)
}
fn signed_out() -> PathBuf {
    user_data::data_dir().join("signed-out")
}
/// `saved` takes the login on this device for good until a request says otherwise.
fn spawn_auth(device: bool, saved: bool) -> (mpsc::Receiver<Auth>, tokio::task::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let task = tokio::spawn(async move {
        if let Some(session) = (!device && saved).then(AuthSession::saved).flatten() {
            let _ = tx.send(Auth::Ready(session.clone()));
            tray::wake();
            if session.token().await.is_err_and(|e| mystify_core::auth::login_rejected(&e)) {
                let _ = tx.send(Auth::Ended);
                tray::wake();
            }
            return;
        }
        let event = if !device {
            match AuthSession::from_default().await {
                Ok(s) => Auth::Ready(s),
                // A saved login that merely couldn't be checked is still good.
                Err(e)
                    if login::poll_retryable(&e)
                        && login::load_stored_session().is_some() =>
                {
                    Auth::Start(tr("Couldn't reach Spotify. Check your connection."))
                }
                Err(_) => Auth::Start(tr("Connect your Spotify account to get started.")),
            }
        } else {
            Mystify::pair(&tx).await
        };
        let _ = tx.send(event);
        tray::wake();
    });
    (rx, task)
}

impl Mystify {
    /// Measures the monitor of the window. Returns whether that changes how large things are.
    fn measure_display(&mut self) -> bool {
        let Some(w) = &self.window else { return false };
        // Wayland tells which monitor a window is on once it is there, so the first look guesses.
        let guess = cfg!(target_os = "linux") && self.display.is_none();
        let monitor = w.current_monitor().or_else(|| guess.then(|| w.available_monitors().next())?);
        // On Windows winit panics when asked for the size of a monitor that was just unplugged.
        let Some(m) = monitor.filter(|m| !cfg!(windows) || m.refresh_rate_millihertz().is_some()) else { return false };
        let size = m.size();
        let scale = m.scale_factor().max(0.25) as f32;
        let display = display_scale(size.width.min(size.height) as f32 / scale);
        self.display.replace(display) != Some(display)
    }
    fn sync_tray_visibility(&self) {
        tray::set_visible(self.window.as_ref().is_some_and(|w| {
            w.is_visible() != Some(false) && w.is_minimized() != Some(true)
        }));
    }
    fn pump_tray(&mut self, ctx: &mut Context) {
        let mut show = false;
        let mut hide = false;
        let mut quit = false;
        while let Some(command) = tray::next() {
            match command {
                tray::Command::Show => show = true,
                tray::Command::Hide => hide = true,
                tray::Command::Quit => quit = true,
                tray::Command::Toggle => {
                    if let Some(d) = self.desk.as_mut() {
                        d.toggle()
                    }
                }
                tray::Command::Next => {
                    if let Some(d) = self.desk.as_mut() {
                        d.skip(1)
                    }
                }
                tray::Command::Previous => {
                    if let Some(d) = self.desk.as_mut() {
                        d.skip(-1)
                    }
                }
            }
        }
        if let Some(d) = self.desk.as_mut() {
            d.pump_hotkeys(ctx)
        }
        if quit {
            ctx.host_commands.push(HostCommand::Close);
        } else if show {
            ctx.show_window();
            tray::set_visible(true);
            if let Some(d) = self.desk.as_mut() {
                d.v.transition = Transition::Reveal;
                d.v.transition_at = -1.;
                d.v.entered = -1.;
                d.v.prev_route = None;
                d.v.prev_page = None;
                d.v.loading_done = None;
                d.v.loading_since = None;
            } else {
                self.login_since = None;
            }
        } else if hide {
            ctx.hide_window();
            tray::set_visible(false);
        }
    }
    /// Runs what was chosen in the menu bar. Between frames that is only playback.
    #[cfg(target_os = "macos")]
    fn pump_menu(&mut self, ctx: &mut Context, frame: bool) {
        for command in menubar::take(frame) {
            if self.mini.active() && menubar::leaves_mini(command) {
                if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                if let Some(d) = self.desk.as_mut() {
                    d.v.mini_artwork.clear(ctx);
                    d.v.mini_lyrics.clear();
                }
                ctx.set_focus(None);
                ctx.request_repaint();
                if command == menubar::Command::MiniPlayer {
                    continue;
                }
            }
            menubar::run(self.desk.as_mut(), ctx, command);
        }
        if menubar::waiting() {
            // Pages and dialogs need the window.
            if self.window.as_ref().is_some_and(|w| w.is_visible() == Some(false) || w.is_minimized() == Some(true)) {
                ctx.show_window();
            }
            ctx.request_repaint();
        }
        menubar::sync(self.desk.as_ref());
        now_playing::sync(self.desk.as_mut());
    }
    /// Tracks the normal logical window size and maximized state (ignoring mini-player,
    /// fullscreen, and minimized states) so closing and reopening restores the listener's resize.
    fn observe_window(&mut self) {
        if self.mini.active() {
            return;
        }
        let Some(w) = &self.window else { return };
        if w.is_visible() == Some(false) || w.is_minimized() == Some(true) || w.fullscreen().is_some() {
            return;
        }
        let maximized = w.is_maximized();
        let mut bounds = self.stored_window.unwrap_or(WindowBounds {
            width: 1340. * USUAL,
            height: 844. * USUAL,
            maximized: false,
            x: None,
            y: None,
        });
        if !maximized {
            let size = w.inner_size();
            if size.width > 0 && size.height > 0 {
                let logical = size.to_logical::<f32>(w.scale_factor());
                if logical.width >= MIN_SIZE.0 - 1. && logical.height >= MIN_SIZE.1 - 1. {
                    bounds.width = logical.width.round();
                    bounds.height = logical.height.round();
                }
            }
            if let Ok(pos) = w.outer_position() {
                if (-32000..=32000).contains(&pos.x) && (-32000..=32000).contains(&pos.y) {
                    bounds.x = Some(pos.x);
                    bounds.y = Some(pos.y);
                }
            }
        } else if let Some(m) = w.current_monitor().filter(|m| !cfg!(windows) || m.refresh_rate_millihertz().is_some()) {
            let mp = m.position();
            let ms = m.size();
            let on_this_monitor = bounds.x.zip(bounds.y).is_some_and(|(x, y)| {
                x >= mp.x && x < mp.x + ms.width as i32 && y >= mp.y && y < mp.y + ms.height as i32
            });
            if !on_this_monitor {
                bounds.x = Some(mp.x + 40);
                bounds.y = Some(mp.y + 40);
            }
        }
        bounds.maximized = maximized;
        if let Some(clean) = bounds.sanitized() {
            self.stored_window = Some(clean);
            if let Some(d) = self.desk.as_mut() {
                d.extra.window_bounds = Some(clean);
            }
        }
    }
    fn sorted_monitors(w: &Window) -> Vec<MonitorHandle> {
        let mut list: Vec<MonitorHandle> = w
            .available_monitors()
            .filter(|m| !cfg!(windows) || m.refresh_rate_millihertz().is_some())
            .collect();
        list.sort_by_key(|m| {
            let p = m.position();
            (p.x, p.y)
        });
        list
    }
    fn monitor_entries(monitors: &[MonitorHandle]) -> Vec<(String, String)> {
        monitors
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let s = m.size();
                let id = format!("display-{}", i + 1);
                let label = format!("{} {} ({}×{})", tr("Display"), i + 1, s.width, s.height);
                (id, label)
            })
            .collect()
    }
    fn apply_startup_placement(&self, w: &Window, monitors: &[MonitorHandle]) {
        if monitors.is_empty() {
            return;
        }
        let place_on = |x: i32, y: i32| {
            #[cfg(windows)]
            {
                use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                use windows::Win32::{
                    Foundation::HWND,
                    UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER},
                };
                if let Ok(handle) = w.window_handle() {
                    if let RawWindowHandle::Win32(raw) = handle.as_raw() {
                        unsafe {
                            let _ = SetWindowPos(
                                HWND(raw.hwnd.get() as _),
                                None,
                                x,
                                y,
                                0,
                                0,
                                SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                        }
                        return;
                    }
                }
            }
            w.set_outer_position(PhysicalPosition::new(x, y));
        };
        let outer = w.outer_size();
        let win_w = outer.width.max(400) as i32;
        let win_h = outer.height.max(300) as i32;
        // 1. Explicit startup display preference takes precedence.
        let preferred = self
            .desk
            .as_ref()
            .and_then(|d| d.extra.startup_monitor.as_deref())
            .or(self.stored_startup_monitor.as_deref());
        if let Some(pref) = preferred {
            let picked = monitors.iter().enumerate().find(|(i, m)| {
                format!("display-{}", i + 1) == pref
                    || m.name().as_deref() == Some(pref)
            });
            if let Some((_, m)) = picked {
                let mp = m.position();
                let ms = m.size();
                let x = mp.x + ((ms.width as i32 - win_w) / 2).max(0);
                let y = mp.y + ((ms.height as i32 - win_h) / 2).max(0);
                place_on(x, y);
                return;
            }
        }
        // 2. Otherwise restore the last remembered window position if it lands on a live monitor.
        if let Some((x, y)) = self.stored_window.and_then(|b| b.x.zip(b.y)) {
            let probe_x = x + (win_w / 2).min(200);
            let probe_y = y + 24;
            let host = monitors.iter().find(|m| {
                let mp = m.position();
                let ms = m.size();
                probe_x >= mp.x
                    && probe_x < mp.x + ms.width as i32
                    && probe_y >= mp.y
                    && probe_y < mp.y + ms.height as i32
            });
            if let Some(m) = host {
                let mp = m.position();
                let ms = m.size();
                let max_x = (mp.x + ms.width as i32 - 120).max(mp.x);
                let max_y = (mp.y + ms.height as i32 - 80).max(mp.y);
                let cx = x.clamp(mp.x, max_x);
                let cy = y.clamp(mp.y, max_y);
                place_on(cx, cy);
            }
        }
    }
    /// Everything that is quick. The slow rest is in `closed`, once the window is gone.
    fn shutdown(&mut self) {
        self.observe_window();
        if let Some(d) = self.desk.as_mut() {
            d.save();
            d.extensions.close();
            d.player.stop();
            d.media = None;
            d.hotkeys = None;
        } else if let Some(bounds) = self.stored_window {
            if let Ok(val) = serde_json::to_value(bounds) {
                skin::store_value("window_bounds", val);
            }
        }
        tray::shutdown();
    }
    fn poll_auth(&mut self) {
        if self.task.as_ref().is_some_and(tokio::task::JoinHandle::is_finished) {
            self.task = None;
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Auth::Preloaded(p) => {
                    let mut d = Desk::from_preloaded(*p);
                    d.v.monitors = self.monitors.clone();
                    self.desk = Some(d);
                    self.login_since = None;
                    self.proxy = None;
                    self.auth = Auth::Checking;
                }
                Auth::Ready(s) => {
                    let mut d = Desk::new(s);
                    d.v.monitors = self.monitors.clone();
                    self.desk = Some(d);
                    self.login_since = None;
                    self.proxy = None;
                    self.auth = Auth::Checking;
                }
                Auth::Ended => self.ended = true,
                Auth::Approved(s) => {
                    if login::save_stored_session(&s).is_ok() {
                        let _ = std::fs::remove_file(signed_out());
                        self.connect(false);
                    } else {
                        self.auth =
                            Auth::Start(tr("Can’t save the session. Check disk permissions."))
                    }
                }
                e => self.auth = e,
            }
        }
    }
    fn connect(&mut self, device: bool) {
        // Only pairing is cut off. A check of the saved login may be about to store a new token,
        // and the old one is worth nothing then.
        if let Some(t) = self.task.take().filter(|_| self.auth_device) {
            t.abort()
        }
        self.auth_device = device;
        let (rx, task) = spawn_auth(device, !std::mem::take(&mut self.ended));
        self.rx = rx;
        self.auth = Auth::Checking;
        self.task = Some(task);
    }
    async fn pair(tx: &mpsc::Sender<Auth>) -> Auth {
        let Ok(d) = login::start_device_login(login::DEFAULT_SCOPES).await else {
            return Auth::Start(tr("Couldn’t request a code. Try again."));
        };
        let end = Instant::now() + Duration::from_secs(d.expires_in.min(3600));
        let _ = tx.send(Auth::Waiting {
            code: d.user_code,
            url: if d.verification_uri_complete.is_empty() {
                d.verification_uri.clone()
            } else {
                d.verification_uri_complete
            },
            base: d.verification_uri,
            end,
        });
        let mut wait = Duration::from_secs(d.interval.clamp(1, 60));
        loop {
            tokio::time::sleep(wait).await;
            if Instant::now() >= end {
                break;
            }
            match login::poll_device_token(&d.device_code).await {
                Ok(login::DevicePoll::Pending) => (),
                Ok(login::DevicePoll::SlowDown) => wait += login::SLOW_DOWN,
                Ok(login::DevicePoll::Denied) => {
                    return Auth::Start(tr("Request declined. You can try again."))
                }
                Ok(login::DevicePoll::Expired) => break,
                Ok(login::DevicePoll::Approved(mut session)) => {
                    session.username = login::fetch_current_username(&session.access_token).await;
                    return Auth::Approved(session);
                }
                // One lost request must not throw away a code that is still valid.
                Err(e) if login::poll_retryable(&e) => (),
                Err(_) => {
                    return Auth::Start(tr("Couldn't verify this code. Check your connection."))
                }
            }
        }
        Auth::Start(tr("Your code expired. Request a new one."))
    }
    fn login_screen(&mut self, ctx: &mut Context) {
        use updater::{update_primary, update_secondary};
        let t = if ctx.theme.reduce_motion {
            1.
        } else {
            stage::phase(ctx.time, *self.login_since.get_or_insert(ctx.time), 0.36)
        };
        if t < 1. {
            ctx.request_repaint();
        }
        welcome_panel("sign", ctx.screen, t, 0.).show(ctx, |ui| {
            welcome_card(ui);
            let a = ui.available();
            let w = a.width();
            let primary = sub(a, 142., 306., w - 142., 58.);
            let secondary = sub(a, 0., 306., 130., 58.);
            if let Some(form) = &mut self.proxy {
                welcome_header(ui, tr("Proxy settings"), "", t, false);
                text(ui, sub(a, 0., 124., w - 276., 36.), tr("Proxy type"), 15., Weight::Medium, WHITE);
                form.mode(ui, sub(a, w - 266., 124., 266., 36.));
                // Escape first leaves the field. That happens while it is drawn, so ask before.
                let typing = form.typing;
                ui.in_rect("proxy", sub(a, 0., 172., w, 122.), |ui| form.fields(ui));
                let applied = ui.add_enabled(form.ready(), |ui| update_primary(ui, primary, tr("Apply and reconnect"), false, 0., false)) && form.apply(ui.ctx);
                if applied || update_secondary(ui, secondary, tr("Cancel")) || !typing && ui.ctx.input.take_key(Key::Escape) {
                    self.proxy = None
                }
                if applied && !(signed_out().exists() && matches!(self.auth, Auth::Start(_))) {
                    // A saved login may only have needed a way to Spotify.
                    self.connect(self.auth_device && login::load_stored_session().is_none())
                }
                return;
            }
            match &self.auth {
                Auth::Waiting {
                    code,
                    url,
                    base,
                    end,
                } => {
                    welcome_header(
                        ui,
                        tr("Connect Spotify"),
                        tr("Enter this code on the Spotify pairing page."),
                        t,
                        false,
                    );
                    let code_box = sub(a, 80., 147., w - 160., 68.);
                    surface(ui, code_box, 21., 0.25);
                    center(ui, code_box.shrink(8.), code, 36., Weight::Bold, ACCENT);
                    center(
                        ui,
                        sub(a, 0., 222., w, 26.),
                        base,
                        14.,
                        Weight::Medium,
                        WHITE,
                    );
                    if update_primary(ui, primary, tr("Open in browser"), false, 0., false)
                        && url.starts_with("https://")
                    {
                        ui.ctx
                            .host_commands
                            .push(rust_glass::context::HostCommand::OpenUrl(url.clone()))
                    }
                    let secs = end.saturating_duration_since(Instant::now()).as_secs();
                    center(
                        ui,
                        sub(a, 0., 249., w, 28.),
                        &tf(
                            "Waiting for approval  ·  {time}",
                            &[("time", &format!("{}:{:02}", secs / 60, secs % 60))],
                        ),
                        14.,
                        Weight::Medium,
                        MUTED,
                    );
                    ui.ctx.request_repaint_after(Duration::from_millis(250));
                    if update_secondary(ui, secondary, tr("Cancel"))
                        || ui.ctx.input.take_key(Key::Escape)
                    {
                        if let Some(task) = self.task.take() {
                            task.abort()
                        }
                        self.rx = mpsc::channel().1;
                        self.auth = Auth::Start(tr("Sign in when you’re ready."));
                    }
                }
                Auth::Start(msg) => {
                    welcome_header(ui, if portfolio::on() { portfolio::NAME } else { tr("Welcome to yub4-tify") }, msg, t, false);
                    let retry = !signed_out().exists();
                    center(
                        ui,
                        sub(a, 0., 178., w, 32.),
                        tr("Sign in through your browser"),
                        18.,
                        Weight::Semibold,
                        WHITE,
                    );
                    center(
                        ui,
                        sub(a, 0., 213., w, 28.),
                        tr("Use a one-time code to link this device to Spotify."),
                        14.,
                        Weight::Regular,
                        MUTED,
                    );
                    let slot = if retry {
                        primary
                    } else {
                        sub(a, 0., 306., w, 58.)
                    };
                    if update_primary(ui, slot, tr("Sign in with Spotify"), false, 0., false) {
                        self.connect(true)
                    } else if retry && update_secondary(ui, secondary, tr("Retry")) {
                        if self.auth_device || login::load_stored_session().is_none() {
                            self.connect(true)
                        } else {
                            self.connect(false)
                        }
                    }
                }
                _ => {
                    welcome_header(ui, if portfolio::on() { portfolio::NAME } else { tr("yub4-tify") }, tr("Connecting to Spotify…"), t, true);
                    ui.in_rect("busy", sub(a, w * 0.5 - 14., 210., 28., 28.), |ui| {
                        ui.spinner();
                    });
                    ui.ctx.request_repaint_after(Duration::from_millis(25));
                }
            }
            if !matches!(self.auth, Auth::Waiting { .. }) {
                let label = tr("Proxy settings");
                let size = ui.ctx.measure(label, 14., Weight::Semibold).x + 36.;
                if pill(ui, "proxy-settings", sub(a, (w - size) * 0.5, 255., size, 34.), label, None, false) {
                    self.proxy = Some(proxy::Form::default())
                }
            }
        });
    }
}
impl Mystify {
    /// The chosen version of the interface. `None` before the first choice.
    fn skin(&self) -> Option<Skin> {
        self.desk.as_ref().map_or(self.stored_skin, |d| d.extra.skin)
    }
    fn apply_skin(&self, ctx: &mut Context) {
        let skin = self.skin().unwrap_or_default();
        css::set_skin(skin);
        if let Some(d) = &self.desk {
            css::set_base(d.theme_base());
        } else {
            css::set_base(self.stored_theme);
        }
        Look::of(skin).apply(ctx);
        self.stored_graphics.apply(ctx, false, self.stored_reduce)
    }
}
fn decompress_gz(bytes: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .expect("embedded asset");
    out
}

/// The fonts of the interface, and the forms of letters that its language prefers.
pub fn add_fonts(ctx: &mut Context) {
    for font in [
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/SpotifyMixUI-Regular.ttf.gz")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/SpotifyMixUI-Bold.ttf.gz")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/SpotifyMixUITitle-Bold.ttf.gz")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/SpotifyMixUITitle-Extrabold.ttf.gz")).as_slice(),
    ] {
        ctx.text.add_font(decompress_gz(font));
    }
    let cyrillic_now = i18n::current() == i18n::Language::Russian;
    for font in [
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/SpotifyMixUI-Cyrl-Regular.ttf.gz")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/SpotifyMixUI-Cyrl-Bold.ttf.gz")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/SpotifyMixUITitle-Cyrl-Bold.ttf.gz")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/SpotifyMixUITitle-Cyrl-Extrabold.ttf.gz")).as_slice(),
    ] {
        if cyrillic_now {
            ctx.text.add_font(decompress_gz(font));
        } else {
            ctx.text.add_font_deferred_fn(move || decompress_gz(font));
        }
    }
    let arabic_now = i18n::current() == i18n::Language::Arabic;
    for font in [
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/IBMPlexSansArabic-Regular.ttf.gz")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/IBMPlexSansArabic-Bold.ttf.gz")).as_slice(),
    ] {
        if arabic_now {
            ctx.text.add_font(decompress_gz(font));
        } else {
            ctx.text.add_font_deferred_fn(move || decompress_gz(font));
        }
    }
    ctx.text.set_locale(i18n::current().code());
    ctx.text.sans = themes::FONT.into();
    ctx.text.title = themes::TITLE_FONT.into();
    ctx.text.sans_companion = themes::CYRILLIC_FONT.into();
    ctx.text.title_companion = themes::CYRILLIC_TITLE_FONT.into();
    if arabic_now {
        ctx.text.sans_companion = "IBM Plex Sans Arabic".into();
        ctx.text.title_companion = "IBM Plex Sans Arabic".into();
    }
}

impl App for Mystify {
    fn zoom(&self) -> f32 {
        if self.mini.active() { return 1.; }
        // Spotify's 100 % is about a step smaller than the glass layout's usual size.
        let usual = if self.skin() == Some(Skin::Spotify) { USUAL * 0.9 } else { USUAL };
        usual
            * self.display.unwrap_or(1.)
            * self
                .desk
                .as_ref()
                .map_or(self.stored_zoom, |d| d.extra.percent()) as f32 / 100.
    }
    fn decorations(&self) -> bool {
        !chrome::OWN_FRAME
    }
    fn corner_radius(&self) -> f32 {
        // DWM rounds the window on Windows.
        if cfg!(any(windows, target_os = "macos")) {
            0.
        } else {
            14.
        }
    }
    fn follows_window(&self) -> bool {
        cfg!(windows) && self.desk.as_ref().is_some_and(|d| d.extra.desktop.on)
    }
    fn minimized_interval(&self) -> Option<Duration> {
        let ms = if self.desk.as_ref().is_some_and(Desk::remote_ab_active) {
            125
        } else if self.desk.as_ref().is_some_and(|d| d.audio.is_playing() || d.audio.audio_loading) {
            500
        } else {
            1500
        };
        Some(Duration::from_millis(ms))
    }
    fn entered_idle(&mut self, ctx: &mut Context) {
        if let Some(d) = self.desk.as_mut() {
            d.set_net_paused(true);
            d.art.trim_idle(ctx);
            d.movie.release_video(ctx);
            d.trim_idle_pages();
        }
        ctx.text.trim_idle();
        ctx.trim_idle();
        self.idle_trimmed = true;
    }
    fn minimized_update(&mut self) {
        self.poll_auth();
        self.sync_tray_visibility();
        if let Some(d) = &mut self.desk {
            let a = d.player.snapshot();
            d.poll_remote_ab_minimized(&a);
            d.local = a.clone();
            d.sync_upnp_playback();
            d.mix_tick();
            if let Some(media) = &mut d.media {
                d.v.media_error = media.sync(&a).is_err();
            }
            if d.v.connect_remote.is_empty() {
                d.audio = d.apply_upnp_display(&a);
            }
            d.tick_listening();
            d.tick_output_profile();
            d.sleep_poll(None);
            d.sync_tray();
            d.extensions_step(None);
        }
        #[cfg(target_os = "macos")]
        now_playing::sync(self.desk.as_mut());
        if std::mem::take(&mut self.idle_trimmed) {
            native::trim_working_set();
        }
    }
    fn frame_limit(&self) -> Option<Duration> {
        self.desk.as_ref().and_then(|d| {
            if d.extra.eco {
                Some(Duration::from_micros(33333))
            } else {
                d.extra.frame_limit().interval()
            }
        })
    }
    fn host_window(&mut self, w: Arc<Window>) {
        chrome::native_frame(&w, true);
        tray::init(w.clone());
        #[cfg(target_os = "macos")]
        menubar::init();
        tray::set_visible(true);
        let monitors = Self::sorted_monitors(&w);
        self.monitors = Self::monitor_entries(&monitors);
        if let Some(d) = self.desk.as_mut() {
            d.v.monitors = self.monitors.clone();
            d.v.last_tray = None;
        }
        self.apply_startup_placement(&w, &monitors);
        #[cfg(windows)]
        if self.start_minimized {
            chrome::show_minimized(&w);
        } else if self.stored_window.is_some_and(|b| b.maximized) {
            w.set_maximized(true);
        }
        #[cfg(not(windows))]
        if self.stored_window.is_some_and(|b| b.maximized) {
            w.set_maximized(true);
        }
        self.css.set_window(w.clone());
        self.window = Some(w);
        self.measure_display();
    }
    fn window_dropped(&mut self) {
        self.window = None;
        self.css.clear_window();
        self.mini = mini::MiniWindow::default();
        tray::set_visible(false);
    }
    fn woken(&mut self, ctx: &mut Context) {
        self.pump_tray(ctx);
        #[cfg(target_os = "macos")]
        self.pump_menu(ctx, false);
        // A covered window gets no frames, and the next song still needs its transition.
        if let Some(d) = self.desk.as_mut() {
            d.local = d.player.snapshot();
            d.sync_upnp_playback();
            d.mix_tick();
            d.extensions_step(Some(ctx))
        }
    }
    fn closed(&mut self) {
        if let Some(d) = &self.desk {
            d.history_log.close();
            d.connect.close()
        }
        crash::record("shutdown", "app closed cleanly");
        crash::flush_session_log();
    }

    fn setup(&mut self, ctx: &mut Context) {
        tray::set_waker(ctx.waker());
        ctx.theme.dark = true;
        ctx.theme.accent = ACCENT;
        ctx.theme.body_size = 15.;
        ctx.theme.scroll_bars = true;
        add_fonts(ctx);
        self.apply_skin(ctx);
        self.css.poll();
        css::apply_to_context(ctx, ACCENT);
        self.glow = Some(glow(ctx));
        self.poll_auth();
        if let Some(d) = self.desk.as_mut() {
            // Wake immediately for cached pages/art that finished loading while the window opened.
            d.jobs.woken.store(false, std::sync::atomic::Ordering::Release);
            ctx.request_repaint();
        } else if !signed_out().exists() && self.task.is_none() {
            self.connect(false)
        }
    }
    fn update(&mut self, ctx: &mut Context, info: &FrameInfo) {
        self.idle_trimmed = false;
        // Opaque, unless the desktop shows through the glass in this frame.
        ctx.clear_color.a = 1.;
        let poll_ms = if self.desk.is_none() && self.task.is_some() {
            25
        } else if self.task.is_some()
            || self.desk.is_none()
            || self.desk.as_ref().is_some_and(|d| d.extra.custom_css)
        {
            400
        } else if self.desk.as_ref().is_some_and(|d| d.audio.is_playing() || d.audio.audio_loading) {
            1500
        } else {
            4000
        };
        ctx.request_repaint_after(Duration::from_millis(poll_ms));
        if self.measure_display() {
            ctx.request_repaint()
        }
        self.sync_tray_visibility();
        self.poll_auth();
        if let Some(d) = self.desk.as_mut() {
            d.pump_hotkeys(ctx);
        }
        #[cfg(target_os = "macos")]
        self.pump_menu(ctx, true);
        self.css
            .set_enabled(self.desk.as_ref().is_some_and(|d| d.extra.custom_css));
        self.css.poll();
        css::apply_to_context(ctx, ACCENT);
        if let Some(w) = self.window.as_deref() {
            self.mini.observe(w);
        }
        self.observe_window();
        if self.skin().is_none() {
            if let Some(d) = self.desk.as_mut() {
                if let Some(value) = display::zoom_input(ctx, d.extra.percent()) {
                    d.set_zoom(ctx, value);
                }
            }
        }
        if self.desk.is_none() {
            if let Some(value) = display::zoom_input(ctx, self.stored_zoom) {
                self.stored_zoom = value;
                skin::store_value("zoom_percent", serde_json::json!(value));
                ctx.request_repaint();
            }
        }
        let mut drew_mini = false;
        if self.skin().is_none() {
            if let Some(d) = self.desk.as_mut() {
                d.tick(ctx)
            }
            background(ctx, self.glow.unwrap(), 0x8056fa);
            if let Some(skin) = skin::choose(ctx) {
                self.stored_skin = Some(skin);
                match self.desk.as_mut() {
                    Some(d) => d.set_skin(ctx, skin),
                    None => skin::store(skin),
                }
            }
        } else if let Some(d) = self.desk.as_mut() {
            d.tick(ctx);
            if self.mini.active() && !d.can_mini_player() {
                if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                d.v.mini_artwork.clear(ctx);
                d.v.mini_lyrics.clear();
            }
            if self.mini.active() {
                drew_mini = true;
                if let Some(action) = d.mini_ui(ctx, self.glow.unwrap(), self.mini.lyrics_open()) {
                    if action == mini::MiniAction::Restore {
                        if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                        d.v.mini_artwork.clear(ctx);
                        d.v.mini_lyrics.clear();
                        ctx.set_focus(None);
                        ctx.request_repaint();
                    } else if action == mini::MiniAction::Lyrics {
                        if let Some(w) = self.window.as_deref() { self.mini.toggle_lyrics(w); }
                        ctx.request_repaint();
                    } else {
                        d.mini_action(action, ctx.time);
                    }
                }
            } else {
                d.shell(ctx, self.glow.unwrap());
                if std::mem::take(&mut d.v.mini_requested) && d.can_mini_player() {
                    if let Some(w) = self.window.as_deref() {
                        if self.mini.enter(w) {
                            d.v.search_history_open = false;
                            d.v.editing = false;
                            ctx.set_focus(None);
                            ctx.request_repaint();
                        }
                    }
                }
            }
            d.windows(self.window.as_deref(), ctx.time);
            d.copy_debug_info(ctx, self.window.as_deref(), info);
            if d.v.logout {
                if std::fs::write(signed_out(), b"").is_ok() && login::logout().is_ok() {
                    if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                    d.v.mini_artwork.clear(ctx);
                    d.v.mini_lyrics.clear();
                    self.stored_zoom = d.extra.percent();
                    self.stored_graphics = d.extra.graphics;
                    self.stored_reduce = d.extra.reduce;
                    self.stored_skin = d.extra.skin;
                    self.stored_theme = d.theme_base();
                    d.extra.local_recent.clear();
                    d.extra.hidden_recent.clear();
                    d.shutdown(ctx);
                    mystify_core::spclient::reset_format_access();
                    page_cache::clear();
                    self.desk = None;
                    #[cfg(windows)]
                    tray::thumbnail::status(None);
                    self.auth = Auth::Start(tr("Sign in to listen on this device."));
                } else {
                    d.v.logout = false;
                    let _ = std::fs::remove_file(signed_out());
                    ctx.toast(Some(Icon::Warning), tr("Couldn’t sign out. Try again."))
                }
            }
            let ended = self.ended;
            if let Some(d) = self.desk.as_mut().filter(|d| d.v.reconnect || ended) {
                self.stored_zoom = d.extra.percent();
                self.stored_graphics = d.extra.graphics;
                self.stored_reduce = d.extra.reduce;
                self.stored_skin = d.extra.skin;
                self.stored_theme = d.theme_base();
                d.shutdown(ctx);
                self.desk = None;
                self.connect(false);
            }
        } else {
            if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
            self.apply_skin(ctx);
            if portfolio::on() {
                portfolio::backdrop(ctx)
            } else {
                background(ctx, self.glow.unwrap(), 0x8056fa);
            }
            self.login_screen(ctx)
        }
        if !drew_mini {
            if let Some(w) = &self.window {
                chrome::controls(ctx, w)
            }
        }
        self.mini.finish_frame(ctx, drew_mini);
    }
    fn file_dropped(&mut self, ctx: &mut Context, p: &std::path::Path) {
        if let Some(d) = self.desk.as_mut() {
            if p.is_dir() {
                d.add_folder(p.to_string_lossy().into_owned());
                d.go(Route::Files)
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("js")) {
                d.install_extension(ctx, p)
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")) {
                d.install_theme(ctx, p)
            } else if local_files::is_audio_file(p) {
                d.add_file(p);
                d.go(Route::Files)
            } else {
                ctx.toast(Some(Icon::Warning), tr("This file type can’t be played"))
            }
        }
    }
    fn close_requested(&mut self, ctx: &mut Context) -> bool {
        if self.mini.active()
            && !tray::exiting()
            && self.desk.as_ref().is_none_or(|d| !d.updater.installed && !d.updater.restarting())
        {
            if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
            if let Some(d) = self.desk.as_mut() {
                d.v.mini_artwork.clear(ctx);
                d.v.mini_lyrics.clear();
            }
            ctx.set_focus(None);
            ctx.request_repaint();
            return false;
        }
        let minimize = self.desk.as_ref().is_some_and(|d| {
            d.extra.close_behavior == CloseBehavior::MinimizeToTray
                && !d.updater.installed
                && !d.updater.restarting()
        });
        if tray::enabled() && !tray::exiting() && minimize {
            if let Some(d) = self.desk.as_mut() {
                d.art.trim_idle(ctx);
            }
            ctx.hide_window();
            tray::set_visible(false);
            return false;
        }
        self.shutdown();
        true
    }
}
fn run_app() -> Result<(), String> {
    #[cfg(windows)]
    if let Some(result) = setup::startup() {
        return result;
    }
    let handoff = std::env::args_os()
        .skip(1)
        .any(|arg| arg.to_str() == Some("--replace-instance"));
    #[cfg(windows)]
    mystify_core::time_zone::set_platform_lookup(native::time_zone);
    #[cfg(windows)]
    let startup = autostart::Mode::from_arg(
        std::env::args_os()
            .nth(1)
            .as_deref()
            .and_then(std::ffi::OsStr::to_str),
    );
    #[cfg(windows)]
    let background = startup != autostart::Mode::Off;
    #[cfg(not(windows))]
    let background = false;
    let instance = match instance::acquire(handoff, background) {
        instance::Start::First(guard) => guard,
        instance::Start::Existing => return Ok(()),
    };
    // Setup can be cancelled. Move the profile only when the player owns the lock.
    let mut stored = std::fs::read(user_data::data_dir().join("interface.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<model::Extras>(&b).ok());
    if let Some(extra) = &mut stored {
        extra.choose_portfolio_once()
    }
    i18n::set(
        stored
            .as_ref()
            .and_then(|e| e.language)
            .unwrap_or_else(i18n::Language::detect),
    );
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(8)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let _ = RUNTIME.set(rt.handle().clone());
    let entered = rt.enter();
    tokio::task::spawn_blocking(user_data::remove_old_logs);
    let stored_window = stored
        .as_ref()
        .and_then(|e| e.window_bounds)
        .and_then(WindowBounds::sanitized);
    let stored_startup_monitor = stored.as_ref().and_then(|e| e.startup_monitor.clone());
    let initial_size = stored_window
        .map(|b| (b.width.max(MIN_SIZE.0), b.height.max(MIN_SIZE.1)))
        .unwrap_or((1340. * USUAL, 844. * USUAL));
    let stored_zoom = stored.as_ref().map_or(DEFAULT_ZOOM, Extras::percent);
    let stored_graphics = stored.as_ref().map_or(Graphics::default(), |e| e.graphics);
    let stored_reduce = stored.as_ref().is_some_and(|e| e.reduce);
    let stored_skin = stored.as_ref().map_or(Some(Skin::Spotify), |e| e.skin);
    let stored_theme = stored
        .as_ref()
        .map_or_else(
            || themes::Library::default().base(portfolio::THEME, Default::default()),
            |e| themes::Library::default().base(&e.theme, e.custom_colors),
        );
    // Build Desk (including HTTP client, cached pages, and API fetches) on a background
    // thread concurrently with Win32 window creation and DX12 GPU/shader initialization.
    let (auth, rx, task) = if !signed_out().exists() {
        let (tx, rx) = mpsc::channel();
        let handle = rt.handle().clone();
        let task = tokio::spawn(async move {
            let built = tokio::task::spawn_blocking(move || {
                let _guard = handle.enter();
                AuthSession::saved().map(|session| {
                    let pre = session::PreloadedDesk::build(session.clone(), stored);
                    (session, Box::new(pre))
                })
            })
            .await
            .ok()
            .flatten();
            if let Some((session, pre)) = built {
                let _ = tx.send(Auth::Preloaded(pre));
                tray::wake();
                if session
                    .token()
                    .await
                    .is_err_and(|e| mystify_core::auth::login_rejected(&e))
                {
                    let _ = tx.send(Auth::Ended);
                    tray::wake();
                }
                return;
            }
            let event = match AuthSession::from_default().await {
                Ok(s) => Auth::Ready(s),
                Err(e)
                    if login::poll_retryable(&e)
                        && login::load_stored_session().is_some() =>
                {
                    Auth::Start(tr("Couldn't reach Spotify. Check your connection."))
                }
                Err(_) => Auth::Start(tr("Connect your Spotify account to get started.")),
            };
            let _ = tx.send(event);
            tray::wake();
        });
        (Auth::Checking, rx, Some(task))
    } else {
        (
            Auth::Start(tr("Sign in to listen on this device.")),
            mpsc::channel().1,
            None,
        )
    };
    let app = Mystify {
        #[cfg(windows)]
        start_minimized: startup == autostart::Mode::Minimized,
        window: None,
        auth,
        auth_device: false,
        rx,
        task,
        desk: None,
        ended: false,
        glow: None,
        login_since: None,
        proxy: None,
        css: css::CssWatcher::new(css::default_css_path()),
        display: None,
        stored_zoom,
        stored_graphics,
        stored_reduce,
        stored_skin,
        stored_theme,
        stored_window,
        stored_startup_monitor,
        monitors: Vec::new(),
        mini: mini::MiniWindow::default(),
        idle_trimmed: false,
    };
    let result = run(
        Options {
            #[cfg(windows)]
            visible: !app.start_minimized,
            title: tr("yub4-tify").into(),
            app_id: "yub4-tify".into(),
            icon: Some(chrome::app_icon()),
            size: initial_size,
            min_size: MIN_SIZE,
            ..Default::default()
        },
        app,
    );
    drop(instance);
    drop(entered);
    // Dropping the runtime would wait for a running file scan or an open folder dialog.
    rt.shutdown_timeout(Duration::from_millis(250));
    result
}

fn report_startup_error(error: &str) {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let body: Vec<u16> = format!("{}\n\n{error}", tr("yub4-tify couldn’t start:"))
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let title: Vec<u16> = tr("yub4-tify").encode_utf16().chain(Some(0)).collect();
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(body.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    eprintln!("yub4-tify couldn’t start: {error}");
}

#[test]
fn larger_monitors_get_a_larger_interface() {
    let at = |points: f32| (display_scale(points) * 100.).round() / 100.;
    assert_eq!([1080., 1440., 2160.].map(at), [1., 1.15, 1.41]);
    assert_eq!(at(768.), 1., "a small one keeps its points");
    assert_eq!(at(0.), 1., "and so does one of unknown size");
    assert_eq!(at(8640.), 1.5);
}

static RUNTIME: std::sync::OnceLock<tokio::runtime::Handle> = std::sync::OnceLock::new();

/// Runs an async future on the shared Tokio runtime (or a tiny temporary current-thread runtime
/// in unit tests where `run_app` hasn't initialized `RUNTIME`).
pub fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    if let Some(handle) = RUNTIME.get() {
        handle.block_on(fut)
    } else if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.block_on(fut)
    } else {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("fallback tokio runtime")
            .block_on(fut)
    }
}

fn main() {
    crash::install();
    mystify_core::proxy::init_tls();
    rust_glass::hide_unused_nvidia_vulkan();
    native::tune_allocator();
    let _ = i18n::init_for_launch();
    if let Err(error) = run_app() {
        crash::record_error("startup", &error);
        report_startup_error(&error);
    }
}

struct Desk {
    #[cfg(windows)]
    startup: Option<(Instant, autostart::Mode)>,
    #[cfg(windows)]
    setup_child: Option<std::process::Child>,
    dj: dj::PanelState,
    dj_access: Option<bool>,
    friends: Arc<Vec<mystify_core::friends::FriendActivity>>,
    friends_loading: bool,
    friends_error: Option<String>,
    friends_loaded_at: Option<Instant>,
    connect: connect::Receiver,
    discord: discord::DiscordRpc,
    history_log: connect::History,
    media: Option<media::Media>,
    extensions: extensions::Extensions,
    themes: themes::Library,
    hotkeys: Option<hotkeys::Hotkeys>,
    jobs: Jobs,
    rx: mpsc::Receiver<Event>,
    player: Player,
    audio: Arc<PlayerState>,
    local: Arc<PlayerState>,
    prefs: Preferences,
    extra: Extras,
    downloads: OfflineManifest,
    download: Option<offline::ActiveDownload>,
    route: Route,
    pages: Pages,
    page_touched: HashMap<Route, u64>,
    page_touch_seq: u64,
    loading: HashMap<Route, u64>,
    errors: HashMap<Route, &'static str>,
    serial: u64,
    likes: HashSet<String>,
    pending: Option<changes::Undo>,
    art: Art,
    movie: playback::Movie,
    desktop: desktop::Desktop,
    mixer: mixer::Mixer,
    updater: updater::Updater,
    news: Option<updater::News>,
    v: View,
    look: Look,
    #[cfg(feature = "lab")]
    lab: lab::Lab,
}

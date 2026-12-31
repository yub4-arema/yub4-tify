//! The big player, and what the inspector says about the song and the devices.
use super::*;
use changes::Change;
use menus::Menu;
use std::sync::atomic::Ordering;
/// Height of the title and controls next to the big cover.
const DECK: f32 = 256.;
#[derive(Default)]
pub struct Stage {
    /// 1 shows the lyrics next to the cover.
    pub mode: usize,
    /// Direction the listener skipped in, until the next track arrives.
    requested: i8,
    /// Live cover-column width while dragging the fullscreen lyrics divider.
    pull: f32,
    /// Whether the quick Equalizer popover is open in Full-Screen Mode.
    pub eq_open: bool,
    /// Anchor rect of the Equalizer button in `deck()`.
    pub eq_btn: Rect,
    /// Live FFT spectrum reader for the optional Full-Screen ambient visualizer.
    pub vis_spectrum: Option<mystify_player::Spectrum>,
    /// Smoothed frequency levels for the Full-Screen ambient visualizer.
    pub vis_levels: Vec<f32>,
    /// Last frame timestamp when `vis_levels` was sampled.
    pub vis_sampled: f64,
}

/// Computes the anchored rect for the compact Full-Screen Equalizer popover.
fn stage_eq_popup_rect(screen: Rect, anchor: Rect) -> Rect {
    let bounds = screen.shrink(12.);
    let pw = 424.0_f32.min(bounds.width().max(260.));
    let ph = 330.0_f32.min(bounds.height().max(240.));
    let px = (anchor.center().x - pw * 0.5).clamp(bounds.left(), (bounds.right() - pw).max(bounds.left()));
    let py = (anchor.top() - ph - 10.).clamp(bounds.top(), (bounds.bottom() - ph).max(bounds.top()));
    rect(px, py, pw, ph)
}

/// Computes `(col_width, min_col, max_col)` for the cover/deck column beside lyrics in stage mode.
fn stage_column_width(w: f32, gap: f32, split: f32) -> (f32, f32, f32) {
    let min_col = 256.0_f32.min(w * 0.45);
    let max_col = (w - gap - 280.0).max(min_col);
    let col = if split > 0. {
        (w * split).clamp(min_col, max_col)
    } else {
        (w * 0.36).clamp(min_col, 420.0_f32.min(max_col))
    };
    (col, min_col, max_col)
}
pub(crate) fn phase(time: f64, start: f64, duration: f64) -> f32 {
    let x = ((time - start) / duration).clamp(0., 1.) as f32;
    1. - (1. - x).powi(3) * (1. + 3. * x)
}
fn device_icon(kind: connect::DeviceKind) -> Icon {
    use connect::DeviceKind as K;
    match kind {
        K::Computer | K::Chromebook | K::Observer => Icon::Desktop,
        K::Phone | K::Tablet | K::Smartwatch => Icon::Smartphone,
        K::Tv | K::CastVideo | K::CastAudio | K::Stb => Icon::Cast,
        K::Speaker | K::Avr | K::AudioDongle | K::HomeThing => Icon::Volume,
        K::GameConsole => Icon::Grid,
        K::Automobile | K::CarThing => Icon::PointerArrow,
        _ => Icon::Devices,
    }
}
fn local_device(id: &str) -> connect::DeviceView {
    connect::DeviceView {
        id: id.into(),
        name: "yub4-tify".into(),
        kind: connect::DeviceKind::Computer,
        is_self: true,
        can_play: true,
        can_transfer: true,
        ..Default::default()
    }
}

/// DLNA works without a Spotify device list. Google Cast needs Spotify Connect.
fn pane_devices(
    casting: &casting::Casting,
    cluster: Option<&connect::ClusterView>,
    local_id: &str,
) -> Vec<connect::DeviceView> {
    let mut devices = if let Some(cluster) = cluster {
        casting.with_speakers(&cluster.devices)
    } else {
        let mut devices = Vec::new();
        casting.upnp.append_devices(&mut devices);
        devices
    };
    // Returning from a renderer stops the local UPnP worker, even if Connect is offline.
    if casting.upnp.is_active() {
        if let Some(pc) = devices.iter_mut().find(|d| d.id == local_id) {
            pc.is_self = true;
            pc.is_offline = false;
            pc.can_play = true;
            pc.can_transfer = true;
        } else {
            devices.insert(0, local_device(local_id));
        }
    }
    devices
}

fn draw_connect_active(
    ui: &mut Ui,
    card: Rect,
    dev: &connect::DeviceView,
    alpha: f32,
    dy: f32,
) {
    if alpha <= 0.002 {
        return;
    }
    let old = ui.opacity;
    ui.opacity = old * alpha;
    ui.painter().icon(
        vec2(card.left() + 34., card.center().y + dy),
        34.,
        device_icon(dev.kind),
        accent_color(),
    );
    let tx = card.left() + 68.;
    let tw = (card.right() - tx - 16.).max(60.);
    text(
        ui,
        rect(tx, card.top() + 16. + dy, tw, 24.),
        &ellipsize(&dev.name, 30),
        18.,
        Weight::Bold,
        accent_color(),
    );
    text(
        ui,
        rect(tx, card.top() + 41. + dy, tw, 20.),
        &ellipsize(&dev.subtitle(), 42),
        13.,
        Weight::Medium,
        accent_color().lerp(muted_color(), 0.45),
    );
    ui.opacity = old;
}
impl Desk {
    pub fn skip(&mut self, step: i8) {
        self.v.stage.requested = step;
        // While clips play, the next song is the next clip.
        if step > 0 && self.clip_plays() {
            self.v.discover.skip = true;
            return;
        }
        if let Some(id) = self.remote_target().map(str::to_owned) {
            self.v.remote_ab.clear();
            self.connect.skip(&id, step);
        } else if step < 0 {
            self.player.previous()
        } else {
            self.player.next()
        }
    }
    pub fn show_mode(&mut self, mode: usize) {
        self.v.stage.mode = mode;
        if mode == 1 {
            if let Some(t) = &self.audio.now_playing {
                let key = Route::Lyrics(t.uri.clone());
                if t.uri.starts_with("spotify:track:") && self.errors.contains_key(&key) {
                    self.reload(key);
                }
            }
        }
        self.v.lyrics_open = false;
        if self.v.pane == Pane::Lyrics {
            self.v.pane = Pane::None
        }
    }
    /// Whether the currently playing track has loaded lyrics (non-empty) or is still fetching them.
    pub fn stage_lyrics_ready_or_loading(&self, song: &Track) -> bool {
        let key = Route::Lyrics(song.uri.clone());
        if self.loading.contains_key(&key) {
            return true;
        }
        matches!(
            self.pages.get(&key).map(AsRef::as_ref),
            Some(Page::Lyrics(l)) if l.lines.iter().any(|line| !line.words.trim().is_empty())
        )
    }
    fn stage_has_lyrics(&mut self, song: &Track) -> bool {
        let key = Route::Lyrics(song.uri.clone());
        if song.uri.starts_with("spotify:track:") {
            self.ensure(&key);
        }
        self.stage_lyrics_ready_or_loading(song)
    }
    pub fn track_transition(&mut self, ctx: &Context, next: &PlayerState) {
        if let Some(media) = &self.media {
            let step = media.direction.swap(0, Ordering::Relaxed);
            if step != 0 {
                self.v.stage.requested = step
            }
        }
        let prev_gen = std::mem::replace(&mut self.v.last_playback_gen, next.playback_generation);
        let uri_changed = self.audio.now_playing.as_ref().map(|t| &t.uri)
            != next.now_playing.as_ref().map(|t| &t.uri);
        let gen_changed = prev_gen != 0
            && next.playback_generation != prev_gen
            && next.now_playing.is_some();
        let engine_reset = self.remote_target().is_none()
            && self.extra.pitch_current_only
            && self.extra.pitch_semitones.abs() >= 0.01
            && self.player.equalizer().pitch_semitones().abs() < 0.001;
        if engine_reset
            || ((uri_changed || gen_changed)
                && self.audio.now_playing.is_some()
                && self.extra.pitch_current_only
                && self.extra.pitch_semitones.abs() >= 0.01)
        {
            self.extra.pitch_semitones = 0.;
            self.player.equalizer().configure(self.extra.eq_config());
            self.save();
        }
        if uri_changed {
            let sign = if self.v.stage.requested < 0 { -1. } else { 1. };
            self.v.stage.requested = 0;
            self.v.bar_old = self.audio.now_playing.clone();
            self.v.bar_sign = sign;
            self.v.bar_since = ctx.time;
            self.v.seek = None
        } else if self.audio.position_ms > 2000 && next.position_ms < 500 {
            self.v.stage.requested = 0
        }
    }
    pub fn devices(&mut self, ui: &mut Ui) {
        let a = row(ui, 54.);
        surface(ui, a, 16., 0.);
        ui.painter().icon(
            vec2(a.left() + 25., a.center().y),
            23.,
            Icon::Devices,
            accent_color(),
        );
        text(
            ui,
            sub(a, 47., 0., a.width() - 96., 54.),
            tr("This computer"),
            16.,
            Weight::Bold,
            WHITE,
        );
        if icon(
            ui,
            "refresh-outputs",
            sub(a, a.width() - 45., 8., 38., 38.),
            Icon::Repeat,
            tr("Refresh outputs"),
            false,
        ) {
            self.v.outputs = None;
            self.jobs.outputs()
        }
        for (id, label, tip, current, apply) in [
            (
                "output-auto-switch",
                tr("Auto-switch to new output"),
                tr("Switch automatically when a new output connects; turn off to stay on the current output"),
                self.auto_switch_output(),
                true,
            ),
            (
                "output-pause-disconnect",
                tr("Pause on disconnect"),
                tr("Pause playback if your current output unplugs or disconnects"),
                self.pause_on_disconnect(),
                false,
            ),
        ] {
            let t = row(ui, 38.);
            let label_r = sub(t, 11., 0., (t.width() - 72.).max(40.), t.height());
            text(ui, label_r, label, 13.5, Weight::Medium, text_color());
            let tip_r = ui.interact(ui.make_id((id, "tip")), label_r, Sense::Hover);
            if tip_r.hovered {
                tooltip(ui.ctx, tip_r.id, label_r, tip);
            }
            let mut val = current;
            let r = ui.in_rect(
                id,
                sub(t, t.width() - 56., 3., 52., 32.),
                |ui| ui.add(Toggle::new(&mut val).scale(0.82).tint(accent_color())),
            );
            ui.ctx.access_label(r.id, label);
            if r.changed() {
                if apply {
                    self.set_auto_switch_output(val);
                } else {
                    self.set_pause_on_disconnect(val);
                }
            }
        }
        let Some(devices) = &self.v.outputs else {
            spinner(ui, ui.available().center(), 1.);
            return;
        };
        if self
            .extra
            .output
            .as_ref()
            .is_some_and(|id| !devices.iter().any(|(d, _)| d == id))
        {
            para(ui, tr("Output unavailable. Choose a connected device."))
        }
        let mut change = None;
        ScrollArea::new()
            .id("outputs")
            .fade(6., 20.)
            .show(ui, |ui| {
                for (id, name) in std::iter::once((None, tr("System default")))
                    .chain(devices.iter().map(|(d, name)| (Some(d), name.as_str())))
                {
                    let b = row(ui, 54.);
                    let on = self.extra.output.as_ref() == id;
                    let (r, h) = hit(ui, id, b, name);
                    ui.painter()
                        .fill(b, 14., tone(if on { 0.12 } else { 0.07 * h }));
                    text(
                        ui,
                        sub(b, 11., 0., b.width() - 50., 54.),
                        name,
                        14.,
                        Weight::Semibold,
                        if on { accent_color() } else { text_color() },
                    );
                    if on {
                        ui.painter().icon(
                            vec2(b.right() - 21., b.center().y),
                            20.,
                            Icon::Check,
                            accent_color(),
                        )
                    }
                    if r.hovered {
                        tooltip(ui.ctx, r.id, b, name)
                    }
                    let pinned_away = id.is_none() && self.is_pinned_away_from_default();
                    if r.clicked() && (!on || pinned_away) {
                        change = Some(id.cloned());
                    }
                }
            });
        if let Some(output) = change {
            self.switch_output_profile(output);
            self.v.eq = Default::default();
            self.player.equalizer().configure(self.extra.eq_config());
            self.player
                .send(PlayerCommand::SetOutput(self.output_for_player()));
            self.save();
        }
    }
    pub fn connect_pane(&mut self, ui: &mut Ui) {
        let mut snap = self.v.connect.clone();
        let enabled = !self.v.offline && !self.extra.no_connect && snap.enabled;
        let cluster = snap.cluster.take().filter(|_| enabled);
        let mut others = pane_devices(&self.v.casting, cluster.as_ref(), &snap.local_id);
        if self.v.offline && others.is_empty() {
            state(
                ui,
                Icon::Devices,
                tr("Offline"),
                tr("Spotify Connect requires an internet connection."),
                None,
            );
            return;
        }
        if !enabled && !self.v.offline {
            let turn_on = if others.is_empty() {
                state(ui, Icon::Devices, tr("Connect is off"), tr("Plays here, controlled from anywhere"), Some((tr("Turn on Connect"), Icon::Devices)))
            } else {
                let b = row(ui, 36.);
                pill(ui, "connect-enable", b, tr("Turn on Connect"), Some(Icon::Devices), false)
            };
            if turn_on {
                self.extra.no_connect = false;
                self.connect.enable(true);
                self.save();
            }
            if others.is_empty() {
                return;
            }
        } else if cluster.is_none() && others.is_empty() {
            let a = row(ui, 170.);
            spinner(ui, a.center(), 1.);
            center(
                ui,
                sub(a, 0., 96., a.width(), 24.),
                if snap.status.is_empty() {
                    tr("Connecting…")
                } else {
                    tr(&snap.status)
                },
                14.,
                Weight::Medium,
                MUTED,
            );
            let b = row(ui, 42.);
            if !snap.connected
                && pill(
                    ui,
                    "connect-retry",
                    Rect::from_center_size(b.center(), vec2(126., 36.)),
                    tr("Try again"),
                    Some(Icon::Repeat),
                    false,
                )
            {
                self.connect.refresh();
            }
            return;
        }
        let waiting = enabled && cluster.is_none();
        let cluster = cluster.unwrap_or_default();
        let connected = enabled && snap.connected;
        let local_id = &snap.local_id;
        let active = self
            .v
            .casting
            .upnp
            .active_device_view()
            .or_else(|| cluster.active().cloned())
            .or_else(|| cluster.device(local_id).cloned())
            .or_else(|| Some(local_device(local_id)));
        let active_id = active.as_ref().map(|d| d.id.as_str()).unwrap_or_default();
        others.retain(|d| d.id != active_id);
        if self
            .v
            .connect_active
            .as_ref()
            .map(|d| d.id.as_str())
            != Some(active_id)
        {
            self.v.connect_prev_active = self.v.connect_active.take();
            if self.v.connect_prev_active.is_some() {
                self.v.connect_switch_at = ui.ctx.time;
            }
            self.v.connect_active = active.clone();
        } else {
            self.v.connect_active = active.clone();
        }
        let swap = phase(ui.ctx.time, self.v.connect_switch_at, 0.36);
        if swap < 1. {
            ui.ctx.request_repaint();
        }
        let prev_active = if swap < 1. {
            self.v.connect_prev_active.clone()
        } else {
            self.v.connect_prev_active = None;
            None
        };
        let body = ui.available();
        let footer_h = 32.;
        let footer_bottom = 6.;
        let content_h = (body.height() - footer_h - footer_bottom).max(120.);
        let mut transfer: Option<String> = None;
        let mut open_help = false;
        let content_rect = ui.allocate(vec2(body.width(), content_h));
        ui.in_rect("connect-body", content_rect, |ui| {
            ScrollArea::new()
                .id("connect-scroll")
                .height(content_h)
                .fade(6., 18.)
                .show(ui, |ui| {
                    ui.spacing = 8.;
                    if enabled && !connected {
                        let b = row(ui, 30.);
                        surface(ui, b, 12., 0.12);
                        spinner(ui, vec2(b.left() + 19., b.center().y), 0.9);
                        text(
                            ui,
                            sub(b, 40., 0., b.width() - 48., 30.),
                            if snap.status.is_empty() {
                                tr("Reconnecting to Connect…")
                            } else {
                                tr(&snap.status)
                            },
                            12.5,
                            Weight::Medium,
                            MUTED,
                        );
                        if waiting {
                            let b = row(ui, 36.);
                            if pill(ui, "connect-retry", b, tr("Try again"), Some(Icon::Repeat), false) {
                                self.connect.refresh();
                            }
                        }
                    }
                    if let Some(dev) = &active {
                        let card = row(ui, 78.);
                        surface(ui, card, 20., 0.18);
                        ui.painter().fill(card, 20., accent_color().fade(0.10));
                        ui.painter().stroke(card, 20., 1., accent_color().fade(0.36));
                        if let Some(prev) = &prev_active {
                            if swap < 1. {
                                draw_connect_active(ui, card, prev, 1. - swap, -4. * swap);
                            }
                        }
                        draw_connect_active(ui, card, dev, swap, (1. - swap) * 6.);
                    }
                    self.jam_section(ui);
                    if !others.is_empty() {
                        ui.space(4.);
                        let h = row(ui, 24.);
                        text(
                            ui,
                            sub(h, 4., 0., h.width() - 8., 24.),
                            tr("DEVICES"),
                            11.5,
                            Weight::Bold,
                            FAINT,
                        );
                        for dev in others {
                            let b = row(ui, 58.);
                            let direct = dev.id.starts_with("upnp:") || (dev.is_self && self.v.casting.upnp.is_active());
                            let pending = (!direct && self.v.connect_pending.as_ref().is_some_and(|(id, _)| id == &dev.id))
                                || self.v.casting.is_starting(&dev.id);
                            let available = (connected || direct) && dev.can_play && !dev.is_offline && dev.can_transfer;
                            let anim_id = ui.make_id(("connect-row", &dev.id));
                            let sel = ui
                                .ctx
                                .animate_bool(
                                    anim_id.with("sel"),
                                    pending,
                                    Tuning::new(0.34, 0.88),
                                )
                                .clamp(0., 1.);
                            let spin = ui
                                .ctx
                                .animate_bool(anim_id.with("spin"), pending, Tuning::SMOOTH)
                                .clamp(0., 1.);
                            let (r, h) =
                                hit(ui, ("connect-device", &dev.id), b, &dev.name);
                            let hv = if available { h } else { h * 0.35 };
                            ui.painter().fill(
                                b,
                                15.,
                                tone(0.075 * hv).lerp(accent_color().fade(0.19), sel),
                            );
                            if hv > 0.1 || sel > 0.01 {
                                ui.painter().stroke(
                                    b,
                                    15.,
                                    1.,
                                    tone(0.08 * hv).lerp(accent_color().fade(0.42), sel),
                                );
                            }
                            let base_icon = if dev.is_offline {
                                FAINT
                            } else {
                                muted_color().lerp(text_color(), hv)
                            };
                            ui.painter().icon(
                                vec2(b.left() + 33., b.center().y),
                                28.,
                                device_icon(dev.kind),
                                base_icon.lerp(accent_color(), sel),
                            );
                            text(
                                ui,
                                sub(b, 64., 5., b.width() - 120., 24.),
                                &dev.name,
                                15.5,
                                Weight::Semibold,
                                (if dev.is_offline { MUTED } else { text_color() }).lerp(accent_color(), sel),
                            );
                            text(
                                ui,
                                sub(b, 64., 29., b.width() - 120., 20.),
                                &dev.subtitle(),
                                12.5,
                                Weight::Regular,
                                muted_color().lerp(accent_color(), sel * 0.75),
                            );
                            if spin > 0.01 {
                                spinner(ui, vec2(b.right() - 28., b.center().y), 0.9 * spin);
                            }
                            if spin < 0.99 {
                                let old = ui.opacity;
                                ui.opacity = old * (1. - spin);
                                if dev.is_offline {
                                    center(
                                        ui,
                                        sub(b, b.width() - 86., 0., 74., 58.),
                                        tr("Offline"),
                                        12.,
                                        Weight::Medium,
                                        FAINT,
                                    );
                                } else if available && hv > 0.05 {
                                    ui.painter().icon(
                                        vec2(b.right() - 22., b.center().y),
                                        16.,
                                        Icon::ChevronRight,
                                        muted_color().lerp(text_color(), hv),
                                    );
                                }
                                ui.opacity = old;
                            }
                            if r.clicked() && !pending {
                                if !connected && !direct {
                                    ui.ctx.toast(Some(Icon::Warning), tr("Spotify Connect is offline."));
                                } else if dev.is_offline || !available {
                                    ui.ctx.toast(
                                        Some(Icon::Info),
                                        tr("This device can't receive playback."),
                                    );
                                } else {
                                    transfer = Some(dev.id.clone());
                                }
                            }
                        }
                    } else if connected {
                        ui.space(6.);
                        let h = row(ui, 24.);
                        center(
                            ui,
                            h,
                            tr("No other devices found"),
                            12.5,
                            Weight::Medium,
                            FAINT,
                        );
                        let b = row(ui, 38.);
                        if pill(
                            ui,
                            "connect-refresh",
                            Rect::from_center_size(b.center(), vec2(126., 34.)),
                            tr("Refresh"),
                            Some(Icon::Repeat),
                            false,
                        ) {
                            self.connect.refresh();
                        }
                    }
                });
        });
        let f = rect(
            body.left(),
            body.bottom() - footer_bottom - footer_h,
            body.width(),
            footer_h,
        );
        let (r, h) = hit(ui, "connect-help", f, tr("Don't see your device?"));
        let c = muted_color().lerp(text_color(), h);
        text(
            ui,
            sub(f, 4., 0., f.width() - 34., footer_h),
            tr("Don't see your device?"),
            13.,
            Weight::Medium,
            c,
        );
        ui.painter().icon(
            vec2(f.right() - 13., f.center().y),
            16.,
            Icon::Link,
            c,
        );
        if r.clicked() {
            open_help = true;
        }
        if open_help {
            ui.ctx
                .host_commands
                .push(rust_glass::context::HostCommand::OpenUrl(
                    "https://support.spotify.com/us/article/spotify-connect/".into(),
                ));
        }
        if let Some(to) = transfer {
            self.play_on(ui.ctx, &to);
        }
    }
    /// The big player: cover with its title and controls right beside it. Mode 1 adds the lyrics
    /// (and centers & enlarges the cover automatically when the current track has no lyrics).
    pub fn stage(&mut self, ctx: &mut Context, area: Rect, t: f32) {
        if !self.v.expanded {
            self.v.stage.eq_open = false;
        }
        let playing = self.audio.now_playing.clone();
        let words = self.v.stage.mode == 1
            && playing.as_ref().is_some_and(|track| self.stage_has_lyrics(track));
        let vis_tint = playing
            .as_ref()
            .and_then(|song| song.color.or_else(|| self.art.color(&song.art)))
            .map(Color::hex)
            .unwrap_or_else(accent_color);
        let scene = portfolio::on().then(|| portfolio::scene(ctx));
        region(ctx, "stage", area.translate(vec2(0., 12. * (1. - t))), |ui| {
            ui.opacity = t;
            let a = ui.available();
            self.stage_visualizer(ui, a, vis_tint);
            if scene.is_some() {
                let named = if self.audio.context_label.is_empty() { 0. } else { ui.ctx.measure(&self.source_line(), 14., Weight::Medium).x + 24. };
                portfolio::plate(&mut ui.painter(), sub(a, 0., 0., (40. + named).min(a.width()), 40.))
            }
            if icon(ui, "down", sub(a, 0., 0., 40., 40.), Icon::ChevronDown, tr("Close player"), false) {
                self.v.expanded = false;
                self.v.fullscreen = false;
                self.v.stage.eq_open = false;
            }
            let (label, uri) = (self.audio.context_label.clone(), self.audio.context_uri.clone());
            if !label.is_empty() && link_text_ex(ui, "from", sub(a, 48., 0., a.width() - 96., 40.), &self.source_line(), 14., Weight::Medium, MUTED).0 && !uri.is_empty() {
                self.v.expanded = false;
                self.v.stage.eq_open = false;
                self.open(ui.ctx, &uri)
            }
            let mut b = Rect { min: a.min + vec2(0., 52.), max: a.max - vec2(0., 12.) };
            if let Some(scene) = scene.filter(|_| words || b.width() < 560.) {
                let screen = ui.ctx.screen;
                portfolio::card(&mut ui.painter(), scene, screen, b);
                b = b.shrink2(Vec2::splat(portfolio::PAD));
            }
            let (w, h) = (b.width(), b.height());
            let gap = if w < 760. { 28. } else { 48. };
            if words && w < 560. {
                // No room for both: the words take the place of the cover.
                let deck = w.min(480.);
                self.deck(ui, sub(b, (w - deck) * 0.5, h - DECK, deck, DECK));
                if let Some(t) = &playing {
                    self.verse(ui, sub(b, 0., 0., w, h - DECK - 16.), t, self.audio.position_ms, false)
                }
            } else if words {
                let (mut col, min_col, max_col) = stage_column_width(w, gap, self.extra.stage_split);
                if max_col > min_col + 1. {
                    let edge_w = gap.clamp(16., 32.);
                    let edge = rect(b.left() + col + (gap - edge_w) * 0.5, b.top(), edge_w, h);
                    let id = ui.make_id("stage-lyrics-edge");
                    let r = ui.ctx.interact(id, edge, ui.clip, ui.layer, Sense::Drag);
                    let mut reset = ui.ctx.input.double_clicked && r.hovered;
                    let mut to = ui.ctx.take_access_number(id).map(|v| v as f32);
                    if r.pressed {
                        self.v.stage.pull = col;
                    } else if r.held && r.delta.x != 0. {
                        self.v.stage.pull += r.delta.x;
                        to = Some(self.v.stage.pull);
                    }
                    if r.focused {
                        if ui.ctx.input.take_key(Key::Right) {
                            to = Some(col + 24.);
                        } else if ui.ctx.input.take_key(Key::Left) {
                            to = Some(col - 24.);
                        } else if ui.ctx.input.take_key(Key::Enter) || ui.ctx.input.take_key(Key::Space) {
                            reset = true;
                        }
                    }
                    if reset {
                        self.extra.stage_split = 0.;
                        col = stage_column_width(w, gap, 0.).0;
                        self.save();
                    } else if let Some(next) = to {
                        let clamped = next.clamp(min_col, max_col);
                        col = clamped;
                        self.extra.stage_split = (clamped / w.max(1.)).clamp(0.15, 0.85);
                        if !r.held {
                            self.save();
                        }
                    }
                    if r.released {
                        self.save();
                    }
                    if r.hovered || r.held {
                        ui.ctx.cursor = rust_glass::context::Cursor::ResizeHorizontal;
                    }
                    let hover = ui.ctx.animate_bool(id.with("hover"), r.hovered || r.held, Tuning::SNAP).clamp(0., 1.);
                    let line_h = (h * 0.24).clamp(48., 160.);
                    let line = Rect::from_center_size(
                        vec2(b.left() + col + gap * 0.5, b.center().y),
                        vec2(3. + hover, line_h),
                    );
                    ui.painter().fill(line, Corner::Capsule, tone(0.08 + 0.30 * hover));
                    ui.focus_ring(id, line, 5.);
                    if let Some(n) = ui.access(id, rust_glass::accessibility::Role::Slider, edge) {
                        n.label(tr("Side panel width")).numeric(col.into(), min_col.into(), max_col.into(), None);
                    }
                    ui.ctx.focusable(id);
                }
                let z = col.min(h - DECK - 24.).max(80.);
                let top = ((h - z - 24. - DECK) * 0.5).max(0.);
                let art_x = (col - z) * 0.5;
                let deck_w = col.min(z.max(420.));
                let deck_x = (col - deck_w) * 0.5;
                self.stage_art(ui, sub(b, art_x, top, z, z));
                self.deck(ui, sub(b, deck_x, top + z + 8., deck_w, DECK));
                if let Some(t) = &playing {
                    let lyrics_w = (w - col - gap).max(1.);
                    self.verse(ui, sub(b, col + gap, 0., lyrics_w, h), t, self.audio.position_ms, w >= 760.)
                }
            } else if w < 560. {
                let z = w.min(h - DECK - 24.).max(80.);
                let top = ((h - z - 24. - DECK) * 0.5).max(0.);
                self.stage_art(ui, sub(b, (w - z) * 0.5, top, z, z));
                self.deck(ui, sub(b, 0., top + z + 8., w, DECK));
            } else if let Some(scene) = scene {
                // The cover stands out of the card, like the portrait on the site.
                let pad = 36.;
                let z = (w * 0.34).min(h * 0.62).min(if self.v.fullscreen { 520. } else { 420. });
                let deck = (w - z - gap - 2. * pad).min(440.);
                let size = vec2(z + gap + deck + 2. * pad, DECK + 2. * pad);
                let over = (z + pad - size.y).max(0.);
                let card = sub(b, (w - size.x) * 0.5, (h - size.y + over) * 0.5, size.x, size.y);
                let screen = ui.ctx.screen;
                portfolio::card(&mut ui.painter(), scene, screen, card);
                let y = if z > DECK { size.y - pad - z } else { (size.y - z) * 0.5 };
                self.stage_art(ui, sub(card, pad, y, z, z));
                self.deck(ui, sub(card, pad + z + gap, pad - 6., deck, DECK))
            } else {
                let max_z = if self.v.fullscreen { 720. } else { 640. };
                let z = (w * 0.48).min(h - 24.).min(max_z);
                let deck = (w - z - gap).min(440.);
                let x = (w - z - gap - deck) * 0.5;
                self.stage_art(ui, sub(b, x, (h - z) * 0.5, z, z));
                // Most titles take one of the two lines, so the middle of the deck lies lower.
                self.deck(ui, sub(b, x + z + gap, (h - DECK) * 0.5 - 16., deck, DECK))
            }
        });
        if self.v.stage.eq_open && self.v.expanded && t > 0.5 {
            self.stage_eq_popup(ctx);
        }
    }

    /// Compact Equalizer + live spectrum popover anchored above the stage EQ button.
    fn stage_eq_popup(&mut self, ctx: &mut Context) {
        let anchor = self.v.stage.eq_btn;
        let popup_rect = stage_eq_popup_rect(ctx.screen, anchor);
        let had_popup = ctx.any_popup_open();
        Panel::new("stage-eq-popup", popup_rect)
            .order(Order::Popup)
            .padding(14.)
            .corner(20.)
            .show(ctx, |ui| {
                self.stage_equalizer(ui);
            });
        let has_popup = ctx.any_popup_open();
        if !had_popup
            && !has_popup
            && ctx.input.pressed
            && ctx.input.pointer.is_some_and(|p| !popup_rect.contains(p) && !anchor.contains(p))
        {
            self.v.stage.eq_open = false;
            ctx.set_focus(None);
            ctx.request_repaint();
        }
    }
    /// The Canvas of the current track when it has one and it is wanted, otherwise its cover.
    pub fn now_art(&mut self, ui: &mut Ui, a: Rect) {
        let video = self.extra.canvas && !self.movie.frames.is_empty() && self.audio.now_playing.as_ref().is_some_and(|t| t.uri == self.movie.uri);
        if video {
            let clip = Rect::from_center_size(a.center(), vec2(a.height() * worker::VW as f32 / worker::VH as f32, a.height()));
            ui.painter().shadow(clip, 30., 25., Color::black(0.48));
            self.movie.draw(ui, clip, self.audio.is_playing())
        } else {
            self.now_cover(ui, a)
        }
    }
    /// A press plays or pauses, except on the download and enlarge buttons.
    fn stage_art(&mut self, ui: &mut Ui, a: Rect) {
        self.now_art(ui, a);
        let song_art = self
            .audio
            .now_playing
            .as_ref()
            .filter(|t| t.narration.is_none() && !t.art.sources.is_empty())
            .filter(|t| !(self.extra.canvas && !self.movie.frames.is_empty() && t.uri == self.movie.uri))
            .map(|t| t.art.clone());
        let side = ((a.width() - 26.) * 0.5).min(36.);
        let zoom_rect = sub(a, a.width() - side - 10., 10., side, side);
        let download_rect = zoom_rect.translate(vec2(-side - 6., 0.));
        let over_button = song_art.is_some() && ui.ctx.input.pointer.is_some_and(|p| zoom_rect.contains(p) || download_rect.contains(p));
        let r = hit(ui, "art", a, if self.audio.is_playing() { tr("Pause") } else { tr("Play") }).0;
        if let Some(art) = song_art {
            let focused = [r.id, ui.make_id("download-artwork"), ui.make_id("stage-enlarge-artwork")]
                .into_iter().any(|id| ui.ctx.shows_focus(id));
            let show = if focused { 1. } else {
                ui.ctx.animate_bool(ui.make_id("stage-art-zoom-vis"), r.hovered || over_button, Tuning::SNAP).clamp(0., 1.)
            };
            if show > 0.01 {
                let prev = ui.opacity;
                ui.opacity = prev * show;
                for button in [download_rect, zoom_rect] {
                    ui.painter().fill(button, Corner::Capsule, Color::black(0.64));
                    ui.painter().stroke(button, Corner::Capsule, 1., Color::white(0.18));
                }
                self.download_artwork_button(ui, download_rect, &art);
                if icon(ui, "stage-enlarge-artwork", zoom_rect, Icon::ArrowsOut, tr("Enlarge artwork"), false) {
                    self.open_artwork_preview(ui.ctx, a, &art, false, false);
                }
                ui.opacity = prev;
            }
        }
        if r.clicked() && (!over_button || ui.ctx.shows_focus(r.id)) {
            self.toggle()
        } else if r.secondary_clicked {
            self.song_menu(ui.ctx)
        }
    }
    /// Title, artists, seek line, transport and tools, `DECK` high.
    fn deck(&mut self, ui: &mut Ui, a: Rect) {
        let w = a.width();
        let song = self.audio.now_playing.clone();
        let name = song.as_ref().map_or(tr("Nothing playing"), |t| {
            if t.title.is_empty() {
                tr("Untitled")
            } else {
                item_title(&t.uri, &t.title)
            }
        });
        let l = clamp(ui, name, if w < 360. { 22. } else { 28. }, Weight::Bold, w - 48., 2);
        // The title grows upwards, so everything under it stays put.
        let title_pos = vec2(a.left(), (a.top() + 72. - l.size.y).round());
        let title_rect = rect(title_pos.x, title_pos.y, l.size.x.min(w - 48.), l.size.y);
        if let Some(t) = &song {
            let (r, h) = hit(ui, "stage-title", title_rect, name);
            ui.painter().text(title_pos, &l, text_color().lerp(accent_color(), h));
            if r.clicked() {
                self.open_song_release(t);
            }
        } else {
            ui.painter().text(title_pos, &l, text_color());
        }
        let low = sub(a, 0., 76., w, 24.);
        if let Some(t) = &song {
            let about = sub(a, 0., 0., w, 100.);
            self.v.right_targets.push((about, Menu::track(t.clone(), None)));
            let low = if t.explicit {
                let e = explicit_badge(ui, sub(low, 0., 0., 14., low.height()));
                sub(low, e, 0., (low.width() - e).max(0.), low.height())
            } else {
                low
            };
            let menu = self.artist_line(ui, ui.make_id("stage-by"), low, t, 16.);
            if !menu
                && ui.ctx.input.secondary_clicked
                && ui.ctx.input.pointer.is_some_and(|p| about.contains(p))
                && !self.updater.visible()
                && self.v.artist_modal.is_none()
                && self.v.credits.is_none()
                && !self.dj.open
                && self.v.menu.is_none()
            {
                self.song_menu(ui.ctx)
            }
            self.heart(ui, "stage-like", sub(a, w - 38., 36., 38., 38.), t, 1.)
        } else {
            text(ui, low, tr("Press play for Liked Songs"), 16., Weight::Regular, MUTED)
        }
        if song.as_ref().is_some_and(|t| t.narration.is_some()) {
            self.v.seek = None;
        } else {
            self.progress(ui, sub(a, -4., 112., w + 8., 32.));
        }
        self.transport(ui, vec2(a.center().x, a.top() + 176.), if w < 300. { 0.9 } else { 1.1 });
        let y = 220.;
        let step = if w < 300. { 32. } else { 36. };
        let vol_w = (w - step * 4. - 16.).clamp(64., 170.);
        self.volume(ui, sub(a, -6., y + 1., vol_w, 34.));
        let eq_btn = sub(a, w - step * 4., y, step, 36.);
        self.v.stage.eq_btn = eq_btn;
        if icon(
            ui,
            "stage-eq",
            eq_btn,
            Icon::Sliders,
            tr("Equalizer"),
            self.v.stage.eq_open || self.extra.eq_enabled,
        ) {
            self.v.stage.eq_open ^= true;
            ui.ctx.request_repaint();
        }
        let words = self.v.stage.mode == 1;
        if icon(ui, "stage-words", sub(a, w - step * 3., y, step, 36.), Icon::Lyrics, tr("Lyrics"), words) {
            self.show_mode(if words { 0 } else { 1 })
        }
        if icon(ui, "stage-next", sub(a, w - step * 2., y, step, 36.), Icon::MusicQueue, tr("Queue"), self.v.pane == Pane::Queue) {
            self.flip(Pane::Queue)
        }
        self.more_button(ui, sub(a, w - step, y, step, 36.))
    }
    /// Everything about the current song: its cover, the people behind it, what comes next.
    pub fn details(&mut self, ui: &mut Ui) {
        let Some(song) = self.audio.now_playing.clone() else {
            state(ui, Icon::Music, tr("Nothing playing"), tr("Details appear when a song plays"), None);
            return;
        };
        let lead = song.artists.iter().find(|a| a.uri.starts_with("spotify:artist:")).map(|a| Route::item(&a.uri));
        if let Some(r) = &lead {
            self.ensure(r)
        }
        ScrollArea::new().id("about").fade(8., 22.).show(ui, |ui| {
            ui.spacing = 0.;
            let w = ui.available_width();
            let a = row(ui, w);
            self.now_art(ui, a);
            let can_zoom = song.narration.is_none()
                && !song.art.sources.is_empty()
                && !(self.extra.canvas && !self.movie.frames.is_empty() && song.uri == self.movie.uri);
            let zoom_rect = sub(a, (a.width() - 42.).max(4.), 8., 34., 34.);
            let over_zoom = can_zoom && ui.ctx.input.pointer.is_some_and(|p| zoom_rect.contains(p));
            let cover_tip = song
                .album
                .as_ref()
                .filter(|al| al.uri.starts_with("spotify:album:"))
                .map_or_else(|| tr("Expand player"), |_| tr("Go to album"));
            let r = hit(ui, "show", a, cover_tip).0;
            let mut zoomed = false;
            if can_zoom {
                let show = ui
                    .ctx
                    .animate_bool(ui.make_id("details-art-zoom-vis"), r.hovered || over_zoom, Tuning::SNAP)
                    .clamp(0., 1.);
                if show > 0.01 {
                    let prev = ui.opacity;
                    ui.opacity = prev * show;
                    ui.painter().fill(zoom_rect, Corner::Capsule, Color::black(0.64));
                    ui.painter().stroke(zoom_rect, Corner::Capsule, 1., Color::white(0.18));
                    if icon(ui, "details-enlarge-artwork", zoom_rect, Icon::ArrowsOut, tr("Enlarge artwork"), false) {
                        self.open_artwork_preview(ui.ctx, a, &song.art, false, false);
                        zoomed = true;
                    }
                    ui.opacity = prev;
                }
            }
            if !zoomed && !over_zoom && r.clicked() && !self.open_song_album(&song) {
                self.expand_player()
            }
            ui.space(16.);
            let title = if song.title.is_empty() { tr("Untitled") } else { item_title(&song.uri, &song.title) };
            let l = clamp(ui, title, 20., Weight::Bold, w - 40., 2);
            let a = row(ui, l.size.y);
            let title_rect = rect(a.left(), a.top(), l.size.x.min(w - 40.), a.height());
            let (title_r, title_h) = hit(ui, "glass-detail-title", title_rect, title);
            ui.painter().text(a.min, &l, text_color().lerp(accent_color(), title_h));
            if title_r.clicked() {
                self.open_song_release(&song);
            }
            self.heart(ui, "like", sub(a, w - 34., a.height() * 0.5 - 17., 34., 34.), &song, 1.);
            let a = row(ui, 24.);
            let a = if song.explicit {
                let e = explicit_badge(ui, sub(a, 0., 0., 14., a.height()));
                sub(a, e, 0., (a.width() - e).max(0.), a.height())
            } else {
                a
            };
            self.artist_line(ui, ui.make_id("by"), a, &song, 14.);
            if let Some(Page::Artist(p)) = lead.and_then(|r| self.pages.get(&r).cloned()).as_deref() {
                self.about(ui, p)
            }
            if song.artists.len() > 1 || song.uri.starts_with("spotify:track:") {
                ui.space(24.);
                self.people(ui, &song)
            }
            if let Some(item) = self.audio.upcoming.first().cloned() {
                ui.space(24.);
                section_title(ui, tr("Next"));
                ui.space(4.);
                let b = row(ui, 56.);
                let (r, h) = hit(ui, "next", b, &item.track.title);
                ui.painter().fill(b, 12., tone(0.08 * h));
                self.cover(ui, sub(b, 4., 4., 48., 48.), &item.track.art, false, Icon::Music);
                text(ui, sub(b, 64., 7., w - 72., 22.), &item.track.title, 14., Weight::Semibold, WHITE);
                let artist_x = if item.track.explicit {
                    64. + explicit_badge(ui, sub(b, 64., 29., 14., 18.))
                } else {
                    64.
                };
                text(ui, sub(b, artist_x, 29., (w - artist_x - 8.).max(10.), 18.), i18n::label(&item.track.artist_names), 13.5, Weight::Regular, MUTED);
                if r.clicked() {
                    self.play_next_up(ui.ctx, 0)
                }
            }
            ui.space(12.)
        })
    }
    fn about(&mut self, ui: &mut Ui, p: &ArtistPage) {
        ui.space(24.);
        section_title(ui, tr("About the artist"));
        ui.space(8.);
        let w = ui.available_width();
        let b = row(ui, 56.);
        let pic = sub(b, 0., 0., 56., 56.);
        self.cover(ui, pic, &p.art, true, Icon::User);
        let on = self.saved(&p.uri);
        let label = if on { tr("Following") } else { tr("Follow") };
        let follow = ui.ctx.measure(label, 13., Weight::Semibold).x + 26.;
        let name = sub(b, 68., 5., w - 76. - follow, 22.);
        let (open, menu) = link_text_ex(ui, "artist", name, &p.name, 16., Weight::Semibold, WHITE);
        if open {
            self.v.expanded = false;
            self.open(ui.ctx, &p.uri)
        } else if menu {
            self.popup(ui.ctx, Menu::artist(ArtistRef { uri: p.uri.clone(), name: p.name.clone() }))
        }
        let listeners = tf("{count} monthly listeners", &[("count", &format_count(p.monthly_listeners))]);
        text(ui, sub(b, 68., 33., w - 68., 18.), &listeners, 12.5, Weight::Regular, MUTED);
        if chip(ui, "follow", sub(b, w - follow, 1., follow, 30.), label, 13., false) {
            let item = LibraryItem { name: p.name.clone(), uri: p.uri.clone(), kind: LibraryKind::Artist, art: p.art.clone(), ..Default::default() };
            self.change(ui.ctx, Change::Save(item, !on))
        }
        let bio = strip_html(&p.bio);
        if !bio.is_empty() {
            ui.space(10.);
            let l = clamp(ui, &bio, 13.5, Weight::Regular, w, 4);
            let a = row(ui, l.size.y);
            ui.painter().text(a.min, &l, muted_color())
        }
        let a = row(ui, 26.);
        if link_text_ex(ui, "read", a, tr("Read more"), 13., Weight::Semibold, WHITE).0 {
            self.open_artist_modal(&p.uri, ui.ctx.time)
        }
    }
    pub fn people(&mut self, ui: &mut Ui, song: &Track) {
        let a = row(ui, 32.);
        text(ui, a, tr("Credits"), if css::spotify() { 16. } else { section_size() }, Weight::Bold, WHITE);
        for (n, a) in song.artists.iter().enumerate() {
            let b = row(ui, 44.);
            let name = sub(b, 0., 4., b.width(), 20.);
            if a.uri.is_empty() {
                text(ui, name, &a.name, 14., Weight::Semibold, WHITE)
            } else {
                let (open, menu) = link_text_ex(ui, ("credit", n), name, &a.name, 14., Weight::Semibold, WHITE);
                if open {
                    self.v.expanded = false;
                    self.open(ui.ctx, &a.uri)
                } else if menu {
                    self.popup(ui.ctx, Menu::artist(a.clone()))
                }
            }
            text(ui, sub(b, 0., 24., b.width(), 18.), if n == 0 { tr("Main artist") } else { tr("Featured artist") }, 12.5, Weight::Regular, MUTED)
        }
        if song.uri.starts_with("spotify:track:") {
            let a = row(ui, 26.);
            if link_text_ex(ui, "all-credits", a, tr("All credits"), 13., Weight::Semibold, WHITE).0 {
                self.open_credits(ui.ctx, song.clone())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dlna_tv_and_return_to_pc_do_not_require_a_spotify_device_list() {
        use mystify_core::cast::Speaker;
        let mut casting = casting::Casting::default();
        casting.speakers.push(Speaker::new("Kitchen", "Nest Audio", "199172", [192, 168, 1, 2].into(), 8009).unwrap());
        assert!(pane_devices(&casting, None, "pc").is_empty());
        let tv = upnp_cast::test_tv();
        casting.upnp.devices.push(tv.clone());
        let rows = pane_devices(&casting, None, "pc");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, connect::DeviceKind::Tv);
        assert!(rows[0].id.starts_with("upnp:") && rows[0].can_play && rows[0].can_transfer);
        assert_eq!(pane_devices(&casting, Some(&connect::ClusterView::default()), "pc").len(), 2);

        casting.upnp.active = Some(upnp_cast::ActiveUpnp::new(tv, 1.).0);
        let mut stale = connect::ClusterView::default();
        stale.devices.push(connect::DeviceView { id: "pc".into(), is_offline: true, ..Default::default() });
        for cluster in [None, Some(&stale)] {
            let rows = pane_devices(&casting, cluster, "pc");
            let mut local = rows.iter().filter(|d| d.id == "pc");
            let pc = local.next().unwrap();
            assert!(pc.is_self && pc.can_play && pc.can_transfer && !pc.is_offline);
            assert!(local.next().is_none());
        }
    }

    #[test]
    fn stage_split_allows_larger_cover_and_smaller_lyrics() {
        let (default_col, min_col, max_col) = stage_column_width(1800., 48., 0.);
        assert_eq!(default_col, 420.);
        assert_eq!(min_col, 256.);
        assert_eq!(max_col, 1800. - 48. - 280.);

        let (wider_col, _, _) = stage_column_width(1800., 48., 0.55);
        assert!((wider_col - 990.).abs() < 0.01);
        assert!(wider_col > default_col);

        let (clamped_max, _, _) = stage_column_width(1800., 48., 0.99);
        assert_eq!(clamped_max, max_col);

        let (clamped_min, _, _) = stage_column_width(1800., 48., 0.05);
        assert_eq!(clamped_min, min_col);
    }

    #[test]
    fn stage_eq_popup_stays_inside_screen_bounds() {
        let screen = rect(0., 0., 1280., 720.);
        let anchor = rect(900., 620., 36., 36.);
        let pop = stage_eq_popup_rect(screen, anchor);
        assert!(pop.left() >= 12. && pop.right() <= screen.right() - 12.);
        assert!(pop.top() >= 12. && pop.bottom() <= anchor.top());

        // Tight corner anchor still stays clamped inside viewport margins.
        let corner_pop = stage_eq_popup_rect(rect(0., 0., 760., 540.), rect(720., 500., 36., 36.));
        assert!(corner_pop.left() >= 12. && corner_pop.right() <= 748.);
        assert!(corner_pop.top() >= 12. && corner_pop.bottom() <= 528.);
    }
}

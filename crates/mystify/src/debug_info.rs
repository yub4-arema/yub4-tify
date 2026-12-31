//! What a bug report needs to know about the build, hardware, live GPU/FPS profile, and session.
//!
//! The text ends up in public issues, so every field is listed here by hand: no account, paths,
//! host, device or song names, and no raw error texts.
use crate::{model::*, updater::CURRENT_VERSION, Desk};
use mystify_player::PlayerState;
use rust_glass::{
    prelude::*,
    winit::{
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::Window,
    },
};

/// Rolling 10-second summary of actual GPU/UI frame activity.
#[derive(Clone, Debug, Default)]
struct WindowSummary {
    secs: f64,
    presented: u64,
    skipped: u64,
    full_redraws: u64,
    partial_redraws: u64,
    upload_frames: u64,
    anim_frames: u64,
    desktop_uploads: u64,
    gpu_avg_ms: Option<f32>,
    gpu_max_ms: Option<f32>,
    ui_avg_ms: f32,
    ui_max_ms: f32,
    enc_avg_ms: f32,
    enc_max_ms: f32,
    max_passes: u32,
    max_glasses: u32,
    avg_redrawn_kpx: f64,
    avg_captured_kpx: f64,
}

impl WindowSummary {
    fn fps(&self) -> f64 {
        if self.secs > 0.05 {
            self.presented as f64 / self.secs
        } else {
            0.0
        }
    }

    fn format_short(&self) -> String {
        let gpu = match (self.gpu_avg_ms, self.gpu_max_ms) {
            (Some(a), Some(m)) => format!("avg {a:.1} ms / max {m:.1} ms"),
            _ => "unknown".into(),
        };
        format!(
            "{:.1} rendered fps ({} presented, {} skipped in {:.1}s) | redraws: {} full, {} partial | uploads={}, desktop_caps={}, anim={} | UI avg {:.1}/max {:.1} ms | enc avg {:.1}/max {:.1} ms | GPU {gpu} | max passes={}, glasses={}, avg redrawn {:.1} kpx, avg captured {:.1} kpx",
            self.fps(),
            self.presented,
            self.skipped,
            self.secs,
            self.full_redraws,
            self.partial_redraws,
            self.upload_frames,
            self.desktop_uploads,
            self.anim_frames,
            self.ui_avg_ms,
            self.ui_max_ms,
            self.enc_avg_ms,
            self.enc_max_ms,
            self.max_passes,
            self.max_glasses,
            self.avg_redrawn_kpx,
            self.avg_captured_kpx,
        )
    }
}

/// Snapshot of user-facing settings and runtime state used to log state transitions cleanly.
#[derive(Clone, Debug, PartialEq)]
struct LoggedState {
    focused: bool,
    window_desc: String,
    pane: Pane,
    lyrics_open: bool,
    expanded: bool,
    graphics: Graphics,
    effective_quality: Quality,
    fps_limit: FpsLimit,
    eco: bool,
    reduce: bool,
    skin: Skin,
    theme: String,
    desktop_on: bool,
    desktop_blur: u8,
    desktop_dim: u8,
    moving_bg: bool,
    canvas: bool,
    eq_enabled: bool,
    pitch_tenths: i16,
    playback: &'static str,
    track_key: String,
    remote: bool,
    connect_ready: bool,
}

/// Continuous frame profiler & state-transition tracker kept on `View`.
#[derive(Default)]
pub struct Telemetry {
    win_start: f64,
    last_seen_presented: u64,
    last_seen_skipped: u64,
    last_seen_desktop_uploads: u64,
    win_presented: u64,
    win_skipped: u64,
    win_full_redraws: u64,
    win_partial_redraws: u64,
    win_upload_frames: u64,
    win_anim_frames: u64,
    win_desktop_uploads: u64,
    win_gpu_sum: f64,
    win_gpu_n: u64,
    win_gpu_max: f32,
    win_ui_sum: f64,
    win_ui_n: u64,
    win_ui_max: f32,
    win_enc_sum: f64,
    win_enc_n: u64,
    win_enc_max: f32,
    win_max_passes: u32,
    win_max_glasses: u32,
    win_redrawn_sum: f64,
    win_captured_sum: f64,
    last_window: Option<WindowSummary>,
    last_periodic_log: f64,
    total_full_redraws: u64,
    total_partial_redraws: u64,
    total_upload_frames: u64,
    total_gpu_spikes: u64,
    total_ui_spikes: u64,
    total_enc_spikes: u64,
    state: Option<LoggedState>,
}

impl Telemetry {
    fn snapshot_current_window(&self, now: f64) -> WindowSummary {
        let secs = (now - self.win_start).max(0.0);
        let ui_avg = if self.win_ui_n > 0 {
            (self.win_ui_sum / self.win_ui_n as f64) as f32
        } else {
            0.0
        };
        let enc_avg = if self.win_enc_n > 0 {
            (self.win_enc_sum / self.win_enc_n as f64) as f32
        } else {
            0.0
        };
        let (gpu_avg, gpu_max) = if self.win_gpu_n > 0 {
            (
                Some((self.win_gpu_sum / self.win_gpu_n as f64) as f32),
                Some(self.win_gpu_max),
            )
        } else {
            (None, None)
        };
        let denom = self.win_presented.max(1) as f64;
        WindowSummary {
            secs,
            presented: self.win_presented,
            skipped: self.win_skipped,
            full_redraws: self.win_full_redraws,
            partial_redraws: self.win_partial_redraws,
            upload_frames: self.win_upload_frames,
            anim_frames: self.win_anim_frames,
            desktop_uploads: self.win_desktop_uploads,
            gpu_avg_ms: gpu_avg,
            gpu_max_ms: gpu_max,
            ui_avg_ms: ui_avg,
            ui_max_ms: self.win_ui_max,
            enc_avg_ms: enc_avg,
            enc_max_ms: self.win_enc_max,
            max_passes: self.win_max_passes,
            max_glasses: self.win_max_glasses,
            avg_redrawn_kpx: self.win_redrawn_sum / denom / 1000.0,
            avg_captured_kpx: self.win_captured_sum / denom / 1000.0,
        }
    }

    fn reset_window(&mut self, now: f64) {
        self.win_start = now;
        self.win_presented = 0;
        self.win_skipped = 0;
        self.win_full_redraws = 0;
        self.win_partial_redraws = 0;
        self.win_upload_frames = 0;
        self.win_anim_frames = 0;
        self.win_desktop_uploads = 0;
        self.win_gpu_sum = 0.0;
        self.win_gpu_n = 0;
        self.win_gpu_max = 0.0;
        self.win_ui_sum = 0.0;
        self.win_ui_n = 0;
        self.win_ui_max = 0.0;
        self.win_enc_sum = 0.0;
        self.win_enc_n = 0;
        self.win_enc_max = 0.0;
        self.win_max_passes = 0;
        self.win_max_glasses = 0;
        self.win_redrawn_sum = 0.0;
        self.win_captured_sum = 0.0;
    }

    fn active_summary(&self, now: f64) -> WindowSummary {
        let cur = self.snapshot_current_window(now);
        if cur.secs >= 2.0 || self.last_window.is_none() {
            cur
        } else {
            self.last_window.clone().unwrap_or(cur)
        }
    }
}

/// What each system has its own way to tell. `None` could not be read.
struct System {
    os: Option<String>,
    cpu: Option<String>,
    /// Memory in bytes: of the machine, free for new programs, and taken by Mystify.
    ram: Option<u64>,
    ram_available: Option<u64>,
    ram_used: Option<u64>,
    processes: Option<usize>,
}

/// `main (955ec14) 0.1.7 x86_64`
pub fn build() -> String {
    format!("{} {CURRENT_VERSION} {}", env!("MYSTIFY_BUILD"), std::env::consts::ARCH).trim_start().into()
}

fn known(fact: Option<impl ToString>) -> String {
    fact.map(|f| f.to_string()).filter(|f| !f.is_empty()).unwrap_or_else(|| "unknown".into())
}

fn visual_effects(extra: &Extras) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !extra.plain {
        parts.push("blurred artwork".into());
    }
    if extra.moving_background {
        parts.push("moving background".into());
    }
    if extra.desktop.on {
        parts.push(format!("desktop glass (blur {}, dim {}%)", extra.desktop.blur, extra.desktop.dim));
    }
    if extra.canvas {
        parts.push("canvas".into());
    }
    if extra.dynamic_accent {
        parts.push("dynamic accent".into());
    }
    if extra.custom_css {
        parts.push("custom CSS".into());
    }
    if extra.custom_background.is_some() {
        parts.push("custom background".into());
    }
    if extra.stage_visualizer {
        parts.push("stage visualizer".into());
    }
    if !extra.eq_no_spectrum {
        parts.push("EQ spectrum".into());
    }
    if let Some(blur) = extra.glass_blur {
        parts.push(format!("glass blur {blur:.0}"));
    }
    if let Some(opacity) = extra.glass_opacity {
        parts.push(format!("glass opacity {:.0}%", opacity * 100.0));
    }
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join(", ")
    }
}

fn active_redraw_drivers(
    ctx: &Context,
    extra: &Extras,
    audio: &PlayerState,
    pane: Pane,
    lyrics_open: bool,
    expanded: bool,
) -> String {
    let playing = audio.playing && !audio.paused;
    let mut drivers = Vec::new();
    if extra.desktop.on {
        drivers.push("desktop_glass");
    }
    if extra.moving_background && playing && ctx.input.focused {
        drivers.push("moving_bg");
    }
    if (pane == Pane::Lyrics || lyrics_open || expanded) && playing {
        drivers.push("lyrics_visible");
    }
    if !extra.eq_no_spectrum && playing && ctx.input.focused {
        drivers.push("eq_spectrum");
    }
    if extra.canvas && playing && ctx.input.focused && (pane == Pane::Details || expanded) {
        drivers.push("canvas");
    }
    if extra.stage_visualizer && playing && expanded && ctx.input.focused {
        drivers.push("stage_visualizer");
    }
    if ctx.wants_repaint() {
        drivers.push("ui_animating");
    }
    if drivers.is_empty() {
        "none (idle)".into()
    } else {
        drivers.join(", ")
    }
}

fn playback_state(audio: &PlayerState) -> &'static str {
    if audio.audio_loading {
        "loading"
    } else if audio.playing && !audio.paused {
        "playing"
    } else if audio.paused {
        "paused"
    } else {
        "idle"
    }
}

fn window_desc(window: Option<&Window>) -> String {
    known(window.map(|w| {
        let state = if w.fullscreen().is_some() {
            "full screen"
        } else if w.is_maximized() {
            "maximized"
        } else {
            "windowed"
        };
        format!("{}x{}, {state}", w.inner_size().width, w.inner_size().height)
    }))
}

fn theme_label(extra: &Extras) -> String {
    if extra.theme.is_empty() {
        "default".into()
    } else if crate::themes::find(&extra.theme).is_some() {
        extra.theme.clone()
    } else {
        "custom".into()
    }
}

fn track_source_label(uri: &str) -> &'static str {
    if uri.is_empty() {
        "none"
    } else if crate::local_files::is_local_uri(uri) {
        "local"
    } else if uri.starts_with("spotify:episode:") {
        "episode"
    } else {
        "spotify"
    }
}

fn core_text(
    ctx: &Context,
    window: Option<&Window>,
    frame: &FrameInfo,
    extra: &Extras,
    audio: &PlayerState,
    include_tail_logs: bool,
) -> String {
    let s = system();
    let gib = |bytes: Option<u64>| known(bytes.map(|b| format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64)));
    let ms = |t: f32| format!("{t:.1} ms");
    let mut out = format!("**yub4-tify** {}\n\n", build());
    let mut line = |name: &str, value: String| out += &format!("- {name}: {value}\n");
    line("OS", known(s.os));
    if cfg!(target_os = "linux") {
        // The window knows better than XDG_SESSION_TYPE, which says Wayland for XWayland too.
        let session = match window.and_then(|w| w.window_handle().ok()).map(|h| h.as_raw()) {
            Some(RawWindowHandle::Wayland(_)) => Some("Wayland"),
            Some(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) => Some("X11"),
            _ => None,
        };
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok().map(|d| d.chars().filter(|c| !c.is_control()).take(40).collect::<String>());
        line("Session", format!("{}, desktop {}", known(session), known(desktop)));
    }
    line("CPU", format!("{}, {} threads", known(s.cpu), known(std::thread::available_parallelism().ok())));
    let used = known(s.ram_used.map(|b| format!("{} MiB", b >> 20)));
    line("RAM", format!("{} total, {} available, {used} used by yub4-tify", gib(s.ram), gib(s.ram_available)));
    line("Processes", known(s.processes));
    let gpu = if ctx.software_renderer() {
        format!("{} (software renderer)", known(Some(&ctx.graphics)))
    } else {
        known(Some(&ctx.graphics))
    };
    line("GPU", gpu);
    let monitor = window.and_then(|w| w.current_monitor()).map(|m| {
        let hz = m.refresh_rate_millihertz().map(|r| format!("{:.2} Hz", r as f64 / 1000.));
        format!("{}x{}, {}", m.size().width, m.size().height, known(hz))
    });
    line("Screen", format!("{}, system scale {}", known(monitor), known(window.map(|w| format!("{:.0}%", w.scale_factor() * 100.)))));
    let focus = if ctx.input.focused { "focused" } else { "unfocused" };
    line("Window", format!("{}, {focus}", window_desc(window)));
    let mut preset = format!("{:?}, effective {:?}", extra.graphics, frame.gpu.quality);
    if extra.eco {
        preset.push_str(", eco");
    }
    if extra.reduce {
        preset.push_str(", reduce motion");
    }
    line("Graphics preset", preset);
    line("App zoom", format!("{:.0}%, {:.2} pixels per point in effect", extra.percent() as f32, ctx.pixels_per_point));
    line("Last frame", format!("UI {}, encode {}, GPU {}", ms(frame.last.ui_ms), ms(frame.last.encode_ms), known(frame.last.gpu_ms.map(ms))));
    line(
        "Peak frame (2s)",
        format!(
            "UI {}, encode {}, GPU {}, smoothed GPU {}",
            ms(frame.peak.ui_ms),
            ms(frame.peak.encode_ms),
            known(frame.peak.gpu_ms.map(ms)),
            known(frame.gpu.gpu_ms.map(ms)),
        ),
    );
    line(
        "Render stats",
        format!(
            "{} passes, {} shapes, {} glasses, redrawn {:.1} kpx, captured {:.1} kpx (presented={}, skipped={})",
            frame.gpu.passes,
            frame.gpu.shapes,
            frame.gpu.glasses,
            frame.gpu.redrawn_px as f64 / 1000.0,
            frame.gpu.captured_px as f64 / 1000.0,
            frame.frames_presented,
            frame.frames_skipped,
        ),
    );
    line("Visual effects", visual_effects(extra));
    let limit = if extra.eco { "Energy saver".into() } else { format!("{:?}", extra.frame_limit()) };
    let rate = (frame.interval_ms > 0.).then(|| format!("{:.0} fps", 1000. / frame.interval_ms));
    line("Frame rate", format!("{} in motion, limit {limit}", known(rate)));
    let backend = if audio.audio_backend.is_empty() { "nothing played yet" } else { audio.audio_backend };
    let device = if extra.output.is_some() { "chosen" } else { "default" };
    let mut audio_line = format!(
        "{backend}, {device} device, quality {}, state {}",
        extra.audio_quality.label(),
        playback_state(audio),
    );
    if !audio.format_label.is_empty() {
        audio_line.push_str(&format!(", format {}", audio.format_label));
    }
    if audio.sample_rate > 0 {
        audio_line.push_str(&format!(" ({} Hz)", audio.sample_rate));
    }
    audio_line.push_str(&format!(
        ", shuffle {}, repeat {:?}, EQ {}, pitch {:+.1} st, crossfade {}, normalize {}",
        if audio.shuffle { "on" } else { "off" },
        audio.repeat,
        if extra.eq_enabled { "on" } else { "off" },
        extra.pitch_semitones,
        if extra.crossfade { "on" } else { "off" },
        if !extra.no_normalize { "on" } else { "off" },
    ));
    line("Audio", audio_line);
    let skin = match extra.skin.unwrap_or_default() {
        Skin::Glass => "Liquid Glass",
        Skin::Spotify => "yub4-tify",
    };
    line("Interface", format!("{skin}, theme {}", theme_label(extra)));
    line("Extensions", format!("{} enabled", extra.extensions.len()));
    let minutes = ctx.time as u64 / 60;
    line("Uptime", format!("{} h {} min", minutes / 60, minutes % 60));
    line("Playback errors", format!("{} since the start, now {}", audio.error_serial, audio.error.as_deref().map_or("none", friendly)));
    if include_tail_logs {
        let recent = crate::crash::recent_errors(8);
        if !recent.is_empty() {
            line("Recent errors", recent.join(" ; "));
        }
    }
    if let Some(crash) = crate::crash::last_crash_summary() {
        line("Last crash", crash);
    }
    out
}

/// Everything a bug report needs, as a Markdown list. Reads the system, so call it on a click only.
#[cfg(test)]
pub fn text(ctx: &Context, window: Option<&Window>, frame: &FrameInfo, extra: &Extras, audio: &PlayerState) -> String {
    core_text(ctx, window, frame, extra, audio, true)
}

impl Desk {
    /// Fast, privacy-safe summary of live UI and session state (no OS calls, no URIs/titles).
    fn session_summary(&self, ctx: &Context) -> String {
        let target = if self.remote_target().is_some() { "remote Connect" } else { "local" };
        let focus = if ctx.input.focused { "focused" } else { "unfocused" };
        let mut flags = Vec::new();
        if self.v.lyrics_open { flags.push("lyrics_open"); }
        if self.v.expanded { flags.push("expanded"); }
        if self.v.fullscreen { flags.push("fullscreen"); }
        if self.v.offline { flags.push("offline"); }
        let flags_text = if flags.is_empty() { "none".into() } else { flags.join(",") };
        format!(
            "route={}, pane={:?}, focus={focus}, target={target}, shuffle_mode={:?}, flags=[{flags_text}], pages={}, loading={}, page_errors={}, upcoming={}",
            self.route.kind_label(),
            self.v.pane,
            self.shuffle_mode(),
            self.pages.len(),
            self.loading.len(),
            self.errors.len(),
            self.audio.upcoming.len(),
        )
    }

    fn cache_summary(&self) -> String {
        let used = known(self.v.cache_bytes.map(|b| format!("{} MiB", b >> 20)));
        format!("{used} / {} MiB limit", self.prefs.audio_cache_limit_mb)
    }

    fn performance_profile_lines(&self, ctx: &Context, frame: &FrameInfo) -> Vec<String> {
        let win = self.v.telemetry.active_summary(ctx.time);
        let drivers = active_redraw_drivers(
            ctx,
            &self.extra,
            &self.local,
            self.v.pane,
            self.v.lyrics_open,
            self.v.expanded,
        );
        vec![
            format!("- Rolling window: {}", win.format_short()),
            format!(
                "- Session totals: presented={}, skipped={}, full_redraws={}, partial_redraws={}, upload_frames={}, desktop_captures={}, spikes(gpu>=15ms / ui>=20ms / enc>=16ms)={}/{}/{}",
                frame.frames_presented,
                frame.frames_skipped,
                self.v.telemetry.total_full_redraws,
                self.v.telemetry.total_partial_redraws,
                self.v.telemetry.total_upload_frames,
                crate::desktop::upload_count(),
                self.v.telemetry.total_gpu_spikes,
                self.v.telemetry.total_ui_spikes,
                self.v.telemetry.total_enc_spikes,
            ),
            format!("- Active redraw drivers: {drivers}"),
        ]
    }

    fn runtime_snapshot(&self, ctx: &Context, window: Option<&Window>, frame: &FrameInfo) -> String {
        let gpu_last = known(frame.last.gpu_ms.map(|t| format!("{t:.1}ms")));
        let gpu_peak = known(frame.peak.gpu_ms.map(|t| format!("{t:.1}ms")));
        let format_info = if self.local.format_label.is_empty() { "none" } else { &self.local.format_label };
        let backend = if self.local.audio_backend.is_empty() { "none" } else { self.local.audio_backend };
        let win_summary = self.v.telemetry.active_summary(ctx.time);
        let drivers = active_redraw_drivers(
            ctx,
            &self.extra,
            &self.local,
            self.v.pane,
            self.v.lyrics_open,
            self.v.expanded,
        );
        format!(
            "GPU: {} (sw={})\n\
             Graphics: preset={:?} effective={:?} eco={} reduce={} fps_limit={:?}\n\
             Window: {} focused={}\n\
             Frames: presented={} skipped={} full_redraws={} partial={} desktop_caps={} spikes(gpu/ui/enc)={}/{}/{}\n\
             Recent 10s: {}\n\
             Last frame: ui={:.1}ms enc={:.1}ms gpu={gpu_last} | peak2s: ui={:.1}ms enc={:.1}ms gpu={gpu_peak}\n\
             Render: passes={} shapes={} glasses={} redrawn={:.1}kpx captured={:.1}kpx\n\
             Effects: {}\n\
             Active drivers: {}\n\
             Audio: state={} backend={backend} format={format_info} ({} Hz) eq={} pitch={:+.1}st\n\
             Session: {}\n\
             Cache: {}",
            ctx.graphics,
            ctx.software_renderer(),
            self.extra.graphics,
            frame.gpu.quality,
            self.extra.eco,
            self.extra.reduce,
            self.extra.frame_limit(),
            window_desc(window),
            ctx.input.focused,
            frame.frames_presented,
            frame.frames_skipped,
            self.v.telemetry.total_full_redraws,
            self.v.telemetry.total_partial_redraws,
            crate::desktop::upload_count(),
            self.v.telemetry.total_gpu_spikes,
            self.v.telemetry.total_ui_spikes,
            self.v.telemetry.total_enc_spikes,
            win_summary.format_short(),
            frame.last.ui_ms,
            frame.last.encode_ms,
            frame.peak.ui_ms,
            frame.peak.encode_ms,
            frame.gpu.passes,
            frame.gpu.shapes,
            frame.gpu.glasses,
            frame.gpu.redrawn_px as f64 / 1000.0,
            frame.gpu.captured_px as f64 / 1000.0,
            visual_effects(&self.extra),
            drivers,
            playback_state(&self.local),
            self.local.sample_rate,
            if self.extra.eq_enabled { "on" } else { "off" },
            self.extra.pitch_semitones,
            self.session_summary(ctx),
            self.cache_summary(),
        )
    }

    fn full_report(
        &self,
        ctx: &Context,
        window: Option<&Window>,
        frame: &FrameInfo,
        event_limit: usize,
        multiline_logs: bool,
    ) -> String {
        let mut out = core_text(ctx, window, frame, &self.extra, &self.local, !multiline_logs);
        out += &format!("- Session: {}\n", self.session_summary(ctx));
        out += &format!("- Cache: {}\n", self.cache_summary());
        if multiline_logs {
            out.push_str("\n## Performance Profile\n");
            for line in self.performance_profile_lines(ctx, frame) {
                out.push_str(&line);
                out.push('\n');
            }
            let errors = crate::crash::recent_errors(32);
            if !errors.is_empty() {
                out.push_str(&format!("\n## Recent Errors ({})\n", errors.len()));
                for err in errors {
                    out.push_str(&err);
                    out.push('\n');
                }
            }
            let events = crate::crash::recent_events(event_limit);
            if !events.is_empty() {
                out.push_str(&format!("\n## Recent Events ({})\n", events.len()));
                for ev in events {
                    out.push_str(&ev);
                    out.push('\n');
                }
            }
            out.push_str("\nNote: live session logs are also written continuously to `session.log` (previous run in `session-prev.log`).\n");
        } else {
            let win = self.v.telemetry.active_summary(ctx.time);
            out += &format!("- Performance (recent): {}\n", win.format_short());
            let drivers = active_redraw_drivers(
                ctx,
                &self.extra,
                &self.local,
                self.v.pane,
                self.v.lyrics_open,
                self.v.expanded,
            );
            out += &format!("- Active redraw drivers: {drivers}\n");
            let events = crate::crash::recent_events(event_limit);
            if !events.is_empty() {
                out += &format!("- Recent events: {}\n", events.join(" ; "));
            }
        }
        out
    }

    fn record_state_transitions(&mut self, ctx: &Context, window: Option<&Window>, frame: &FrameInfo) {
        let track_uri = self.local.now_playing.as_ref().map(|t| t.uri.as_str()).unwrap_or("");
        let track_key = format!(
            "{}:{}:{}",
            track_source_label(track_uri),
            self.local.playback_generation,
            self.local.duration_ms / 1000
        );
        let cur = LoggedState {
            focused: ctx.input.focused,
            window_desc: window_desc(window),
            pane: self.v.pane,
            lyrics_open: self.v.lyrics_open,
            expanded: self.v.expanded,
            graphics: self.extra.graphics,
            effective_quality: frame.gpu.quality,
            fps_limit: self.extra.frame_limit(),
            eco: self.extra.eco,
            reduce: self.extra.reduce,
            skin: self.extra.skin.unwrap_or_default(),
            theme: theme_label(&self.extra),
            desktop_on: self.extra.desktop.on,
            desktop_blur: self.extra.desktop.blur,
            desktop_dim: self.extra.desktop.dim,
            moving_bg: self.extra.moving_background,
            canvas: self.extra.canvas,
            eq_enabled: self.extra.eq_enabled,
            pitch_tenths: (self.extra.pitch_semitones * 10.0).round() as i16,
            playback: playback_state(&self.local),
            track_key,
            remote: self.remote_target().is_some(),
            connect_ready: self.v.connect.connected,
        };
        let Some(prev) = self.v.telemetry.state.as_ref() else {
            self.v.telemetry.state = Some(cur);
            return;
        };
        if prev == &cur {
            return;
        }
        if prev.focused != cur.focused {
            crate::crash::record("window", if cur.focused { "focused" } else { "unfocused" });
        }
        if prev.window_desc != cur.window_desc {
            crate::crash::record("window", format!("geometry {}", cur.window_desc));
        }
        if prev.pane != cur.pane {
            crate::crash::record("pane", format!("{:?} -> {:?}", prev.pane, cur.pane));
        }
        if prev.lyrics_open != cur.lyrics_open {
            crate::crash::record("ui", format!("lyrics_page {} -> {}", prev.lyrics_open, cur.lyrics_open));
        }
        if prev.expanded != cur.expanded {
            crate::crash::record("ui", format!("stage_expanded {} -> {}", prev.expanded, cur.expanded));
        }
        if prev.graphics != cur.graphics {
            crate::crash::record("settings", format!("graphics {:?} -> {:?}", prev.graphics, cur.graphics));
        }
        if prev.effective_quality != cur.effective_quality {
            crate::crash::record("gpu", format!("effective_quality {:?} -> {:?}", prev.effective_quality, cur.effective_quality));
        }
        if prev.fps_limit != cur.fps_limit {
            crate::crash::record("settings", format!("fps_limit {:?} -> {:?}", prev.fps_limit, cur.fps_limit));
        }
        if prev.eco != cur.eco {
            crate::crash::record("settings", format!("eco {} -> {}", prev.eco, cur.eco));
        }
        if prev.reduce != cur.reduce {
            crate::crash::record("settings", format!("reduce_motion {} -> {}", prev.reduce, cur.reduce));
        }
        if prev.skin != cur.skin {
            crate::crash::record("settings", format!("skin {:?} -> {:?}", prev.skin, cur.skin));
        }
        if prev.theme != cur.theme {
            crate::crash::record("settings", format!("theme {} -> {}", prev.theme, cur.theme));
        }
        if prev.desktop_on != cur.desktop_on {
            crate::crash::record(
                "settings",
                format!(
                    "desktop_glass {} -> {} (blur={}, dim={}%)",
                    prev.desktop_on, cur.desktop_on, cur.desktop_blur, cur.desktop_dim
                ),
            );
        } else if cur.desktop_on && (prev.desktop_blur != cur.desktop_blur || prev.desktop_dim != cur.desktop_dim) {
            crate::crash::record(
                "settings",
                format!("desktop_glass blur={} dim={}%", cur.desktop_blur, cur.desktop_dim),
            );
        }
        if prev.moving_bg != cur.moving_bg {
            crate::crash::record("settings", format!("moving_bg {} -> {}", prev.moving_bg, cur.moving_bg));
        }
        if prev.canvas != cur.canvas {
            crate::crash::record("settings", format!("canvas {} -> {}", prev.canvas, cur.canvas));
        }
        if prev.eq_enabled != cur.eq_enabled {
            crate::crash::record("settings", format!("eq {} -> {}", prev.eq_enabled, cur.eq_enabled));
        }
        if prev.pitch_tenths != cur.pitch_tenths {
            crate::crash::record(
                "settings",
                format!("pitch {:+.1}st -> {:+.1}st", prev.pitch_tenths as f32 / 10.0, cur.pitch_tenths as f32 / 10.0),
            );
        }
        if prev.playback != cur.playback || prev.track_key != cur.track_key {
            let fmt = if self.local.format_label.is_empty() { "unknown" } else { &self.local.format_label };
            let backend = if self.local.audio_backend.is_empty() { "none" } else { self.local.audio_backend };
            crate::crash::record(
                "audio",
                format!(
                    "{} -> {} (source={}, format={}, {}Hz, backend={}, dur={}s)",
                    prev.playback,
                    cur.playback,
                    track_source_label(track_uri),
                    fmt,
                    self.local.sample_rate,
                    backend,
                    self.local.duration_ms / 1000,
                ),
            );
        }
        if prev.remote != cur.remote {
            crate::crash::record(
                "connect",
                if cur.remote { "target local -> remote" } else { "target remote -> local" },
            );
        }
        if prev.connect_ready != cur.connect_ready {
            crate::crash::record(
                "connect",
                if cur.connect_ready { "connected" } else { "disconnected" },
            );
        }
        self.v.telemetry.state = Some(cur);
    }

    fn update_frame_profiler(&mut self, ctx: &Context, window: Option<&Window>, frame: &FrameInfo) {
        let t = &mut self.v.telemetry;
        if t.win_start == 0.0 {
            t.win_start = ctx.time;
            t.last_seen_presented = frame.frames_presented;
            t.last_seen_skipped = frame.frames_skipped;
            t.last_seen_desktop_uploads = crate::desktop::upload_count();
        }

        let dp = frame.frames_presented.saturating_sub(t.last_seen_presented);
        let ds = frame.frames_skipped.saturating_sub(t.last_seen_skipped);
        let cur_desktop_uploads = crate::desktop::upload_count();
        let d_desk = cur_desktop_uploads.saturating_sub(t.last_seen_desktop_uploads);
        t.last_seen_presented = frame.frames_presented;
        t.last_seen_skipped = frame.frames_skipped;
        t.last_seen_desktop_uploads = cur_desktop_uploads;

        t.win_presented += dp;
        t.win_skipped += ds;
        t.win_desktop_uploads += d_desk;

        if dp > 0 {
            let win_px = window
                .map(|w| w.inner_size().width as u64 * w.inner_size().height as u64)
                .unwrap_or(0);
            let is_full = win_px > 0 && frame.gpu.redrawn_px * 4 >= win_px * 3;
            if is_full {
                t.win_full_redraws += dp;
                t.total_full_redraws += dp;
            } else {
                t.win_partial_redraws += dp;
                t.total_partial_redraws += dp;
            }
            if frame.last_had_uploads {
                t.win_upload_frames += dp;
                t.total_upload_frames += dp;
            }
            if frame.last_requested_repaint {
                t.win_anim_frames += dp;
            }
            t.win_ui_sum += frame.last.ui_ms as f64;
            t.win_ui_n += 1;
            t.win_ui_max = t.win_ui_max.max(frame.last.ui_ms);
            t.win_enc_sum += frame.last.encode_ms as f64;
            t.win_enc_n += 1;
            t.win_enc_max = t.win_enc_max.max(frame.last.encode_ms);
            if let Some(g) = frame.last.gpu_ms {
                t.win_gpu_sum += g as f64;
                t.win_gpu_n += 1;
                t.win_gpu_max = t.win_gpu_max.max(g);
            }
            t.win_max_passes = t.win_max_passes.max(frame.gpu.passes);
            t.win_max_glasses = t.win_max_glasses.max(frame.gpu.glasses);
            t.win_redrawn_sum += frame.gpu.redrawn_px as f64 * dp as f64;
            t.win_captured_sum += frame.gpu.captured_px as f64 * dp as f64;

            let gpu_spike = frame.last.gpu_ms.is_some_and(|g| g >= 15.0);
            let ui_spike = frame.last.ui_ms >= 20.0;
            let enc_spike = frame.last.encode_ms >= 16.0;
            if gpu_spike {
                t.total_gpu_spikes += 1;
            }
            if ui_spike {
                t.total_ui_spikes += 1;
            }
            if enc_spike {
                t.total_enc_spikes += 1;
            }
            if ctx.time >= 3.0
                && ctx.time - self.v.last_perf_log >= 8.0
                && (gpu_spike || ui_spike || enc_spike)
            {
                self.v.last_perf_log = ctx.time;
                let gpu_ms = known(frame.last.gpu_ms.map(|ms| format!("{ms:.1}ms")));
                let drivers = active_redraw_drivers(
                    ctx,
                    &self.extra,
                    &self.local,
                    self.v.pane,
                    self.v.lyrics_open,
                    self.v.expanded,
                );
                crate::crash::record(
                    "perf_spike",
                    format!(
                        "ui={:.1}ms enc={:.1}ms gpu={gpu_ms} passes={} glasses={} redrawn={:.1}kpx captured={:.1}kpx upload={} anim={} focused={} route={} pane={:?} quality={:?} playing={} drivers=[{drivers}]",
                        frame.last.ui_ms,
                        frame.last.encode_ms,
                        frame.gpu.passes,
                        frame.gpu.glasses,
                        frame.gpu.redrawn_px as f64 / 1000.0,
                        frame.gpu.captured_px as f64 / 1000.0,
                        frame.last_had_uploads,
                        frame.last_requested_repaint,
                        ctx.input.focused,
                        self.route.kind_label(),
                        self.v.pane,
                        frame.gpu.quality,
                        self.local.playing && !self.local.paused,
                    ),
                );
            }
        }

        // Roll over the 10-second profiling window and emit periodic / high-unfocused-FPS diagnostics.
        if ctx.time - self.v.telemetry.win_start >= 10.0 {
            let summary = self.v.telemetry.snapshot_current_window(ctx.time);
            let drivers = active_redraw_drivers(
                ctx,
                &self.extra,
                &self.local,
                self.v.pane,
                self.v.lyrics_open,
                self.v.expanded,
            );
            let high_unfocused = !ctx.input.focused && summary.fps() >= 10.0;
            let periodic_due =
                summary.presented > 0 && ctx.time - self.v.telemetry.last_periodic_log >= 30.0;
            if high_unfocused {
                self.v.telemetry.last_periodic_log = ctx.time;
                crate::crash::record(
                    "perf_unfocused",
                    format!(
                        "{} | focused=false route={} pane={:?} quality={:?} playing={} drivers=[{drivers}]",
                        summary.format_short(),
                        self.route.kind_label(),
                        self.v.pane,
                        frame.gpu.quality,
                        self.local.playing && !self.local.paused,
                    ),
                );
            } else if periodic_due {
                self.v.telemetry.last_periodic_log = ctx.time;
                crate::crash::record(
                    "perf_summary",
                    format!(
                        "{} | focused={} route={} pane={:?} quality={:?} playing={} drivers=[{drivers}]",
                        summary.format_short(),
                        ctx.input.focused,
                        self.route.kind_label(),
                        self.v.pane,
                        frame.gpu.quality,
                        self.local.playing && !self.local.paused,
                    ),
                );
            }
            self.v.telemetry.last_window = Some(summary);
            self.v.telemetry.reset_window(ctx.time);
        }
    }

    /// Updates lightweight runtime telemetry and handles Settings debug/log actions.
    pub fn copy_debug_info(&mut self, ctx: &mut Context, window: Option<&Window>, frame: &FrameInfo) {
        self.record_state_transitions(ctx, window, frame);
        self.update_frame_profiler(ctx, window, frame);

        if self.v.last_snapshot_at == 0.0 || ctx.time - self.v.last_snapshot_at >= 5.0 {
            self.v.last_snapshot_at = ctx.time;
            crate::crash::set_runtime_snapshot(self.runtime_snapshot(ctx, window, frame));
        }

        if std::mem::take(&mut self.v.copy_debug_info) {
            let clipboard = self.full_report(ctx, window, frame, 16, false);
            let file_log = self.full_report(ctx, window, frame, 128, true);
            let _ = crate::crash::write_debug_log(&file_log);
            ctx.copy_text(clipboard);
            ctx.toast(Some(Icon::Copy), crate::i18n::tr("Debug info copied"))
        }

        if std::mem::take(&mut self.v.open_logs_folder) {
            let file_log = self.full_report(ctx, window, frame, 128, true);
            let _ = crate::crash::write_debug_log(&file_log);
            crate::crash::open_logs_folder();
        }
    }
}

#[cfg(target_os = "linux")]
fn system() -> System {
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let field = |text: &str, key: &str| Some(text.lines().find_map(|l| l.strip_prefix(key))?.trim_matches([' ', '\t', ':', '"', '\'']).to_owned());
    let bytes = |text: &str, key: &str| Some(field(text, key)?.strip_suffix(" kB")?.parse::<u64>().ok()? * 1024);
    let memory = read("/proc/meminfo");
    System {
        os: Some(format!("{}, kernel {}", known(field(&read("/etc/os-release"), "PRETTY_NAME=")), known(Some(read("/proc/sys/kernel/osrelease").trim())))),
        cpu: field(&read("/proc/cpuinfo"), "model name"),
        ram: bytes(&memory, "MemTotal"),
        ram_available: bytes(&memory, "MemAvailable"),
        ram_used: bytes(&read("/proc/self/status"), "VmRSS"),
        processes: std::fs::read_dir("/proc").ok().map(|d| d.flatten().filter(|e| e.file_name().as_encoded_bytes().iter().all(u8::is_ascii_digit)).count()),
    }
}

#[cfg(windows)]
fn system() -> System {
    use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let key = |path: &str| windows_registry::LOCAL_MACHINE.open(path).ok();
    let os = key(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").and_then(|k| {
        let build = k.get_string("CurrentBuildNumber").ok()?;
        // The product name in the registry still says 10 on Windows 11.
        let name = if build.parse::<u32>().ok()? >= 22000 { 11 } else { 10 };
        Some(format!("Windows {name} {}, build {build}.{}", known(k.get_string("DisplayVersion").ok()), known(k.get_u32("UBR").ok())))
    });
    let cpu = key(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0").and_then(|k| k.get_string("ProcessorNameString").ok());
    let mut all = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
    let mut own = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: both structs are as large as their `cb` says.
    let (all_read, own_read) = unsafe { (K32GetPerformanceInfo(&mut all, all.cb).as_bool(), K32GetProcessMemoryInfo(GetCurrentProcess(), &mut own, own.cb).as_bool()) };
    let pages = |n: usize| all_read.then_some(n as u64 * all.PageSize as u64);
    System {
        os,
        cpu: cpu.map(|c| c.trim().to_owned()),
        ram: pages(all.PhysicalTotal),
        ram_available: pages(all.PhysicalAvailable),
        ram_used: own_read.then_some(own.WorkingSetSize as u64),
        processes: all_read.then_some(all.ProcessCount as usize),
    }
}

#[cfg(target_os = "macos")]
fn system() -> System {
    use std::{ffi::CStr, ptr::null_mut};
    let sysctl = |name: &CStr| {
        let mut value = vec![0u8; 256];
        let mut len = value.len();
        // SAFETY: `len` is the size of the buffer, and the call puts the size of the value there.
        let read = unsafe { libc::sysctlbyname(name.as_ptr(), value.as_mut_ptr().cast(), &mut len, null_mut(), 0) } == 0;
        value.truncate(len);
        read.then_some(value)
    };
    let text = |name: &CStr| Some(CStr::from_bytes_until_nul(&sysctl(name)?).ok()?.to_str().ok()?.to_owned());
    let mut pids = vec![0i32; 1 << 15];
    // SAFETY: the size is that of the buffer. Without one the call only gives an estimate.
    let processes = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size_of_val(&pids[..]) as i32) };
    // SAFETY: the struct is plain numbers and the one that belongs to V0.
    let own = unsafe {
        let mut own: libc::rusage_info_v0 = std::mem::zeroed();
        (libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V0, (&raw mut own).cast()) == 0).then_some(own.ri_phys_footprint)
    };
    System {
        os: Some(format!("macOS {} ({})", known(text(c"kern.osproductversion")), known(text(c"kern.osversion")))),
        cpu: text(c"machdep.cpu.brand_string"),
        ram: sysctl(c"hw.memsize").and_then(|v| Some(u64::from_ne_bytes(v.try_into().ok()?))),
        // macOS has no such number, only page counts that everyone adds up differently.
        ram_available: None,
        ram_used: own,
        processes: usize::try_from(processes).ok().filter(|n| *n > 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn debug_info_names_nobody() {
        let extra = Extras {
            output: Some("pulseaudio:Zebediah's AirPods".into()),
            custom_background: Some(r"C:\Users\Zebediah\Pictures\SecretWallpaper.png".into()),
            desktop: crate::desktop::Preferences { on: true, dim: 50, blur: 8 },
            ..Default::default()
        };
        let audio = PlayerState {
            error: Some("local file /home/zebediah/Music/Secret.flac: not found".into()),
            error_serial: 1,
            playing: true,
            format_label: "Ogg Vorbis 320".into(),
            sample_rate: 44100,
            ..Default::default()
        };
        let text = text(&Context::new(), None, &FrameInfo::default(), &extra, &audio);
        println!("{text}");
        for private in ["zebediah", "airpods", "/home", "secret", "secretwallpaper", "spotify:user:"] {
            assert!(!text.to_lowercase().contains(private), "{private} in\n{text}");
        }
        assert!(text.contains("chosen device") && text.contains(friendly("local file")), "{text}");
        for section in [
            "- Peak frame (2s):",
            "- Render stats:",
            "- Visual effects:",
            "custom background",
            "desktop glass (blur 8, dim 50%)",
            "- Extensions:",
            "state playing",
            "Ogg Vorbis 320 (44100 Hz)",
        ] {
            assert!(text.contains(section), "missing {section} in\n{text}");
        }
    }

    #[test]
    fn window_summary_reports_real_fps_and_gpu_stats() {
        let s = WindowSummary {
            secs: 10.0,
            presented: 300,
            skipped: 12,
            full_redraws: 280,
            partial_redraws: 20,
            upload_frames: 150,
            anim_frames: 30,
            desktop_uploads: 145,
            gpu_avg_ms: Some(2.4),
            gpu_max_ms: Some(18.5),
            ui_avg_ms: 0.6,
            ui_max_ms: 2.1,
            enc_avg_ms: 1.1,
            enc_max_ms: 3.4,
            max_passes: 5,
            max_glasses: 19,
            avg_redrawn_kpx: 950.3,
            avg_captured_kpx: 564.7,
        };
        let line = s.format_short();
        assert!(line.contains("30.0 rendered fps"), "{line}");
        assert!(line.contains("280 full, 20 partial"), "{line}");
        assert!(line.contains("desktop_caps=145"), "{line}");
        assert!(line.contains("GPU avg 2.4 ms / max 18.5 ms"), "{line}");
    }
}

//! The desktop as the background: the window becomes one sheet of glass over what is behind it.
//! Windows can leave the window out of a picture of the desktop, which the glass then bends. On
//! Linux the window itself lets the desktop through, and the compositor blurs it if it blurs
//! what is behind windows.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
mod capture;
#[cfg(windows)]
pub use capture::before_move;

static DESKTOP_UPLOADS: AtomicU64 = AtomicU64::new(0);

/// Total desktop capture frames uploaded to the GPU in this session.
pub fn upload_count() -> u64 {
    DESKTOP_UPLOADS.load(Ordering::Relaxed)
}

/// Whether the desktop can be behind the glass here. Windows turns it down on a software renderer
/// when it starts; elsewhere it is not offered there.
pub fn possible(ctx: &Context) -> bool {
    cfg!(windows) || (ctx.transparent_window() && !ctx.software_renderer())
}
const DIM: u8 = 50;
pub const MAX_DIM: u8 = 85;
pub const MAX_BLUR: u8 = 40;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub on: bool,
    /// How much the desktop is darkened, in percent.
    pub dim: u8,
    /// Blur radius in points.
    pub blur: u8,
}
impl Default for Preferences {
    fn default() -> Self {
        Self { on: false, dim: DIM, blur: 7 }
    }
}

#[derive(Default)]
pub struct Desktop {
    #[cfg(windows)]
    live: Option<Live>,
    #[cfg(windows)]
    window: Option<isize>,
}

#[cfg(windows)]
struct Live {
    capture: capture::Capture,
    image: Option<ImageId>,
    /// The part of the desktop in `image`: place, size and pixels per pixel.
    part: (i32, i32, u32, u32, u32),
    /// How bright its bright places are, from 0 to 255.
    light: f32,
}

#[cfg(not(windows))]
impl Desktop {
    pub fn set_window(&mut self, _: &Window) {}
    /// `false` when the window cannot be see-through.
    pub fn sync(&mut self, ctx: &mut Context, want: Preferences, _: Duration) -> bool {
        !want.on || possible(ctx)
    }
    /// Clears the window to nothing and lays the dimmed background over it, so the desktop shows
    /// through wherever no panel, picture or text is.
    pub fn draw(&mut self, ctx: &mut Context, want: Preferences, _: bool, _: f32) -> bool {
        if !possible(ctx) {
            return false;
        }
        ctx.clear_color.a = 0.;
        let s = ctx.screen;
        let dim = want.dim.min(MAX_DIM) as f32 / 100.;
        ctx.background().fill(s, 0., css::active().bg_top.unwrap_or(Color::hex(0x080714)).fade(dim));
        true
    }
}

#[cfg(windows)]
impl Desktop {
    pub fn set_window(&mut self, w: &Window) {
        use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(RawWindowHandle::Win32(raw)) = w.window_handle().map(|h| h.as_raw()) {
            self.window = Some(raw.hwnd.get());
        }
    }
    /// Starts and stops the pictures. `false` when Windows cannot take them.
    pub fn sync(&mut self, ctx: &mut Context, want: Preferences, pause: Duration) -> bool {
        if !want.on || ctx.software_renderer() {
            if let Some(live) = self.live.take() {
                live.image.into_iter().for_each(|id| ctx.remove_image(id));
                crate::crash::record("desktop", "capture stopped");
            }
            return !want.on;
        }
        let (Some(window), Some(waker)) = (self.window, ctx.waker()) else { return true };
        if self.live.is_none() {
            let Some(capture) = capture::Capture::start(window, waker) else {
                crate::crash::record_error("desktop", "DXGI desktop capture failed to start");
                return false;
            };
            crate::crash::record("desktop", "capture started");
            self.live = Some(Live { capture, image: None, part: (0, 0, 0, 0, 1), light: 0. });
        }
        if let Some(live) = &mut self.live {
            // Behind a blur of a few pixels nobody sees half the resolution.
            live.capture.set(want.blur as f32 * ctx.pixels_per_point >= 6., pause);
            if let Some(f) = live.capture.take() {
                live.light = brightness(&f.pixels);
                if let Some(id) = ctx.upload_bgra(live.image, f.w, f.h, f.pixels) {
                    DESKTOP_UPLOADS.fetch_add(1, Ordering::Relaxed);
                    live.image = Some(id);
                    live.part = (f.x, f.y, f.w, f.h, f.step);
                }
            }
        }
        true
    }
    /// Paints the desktop where it is, below everything. `sheet` lays the glass of the window over
    /// it. `most` is the brightest it may get behind text, from 0 to 255. `false` until there is a
    /// picture.
    pub fn draw(&mut self, ctx: &mut Context, want: Preferences, sheet: bool, most: f32) -> bool {
        let Some(live) = &self.live else { return false };
        let Some(image) = live.image else { return false };
        let (x, y, w, h, step) = live.part;
        if w == 0 || h == 0 || step == 0 {
            return false;
        }
        let (left, top) = live.capture.origin();
        // The glass at the edge bends what lies outside the window into view.
        let all = ctx.screen.expand(64.);
        let ppp = ctx.pixels_per_point;
        let uv = |at: f32, origin: i32, start: i32, size: u32| (at * ppp + (origin - start) as f32) / (size * step) as f32;
        let uv = Rect {
            min: vec2(uv(all.min.x, left, x, w), uv(all.min.y, top, y, h)),
            max: vec2(uv(all.max.x, left, x, w), uv(all.max.y, top, y, h)),
        };
        let s = ctx.screen;
        let base_dim = want.dim.min(MAX_DIM) as f32 / 100.;
        let target_dim = desktop_effective_dim(live.light, want.dim, most);
        // Only animate desktop dimming while focused; unfocused desktop motion must not spin 60 fps redraws.
        let dim = if ctx.input.focused && !ctx.theme.reduce_motion {
            ctx.animate(Id::new("desktop-dim"), target_dim, Tuning::SMOOTH)
        } else {
            ctx.set(Id::new("desktop-dim"), rust_glass::animation::Spring::new(target_dim));
            target_dim
        };
        let _ = base_dim;
        let mut p = ctx.background();
        p.image(all, 0., image, uv, WHITE);
        if sheet {
            let glass = Material {
                refraction: 88.,
                depth: 46.,
                outer_refraction: 8.,
                outer_depth: 6.,
                dispersion: 0.,
                light_spill: 0.,
                shadow_tint: 0.,
                blur: want.blur.min(MAX_BLUR) as f32,
                dark_range: (0.02, 1.),
                saturation: 1.3,
                shadow: 0.,
                glass_tint_response: 0.,
                ..Material::CLEAR
            };
            // Windows rounds the corners of the window like this.
            p.glass(&Glass::new(s, 8., glass).darkness(1.));
        }
        p.fill(s, 0., css::active().bg_top.unwrap_or(Color::hex(0x080714)).fade(dim));
        true
    }
}

/// Effective desktop dim opacity after clamping bright windows behind text.
#[cfg(any(windows, test))]
fn desktop_effective_dim(light: f32, want_dim: u8, most: f32) -> f32 {
    let base = want_dim.min(MAX_DIM) as f32 / 100.;
    let veil = (1. - most / (light * (1. - base)).max(1.)).clamp(0., 1.)
        * (want_dim as f32 / DIM as f32).min(1.);
    1. - (1. - base) * (1. - veil)
}

/// The brightness that a sixth of a BGRA picture is above, from every 61st pixel.
#[cfg(any(windows, test))]
fn brightness(pixels: &[u8]) -> f32 {
    let mut count = [0u32; 256];
    let mut all = 0;
    for p in pixels.chunks_exact(4).step_by(61) {
        count[(p[0] as usize * 18 + p[1] as usize * 183 + p[2] as usize * 54) / 255] += 1;
        all += 1;
    }
    let mut above = 0;
    (0..256).rev().find(|n| { above += count[*n]; above * 6 > all }).unwrap_or(0) as f32
}

impl Extras {
    /// Least time between two pictures of the desktop.
    fn desktop_pause(&self, focused: bool) -> Duration {
        if !focused {
            return Duration::from_millis(1000);
        }
        // A new desktop texture invalidates the whole window, independent of UI refresh.
        // Dragging already overrides this to 60 fps inside capture.rs.
        if self.eco {
            Duration::from_millis(100)
        } else {
            Duration::from_millis(50)
        }
    }
}

impl Desk {
    /// Paints the desktop as the background if that is wanted and possible.
    pub fn desktop_background(&mut self, ctx: &mut Context, sheet: bool) -> bool {
        let pause = self.extra.desktop_pause(ctx.input.focused);
        if !self.desktop.sync(ctx, self.extra.desktop, pause) {
            self.extra.desktop.on = false;
            self.save();
            let why = if cfg!(windows) { "Windows can’t show the desktop here" } else { "The desktop can’t show through the window here" };
            ctx.toast(Some(Icon::Warning), tr(why));
            return false;
        }
        self.extra.desktop.on && self.desktop.draw(ctx, self.extra.desktop, sheet && self.extra.graphics != Graphics::Off, self.look.light)
    }
    pub fn desktop_settings(&mut self, ui: &mut Ui) {
        if !possible(ui.ctx) {
            return;
        }
        if self.setting_switch(ui, tr("Desktop behind the glass"), self.extra.desktop.on) {
            self.extra.desktop.on ^= true;
            self.save();
            ui.ctx.request_repaint();
        }
        settings::setting_hint(ui, tr(if cfg!(windows) {
            "The window becomes glass over your desktop. Screenshots and screen sharing leave yub4-tify out while this is on."
        } else {
            "The window becomes glass over your desktop. Your desktop’s own settings decide whether it is blurred."
        }));
        if !self.extra.desktop.on {
            return;
        }
        let was = self.extra.desktop;
        self.extra.desktop.dim = self.amount(ui, "desktop-dim", tr("Background dim"), was.dim, MAX_DIM, "%");
        // On Linux the compositor blurs what is behind the window, or does not.
        if cfg!(windows) {
            self.extra.desktop.blur = self.amount(ui, "desktop-blur", tr("Background blur"), was.blur, MAX_BLUR, "");
        }
        if self.extra.desktop != was {
            self.v.color_dirty = true;
            ui.ctx.request_repaint();
        }
    }
    fn amount(&self, ui: &mut Ui, key: &str, label: &str, value: u8, most: u8, unit: &str) -> u8 {
        let slot = self.setting_with(ui, label, 230.);
        let mut v = value.min(most) as f32;
        let track = sub(slot, 0., 1., (slot.width() - 52.).max(40.), 32.);
        let r = ui.in_rect(key, track, |ui| {
            ui.add(Slider::new(&mut v, 0.0..=most as f32).step(1.).width(track.width()).scale(0.72).tint(accent_color()))
        });
        ui.ctx.access_label(r.id, label);
        right(ui, sub(slot, slot.width() - 48., 0., 48., 34.), &format!("{v:.0}{unit}"), 13.5, Weight::Semibold, WHITE);
        v.round() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_is_that_of_the_bright_places() {
        assert_eq!(brightness(&[]), 0.);
        assert_eq!(brightness(&[255; 40_000]), 255.);
        assert_eq!(brightness(&[0; 40_000]), 0.);
        // A white window over a fifth of a dark desktop counts, a line of text does not.
        let part = |white: usize| [vec![255; white], vec![20; 400_000 - white]].concat();
        assert_eq!(brightness(&part(80_000)), 255.);
        assert_eq!(brightness(&part(8_000)), 20.);
    }

    #[test]
    fn preset_timing_and_energy_saver_override() {
        let mut prefs = Extras::default();
        for (graphics, eco, lighter, micros, limit) in [
            (Graphics::Maximum, false, false, 50_000, FpsLimit::Adaptive),
            (Graphics::Medium, false, true, 50_000, FpsLimit::Adaptive),
            (Graphics::Off, false, false, 50_000, FpsLimit::Adaptive),
            (Graphics::Maximum, true, true, 100_000, FpsLimit::Adaptive),
            (Graphics::Medium, true, true, 100_000, FpsLimit::Adaptive),
        ] {
            prefs.graphics = graphics;
            prefs.eco = eco;
            assert_eq!(prefs.lighter_animations(), lighter);
            assert_eq!(prefs.frame_limit(), limit);
            assert_eq!(prefs.desktop_pause(true), Duration::from_micros(micros));
            assert_eq!(prefs.desktop_pause(false), Duration::from_millis(1000));
        }
    }

    #[test]
    fn desktop_dim_stays_flat_on_dark_desktop_brightness_changes() {
        let a = desktop_effective_dim(20., DIM, 54.);
        let b = desktop_effective_dim(95., DIM, 54.);
        assert_eq!(a, 0.5);
        assert_eq!(b, 0.5);
        assert!(desktop_effective_dim(240., DIM, 54.) > 0.7);
    }

    #[test]
    fn old_settings_leave_the_desktop_off() {
        let extra: Extras = serde_json::from_str("{}").unwrap();
        assert_eq!(extra.desktop, Preferences::default());
        assert!(!extra.desktop.on);
        let extra: Extras = serde_json::from_str(r#"{"desktop":{"on":true}}"#).unwrap();
        assert_eq!(extra.desktop, Preferences { on: true, ..Default::default() });
    }
}

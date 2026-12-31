//! The color themes that come with the app. They work in both versions of the interface, and the
//! listener's own `custom.css` goes on top of them. [`files`] has the themes that listeners make.
use super::*;
use css::{Base, CustomTheme};
use crate::model::BackgroundMotionStyle;

mod editor;
pub mod files;
mod gallery;
pub use files::{folder, is_own, Library, PICTURE};

pub const FONT: &str = "Spotify Mix UI";
pub const TITLE_FONT: &str = "Spotify Mix UI Title";
/// The Cyrillic letters of both are in families of their own.
pub const CYRILLIC_FONT: &str = "Spotify Mix UI Cyrillic";
pub const CYRILLIC_TITLE_FONT: &str = "Spotify Mix UI Title Cyrillic";

/// The colors a theme is made of, from the darkest surface to the lightest text.
#[derive(PartialEq)]
pub struct Preset {
    /// What the settings store. Never change one.
    pub id: &'static str,
    pub name: &'static str,
    /// Behind everything.
    pub base: u32,
    /// Panels, and the lighter end of the backdrop.
    pub panel: u32,
    /// Cards and fields on a panel.
    pub raised: u32,
    /// Menus, and a card under the pointer.
    pub hover: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
}

macro_rules! presets {
    ($($id:literal $name:literal $base:literal $panel:literal $raised:literal $hover:literal $text:literal $muted:literal $accent:literal;)*) => {
        pub const PRESETS: &[Preset] = &[$(Preset {
            id: $id, name: $name, base: $base, panel: $panel, raised: $raised, hover: $hover, text: $text, muted: $muted, accent: $accent,
        }),*];
    };
}
presets! {
    // id          name                  base     panel    raised   hover    text     muted    accent
    "catppuccin"   "Catppuccin Mocha"    0x11111b 0x1e1e2e 0x313244 0x45475a 0xcdd6f4 0xb4bbd6 0xcba6f7;
    "dracula"      "Dracula"             0x191a21 0x282a36 0x363948 0x44475a 0xf8f8f2 0xb9bfda 0xbd93f9;
    "nord"         "Nord"                0x242933 0x2e3440 0x3b4252 0x434c5e 0xeceff4 0xc3cbd9 0x88c0d0;
    "gruvbox"      "Gruvbox"             0x1d2021 0x282828 0x3c3836 0x504945 0xebdbb2 0xc9baa0 0xfabd2f;
    "tokyo-night"  "Tokyo Night"         0x13131a 0x1a1b26 0x292e42 0x3b4261 0xc0caf5 0xa9b1d6 0x7aa2f7;
    "rose-pine"    "Rosé Pine"           0x13111c 0x1f1d2e 0x2a2740 0x403d52 0xe0def4 0xaaa6c3 0xebbcba;
    "everforest"   "Everforest"          0x1e2326 0x2d353b 0x36403f 0x434e53 0xe0d5ba 0xb5bfb0 0xa7c080;
    "solarized"    "Solarized Dark"      0x00212b 0x002b36 0x073642 0x11485a 0xeee8d5 0xa3b1b1 0x2aa198;
    "one-dark"     "One Dark"            0x1b1e23 0x282c34 0x353b45 0x3e4451 0xdce0e8 0xb3bac6 0x61afef;
    "midnight"     "Midnight"            0x000000 0x0a0a0a 0x181818 0x262626 0xffffff 0xb0b0b0 0xe8e8e8;
    "synthwave"    "Synthwave"           0x150d26 0x241b3a 0x352954 0x473870 0xffffff 0xc0b3e0 0xff7edb;
    "ocean"        "Ocean"               0x06141f 0x0b2030 0x123047 0x1b4260 0xe6f4ff 0x9cbdd4 0x38bdf8;
    "sunset"       "Sunset"              0x1a0e14 0x28141d 0x3d1f2a 0x55293a 0xffeee6 0xdab3ab 0xff8a5c;
    "forest"       "Forest"              0x0b1510 0x12211a 0x1c3227 0x274436 0xe9f5ec 0xa3c2ae 0x5fd38d;
    "cherry"       "Cherry"              0x17090e 0x240f16 0x3a1823 0x522232 0xffe9ee 0xdcaeb9 0xff6b95;
}

pub fn find(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

impl Preset {
    pub fn colors(&self, skin: Skin) -> CustomTheme {
        let c = |hex| Some(Color::hex(hex));
        let shared = CustomTheme {
            accent: c(self.accent),
            text: c(self.text),
            muted: c(self.muted),
            faint: Some(Color::hex(self.muted).lerp(Color::hex(self.panel), 0.22)),
            ink: c(self.base),
            play_bg: c(self.accent),
            play_color: c(self.base),
            panel: c(self.panel),
            raised: c(self.raised),
            hover: c(self.hover),
            popup: c(self.raised),
            ..Default::default()
        };
        match skin {
            // White over glass takes on the color of the backdrop, so the surfaces stay as they are.
            Skin::Glass => CustomTheme {
                bg_top: Some(Color::hex(self.panel).lerp(Color::hex(self.raised), 0.5)),
                bg_bottom: c(self.base),
                bg_glow: Some(Color::hex(self.accent).fade(0.2)),
                ..shared
            },
            Skin::Spotify => CustomTheme {
                bg_top: c(self.base),
                bg_bottom: c(self.base),
                button_bg: c(self.raised),
                button_hover_bg: c(self.hover),
                button_active_bg: c(self.text),
                button_active_color: c(self.base),
                surface_bg: c(self.raised),
                ..shared
            },
        }
    }
}

/// Store the listener's exact choices. Adapt only the rendered colors so
/// white text and the dark play icon remain legible on extreme selections.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Palette {
    top: u32,
    bottom: u32,
    accent: u32,
}

impl Default for Palette {
    fn default() -> Self {
        Self { top: 0x493568, bottom: 0x100f27, accent: 0xf39acf }
    }
}

impl Palette {
    pub fn theme(self, skin: Skin) -> CustomTheme {
        let surface = |rgb| {
            let (h, s, v) = Color::hex(rgb).to_hsv();
            Color::from_hsv(h, s, v.min(0.44))
        };
        let top = surface(self.top);
        let bottom = surface(self.bottom);
        let panel = bottom.lerp(top, 0.3).lerp(Color::BLACK, 0.32);
        let accent = Color::hex(self.accent);
        let accent = if accent.luma() < 0.56 { accent.lerp(Color::WHITE, (0.56 - accent.luma()) / (1. - accent.luma())) } else { accent };
        let preset = Preset {
            id: "custom", name: "Custom", base: 0x090914, panel: panel.to_hex(),
            raised: panel.lerp(Color::WHITE, 0.08).to_hex(),
            hover: panel.lerp(Color::WHITE, 0.16).to_hex(),
            text: 0xffffff, muted: 0xd3d3df, accent: accent.to_hex(),
        };
        CustomTheme {
            bg_top: Some(top), bg_bottom: Some(bottom),
            bg_glow: Some(accent.fade(0.08)), ..preset.colors(skin)
        }
    }
}

const GAP: f32 = 8.;
const NAME: f32 = 32.;
/// Cards with only colors, and those of whole themes, that stand in a row.
const COLORS_IN_ROW: usize = 5;
const THEMES_IN_ROW: usize = 4;

/// Width and height of a card.
fn card_size(w: f32, columns: usize) -> (f32, f32) {
    let card = (w - GAP * (columns - 1) as f32) / columns as f32;
    (card, (card - 16.) * 0.52 + 8. + NAME)
}
struct Card<'a> {
    id: &'a str,
    name: &'a str,
    colors: CustomTheme,
    /// The version of the interface it is shown in.
    skin: Skin,
}
/// A window in the colors of a theme.
fn preview(ui: &mut Ui, a: Rect, theme: &CustomTheme, skin: Skin) {
    let k = a.width() / 100.;
    let at = |x: f32, y: f32, w: f32, h: f32| sub(a, x * k, y * k, w * k, h * k);
    let or = |c: Option<Color>, d: u32| c.unwrap_or(Color::hex(d));
    let glass = skin == Skin::Glass;
    // The corners and gaps of the theme, where it has any.
    let corner = |r: Option<f32>, most: f32, usual: f32| r.map_or(usual, |r| r / most * usual * 2.);
    let (round, soft) = (corner(theme.panel_radius, 26., 4.), corner(theme.cover_radius, 16., 3.));
    let inset = corner(theme.gap, 24., 4.).clamp(1.5, 6.);
    let button = theme.button_radius.map_or(Corner::Capsule, |r| if r > 14. { Corner::Capsule } else { (r * 0.2).into() });
    let (panel, raised) = if glass { (Color::white(0.12), Color::white(0.24)) } else { (or(theme.panel, 0x121212), or(theme.raised, 0x2a2a2a)) };
    let (accent, title) = (or(theme.accent, if glass { ACCENT.to_hex() } else { 0x1ed760 }), theme.text.unwrap_or(Color::WHITE));
    let line = theme.muted.unwrap_or(MUTED).fade(0.6);
    let mut p = ui.painter();
    let (top, bottom) = if glass { (or(theme.bg_top, 0x4b3d80), or(theme.bg_bottom, 0x15142b)) } else { (or(theme.bg_top, 0), or(theme.bg_bottom, 0)) };
    p.gradient(a, 7., top, bottom, vec2(0.25, 1.));
    let page = 28. + inset;
    for b in [at(inset, inset, 28. - inset, 52. - inset * 2.), at(page, inset, 100. - inset - page, 36. - inset)] {
        p.fill(b, round, panel);
        if let Some(line) = theme.panel_border.filter(|_| !glass) {
            p.stroke(b, round, 1., line);
        }
    }
    for n in 0..4 {
        p.fill(at(8., 8. + n as f32 * 9.6, 6., 6.), soft * 0.6, raised);
        p.fill(at(17., 10.2 + n as f32 * 9.6, 8., 1.8), 1., line);
    }
    p.gradient(at(36., 8., 15., 15.), soft, accent, accent.lerp(bottom, 0.55), vec2(0.6, 1.));
    p.fill(at(55., 11., 28., 4.), 2., title);
    p.fill(at(55., 18., 18., 2.), 1., line);
    p.fill(at(36., 28., 40., 1.8), 1., line);
    p.fill(at(36., 32., 32., 1.8), 1., line);
    p.fill(at(page, 40., 100. - inset - page, 8.), round, panel);
    p.fill(at(47., 43.4, 40., 1.4), 1., raised);
    p.fill(at(47., 43.4, 18., 1.4), 1., accent);
    p.fill(at(37., 41.8, 4.6, 4.6), button, theme.play_bg.unwrap_or(accent));
}
/// Those that come with the app.
pub fn shipped() -> &'static [files::Theme] {
    gallery::all()
}
pub fn preview_file(ui: &mut Ui, a: Rect, theme: &files::Theme) {
    let skin = theme.layout.unwrap_or_default();
    preview(ui, a, &Base::File(theme.colors).colors(skin), skin)
}
/// Themes to choose from. Returns the id of the one that was pressed.
fn cards(ui: &mut Ui, on: &str, columns: usize, all: &[Card]) -> Option<String> {
    let (w, h) = card_size(ui.available_width(), columns);
    let a = row(ui, all.len().div_ceil(columns) as f32 * (h + GAP) - GAP);
    let mut picked = None;
    for (n, &Card { id, name, ref colors, skin }) in all.iter().enumerate() {
        let b = sub(a, (n % columns) as f32 * (w + GAP), (n / columns) as f32 * (h + GAP), w, h);
        let (r, hover) = hit(ui, ("theme", id), b, name);
        let t = ui.ctx.animate_bool(r.id.with("on"), on == id, Tuning::SNAP);
        ui.painter().fill(b, 12., tone(0.05 + 0.05 * hover));
        ui.painter().stroke(b, 12., 2., accent_color().fade(t.max(hover * 0.5)));
        let pic = sub(b, 8., 8., w - 16., (w - 16.) * 0.52);
        preview(ui, pic, colors, skin);
        let short = if w < 154. && id == "catppuccin" { "Mocha" } else { name };
        let label = rect(b.left() + 4., pic.bottom(), w - 8., NAME);
        center(ui, label, short, if w < 92. { 11. } else { 13. }, Weight::Semibold, WHITE);
        if t > 0.01 {
            let badge = rect(b.right() - 23., b.top() + 4., 19., 19.);
            ui.painter().fill(badge, Corner::Capsule, Color::black(0.75 * t));
            ui.painter().icon(badge.center(), 15. * t, Icon::Check, accent_color().fade(t));
        }
        if r.hovered && (w < 115. || short != name) {
            rust_glass::widgets::popup::tooltip(ui.ctx, r.id, b, name);
        }
        if r.clicked() {
            picked = Some(id.to_owned())
        }
    }
    picked
}

impl Desk {
    pub fn theme_settings(&mut self, ui: &mut Ui) {
        let expanded = self.v.all_themes;
        let skin = self.extra.skin.unwrap_or_default();
        let all: Vec<_> = std::iter::once(Card { id: "", name: tr("Default"), colors: CustomTheme::default(), skin })
            .chain(PRESETS.iter().map(|p| Card { id: p.id, name: p.name, colors: p.colors(skin), skin }))
            .take(if expanded { PRESETS.len() + 1 } else { COLORS_IN_ROW })
            .collect();
        let on = match self.effective_theme() {
            "custom" => "custom",
            id => find(id).map_or("", |p| p.id),
        };
        if let Some(id) = cards(ui, on, COLORS_IN_ROW, &all) {
            self.set_theme(ui.ctx, &id);
        }
        let custom = self.extra.theme == "custom";
        let a = row(ui, 38.);
        let w = ((a.width() - 8.) * 0.5).min(172.);
        let toggle = if expanded { tr("See less") } else { tr("See more") };
        let arrow = if expanded { Icon::ChevronUp } else { Icon::ChevronDown };
        if pill(ui, "more-themes", sub(a, 0., 0., w, 38.), toggle, Some(arrow), false) {
            self.v.all_themes = !expanded;
            ui.ctx.request_repaint();
        }
        if css::spotify() || custom {
            let edit = sub(a, w + 8., 0., w, 38.);
            self.v.settings_find.mark(ui, edit, tr("Custom theme"));
            if pill(ui, "custom-theme", edit, tr("Custom theme"), Some(Icon::Pencil), custom) && !custom {
                self.set_theme(ui.ctx, "custom");
            }
        }
        if custom {
            let a = row(ui, 56.);
            let theme = self.extra.custom_colors.theme(self.extra.skin.unwrap_or_default());
            ui.painter().gradient(a, 12., theme.bg_top.unwrap(), theme.bg_bottom.unwrap(), vec2(1., 0.));
            ui.painter().stroke(a, 12., 1., tone(0.16));
            text(ui, a.shrink2(vec2(16., 0.)), tr("Gradient"), 15., Weight::Semibold, WHITE);
            let mut palette = self.extra.custom_colors;
            for (label, rgb) in [
                (tr("Gradient top"), &mut palette.top),
                (tr("Gradient bottom"), &mut palette.bottom),
                (tr("Accent color"), &mut palette.accent),
            ] {
                let b = self.setting_with(ui, label, 140.);
                let mut color = Color::hex(*rgb);
                let r = ui.in_rect(label, sub(b, 94., 2., 46., 30.), |ui| ui.color_picker(&mut color));
                ui.ctx.access_label(r.id, label);
                *rgb = color.to_hex();
                text(ui, sub(b, 0., 0., 90., 34.), &format!("#{:06X}", *rgb), 14., Weight::Medium, MUTED);
            }
            let a = row(ui, 36.);
            if pill(ui, "reset-colors", sub(a, 0., 0., 156., 36.), tr("Reset colors"), None, false) {
                palette = Palette::default();
            }
            if palette != self.extra.custom_colors {
                self.extra.custom_colors = palette;
                self.v.color_dirty = true;
                ui.ctx.request_repaint();
            }
        }
    }

    /// Whole themes: those that come with the app, and those of the listener.
    pub fn theme_gallery(&mut self, ui: &mut Ui) {
        let now = self.extra.skin.unwrap_or_default();
        let on = self.effective_theme();
        // Liquid Glass has the themes of the app. One that somebody made for it before stays while it is chosen.
        let own = self.themes.list.iter().filter(|t| css::spotify() || t.id == on);
        let all: Vec<_> = own
            .chain(gallery::all())
            .map(|t| {
                let skin = self.themes.layout(&t.id).unwrap_or(now);
                Card { id: &t.id, name: &t.name, colors: Base::File(t.colors).colors(skin), skin }
            })
            .collect();
        if let Some(id) = cards(ui, on, THEMES_IN_ROW, &all) {
            self.set_theme(ui.ctx, &id);
        }
        self.own_themes(ui);
    }
    /// Whether the chosen theme is one of the gallery, and not only colors.
    pub fn whole_theme(&self) -> bool {
        self.themes.find(self.effective_theme()).is_some()
    }
    /// Goes back to one of the two versions of the interface itself.
    pub fn leave_gallery(&mut self, ctx: &mut Context, skin: Skin) {
        self.v.gallery = false;
        if self.whole_theme() {
            self.set_theme(ctx, "");
        }
        self.set_skin(ctx, skin)
    }

    pub fn background_settings(&mut self, ui: &mut Ui) {
        ui.space(6.);
        if self.setting_switch(ui, tr("Dynamic accent from cover art"), self.extra.dynamic_accent) {
            self.extra.dynamic_accent ^= true;
            if !self.extra.dynamic_accent {
                self.v.dynamic_accent_color = None;
                css::set_dynamic_accent(None);
            }
            self.save();
            ui.ctx.request_repaint();
        }
        settings::setting_hint(ui, tr("Match buttons, highlights, and progress bars to the playing album cover."));
        if self.extra.dynamic_accent {
            let sb = self.setting(ui, tr("Apply cover theme to"));
            let slabels = DynamicThemeScope::ALL.map(|(_, label)| tr(label));
            let mut sidx = DynamicThemeScope::ALL
                .iter()
                .position(|(s, _)| *s == self.extra.dynamic_theme_scope)
                .unwrap_or(0);
            if ui
                .in_rect("dynamic-theme-scope", sb, |ui| {
                    ui.add(Segmented::new(&mut sidx, &slabels).width(sb.width()))
                })
                .changed()
            {
                self.extra.dynamic_theme_scope = DynamicThemeScope::ALL[sidx].0;
                self.save();
                ui.ctx.request_repaint();
            }
        }
        if !css::spotify() && self.extra.graphics != Graphics::Off && !self.has_background() {
            if self.setting_switch(ui, tr("Moving background"), self.extra.moving_background) {
                self.extra.moving_background ^= true;
                self.save()
            }
            settings::setting_hint(ui, tr("The colors of the playing song drift slowly while the window is in front. Uses more of the GPU."));
            if self.extra.moving_background {
                let b = self.setting(ui, tr("Background motion"));
                let labels = BackgroundMotionStyle::ALL.map(|(_, label)| tr(label));
                let mut idx = BackgroundMotionStyle::ALL
                    .iter()
                    .position(|(s, _)| *s == self.extra.moving_background_style)
                    .unwrap_or(0);
                if ui
                    .in_rect("moving-background-style", b, |ui| {
                        ui.add(Segmented::new(&mut idx, &labels).width(b.width()))
                    })
                    .changed()
                {
                    self.extra.moving_background_style = BackgroundMotionStyle::ALL[idx].0;
                    self.save();
                    ui.ctx.request_repaint();
                }
                settings::setting_hint(
                    ui,
                    match self.extra.moving_background_style {
                        BackgroundMotionStyle::Classic => tr("Subtle low-FPS drift and gentle color glow."),
                        BackgroundMotionStyle::Fluid => tr("Smooth 30 FPS fluid color orbs inspired by animated album art."),
                    },
                );
            }
        }
        if !css::spotify() && self.extra.graphics != Graphics::Off {
            let custom_glass = self.extra.glass_blur.is_some()
                || self.extra.glass_opacity.is_some()
                || self.extra.glass_tint_strength.is_some();
            let glass_state = if custom_glass { tr("Custom") } else { tr("Default") };
            if self.fold(ui, "glass-tuning", tr("Glass appearance"), glass_state) {
                self.fold_body(ui, |this, ui| {
                    let mut blur = this.extra.glass_blur.unwrap_or(ui.ctx.theme.thick.blur).clamp(0., 64.);
                    let blur_rect = this.setting(ui, tr("Glass blur"));
                    let blur_r = ui.in_rect("glass-blur-slider", sub(blur_rect, 0., 2., (blur_rect.width() - 56.).max(80.), 32.), |ui| {
                        ui.add(Slider::new(&mut blur, 0.0..=64.0).width((blur_rect.width() - 56.).max(80.)).scale(0.59).step(1.0).tint(accent_color()))
                    });
                    right(ui, sub(blur_rect, blur_rect.width() - 52., 0., 52., 34.), &format!("{:.0} px", blur), 13., Weight::Medium, MUTED);
                    if blur_r.changed() {
                        this.extra.glass_blur = Some(blur.round());
                        if blur_r.held {
                            this.v.color_dirty = true;
                        } else {
                            this.save();
                        }
                    }
                    let mut opacity = (this.extra.glass_opacity.unwrap_or(ui.ctx.theme.glass_tint) * 100.).clamp(0., 100.);
                    let op_rect = this.setting(ui, tr("Glass opacity"));
                    let op_r = ui.in_rect("glass-opacity-slider", sub(op_rect, 0., 2., (op_rect.width() - 56.).max(80.), 32.), |ui| {
                        ui.add(Slider::new(&mut opacity, 0.0..=100.0).width((op_rect.width() - 56.).max(80.)).scale(0.59).step(1.0).tint(accent_color()))
                    });
                    right(ui, sub(op_rect, op_rect.width() - 52., 0., 52., 34.), &format!("{:.0}%", opacity), 13., Weight::Medium, MUTED);
                    if op_r.changed() {
                        this.extra.glass_opacity = Some((opacity.round() / 100.).clamp(0., 1.));
                        if op_r.held {
                            this.v.color_dirty = true;
                        } else {
                            this.save();
                        }
                    }
                    let mut tint = (this.extra.glass_tint_strength.unwrap_or(0.) * 100.).clamp(0., 100.);
                    let tint_rect = this.setting(ui, tr("Glass tint"));
                    let tint_r = ui.in_rect("glass-tint-slider", sub(tint_rect, 0., 2., (tint_rect.width() - 56.).max(80.), 32.), |ui| {
                        ui.add(Slider::new(&mut tint, 0.0..=100.0).width((tint_rect.width() - 56.).max(80.)).scale(0.59).step(1.0).tint(accent_color()))
                    });
                    right(ui, sub(tint_rect, tint_rect.width() - 52., 0., 52., 34.), &format!("{:.0}%", tint), 13., Weight::Medium, MUTED);
                    if tint_r.changed() {
                        this.extra.glass_tint_strength = Some((tint.round() / 100.).clamp(0., 1.));
                        if tint_r.held {
                            this.v.color_dirty = true;
                        } else {
                            this.save();
                        }
                    }
                    if custom_glass {
                        let reset_row = row(ui, 34.);
                        let rw = button_width(ui, tr("Reset glass"), 13., 28., 96.);
                        if pill(ui, "reset-glass-sliders", sub(reset_row, reset_row.width() - rw, 1., rw, 30.), tr("Reset glass"), None, false) {
                            this.extra.glass_blur = None;
                            this.extra.glass_opacity = None;
                            this.extra.glass_tint_strength = None;
                            this.save();
                            ui.ctx.request_repaint();
                        }
                    }
                });
            }
        }
        // Audio visualizer style & color controls (shown in Full-Screen Mode).
        {
            let active_style = if self.extra.stage_visualizer {
                self.extra.visualizer_style
            } else {
                VisualizerStyle::Off
            };
            let vis_state = VisualizerStyle::ALL
                .iter()
                .find(|(s, _)| *s == active_style)
                .map_or(tr("Off"), |(_, label)| tr(label));
            if self.fold(ui, "visuals-tuning", tr("Visualizer and cover"), vis_state) {
                self.fold_body(ui, |this, ui| {
                    let b = this.setting(ui, tr("Visualizer"));
                    let labels = VisualizerStyle::ALL.map(|(_, label)| tr(label));
                    let mut idx = VisualizerStyle::ALL
                        .iter()
                        .position(|(s, _)| *s == active_style)
                        .unwrap_or(4);
                    if ui
                        .in_rect("visualizer-style", b, |ui| {
                            ui.add(Segmented::new(&mut idx, &labels).width(b.width()))
                        })
                        .changed()
                    {
                        let next = VisualizerStyle::ALL[idx].0;
                        this.extra.visualizer_style = next;
                        this.extra.stage_visualizer = next != VisualizerStyle::Off;
                        if !this.extra.stage_visualizer {
                            this.v.stage.vis_levels.clear();
                        }
                        this.save();
                        ui.ctx.request_repaint();
                    }
                    if this.extra.stage_visualizer && this.extra.visualizer_style != VisualizerStyle::Off {
                        let cb = this.setting(ui, tr("Visualizer color"));
                        let clabels = VisualizerColor::ALL.map(|(_, label)| tr(label));
                        let mut cidx = VisualizerColor::ALL
                            .iter()
                            .position(|(c, _)| *c == this.extra.visualizer_color)
                            .unwrap_or(0);
                        if ui
                            .in_rect("visualizer-color", cb, |ui| {
                                ui.add(Segmented::new(&mut cidx, &clabels).width(cb.width()))
                            })
                            .changed()
                        {
                            this.extra.visualizer_color = VisualizerColor::ALL[cidx].0;
                            this.save();
                            ui.ctx.request_repaint();
                        }
                    }
                    let sb = this.setting(ui, tr("Cover shape"));
                    let slabels = CoverShape::ALL.map(|(_, label)| tr(label));
                    let mut sidx = CoverShape::ALL
                        .iter()
                        .position(|(s, _)| *s == this.extra.cover_shape)
                        .unwrap_or(1);
                    if ui
                        .in_rect("cover-shape", sb, |ui| {
                            ui.add(Segmented::new(&mut sidx, &slabels).width(sb.width()))
                        })
                        .changed()
                    {
                        this.extra.cover_shape = CoverShape::ALL[sidx].0;
                        this.save();
                        ui.ctx.request_repaint();
                    }
                });
            }
        }
        self.desktop_settings(ui);

        // Custom background image (works in both Liquid Glass and Mystify layouts).
        let has_bg = self.extra.custom_background.is_some();
        let bg_state = if has_bg { tr("Active") } else { tr("Default") };
        if self.fold(ui, "custom-bg", tr("Custom background"), bg_state) {
            self.fold_body(ui, |this, ui| {
                if let Some(path) = this.extra.custom_background.clone() {
                    let preview_row = row(ui, 68.);
                    {
                        let mut p = ui.painter();
                        p.fill(preview_row, 12., tone(0.04));
                        p.stroke(preview_row, 12., 1., tone(0.09));
                    }
                    let thumb = sub(preview_row, 8., 8., 96., 52.);
                    let art = custom_background_art(&path);
                    this.cover(ui, thumb, &art, false, Icon::Photo);
                    let change_w = button_width(ui, tr("Change image…"), 13.5, 38., 138.);
                    let remove_w = button_width(ui, tr("Remove"), 13.5, 38., 98.);
                    let rx = preview_row.width() - remove_w - 10.;
                    if pill(ui, "custom-bg-remove", sub(preview_row, rx, 16., remove_w, 36.), tr("Remove"), Some(Icon::Trash), false) {
                        this.set_custom_background(ui.ctx, None);
                    }
                    let cx = (rx - change_w - 8.).max(114.);
                    if pill(ui, "custom-bg-change", sub(preview_row, cx, 16., change_w, 36.), tr("Change image…"), Some(Icon::Photo), false) {
                        this.jobs.pick_background();
                    }
                    let dim_slot = this.setting_with(ui, tr("Background dim"), 230.);
                    let mut dim = this.extra.custom_background_dim.min(85) as f32;
                    let track = sub(dim_slot, 0., 1., (dim_slot.width() - 52.).max(40.), 32.);
                    let r = ui.in_rect("custom-bg-dim", track, |ui| {
                        ui.add(Slider::new(&mut dim, 0.0..=85.0).step(1.).width(track.width()).scale(0.72).tint(accent_color()))
                    });
                    ui.ctx.access_label(r.id, tr("Background dim"));
                    right(ui, sub(dim_slot, dim_slot.width() - 48., 0., 48., 34.), &format!("{dim:.0}%"), 13.5, Weight::Semibold, WHITE);
                    if r.changed() {
                        this.extra.custom_background_dim = dim.round().clamp(0., 85.) as u8;
                        this.v.color_dirty = true;
                        ui.ctx.request_repaint();
                    }
                } else {
                    let a = row(ui, 38.);
                    let w = button_width(ui, tr("Choose image…"), 14., 40., 164.);
                    if pill(ui, "custom-bg-pick", sub(a, 0., 0., w, 38.), tr("Choose image…"), Some(Icon::Photo), false) {
                        this.jobs.pick_background();
                    }
                }
                settings::setting_hint(ui, tr("Use a custom wallpaper image in both Liquid Glass and yub4-tify layouts."));
            });
        }
    }

    pub fn theme_base(&self) -> Base {
        let id = self.effective_theme();
        self.themes.base_with(
            id,
            self.extra.custom_colors,
            self.extra.theme_schemes.get(id).map(String::as_str),
            self.extra.theme_settings.get(id),
        )
    }

    /// What Settings calls the chosen theme.
    pub fn theme_name(&self) -> String {
        match self.extra.theme.as_str() {
            "custom" => tr("Custom theme").to_owned(),
            id => match self.themes.find(id) {
                Some(theme) => theme.name.clone(),
                None => find(id).map_or(tr("Default"), |t| t.name).to_owned(),
            },
        }
    }

    pub fn set_theme(&mut self, ctx: &mut Context, id: &str) {
        self.manual_theme();
        self.extra.theme = id.to_owned();
        if let Some(skin) = self.themes.layout(id).filter(|s| *s != self.extra.skin.unwrap_or_default()) {
            self.set_skin(ctx, skin);
        }
        css::set_base(self.theme_base());
        self.save();
        ctx.request_repaint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn contrast(a: u32, b: u32) -> f32 {
        let light = |hex: u32| {
            let part = |shift: u32| {
                let v = (hex >> shift & 255) as f32 / 255.;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_theme_can_be_read() {
        for p in PRESETS {
            let check = |what: &str, a, b, least: f32| {
                let c = contrast(a, b);
                assert!(c >= least, "{}: {what} is {c:.2}:1", p.name);
            };
            check("text on cards", p.text, p.raised, 7.);
            check("text on menus", p.text, p.hover, 4.5);
            check("grey text on panels", p.muted, p.panel, 4.5);
            check("grey text on cards", p.muted, p.raised, 4.5);
            check("accent on panels", p.accent, p.panel, 4.5);
            check("icon on the play button", p.base, p.accent, 4.5);
        }
    }

    /// Yu Gothic of Windows is a font of medium weight with Cyrillic letters. One like it must not
    /// take the menus over.
    #[test]
    fn medium_cyrillic_stays_in_the_font_of_the_app() {
        let mut other = include_bytes!("../../../assets/fonts/SpotifyMixUI-Cyrl-Bold.ttf").to_vec();
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>();
        let (name, new) = (utf16("Spotify"), utf16("Another"));
        while let Some(at) = other.windows(name.len()).position(|w| w == name) {
            other[at..at + name.len()].copy_from_slice(&new);
        }
        let os2 = other.windows(4).position(|w| w == b"OS/2").unwrap() + 8;
        let os2 = u32::from_be_bytes(other[os2..os2 + 4].try_into().unwrap()) as usize;
        other[os2 + 4..os2 + 6].copy_from_slice(&500u16.to_be_bytes());

        let mut ctx = Context::new();
        ctx.text.add_font(other);
        add_fonts(&mut ctx);
        for text in ["Воспроизвести", "Запускать yub4-tify при входе в Windows", "Ой\u{301}, «ёж»…"] {
            let regular = ctx.measure(text, 15., Weight::Regular);
            assert_eq!(ctx.measure(text, 15., Weight::Medium), regular, "{text}");
        }
    }

    #[test]
    fn ids_are_unique_and_an_unknown_one_is_the_default() {
        let mut ids: Vec<_> = PRESETS.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PRESETS.len());
        assert!(find("").is_none() && find("from-a-newer-version").is_none());
        let extra: Extras = serde_json::from_str(r#"{"theme":"from-a-newer-version"}"#).unwrap();
        assert_eq!(extra.theme, "from-a-newer-version", "kept for the version that knows it");
    }

    #[test]
    fn own_css_goes_over_a_theme_and_a_theme_over_the_version() {
        let nord = find("nord").unwrap();
        for skin in Skin::ALL.map(|s| s.0) {
            css::set_skin(skin);
            css::set_base(Base::Preset(nord));
            css::set_active(CustomTheme { accent: Some(Color::hex(0xff0000)), ..Default::default() });
            let t = css::active();
            assert_eq!(t.accent, Some(Color::hex(0xff0000)));
            assert_eq!((t.text, t.panel), (Some(Color::hex(nord.text)), Some(Color::hex(nord.panel))));
            css::set_base(Base::Plain);
            assert_ne!(css::active().panel, Some(Color::hex(nord.panel)));
            css::set_active(CustomTheme::default());
        }
        css::set_skin(Skin::Glass);
    }
}

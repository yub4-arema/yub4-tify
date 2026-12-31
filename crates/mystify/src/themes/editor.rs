//! The part of Settings that makes and changes theme files.
use super::*;
use files::Theme;

const GUIDE: &str = include_str!("../../../../docs/themes.md");
type Hue = (&'static str, &'static str, fn(&CustomTheme) -> Option<Color>, Color);
/// Label, variable, field, and what is there without a theme.
const HUES: [Hue; 14] = [
    ("Background, top", "--bg-top", |t| t.bg_top, Color::hex(0x211c38)),
    ("Background, bottom", "--bg-bottom", |t| t.bg_bottom, Color::hex(0x090911)),
    ("Accent color", "--accent", |t| t.accent, ACCENT),
    ("Main text", "--text", |t| t.text, WHITE),
    ("Secondary text", "--muted", |t| t.muted, MUTED),
    ("Panels", "--panel", |t| t.panel, Color::hex(0x121212)),
    ("Line around panels", "--panel-border", |t| t.panel_border, Color::hex(0x2a2a2a)),
    ("Cards on panels", "--raised", |t| t.raised, Color::hex(0x1f1f1f)),
    ("Cards under the pointer", "--hover", |t| t.hover, Color::hex(0x2a2a2a)),
    ("Menus and dialogs", "--popup", |t| t.popup, Color::hex(0x282828)),
    ("Buttons", "--button-bg", |t| t.button_bg, Color::hex(0x2a2a2a)),
    ("Text on buttons", "--button-color", |t| t.button_color, WHITE),
    ("Play button", "--play-bg", |t| t.play_bg, WHITE),
    ("Icon on the play button", "--play-color", |t| t.play_color, INK),
];
struct Size {
    label: &'static str,
    variable: &'static str,
    field: fn(&CustomTheme) -> Option<f32>,
    /// What is there without a theme.
    usual: fn(&Look) -> f32,
    range: std::ops::RangeInclusive<f32>,
}
const SIZES: [Size; 8] = [
    Size { label: "Panel corners", variable: "--panel-radius", field: |t| t.panel_radius, usual: |l| l.radius, range: 0.0..=40. },
    Size { label: "Card corners", variable: "--card-radius", field: |t| t.card_radius, usual: |_| 12., range: 0.0..=30. },
    Size { label: "Button corners", variable: "--button-radius", field: |t| t.button_radius, usual: |_| 20., range: 0.0..=20. },
    Size { label: "Cover corners", variable: "--cover-radius", field: |t| t.cover_radius, usual: |_| 8., range: 0.0..=40. },
    Size { label: "Space between panels", variable: "--gap", field: |t| t.gap, usual: |l| l.gap, range: 4.0..=28. },
    Size { label: "Height of songs", variable: "--row-height", field: |t| t.row_height, usual: |l| l.row, range: 38.0..=64. },
    Size { label: "Size of covers", variable: "--cover-size", field: |t| t.cover_size, usual: |l| l.card, range: 120.0..=260. },
    Size { label: "Glass blur", variable: "--blur", field: |t| t.blur, usual: |l| l.blur, range: 0.0..=48. },
];

/// Labels for [`css::PARTS`] and their values, in the same order.
const PARTS: [(&str, &[&str]); css::PARTS.len()] = [
    ("Place of the player", &["Bottom", "Top"]),
    ("Frame around the player", &["Off", "On"]),
    ("Names on panels", &["Off", "On"]),
    ("Song lists", &["Plain", "Lines", "Stripes"]),
    ("Letters of titles", &["Normal", "AA", "aa"]),
    ("Cover in the player", &["Square", "Record"]),
    ("Album in the player", &["Off", "On"]),
    ("Cover behind the app", &["Off", "On", "Moving"]),
    ("Place of the library", &["Left", "Right"]),
    ("Frosted card", &["Off", "On"]),
];

fn css_color(c: Color) -> String {
    let alpha = (c.a.clamp(0., 1.) * 255.).round() as u8;
    if alpha == 255 { format!("#{:06x}", c.to_hex()) } else { format!("#{:06x}{alpha:02x}", c.to_hex()) }
}
/// The variables of `theme`, a line each.
pub fn written(theme: &CustomTheme) -> String {
    let glow = theme.bg_glow.map(|c| ("--bg-glow", css_color(c)));
    let hues = HUES.iter().filter_map(|(_, variable, field, _)| Some((*variable, css_color(field(theme)?))));
    let sizes = SIZES.iter().filter_map(|s| Some((s.variable, format!("{}px", (s.field)(theme)?))));
    let tint = theme.page_tint.map(|t| ("--page-tint", format!("{:.0}%", t * 100.)));
    let parts = theme.parts.written().map(|(variable, value)| (variable, value.to_owned()));
    hues.chain(glow).chain(sizes).chain(tint).chain(parts).map(|(variable, value)| format!("  {variable}: {value};\n")).collect()
}

/// The guide goes next to the themes. Returns where it is.
fn write_guide() -> PathBuf {
    let guide = folder().join("README.md");
    let _ = std::fs::create_dir_all(folder()).and_then(|()| std::fs::write(&guide, GUIDE));
    guide
}
fn about(ui: &mut Ui, a: Rect, theme: &Theme) {
    text(ui, sub(a, 0., 0., a.width(), 22.), &theme.name, 15., Weight::Semibold, WHITE);
    text(ui, sub(a, 0., 21., a.width(), 20.), &theme.about, 13., Weight::Regular, MUTED);
}

/// WCAG 2.1 contrast ratio between two colors (`1.0` to `21.0`).
pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    let la = a.luma();
    let lb = b.luma();
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

impl Desk {
    /// Makes, adds and changes the listener's own themes. That is for the Mystify layout only.
    pub(super) fn own_themes(&mut self, ui: &mut Ui) {
        ui.space(2.);
        let on = self.effective_theme().to_owned();
        if let Some(theme) = self.themes.find(&on).cloned() {
            self.theme_schemes_and_settings(ui, &theme);
        }
        if !css::spotify() {
            if let Some(theme) = self.themes.find(&on).cloned() {
                let a = row(ui, 42.);
                about(ui, a, &theme);
                self.theme_script(ui);
            }
            return settings::setting_hint(ui, tr("To make a theme of your own, switch to the yub4-tify layout."));
        }
        // Community sharing shortcut + Install theme from URL.
        let url_row = row(ui, 36.);
        let comm_w = button_width(ui, tr("Browse community"), 12.5, 42., 148.);
        let inst_w = button_width(ui, tr("Install"), 12.5, 36., 82.);
        let input_w = (url_row.width() - comm_w - inst_w - 16.).max(100.);
        let ur = ui.in_rect("theme-install-url", sub(url_row, 0., 1., input_w, 34.), |ui| {
            ui.add(
                TextEdit::new(&mut self.v.theme_install_url)
                    .hint("https://…/theme.css")
                    .width(input_w),
            )
        });
        self.v.editing |= ur.focused;
        let can_install = !self.v.theme_install_url.trim().is_empty();
        if pill(
            ui,
            "theme-install-go",
            sub(url_row, input_w + 8., 1., inst_w, 34.),
            tr("Install"),
            Some(Icon::Download),
            can_install,
        ) && can_install
        {
            let url = std::mem::take(&mut self.v.theme_install_url);
            self.jobs.install_from_url(url, true, None);
        }
        if pill(
            ui,
            "theme-browse-community",
            sub(url_row, url_row.width() - comm_w, 1., comm_w, 34.),
            tr("Browse community"),
            Some(Icon::ArrowsOut),
            false,
        ) {
            ui.ctx
                .host_commands
                .push(rust_glass::context::HostCommand::OpenUrl(extensions::DISCUSSIONS_URL.into()));
        }
        let a = row(ui, 38.);
        let w = ((a.width() - 16.) / 3.).min(172.);
        let slot = |n: f32| sub(a, n * (w + 8.), 0., w, 38.);
        self.v.settings_find.mark(ui, slot(0.), tr("New theme"));
        if pill(ui, "new-theme", slot(0.), tr("New theme"), Some(Icon::Plus), false) {
            self.new_theme(ui.ctx);
            if let Some(theme) = self.themes.own(self.effective_theme()) {
                write_guide();
                css::open_file(&folder().join(&theme.file));
            }
        }
        if pill(ui, "add-theme", slot(1.), tr("Add theme…"), Some(Icon::Download), false) {
            self.jobs.pick_theme();
        }
        if pill(ui, "themes-folder", slot(2.), tr("Themes folder"), Some(Icon::Folder), false) {
            css::open_folder(&write_guide());
        }
        settings::setting_hint(ui, tr("New theme opens a file with the look you have now. The app follows each time you save it. To add a theme from someone else, drop its file on this window."));
        if let Some(theme) = self.themes.own(&on).cloned() {
            self.edit_theme(ui, theme);
        } else if let Some(theme) = self.themes.find(&on).cloned() {
            let a = row(ui, 42.);
            let label = tr("Change a copy");
            let w = button_width(ui, label, 14., 40., 150.);
            about(ui, sub(a, 0., 0., a.width() - w - 12., 42.), &theme);
            if pill(ui, "copy-theme", sub(a, a.width() - w, 2., w, 38.), label, Some(Icon::Pencil), false) {
                self.copy_theme(ui.ctx, &theme.id);
            }
            self.theme_script(ui);
        }
    }
    fn theme_schemes_and_settings(&mut self, ui: &mut Ui, theme: &Theme) {
        if theme.schemes.len() >= 2 {
            let labels: Vec<&str> = theme.schemes.iter().map(|(n, _)| n.as_str()).collect();
            let current = self
                .extra
                .theme_schemes
                .get(&theme.id)
                .map(String::as_str);
            let mut idx = current
                .and_then(|c| theme.schemes.iter().position(|(n, _)| n == c))
                .unwrap_or(0);
            let b = self.setting(ui, tr("Color scheme"));
            if ui
                .in_rect("theme-color-scheme", b, |ui| {
                    ComboBox::new(&mut idx, &labels).width(b.width()).show(ui)
                })
            {
                if let Some((name, _)) = theme.schemes.get(idx) {
                    self.extra.theme_schemes.insert(theme.id.clone(), name.clone());
                    css::set_base(self.theme_base());
                    self.save();
                    ui.ctx.request_repaint();
                }
            }
        }
        if !theme.settings.is_empty() {
            if self.fold(ui, "theme-declared-settings", tr("Theme settings"), "") {
                self.fold_body(ui, |this, ui| {
                    let mut changed = false;
                    for s in &theme.settings {
                        let stored = this
                            .extra
                            .theme_settings
                            .get(&theme.id)
                            .and_then(|m| m.get(&s.key))
                            .cloned();
                        match &s.kind {
                            files::ThemeSettingKind::Slider { min, max, default, unit } => {
                                let mut val = stored
                                    .as_deref()
                                    .and_then(|raw| raw.strip_suffix(unit.as_str()).unwrap_or(raw).trim().parse::<f32>().ok())
                                    .unwrap_or(*default)
                                    .clamp(*min, *max);
                                let b = this.setting_with(ui, &s.label, 230.);
                                let track = sub(b, 0., 1., (b.width() - 56.).max(40.), 32.);
                                let r = ui.in_rect(("theme-set", &s.key), track, |ui| {
                                    ui.add(Slider::new(&mut val, *min..=*max).step(1.).width(track.width()).scale(0.72).tint(accent_color()))
                                });
                                right(ui, sub(b, b.width() - 52., 0., 52., 34.), &format!("{val:.0}{unit}"), 13., Weight::Semibold, WHITE);
                                if r.changed() {
                                    this.extra
                                        .theme_settings
                                        .entry(theme.id.clone())
                                        .or_default()
                                        .insert(s.key.clone(), format!("{val:.0}{unit}"));
                                    changed = true;
                                }
                            }
                            files::ThemeSettingKind::Toggle { default } => {
                                let cur = stored
                                    .as_deref()
                                    .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                                    .unwrap_or(*default);
                                if this.keyed_switch(ui, &format!("theme-toggle-{}", s.key), &s.label, cur) {
                                    this.extra
                                        .theme_settings
                                        .entry(theme.id.clone())
                                        .or_default()
                                        .insert(s.key.clone(), if cur { "0" } else { "1" }.to_owned());
                                    changed = true;
                                }
                            }
                            files::ThemeSettingKind::Color { default } => {
                                let raw = stored.as_deref().unwrap_or(default.as_str());
                                let mut color = css::parse_color(raw).unwrap_or(accent_color());
                                let b = this.setting_with(ui, &s.label, 148.);
                                text(ui, sub(b, 0., 0., 92., 34.), &format!("#{:06X}", color.to_hex()), 13., Weight::Medium, MUTED);
                                let r = ui.in_rect(("theme-color", &s.key), sub(b, 98., 2., 46., 30.), |ui| ui.color_picker(&mut color));
                                if r.changed() {
                                    this.extra
                                        .theme_settings
                                        .entry(theme.id.clone())
                                        .or_default()
                                        .insert(s.key.clone(), format!("#{:06X}", color.to_hex()));
                                    changed = true;
                                }
                            }
                        }
                    }
                    if changed {
                        css::set_base(this.theme_base());
                        this.save();
                        ui.ctx.request_repaint();
                    }
                });
            }
        }
    }
    fn edit_theme(&mut self, ui: &mut Ui, theme: Theme) {
        let mut next = theme.clone();
        let a = row(ui, 38.);
        let w = ((a.width() - 16.) / 3.).min(172.);
        let slot = |n: f32| sub(a, n * (w + 8.), 0., w, 38.);
        if pill(ui, "share-theme", slot(1.), tr("Copy theme"), Some(Icon::Copy), false) {
            ui.ctx.copy_text(theme.source.clone());
            ui.ctx.toast(Some(Icon::Check), tr("Theme copied. Others paste it into yub4-tify with Ctrl+V."));
        }
        if pill(ui, "theme-file", slot(0.), tr("Edit code"), Some(Icon::Pencil), true) {
            css::open_file(&folder().join(&theme.file));
        }
        if pill(ui, "remove-theme", slot(2.), tr("Remove theme"), Some(Icon::Trash), false) {
            self.remove_theme(ui.ctx, &theme.id);
        }
        let mut name = theme.name.clone();
        let b = self.setting(ui, tr("Theme name"));
        let r = ui.in_rect("theme-name", b, |ui| ui.add(TextEdit::new(&mut name).width(b.width())));
        ui.ctx.access_label(r.id, tr("Theme name"));
        self.v.editing |= r.focused;
        if name != theme.name && !name.trim().is_empty() {
            next.rename(&name);
        }
        if !theme.author.is_empty() {
            settings::setting_hint(ui, &tf("Made by {name}", &[("name", &theme.author)]));
        }
        if !theme.update_url.is_empty() && action(ui, tr("Check for update"), Icon::Download, false) {
            self.jobs.install_from_url(theme.update_url.clone(), true, Some(theme.file.clone()));
        }
        self.theme_script(ui);
        if self.fold(ui, "theme-pickers", tr("Change without code"), "") {
            self.theme_pickers(ui, &theme, &mut next);
        }
        if next != theme {
            self.themes.change(&theme.id, |t| *t = next);
            ui.ctx.request_repaint();
        }
    }
    /// The colors, sizes and parts of a theme for those who don't write code.
    fn theme_pickers(&mut self, ui: &mut Ui, theme: &Theme, next: &mut Theme) {
        if theme.script.is_some() {
            settings::setting_hint(ui, tr("The script of this theme can change what you set here."));
        }
        let now = Base::File(theme.colors).colors(Skin::Spotify);
        let fg = now.text.unwrap_or(WHITE);
        let bg = now.panel.unwrap_or(Color::hex(0x121212));
        let ratio = contrast_ratio(fg, bg);
        let contrast_msg = if ratio >= 4.5 {
            format!("Contrast {ratio:.1}:1 · {}", tr("Pass"))
        } else {
            format!("Contrast {ratio:.1}:1 · {}", tr("Low contrast"))
        };
        let contrast_col = if ratio >= 4.5 { Color::hex(0x3ad27a) } else { Color::hex(0xf5b942) };
        let cr = row(ui, 20.);
        text(ui, cr, &contrast_msg, 12., Weight::Medium, contrast_col);
        if self.fold(ui, "theme-colors", tr("Colors"), "") {
            self.fold_body(ui, |this, ui| {
                for (label, variable, field, usual) in HUES.into_iter() {
                    let label = tr(label);
                    let b = this.setting_with(ui, label, 140.);
                    let mut color = field(&now).unwrap_or(usual);
                    text(ui, sub(b, 0., 0., 90., 34.), &format!("#{:06X}", color.to_hex()), 14., Weight::Medium, MUTED);
                    let r = ui.in_rect(variable, sub(b, 94., 2., 46., 30.), |ui| ui.color_picker(&mut color));
                    ui.ctx.access_label(r.id, label);
                    if r.changed() {
                        next.set(variable, &css_color(color));
                    }
                }
            });
        }
        if self.fold(ui, "theme-sizes", tr("Shapes and sizes"), "") {
            let look = Look::of(Skin::Spotify);
            self.fold_body(ui, |this, ui| {
                for s in SIZES.iter().filter(|s| s.variable != "--blur") {
                    let label = tr(s.label);
                    let b = this.setting_with(ui, label, 230.);
                    let mut value = (s.field)(&now).unwrap_or_else(|| (s.usual)(&look));
                    let track = sub(b, 0., 1., (b.width() - 48.).max(40.), 32.);
                    let r = ui.in_rect(s.variable, track, |ui| {
                        ui.add(Slider::new(&mut value, s.range.clone()).step(1.).width(track.width()).scale(0.72).tint(accent_color()))
                    });
                    ui.ctx.access_label(r.id, label);
                    right(ui, sub(b, b.width() - 44., 0., 44., 34.), &format!("{value:.0}"), 13.5, Weight::Semibold, WHITE);
                    if r.changed() {
                        next.set(s.variable, &format!("{value:.0}px"));
                    }
                }
            });
        }
        if self.fold(ui, "theme-parts", tr("Arrangement"), "") {
            self.fold_body(ui, |this, ui| {
                for (n, (label, choices)) in PARTS.iter().enumerate() {
                    let b = this.setting(ui, tr(label));
                    let mut on = now.parts.at(n);
                    let labels: Vec<_> = choices.iter().map(|c| tr(c)).collect();
                    let (variable, values) = css::PARTS[n];
                    if ui.in_rect(variable, b, |ui| ui.add(Segmented::new(&mut on, &labels).width(b.width()))).changed() {
                        next.set(variable, values[on]);
                    }
                }
            });
        }
        let mut font = theme.font.clone().unwrap_or_default();
        let before = font.clone();
        let b = self.setting(ui, tr("Font"));
        let r = ui.in_rect("theme-font", b, |ui| ui.add(TextEdit::new(&mut font).hint(FONT).width(b.width())));
        ui.ctx.access_label(r.id, tr("Font"));
        self.v.editing |= r.focused;
        if font != before {
            font.retain(|c| !matches!(c, '"' | ';' | '{' | '}' | '\n'));
            next.set("--font", &format!("\"{font}\""));
        }
        settings::setting_hint(ui, tr("The name of a font installed on this computer. Leave it empty for the usual one."));
    }
}

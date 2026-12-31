//! The choice between the two versions of the interface, on the first start and in Settings.
use super::*;

/// A version in a few strokes.
fn preview(ui: &mut Ui, a: Rect, skin: Skin) {
    let k = a.width() / 100.;
    let at = |x: f32, y: f32, w: f32, h: f32| sub(a, x * k, y * k, w * k, h * k);
    let line = Color::white(0.32);
    let mut p = ui.painter();
    match skin {
        Skin::Spotify => {
            let panel = Color::hex(0x121212);
            p.fill(a, 6., Color::hex(0));
            p.fill(at(40., 2.5, 26., 4.), Corner::Capsule, Color::hex(0x2a2a2a));
            p.fill(at(34., 2.5, 4., 4.), Corner::Capsule, Color::hex(0x2a2a2a));
            p.fill(at(2., 9., 20., 40.), 3., panel);
            p.fill(at(24., 9., 74., 40.), 3., panel);
            p.gradient(at(24., 9., 74., 22.), 3., Color::hex(0x3f6db5), panel, vec2(0., 1.));
            p.fill(at(28., 13., 13., 13.), 2., Color::hex(0x8fb4e8));
            p.fill(at(44., 19., 30., 5.), 2., Color::WHITE);
            p.fill(at(28., 29., 5., 5.), Corner::Capsule, Color::hex(0x1ed760));
            for n in 0..3 {
                p.fill(at(28., 37. + n as f32 * 4., 40., 1.4), 1., line);
            }
            for n in 0..5 {
                p.fill(at(4., 12. + n as f32 * 7., 5., 5.), 1.5, Color::hex(0x3a3a3a));
                p.fill(at(11., 13.8 + n as f32 * 7., 8., 1.4), 1., line);
            }
            p.fill(at(36., 55.5, 28., 1.), 1., line);
            p.fill(at(48., 50.7, 3.6, 3.6), Corner::Capsule, Color::WHITE);
            p.fill(at(3., 51., 6., 6.), 1.5, Color::hex(0x8fb4e8));
        }
        Skin::Glass => {
            let glass = Color::white(0.15);
            p.gradient(a, 6., Color::hex(0x6d55b8), Color::hex(0x1b1a3a), vec2(0.4, 1.));
            p.fill(at(3., 4., 22., 51.), 5., glass);
            p.fill(at(30., 7., 13., 13.), 3., Color::hex(0xe7beff));
            p.fill(at(46., 9., 28., 4.), 2., Color::WHITE);
            for n in 0..5 {
                p.fill(at(30., 24. + n as f32 * 4.4, 50., 1.4), 1., line);
                p.fill(at(6., 9. + n as f32 * 8., 5., 5.), 1.5, Color::white(0.24));
                p.fill(at(13., 10.8 + n as f32 * 8., 9., 1.4), 1., line);
            }
            p.fill(at(34., 45., 58., 9.), Corner::Capsule, Color::white(0.24));
            p.fill(at(36., 46.5, 6., 6.), 2., Color::hex(0xe7beff));
            p.fill(at(60., 46.8, 5.4, 5.4), Corner::Capsule, Color::WHITE);
        }
    }
}
/// Small windows of a few of the themes.
fn themes_preview(ui: &mut Ui, a: Rect) {
    let (w, h) = ((a.width() - 6.) * 0.5, (a.height() - 6.) * 0.5);
    for (n, theme) in themes::shipped().iter().take(4).enumerate() {
        let b = sub(a, (n % 2) as f32 * (w + 6.), (n / 2) as f32 * (h + 6.), w, h);
        themes::preview_file(ui, b, theme);
    }
}

/// What can be chosen as the look of the app.
#[derive(Clone, Copy, PartialEq)]
pub enum Choice {
    Layout(Skin),
    /// One of the themes that set everything.
    Themes,
}
impl Choice {
    const LAYOUTS: [Self; 2] = [Self::Layout(Skin::ALL[0].0), Self::Layout(Skin::ALL[1].0)];
    pub const ALL: [Self; 3] = [Self::LAYOUTS[0], Self::LAYOUTS[1], Self::Themes];
}

/// How tall [`cards`] are when `n` of them get `w`.
pub fn cards_height(w: f32, n: usize) -> f32 {
    ((w - 16. * (n - 1) as f32) / n as f32 - 24.) * 0.6 + 102.
}
/// The choices next to each other. Returns the one that was pressed.
pub fn cards(ui: &mut Ui, a: Rect, choices: &[Choice], on: Option<Choice>) -> Option<Choice> {
    let w = (a.width() - 16. * (choices.len() - 1) as f32) / choices.len() as f32;
    let mut picked = None;
    for (n, &choice) in choices.iter().enumerate() {
        let name = match choice {
            Choice::Layout(skin) => Skin::ALL.iter().find(|s| s.0 == skin).map_or("", |s| s.1),
            Choice::Themes => tr("Themes"),
        };
        let b = sub(a, n as f32 * (w + 16.), 0., w, a.height());
        let (r, h) = hit(ui, ("skin", n), b, name);
        let t = ui.ctx.animate_bool(r.id.with("on"), on == Some(choice), Tuning::SNAP);
        ui.painter().fill(b, 12., Color::white(0.06 + 0.05 * h));
        ui.painter().stroke(b, 12., 2., accent_color().fade(t.max(h * 0.5)));
        let pic = sub(b, 12., 12., w - 24., (w - 24.) * 0.6);
        let what = match choice {
            Choice::Layout(skin) => {
                preview(ui, pic, skin);
                match skin {
                    Skin::Spotify => tr("Looks like the desktop app. Lightest on the GPU."),
                    Skin::Glass => tr("Blurred glass over the artwork."),
                }
            }
            Choice::Themes => {
                themes_preview(ui, pic);
                tr("Ready-made looks, and those you make.")
            }
        };
        text(ui, sub(b, 14., pic.height() + 20., w - 28., 24.), name, 16., Weight::Bold, WHITE);
        let l = clamp(ui, what, 13., Weight::Regular, w - 28., 2);
        ui.painter().text(vec2(b.left() + 14., pic.bottom() + 34.), &l, muted_color());
        if r.clicked() {
            picked = Some(choice)
        }
    }
    picked
}
/// The first thing a new listener sees.
pub fn choose(ctx: &mut Context) -> Option<Skin> {
    let s = ctx.screen;
    let w = (s.width() - 64.).min(820.);
    let h = cards_height(w, 2);
    let area = Rect::from_center_size(s.center(), vec2(w, h + 104.));
    region(ctx, "choose-skin", area, |ui| {
        center(ui, sub(area, 0., 0., w, 44.), tr("How should yub4-tify look?"), 32., Weight::Bold, WHITE);
        center(ui, sub(area, 0., 48., w, 24.), tr("You can switch at any time in Settings."), 15., Weight::Regular, MUTED);
        cards(ui, sub(area, 0., 104., w, h), &Choice::LAYOUTS, None)
    })
    .and_then(|choice| match choice {
        Choice::Layout(skin) => Some(skin),
        Choice::Themes => None,
    })
}
/// Remembers the choice of somebody who has not signed in yet. Afterwards [`Desk::save`] does.
pub fn store(skin: Skin) {
    store_value("skin", serde_json::json!(skin));
}

pub fn store_value(key: &str, value: serde_json::Value) {
    if cfg!(test) { return; }
    let dir = user_data::data_dir();
    let path = dir.join("interface.json");
    let old = std::fs::read(&path).ok();
    let mut all = old.as_ref().and_then(|b| serde_json::from_slice::<serde_json::Map<_, _>>(b).ok()).unwrap_or_else(|| {
        // What cannot be read is kept, like [`Desk::new`] does.
        if old.is_some() {
            let _ = std::fs::copy(&path, path.with_extension("json.bak"));
        }
        Default::default()
    });
    if !all.contains_key("zoom") && !all.contains_key("zoom_percent") {
        all.insert("zoom_percent".into(), serde_json::json!(DEFAULT_ZOOM));
    }
    all.insert(key.into(), value);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(path, serde_json::Value::Object(all).to_string());
}

impl Desk {
    pub fn set_skin(&mut self, ctx: &mut Context, skin: Skin) {
        if css::spotify() && skin != Skin::Spotify && self.editing_mix() {
            self.request_mix_action(mixer::MixAction::ChangeSkin(skin), ctx);
            return;
        }
        self.extra.skin = Some(skin);
        css::set_skin(skin);
        self.look = Look::of(skin).themed(&css::active());
        self.look.apply(ctx);
        // Only one of the two keeps blurred covers.
        self.art.clear(ctx);
        ctx.close_popups();
        // The page this was chosen on would vanish under them.
        self.v.lyrics_open = false;
        if self.v.pane == Pane::Lyrics {
            self.v.pane = Pane::None
        }
        self.save();
        ctx.request_repaint()
    }
}

#[test]
fn a_choice_before_signing_in_keeps_the_other_settings() {
    let before = serde_json::json!({ "skin": Skin::Spotify, "zoom": 1 });
    let extra: Extras = serde_json::from_value(before).unwrap();
    assert_eq!((extra.skin, extra.zoom, extra.lyric_size), (Some(Skin::Spotify), 1, 1));
    assert_eq!(serde_json::from_str::<Extras>("{}").unwrap().skin, None, "older settings ask once");
}

//! The look of yub4-arema.dev, for themes with `--portfolio: on`: a frosted card on Home, in
//! the large player and at the sign-in, over the cover of the song. Everything else is flat, with
//! words and thin lines instead of filled boxes.
use super::*;
use rust_glass::paint::{Feather, Painter};

/// The name of this app.
pub const NAME: &str = "yub4-tify";
/// The theme with this look.
pub const THEME: &str = "gallery:portfolio";
/// The family name of the font of the site, which comes with the app.
pub const FONT: &str = "LINE Seed JP";
/// From the edge of the card to what is on it.
pub const PAD: f32 = 20.;
/// Room above the card on Home.
pub const ABOVE: f32 = 28.;
/// From the card on Home to the first shelf. The scene ends on the way.
pub const BELOW: f32 = 56.;
const RADIUS: f32 = 28.;

/// What is behind the frosted card: the blurred cover of the song, or soft colors without one.
#[derive(Clone, Copy)]
pub struct Scene {
    plain: ImageId,
    /// The cover before, and how much of the new one shows.
    covers: [Option<ImageId>; 2],
    t: f32,
}

pub fn on() -> bool {
    css::spotify() && css::active().parts.get(css::Part::Portfolio) == 1
}
/// The colors without a cover. Two of them are from the palette of the site.
fn soft_colors() -> Vec<u8> {
    const N: usize = 64;
    let spots = [(0.12, 0.2, 0.55, 0xeef279), (0.82, 0.12, 0.6, 0xf2daac), (0.9, 0.85, 0.5, 0xe9b7a6), (0.25, 0.95, 0.55, 0xcfe0d2)];
    (0..N * N).flat_map(|i| {
        let (x, y) = ((i % N) as f32 / N as f32, (i / N) as f32 / N as f32);
        let c = spots.iter().fold(Color::hex(0xf0ede6), |c, &(sx, sy, r, hex)| {
            let d = ((x - sx).powi(2) + (y - sy).powi(2)) / (r * r);
            c.lerp(Color::hex(hex), (-d * 2.5).exp() * 0.8)
        });
        let hex = c.to_hex();
        [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
    }).collect()
}
/// Says which covers are behind the card. They have to stay loaded for the frame.
pub fn set_covers(ctx: &mut Context, covers: [Option<ImageId>; 2], t: f32) {
    let plain = scene(ctx).plain;
    ctx.set(Id::new("portfolio-scene"), Some(Scene { plain, covers, t }))
}
/// Asking in every frame keeps the picture.
pub fn scene(ctx: &mut Context) -> Scene {
    let id = Id::new("portfolio-scene");
    if let Some(scene) = ctx.get::<Option<Scene>>(id) {
        return scene;
    }
    let scene = Scene { plain: ctx.add_image(64, 64, soft_colors()), covers: [None; 2], t: 1. };
    ctx.set(id, Some(scene));
    scene
}
/// Adds the font of the site once a theme asks for it.
pub fn add_font(ctx: &mut Context, family: &str) {
    if family != FONT || ctx.text.has_family(FONT) {
        return;
    }
    for font in [
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/LINESeedJP-Regular.ttf.gz")).as_slice(),
        include_bytes!(concat!(env!("OUT_DIR"), "/fonts/LINESeedJP-Bold.ttf.gz")).as_slice(),
    ] {
        ctx.text.add_font(decompress_gz(font));
    }
}

/// Sets the font where no theme does that yet.
pub fn use_font(ctx: &mut Context) {
    if ctx.text.sans != FONT {
        add_font(ctx, FONT);
        (ctx.text.sans, ctx.text.title) = (FONT.into(), FONT.into());
        ctx.text.add_font(Vec::new());
    }
}

/// Puts this look on a window without a player.
#[cfg(windows)]
pub fn dress(ctx: &mut Context) {
    css::set_skin(Skin::Spotify);
    css::set_base(themes::Library::default().base(THEME, Default::default()));
    Look::of(Skin::Spotify).apply(ctx);
    Graphics::Medium.apply(ctx, false, false);
    css::apply_to_context(ctx, ACCENT)
}
/// The soft colors behind a window with nothing but the card.
pub fn backdrop(ctx: &mut Context) {
    use_font(ctx);
    set_covers(ctx, [None; 2], 1.);
    let (scene, all) = (scene(ctx), ctx.screen);
    paint(&mut ctx.background(), scene, all, 0., 1.)
}

/// The part of a picture that is behind `part` when it covers `area`.
fn behind(area: Rect, part: Rect) -> Rect {
    // Covers are square. They fill the longer side and lose the rest evenly.
    let side = area.width().max(area.height()).max(1.);
    let from = area.center() - Vec2::splat(side * 0.5);
    rect((part.left() - from.x) / side, (part.top() - from.y) / side, part.width() / side, part.height() / side)
}
/// The part `a` of the scene that covers `area`.
fn fill(p: &mut Painter, scene: Scene, area: Rect, a: Rect, corner: f32, shown: f32) {
    let uv = behind(area, a);
    let [before, now] = scene.covers;
    if before.is_none() || now.is_none() {
        p.image(a, corner, scene.plain, uv, Color::white(shown));
    }
    if let Some(id) = before {
        p.image(a, corner, id, uv, Color::white(shown * if now.is_none() { 1. - scene.t } else { 1. }));
    }
    if let Some(id) = now {
        p.image(a, corner, id, uv, Color::white(shown * scene.t));
    }
    // Lifts dark covers, and dims bright ones at night.
    let veil = if css::light() { Color::hex(0xe6e6e6).fade(0.4) } else { Color::hex(0x121212).fade(0.5) };
    p.fill(a, corner, veil.fade(shown));
}
/// The scene over `area`. It dissolves into what is below over the last `fade` points.
pub fn paint(p: &mut Painter, scene: Scene, area: Rect, fade: f32, shown: f32) {
    let mask = p.add_mask(area, 0., false, Feather { bottom: fade, ..Default::default() });
    p.with_mask(mask, |p| fill(p, scene, area, area, 0., shown));
}
/// Frosted glass at `a`, over the scene that covers `area`.
pub fn card(p: &mut Painter, scene: Scene, area: Rect, a: Rect) {
    let (veil, line) = if css::light() { (Color::hex(0xf4f4f2).fade(0.7), 0.7) } else { (Color::hex(0x161616).fade(0.7), 0.14) };
    p.shadow(a.translate(vec2(0., 14.)), RADIUS, 36., Color::black(0.16));
    fill(p, scene, area, a, RADIUS, 1.);
    p.fill(a, RADIUS, veil);
    p.stroke(a, RADIUS, 1., Color::white(line));
}
/// What makes a small line of text readable right on the scene.
pub fn plate(p: &mut Painter, a: Rect) {
    p.fill(a, Corner::Capsule, css::active().bg_top.unwrap_or(Color::WHITE).fade(0.62));
}
/// A thin line between two parts of the window.
pub fn line(p: &mut Painter, a: Rect, shown: f32) {
    p.fill(a, 0., text_color().fade(0.1 * shown));
}

impl Desk {
    /// Follows the song. Before one plays, the first cover of Home stands in.
    pub fn portfolio_scene(&mut self, ctx: &mut Context) {
        let song = self.audio.now_playing.as_ref().map(|t| &t.art).filter(|a| !a.sources.is_empty());
        let home = self.pages.get(&Route::home());
        let art = song.or_else(|| match home.map(AsRef::as_ref) {
            Some(Page::Home(h)) => h.sections.iter().flat_map(|s| &s.cards).map(|c| &c.art).find(|a| !a.sources.is_empty()),
            _ => None,
        });
        let (covers, t) = self.art.follow(ctx, art);
        set_covers(ctx, covers, t)
    }
}
impl Extras {
    /// This app starts with the look of the site. A theme that somebody has chosen stays, and
    /// later choices are not touched.
    pub fn choose_portfolio_once(&mut self) {
        if !std::mem::replace(&mut self.portfolio_look, true) && self.theme.is_empty() {
            self.skin = Some(Skin::Spotify);
            self.theme = THEME.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_is_chosen_once_and_never_over_a_theme() {
        let mut fresh = Extras::default();
        fresh.choose_portfolio_once();
        assert_eq!((fresh.skin, fresh.theme.as_str()), (Some(Skin::Spotify), THEME));
        assert!(themes::Library::default().find(THEME).is_some());
        // Back to a layout without a theme, and a restart.
        (fresh.skin, fresh.theme) = (Some(Skin::Glass), String::new());
        let mut again: Extras = serde_json::from_slice(&serde_json::to_vec(&fresh).unwrap()).unwrap();
        again.choose_portfolio_once();
        assert_eq!((again.skin, again.theme.as_str()), (Some(Skin::Glass), ""));
        let mut nord = Extras { theme: "nord".into(), ..Default::default() };
        nord.choose_portfolio_once();
        assert_eq!(nord.theme, "nord");
    }

    #[test]
    fn the_card_lines_up_with_what_is_behind_it() {
        let area = rect(300., 100., 1000., 400.);
        let whole = behind(area, area);
        assert_eq!((whole.left(), whole.width()), (0., 1.));
        assert!((whole.center().y - 0.5).abs() < 1e-5 && (whole.height() - 0.4).abs() < 1e-5);
        let part = behind(area, rect(550., 200., 500., 200.));
        assert!((part.left() - 0.25).abs() < 1e-5 && (part.top() - 0.4).abs() < 1e-5);
    }
}

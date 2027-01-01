//! The Spotify version of the window: a bar with the search on top, panels on black below it, and
//! the player along the bottom. Pages, menus and dialogs are shared with the glass version and look
//! at [`css::spotify`] where they differ.
use super::*;
use css::Part;
use menus::Menu;
use pages::Head;
use rust_glass::{geometry::lerp, paint::Feather};
use shell::{PAGE_MIN, RAIL, SLIDE};

const TOP: f32 = 64.;
const BAR: f32 = 80.;
/// From the edge of the page panel to what is on it.
pub const SIDE: f32 = 24.;
/// The panels. Themes change them, like the two below.
pub fn panel_color() -> Color {
    css::active().panel.unwrap_or(Color::hex(0x121212))
}
/// Cards and fields on a panel.
pub fn raised_color() -> Color {
    css::active().raised.unwrap_or(Color::hex(0x1f1f1f))
}
pub fn hover_color() -> Color {
    css::active().hover.unwrap_or(Color::hex(0x2a2a2a))
}

/// Size of the cover in a page head that is `w` wide.
pub fn head_cover(w: f32) -> f32 {
    // Content in the Spotify skin matches its desktop sizes at the physical pixels
    // of the layout (the window supplies the larger interface points).
    if w < 600. { 115. } else if w < 860. { 162. } else { 208. }
}
/// A panel that `face` paints, since flat glass is opaque and has small corners.
fn slab(id: &str, a: Rect) -> Panel {
    let clear = Material { tint: None, shadow: 0., glass_tint_response: 0., ..Material::REGULAR };
    Panel::new(id, a).padding(0.).material(clear)
}
fn face(ui: &mut Ui, a: Rect, radius: f32, has_bg: bool) {
    let mut p = ui.painter();
    p.fill(a, radius, panel_color().fade(if has_bg { 0.7 } else { 1. }));
    outline(&mut p, a, radius, 1.);
}

/// The line that a theme draws around panels.
fn outline(p: &mut rust_glass::paint::Painter, a: Rect, radius: f32, shown: f32) {
    if let Some(line) = css::active().panel_border {
        p.stroke(a, radius, 1., line.fade(shown));
    }
}

/// The panel around the player, inside the room it has.
fn player_frame(bar: Rect, gap: f32, top: bool) -> Rect {
    let (above, below) = if top { (0., gap) } else { (gap, gap.min(6.)) };
    Rect { min: bar.min + vec2(gap, above), max: bar.max - vec2(gap, below) }
}
/// A name that interrupts the upper line of a panel.
fn panel_title(ctx: &mut Context, a: Rect, name: &str, shown: f32) {
    if name.is_empty() || shown < 0.01 {
        return;
    }
    let name = css::cased(name);
    let w = ctx.measure(&name, 12., Weight::Semibold).x.min(a.width() - 40.);
    let b = rect(a.left() + 14., a.top() - 8., w + 12., 16.);
    let line = css::active().panel_border.unwrap_or(accent_color());
    // Above the panel, whose edge it covers.
    let id = Id::new(("panel-title", a.left() as i32, a.top() as i32));
    let layer = ctx.layer(id, Order::Bar);
    let mut ui = Ui::new(ctx, layer, id, b);
    ui.clip = b;
    ui.opacity = shown;
    ui.painter().fill(b, 0., css::active().bg_top.unwrap_or(Color::BLACK));
    text(&mut ui, b.shrink2(vec2(6., 0.)), &name, 12., Weight::Semibold, line.lerp(accent_color(), 0.6))
}

impl Desk {
    pub fn spotify_layout(&mut self, ctx: &mut Context) {
        let (t, s) = (self.look, ctx.screen);
        let gap = t.gap;
        self.v.library_typing = false;
        self.v.playlist_find_typing = false;
        let strip = if self.v.fullscreen { 0. } else { chrome::top_inset(34.) };
        let song = self.audio.now_playing.clone();
        let mix_editor = self.mixer.editor.is_some();
        let (mix_t, mix_full) = if mix_editor { self.mix_panel_motion(ctx) } else { (0., 0.) };
        // Lyrics take the place of the page, everything else opens next to it (so both can stay open).
        let pane_mode = !mix_editor && !matches!(self.v.pane, Pane::None | Pane::Lyrics);
        let lyrics_mode = !mix_editor && (self.v.lyrics_open || self.v.pane == Pane::Lyrics);
        if pane_mode {
            self.v.last_pane = self.v.pane;
        }
        let inspector_room = (s.width() - RAIL - PAGE_MIN - 4. * gap).max(shell::INSPECTOR_MIN);
        let can_resize_side = pane_mode && !mix_editor && !self.v.fullscreen && inspector_room > shell::INSPECTOR_MIN + 1.;
        let inspector_r = can_resize_side.then(|| self.pull_inspector(ctx, sidebar::WIDTH, inspector_room));
        let side_w = self.inspector_width(sidebar::WIDTH, inspector_room);
        let (edge, room) = self.fit_library(
            ctx,
            s.width() - 3. * gap - PAGE_MIN,
            pane_mode || mix_editor,
            if pane_mode && !mix_editor { side_w } else { self.look.side },
        );
        let slide = |ctx: &mut Context, name: &str, on: bool| ctx.animate_bool(Id::new(name), on, SLIDE).clamp(0., 1.);
        let fold = slide(ctx, "library-fold", self.v.rail);
        let pane = slide(ctx, "inspector", pane_mode);
        let expand = slide(ctx, "expand", self.v.expanded);

        let theme = css::active();
        let player_top = theme.parts.get(Part::Player) == 1;
        let (top, bottom) = if player_top { (strip + TOP + BAR, s.bottom() - gap) } else { (strip + TOP, s.bottom() - BAR) };
        let h = bottom - top;
        let shelf_w = lerp(self.library_width(room), RAIL, fold);
        let full_page = mix_editor && mix_full >= 0.999;
        let auto_hide = self.extra.auto_hide_sidebar && !full_page && expand < 0.999;
        let hover_t = if auto_hide {
            self.update_hover_sidebar(ctx, top, bottom, gap + shelf_w)
        } else {
            self.v.sidebar_hover_open = false;
            self.v.sidebar_leave_at = None;
            1.
        };
        let shelf = if auto_hide {
            rect(gap - (shelf_w + gap + 8.) * (1. - hover_t), top, shelf_w, h)
        } else if self.library_on_right() {
            rect(s.right() - gap - shelf_w, top, shelf_w, h)
        } else {
            rect(gap, top, shelf_w, h)
        };
        // Where the panels next to the library end on the right, and where the page starts.
        let (end, start) = if self.library_on_right() {
            (s.right() - (shelf_w + gap) * (1. - expand), gap)
        } else {
            (s.right(), if auto_hide { gap } else { shelf.right() + gap })
        };
        // Without room for a page next to it the side panel lies on top of the page.
        let covers = s.width() - RAIL - side_w - 4. * gap < PAGE_MIN;
        let side_top = lerp(top, strip + gap, expand);
        let side = Rect { min: vec2(end - (side_w + gap) * pane, side_top), max: vec2(end - (side_w + gap) * pane + side_w, lerp(bottom, s.bottom() - gap, expand)) };
        let max_mix = (s.width() - (if auto_hide { gap } else { gap + shelf_w }) - 3. * gap - 310.).clamp(296., 560.);
        let panel_w = self.mixer.panel_width.unwrap_or(s.width() * 0.23).clamp(296., max_mix);
        let base_mix = Rect {
            min: vec2(end - gap - panel_w * mix_t, top),
            max: vec2(end - gap, bottom),
        };
        let full_mix = Rect { min: vec2(gap, top), max: vec2(s.right() - gap, bottom) };
        let mix_rect = Rect {
            min: vec2(lerp(base_mix.min.x, full_mix.min.x, mix_full), lerp(base_mix.min.y, full_mix.min.y, mix_full)),
            max: vec2(lerp(base_mix.max.x, full_mix.max.x, mix_full), lerp(base_mix.max.y, full_mix.max.y, mix_full)),
        };
        let overlay = mix_editor && base_mix.left() - (if auto_hide { gap } else { start - gap }) - 2. * gap < 310.;
        let right = if full_page {
            s.right()
        } else if overlay {
            end
        } else if mix_editor {
            base_mix.left()
        } else if covers {
            end
        } else {
            side.left()
        };
        let mut main = Rect { min: vec2(start, top), max: vec2(right - gap, bottom) };
        if portfolio::on() {
            // Up to the lines on both sides, or the edge of the window.
            let (first, last) = (start <= gap, right >= s.right());
            main.min.x -= if first { gap } else { gap * 0.5 - 1. };
            // A side panel over the page ends where the page does.
            main.max.x += if last { gap * if covers { 1. - pane } else { 1. } } else { gap * 0.5 }
        }
        let list_find = self.v.playlist_find_open && self.can_find() && expand < 0.5 && !full_page && !lyrics_mode;
        let list_find_w = (main.width() - 2. * SIDE).clamp(240., 400.);
        let list_find_rect = rect(main.right() - list_find_w - SIDE, main.top() + 12., list_find_w, 44.);
        self.v.floating = [
            if player_top { rect(0., strip + TOP, s.width(), BAR) } else { Rect { min: vec2(0., bottom), max: s.max } },
            if covers && pane_mode && !mix_editor { side } else { Rect::default() },
            if list_find { list_find_rect } else { Rect::default() },
            if auto_hide && hover_t > 0.05 { shelf } else { Rect::default() },
            Rect::default(),
        ];

        let has_bg = self.has_background();
        if expand < 0.999 {
            self.top_bar(ctx, rect(0., strip, s.width(), TOP), main.left(), 1. - expand);
            if !full_page && !auto_hide {
                slab("library", shelf).presence(1. - expand).show(ctx, |ui| {
                    ui.clip = ui.clip.intersect(shelf);
                    face(ui, shelf, t.radius, has_bg);
                    if fold > 0.5 { self.spotify_rail(ui) } else { self.spotify_shelf(ui) }
                });
                self.library_edge(ctx, shelf, edge, room);
            } else if !full_page {
                self.library_edge(ctx, shelf, edge.filter(|_| hover_t > 0.98), room);
            } else {
                self.dj_button(rect(-99., -99., 32., 32.));
            }
        } else {
            self.dj_button(rect(-99., -99., 32., 32.));
        }
        if !full_page {
            let search_body = matches!(&self.route, Route::Search(q) if !q.is_empty());
            let body = if css::spotify() && !search_body {
                main
            } else {
                main.shrink2(vec2(if css::spotify() { SIDE + 24. } else { SIDE }, 0.))
            };
            match song.as_ref().filter(|_| lyrics_mode) {
                Some(song) => self.lyrics_page(ctx, main, song, 1. - expand),
                None => self.content(ctx, body, (1. - expand * 2.).max(0.), (SIDE, 32.), (0., 0.), 1., 0.),
            }
            // After the page, whose scroll position it follows. It lies in the background all the same.
            self.page_panel(ctx, main, 1. - expand);
            self.profile_sticky(ctx, main, 1. - expand);
            self.v.page_targets = self.v.right_targets.len();
        } else {
            self.v.page_targets = 0;
        }
        if auto_hide {
            if hover_t > 0.005 {
                let tint = if has_bg { panel_color().fade(0.92) } else { panel_color() };
                let elevated = Material { tint: Some(tint), shadow: 18., ..Material::REGULAR };
                Panel::new("library", shelf)
                    .padding(0.)
                    .corner(t.radius)
                    .material(elevated)
                    .order(Order::Bar)
                    .presence(hover_t * (1. - expand))
                    .show(ctx, |ui| {
                        ui.clip = ui.clip.intersect(shelf);
                        outline(&mut ui.painter(), shelf, t.radius, 1.);
                        if fold > 0.5 { self.spotify_rail(ui) } else { self.spotify_shelf(ui) }
                    });
            } else {
                self.dj_button(rect(-99., -99., 32., 32.));
            }
            self.draw_sidebar_peek(ctx, top, bottom, (1. - hover_t) * (1. - expand));
        }
        if mix_editor && mix_t > 0.001 && expand < 0.999 {
            if mix_full < 0.001 && mix_t >= 0.999 {
                let handle = rect(mix_rect.left() - gap, top, gap, h);
                let layer = ctx.layer(Id::new("mix-width"), Order::Bar);
                let r = ctx.interact(Id::new("mix-resize"), handle, s, layer, Sense::Drag);
                if r.hovered || r.held {
                    ctx.cursor = rust_glass::context::Cursor::ResizeHorizontal;
                    ctx.painter(layer, s).fill(handle.shrink2(vec2((gap - 3.) / 2., 8.)), 2., tone(0.38));
                }
                if r.held && !r.pressed {
                    self.mixer.panel_width = Some((panel_w - r.delta.x).clamp(296., max_mix));
                }
            }
            slab("mix-panel", mix_rect).presence(mix_t).padding(0.).show(ctx, |ui| {
                ui.clip = ui.clip.intersect(mix_rect);
                face(ui, mix_rect, t.radius, has_bg);
                self.spotify_mix_editor(ui);
            });
        }
        if expand < 0.999 {
            let bar = self.v.floating[0];
            region(ctx, "player", bar, |ui| {
                ui.opacity = 1. - expand;
                if has_bg {
                    ui.painter().fill(bar, 0., css::active().bg_top.unwrap_or(Color::BLACK).fade(0.38));
                }
                if theme.parts.get(Part::PlayerFrame) == 1 {
                    let a = player_frame(bar, gap, player_top);
                    ui.painter().fill(a, t.radius, panel_color());
                    outline(&mut ui.painter(), a, t.radius, 1.);
                }
                self.spotify_bar(ui, bar)
            });
        }
        if portfolio::on() {
            self.portfolio_scene(ctx)
        }
        let scene = portfolio::on().then(|| portfolio::scene(ctx));
        if scene.is_some() && expand < 0.999 {
            let mut p = ctx.background();
            let mut edge = |x: f32, shown: f32| portfolio::line(&mut p, rect(x.round(), top, 1., h), shown * (1. - expand));
            if !auto_hide && !full_page {
                edge(if self.library_on_right() { shelf.left() - gap * 0.5 } else { shelf.right() + gap * 0.5 }, 1.)
            }
            if mix_editor && !full_page {
                edge(mix_rect.left() - gap * 0.5, mix_t)
            } else if pane_mode {
                edge(side.left() - if covers { 1. } else { gap * 0.5 }, pane)
            }
            let bar = self.v.floating[0];
            let y = if player_top { bar.bottom() } else { bar.top() };
            portfolio::line(&mut p, rect(s.left(), y.round(), s.width(), 1.), 1. - expand)
        }
        if expand > 0.001 {
            if let Some(scene) = scene {
                portfolio::paint(&mut ctx.background(), scene, s, 0., expand)
            } else {
                let color = self.v.dynamic_cover_color.unwrap_or_else(|| self.cover_color(song.as_ref().map(|t| (&t.art, t.color))));
                ctx.background().gradient(s, 0., color.lerp(css::active().bg_top.unwrap_or(Color::BLACK), 0.35).fade(expand), color.lerp(css::active().bg_top.unwrap_or(Color::BLACK), 0.82).fade(expand), vec2(0., 1.));
            }
            let right = if pane_mode { side.left() } else { s.right() };
            self.stage(ctx, Rect { min: vec2(SIDE, strip + 16.), max: vec2(right - SIDE, s.bottom() - 16.) }, expand)
        }
        if pane > 0.001 && !mix_editor {
            slab("inspector", side).show(ctx, |ui| {
                // It slides out from the library when that is on the right.
                ui.clip = ui.clip.intersect(Rect { min: side.min, max: vec2(end, side.bottom()) });
                face(ui, side, t.radius, has_bg);
                self.side_panel(ui)
            });
        }
        if theme.parts.get(Part::PanelTitles) == 1 {
            let page = match &self.route {
                Route::Home(_) => tr("Home"),
                Route::Search(_) => tr("Search"),
                Route::Settings => tr("Settings"),
                Route::Lyrics(_) => tr("Lyrics"),
                route => match self.pages.get(route).map(AsRef::as_ref) {
                    Some(Page::Album(_)) => tr("Album"),
                    Some(Page::Artist(_)) => tr("Artist"),
                    Some(Page::List(_)) => tr("Playlist"),
                    _ => "",
                },
            };
            let pane_name = match self.v.last_pane {
                Pane::Queue => tr("Queue"),
                Pane::Details => tr("Details"),
                Pane::Connect | Pane::AudioOutput => tr("Devices"),
                _ => "",
            };
            let player = if theme.parts.get(Part::PlayerFrame) == 1 { tr("Now playing") } else { "" };
            let shown = 1. - expand;
            for (a, name, shown) in [
                (shelf, if fold > 0.5 || full_page { "" } else { tr("Library") }, shown * hover_t),
                (main, if full_page { "" } else if lyrics_mode { tr("Lyrics") } else { page }, shown),
                (side, if mix_editor { "" } else { pane_name }, pane * shown),
                (player_frame(self.v.floating[0], gap, player_top), player, shown),
            ] {
                panel_title(ctx, a, name, shown);
            }
        }
        self.inspector_edge(ctx, side, inspector_r.filter(|_| pane > 0.99 && !covers), inspector_room);
        self.playlist_find_bar(ctx, list_find_rect, list_find, 1.);
        self.recent_searches(ctx);
        self.library_menu(ctx);
        self.more_menu(ctx, f32::MAX);
        self.pitch_popup(ctx)
    }
    /// The color Spotify picked for a cover, or its average, dark enough for white text.
    pub fn cover_color(&self, art: Option<(&ImageSet, Option<u32>)>) -> Color {
        let hex = art.and_then(|(art, color)| color.or_else(|| self.art.color(art))).unwrap_or(0x535353);
        let (hue, sat, value) = Color::hex(hex).to_hsv();
        Color::from_hsv(hue, sat, value.clamp(0.25, 0.62))
    }
    /// Compact sticky title bar that fades in over the page as a profile scrolls.
    fn profile_sticky(&mut self, ctx: &mut Context, main: Rect, shown: f32) {
        if shown < 0.5 {
            return;
        }
        let name = match self.pages.get(&self.route).map(AsRef::as_ref) {
            Some(Page::User(p)) if !p.display_name.is_empty() => p.display_name.clone(),
            Some(Page::User(p)) if !p.username.is_empty() => p.username.clone(),
            Some(Page::User(_)) => tr("Listener").to_string(),
            _ => return,
        };
        let header = SIDE + 6. + head_cover(main.width() - 2. * SIDE) + 22.;
        let start = header - 10.;
        let end = header + 70.;
        let t = ((self.v.page_scroll - start) / (end - start)).clamp(0., 1.);
        if t <= 0.001 {
            return;
        }
        let t = t * t * (3. - 2. * t);
        let height = 58.;
        let bar = Rect { min: vec2(main.left(), main.top()), max: vec2(main.right(), main.top() + height) };
        let layer = ctx.layer(Id::new("profile-sticky"), Order::Bar);
        let screen = ctx.screen;
        {
            let mut p = ctx.painter(layer, screen);
            let mask = p.add_mask(main, self.look.radius, false, Feather::default());
            p.with_mask(mask, |p| {
                p.fill(bar, 0., raised_color().fade(shown * t));
            });
        }
        let mut ui = Ui::new(ctx, layer, Id::new("profile-sticky-ui"), bar);
        ui.clip = bar;
        ui.opacity = shown * t;
        ui.spacing = 0.;
        let title = Rect {
            min: vec2(main.left() + SIDE + 24., main.top()),
            max: vec2(main.right() - SIDE - 24., main.top() + height),
        };
        text(&mut ui, title, &name, 21.5, Weight::Bold, WHITE);
    }
    /// The panel under the page, tinted by the page down to where its songs begin.
    fn page_panel(&mut self, ctx: &mut Context, a: Rect, shown: f32) {
        let page = self.pages.get(&self.route).cloned();
        let art = match page.as_deref() {
            Some(Page::List(p)) => Some(&p.art),
            Some(Page::Album(p)) => Some(&p.art),
            Some(Page::Artist(p)) => Some(&p.art),
            Some(Page::Track(t)) => Some(&t.art),
            Some(Page::Show(p, _)) => Some(&p.show.art),
            Some(Page::Episode(e)) => Some(&e.art),
            Some(Page::User(p)) => Some(&p.image),
            _ => None,
        };
        let home = matches!(self.route, Route::Home(_));
        let (tint, head) = match (art, page.as_deref()) {
            (Some(_), Some(p)) if p.playback().is_some_and(|p| p.1 == LIKED) => (Color::hex(0x5038a0), SIDE * 2. + head_cover(a.width() - 2. * SIDE)),
            (Some(art), Some(p)) => (self.cover_color(Some((art, p.color()))), SIDE * 2. + head_cover(a.width() - 2. * SIDE)),
            _ if home => (self.cover_color(self.audio.now_playing.as_ref().map(|t| (&t.art, t.color))).lerp(panel_color(), 0.45), 0.),
            _ => (panel_color(), 0.),
        };
        let mut channel = |n: u8, v: f32| ctx.animate(Id::new(("page-tint", n)), v, Tuning::SMOOTH);
        let tint = Color::rgb(channel(0, tint.r), channel(1, tint.g), channel(2, tint.b));
        // Dark text needs a pale one.
        let kept = css::active().page_tint.unwrap_or(1.) * if css::light() { 0.4 } else { 1. };
        let tint = panel_color().lerp(tint, kept);
        let scrolled = self.v.page_scroll;
        let panel_alpha = shown * if self.has_background() { 0.68 } else { 1. };
        let scene = (home && portfolio::on()).then(|| (portfolio::scene(ctx), self.v.scene_area));
        // In the background, which is below the page whichever of the two was drawn first.
        let radius = self.look.radius;
        let mut p = ctx.background();
        if self.extra.theme == "custom" {
            let theme = css::active();
            let top = theme.bg_top.unwrap_or(panel_color());
            let bottom = theme.bg_bottom.unwrap_or(panel_color());
            p.gradient(a, radius, top.fade(panel_alpha), bottom.fade(panel_alpha), vec2(0.25, 1.));
            return;
        }
        p.fill(a, radius, panel_color().fade(panel_alpha));
        let inside = p.add_mask(a, radius, false, Feather::default());
        p.with_mask(inside, |p| {
            let mut shade = |y: f32, h: f32, from: Color, to: Color| {
                let b = sub(a, 0., y - scrolled, a.width(), h);
                if b.intersects(&a) {
                    p.gradient(b, 0., from.fade(panel_alpha), to.fade(panel_alpha), vec2(0., 1.))
                }
            };
            let half = tint.lerp(css::active().bg_top.unwrap_or(Color::BLACK), 0.5 * kept);
            if matches!(page.as_deref(), Some(Page::User(_))) && head > 0. {
                // Spotify's profile header is a grey gradient that ends in a sharp edge,
                // with the dark page colour fading in below it.
                let header = SIDE + 6. + head_cover(a.width() - 2. * SIDE) + 22.;
                shade(0., header, hover_color().lerp(Color::WHITE, 0.207), hover_color());
                shade(header, 230., raised_color(), panel_color());
            } else if kept <= 0. {
                // The panel is all there is.
            } else if head > 0. {
                shade(0., head + 1., tint, half);
                shade(head, 233., half, panel_color())
            } else {
                shade(0., 332., tint, panel_color())
            }
            if let Some((scene, area)) = scene.filter(|(_, area)| area.intersects(&a)) {
                portfolio::paint(p, scene, area, 120., shown)
            }
        });
        outline(&mut p, a, radius, shown);
    }
    fn top_bar(&mut self, ctx: &mut Context, a: Rect, start: f32, shown: f32) {
        let has_bg = self.has_background();
        region(ctx, "top-bar", a, |ui| {
            ui.opacity = shown;
            if has_bg {
                // Up to the edge of the window, whose buttons are above it.
                let a = Rect { min: vec2(a.left(), ui.ctx.screen.top()), max: a.max };
                ui.painter().fill(a, 0., css::active().bg_top.unwrap_or(Color::BLACK).fade(0.32));
            }
            let w = a.width();
            self.history_buttons(ui, sub(a, 12., 16., 72., 32.));
            let field = (w * 0.36).clamp(220., 474.);
            let own = portfolio::on();
            // There it begins where the page does.
            let x = if own { (start - a.left() + 36.).max(96.) } else { ((w - field - 56.) * 0.5).max(96.) };
            // The buttons on the right start here.
            let field = field.min(w - 286. - 8. - x - 56.).max(120.);
            let b = sub(a, x, 8., 48., 48.);
            let (r, h) = hit(ui, "Home", b, tr("Home"));
            let on = matches!(self.route, Route::Home(_));
            if !own {
                ui.painter().fill(b.expand(h), Corner::Capsule, raised_color().lerp(hover_color(), h));
            }
            ui.painter().icon(b.center(), 24., Icon::Home, if on { text_color() } else { muted_color().lerp(text_color(), h) });
            if r.clicked() {
                self.visit(Route::home())
            }
            ui.in_rect("find", sub(a, x + 56., 8., field, 48.), |ui| {
                let usual = std::mem::replace(&mut ui.ctx.theme.control_height, 48.);
                let tint = ui.ctx.theme.regular.tint;
                if own {
                    ui.ctx.theme.regular.tint = Some(css::active().bg_top.unwrap_or(Color::BLACK))
                }
                self.search_box(ui, field, tr("What do you want to play?"));
                ui.ctx.theme.regular.tint = tint;
                if own {
                    let r = self.v.search_rect;
                    let line = rect(r.left(), r.bottom() - 6., r.width(), 1.);
                    ui.painter().fill(line, 0., text_color().fade(if self.v.searching { 0.9 } else { 0.24 }))
                }
                ui.ctx.theme.control_height = usual
            });
            let right_of_search = x + 56. + field;
            let mut x = w - 44.;
            self.me(ui, sub(a, x, 16., 32., 32.));
            x -= 40.;
            if icon(
                ui,
                "friends-toggle",
                sub(a, x, 14., 36., 36.),
                Icon::User,
                tr("Listening activity"),
                self.v.pane == Pane::Friends,
            ) {
                self.flip(Pane::Friends)
            }
            if own {
                // The Portfolio bar keeps search and people close at hand; the four occasional
                // destinations move behind one menu instead of filling the bar with icons.
                x -= 40.;
                let more_on = matches!(
                    self.route,
                    Route::Extensions(_) | Route::Releases | Route::Files | Route::Listening
                );
                if icon(ui, "navigate-more", sub(a, x, 14., 36., 36.), Icon::Ellipsis, tr("More options"), more_on) {
                    self.popup(ui.ctx, Menu::Navigate)
                }
            } else {
                for (i, label, route, on) in [
                    (Icon::Layers, "Extensions", Route::extensions(), matches!(self.route, Route::Extensions(_))),
                    (Icon::Sparkles, "What's New", Route::Releases, self.route == Route::Releases),
                    (Icon::Folder, "Local files", Route::Files, self.route == Route::Files),
                    (Icon::Clock, "History", Route::Listening, self.route == Route::Listening),
                ] {
                    x -= 40.;
                    if icon(ui, label, sub(a, x, 14., 36., 36.), i, tr(label), on) {
                        self.visit(route)
                    }
                }
            }
            x -= 42.;
            self.dj_button(sub(a, x, 14., 36., 36.));
            // As many as fit next to the search. All of them are in the menu of the player as well.
            for b in self.extensions.buttons().into_iter().filter(|b| b.place == extensions::Place::Topbar) {
                x -= 40.;
                if x < right_of_search + 8. {
                    break;
                }
                let old = std::mem::replace(&mut ui.enabled, !b.disabled);
                if icon(ui, ("extension", b.run, b.id), sub(a, x, 14., 36., 36.), b.icon, &b.label, b.active) {
                    self.extensions.press(b.run, b.id)
                }
                ui.enabled = old
            }
        })
    }
    fn spotify_shelf(&mut self, ui: &mut Ui) {
        let a = ui.available();
        let w = a.width() - 32.;
        let shift = self.spotify_download_header(ui, a);
        let shift = shift + self.offline_banner(ui, a, 8. + shift);
        let b = sub(a, 16., 12. + shift, w, 40.);
        let title = tr("Your Library");
        let name = ui.ctx.measure(title, 16., Weight::Bold).x + 36.;
        let (create, create_w) = (tr("Create"), ui.ctx.measure(tr("Create"), 14., Weight::Semibold).x + 48.);
        let words = w >= name + create_w + 44.;
        let size = if words { create_w } else { 32. };
        let (r, h) = hit(ui, "fold", sub(b, 0., 0., name.min((w - size - 44.).max(40.)), 40.), tr("Show covers only"));
        let c = muted_color().lerp(text_color(), h);
        ui.painter().icon(vec2(b.left() + 12., b.center().y), 24., Icon::Library, c);
        text(ui, sub(b, 32., 0., (w - size - 76.).max(20.), 40.), title, 16., Weight::Bold, WHITE);
        if r.clicked() {
            self.fold_library(true)
        }
        let pin_tip = if self.extra.auto_hide_sidebar {
            tr("Pin sidebar")
        } else {
            tr("Auto-hide sidebar")
        };
        if icon(
            ui,
            "auto-hide-sidebar",
            sub(b, w - size - 36., 4., 32., 32.),
            Icon::Pin,
            pin_tip,
            self.extra.auto_hide_sidebar,
        ) {
            self.toggle_auto_hide_sidebar();
        }
        let c = sub(b, w - size, 4., size, 32.);
        let pressed = if words { pill(ui, "create", c, create, Some(Icon::Plus), false) } else { icon(ui, "create", c, Icon::Plus, tr("Create playlist or folder"), false) };
        if pressed {
            self.popup(ui.ctx, Menu::Create)
        }
        let compact_filters = portfolio::on();
        let kinds = if compact_filters {
            0.
        } else {
            self.kinds(ui, sub(a, 16., 64. + shift, w, 28.))
        };
        let y = 72. + shift + kinds;
        let c = sub(a, 16., y, w, 36.);
        let is_grid = self.extra.library_view.is_grid();
        let view_icon = if is_grid { Icon::List } else { Icon::Grid };
        let view_tip = if is_grid { tr("Switch to list view") } else { tr("Switch to grid view") };
        if self.v.library_search {
            self.library_field(ui, sub(c, 0., 0., w - 110., 36.));
            if icon(ui, "close-search", sub(c, w - 102., 2., 32., 32.), Icon::Close, tr("Close"), false) {
                self.search_library(ui.ctx, false)
            }
        } else {
            if icon(ui, "search", sub(c, -4., 2., 32., 32.), Icon::Search, tr("Search in Library"), false) {
                self.search_library(ui.ctx, true)
            }
            if compact_filters {
                self.library_filter_button(ui, sub(c, 36., 2., w - 110., 32.));
            } else {
                let sort = LibrarySort::ALL[self.extra.library_sort as usize].1;
                right(ui, sub(c, 40., 0., w - 110., 36.), tr(sort), 14., Weight::Regular, MUTED)
            }
        }
        if icon(ui, "toggle-grid", sub(c, w - 66., 2., 32., 32.), view_icon, view_tip, is_grid) {
            self.extra.library_view = self.extra.library_view.toggle_grid();
            self.save();
        }
        self.sort_button(ui, sub(c, w - 32., 2., 32., 32.), tr("Sort and view"));
        let open_filters = if compact_filters && (self.v.library_filters_open || self.v.library_search) {
            self.kinds(ui, sub(a, 16., y + 40., w, 28.))
        } else {
            0.
        };
        let bottom = self.update_banner(ui, a);
        self.items(
            ui,
            Rect {
                min: vec2(a.left(), a.top() + y + 40. + open_filters),
                max: vec2(a.max.x, a.max.y - bottom),
            },
            false,
        )
    }
    fn spotify_rail(&mut self, ui: &mut Ui) {
        let a = ui.available();
        let b = sub(a, a.width() * 0.5 - 20., 12., 40., 40.);
        if icon(ui, "unfold", b, Icon::Library, tr("Open library"), false) {
            self.fold_library(false)
        }
        let pin_tip = if self.extra.auto_hide_sidebar {
            tr("Pin sidebar")
        } else {
            tr("Auto-hide sidebar")
        };
        if icon(
            ui,
            "auto-hide-sidebar",
            sub(a, a.width() * 0.5 - 17., 56., 34., 34.),
            Icon::Pin,
            pin_tip,
            self.extra.auto_hide_sidebar,
        ) {
            self.toggle_auto_hide_sidebar();
        }
        let shift = self.spotify_rail_download(ui, a);
        let shift = shift + self.offline_rail_badge(ui, a, 94. + shift);
        self.items(ui, Rect { min: vec2(a.left(), a.top() + 96. + shift), max: a.max }, true)
    }
    fn lyrics_page(&mut self, ctx: &mut Context, a: Rect, song: &Track, shown: f32) {
        let color = self.v.dynamic_cover_color.unwrap_or_else(|| self.cover_color(Some((&song.art, song.color))));
        region(ctx, "lyrics-page", a, |ui| {
            ui.opacity = shown;
            if portfolio::on() {
                ui.painter().fill(a, 0., panel_color())
            } else {
                ui.painter().fill(a, 8., color)
            }
            let pad = if a.width() < 700. { 24. } else { 64. };
            self.verse(ui, a.shrink2(vec2(pad, 16.)), song, self.audio.position_ms, true);
            if icon(ui, "close-lyrics", sub(a, a.width() - 48., 12., 36., 36.), Icon::Close, tr("Close panel"), false) {
                self.v.lyrics_open = false;
                if self.v.pane == Pane::Lyrics {
                    self.v.pane = Pane::None
                }
            }
        })
    }
    fn spotify_bar(&mut self, ui: &mut Ui, a: Rect) {
        self.player_wheel(ui, a);
        let speaking = self.audio.now_playing.as_ref().is_some_and(|t| t.narration.is_some());
        if speaking {
            self.v.seek = None;
        }
        let (mid, width) = self.bar_center(ui, a, 23., 722.);
        let side = mid - width * 0.5;
        let art = sub(a, 12., 12., 56., 56.);
        self.now_cover(ui, art);
        let r = hit(ui, "expand", art, tr("Expand player")).0;
        if let Some(t) = self.audio.now_playing.clone().filter(library::can_drag_track) {
            self.maybe_start_song_drag(ui.ctx, r.id, || vec![t]);
        }
        if r.clicked() && !self.v.expanded && ui.ctx.dragged::<library::DraggedSongs>().is_none() {
            if self.editing_mix() {
                self.request_mix_action(mixer::MixAction::ExpandPlayer, ui.ctx);
            } else {
                self.expand_player()
            }
        } else if r.secondary_clicked {
            self.song_menu(ui.ctx)
        }
        let song = self.audio.now_playing.clone();
        let tempo = song.as_ref().filter(|t| t.narration.is_none() && t.uri.starts_with("spotify:track:")).and_then(|t| {
            if let Some(tempo) = self.tempo(&t.uri).cloned() {
                return Some(tempo);
            }
            let audio = self.audio.clone();
            let ahead = audio.upcoming.iter().map(|i| i.track.uri.as_str());
            self.want_tempos(&t.uri, audio.upcoming.len(), ahead.chain([t.uri.as_str()]));
            None
        });
        self.track_line_tempo(ui, sub(a, 80., 20., side - 88., 48.), 14., tempo.as_ref());
        self.transport(ui, vec2(a.left() + mid, a.top() + 27.), 0.78);
        if !speaking {
            self.progress(ui, sub(a, mid - width * 0.5, 45., width, 32.));
        }
    }
    // ----- page heads -----

    /// Cover, kind and name of a page, the name as large as it fits. Returns the `below` points
    /// under the name.
    pub fn poster(&mut self, ui: &mut Ui, (art, round, fallback): (&ImageSet, bool, Icon), kind: &str, title: &str, verified: bool, below: f32) -> Rect {
        let title = &*css::cased(title);
        let z = head_cover(ui.available_width());
        let a = row(ui, z);
        self.hero_cover(ui, sub(a, 0., 0., z, z), art, round, fallback);
        let b = Rect { min: vec2(a.left() + z + 24., a.top()), max: a.max };
        let w = b.width();
        let own = portfolio::on();
        let sizes = if own { [40., 32., 26.] } else if z > 180. { [86., 65., 43.] } else if z > 130. { [58., 43., 29.] } else { [36., 29., 22.] };
        let weight = if own { Weight::Bold } else { Weight::Black };
        let one = sizes.into_iter().find(|s| ui.ctx.measure(title, *s, weight).x <= w);
        let l = clamp(ui, title, one.unwrap_or(sizes[2]), weight, w, if one.is_some() { 1 } else { 2 });
        let y = a.bottom() - below - l.size.y;
        ui.painter().text(vec2(b.left(), y.round()), &l, text_color());
        let mut x = 0.;
        if verified {
            verified_badge(ui, vec2(b.left() + 11., y - 2.), 22.);
            x = 30.
        }
        text(ui, rect(b.left() + x, y - 13., w - x, 22.), kind, 12.5, Weight::Medium, WHITE);
        rect(b.left(), a.bottom() - below, w, below)
    }
    pub fn spotify_head(&mut self, ui: &mut Ui, h: &Head, order: Option<&[usize]>) {
        let uri = h.rows.uri;
        let kind = match uri.split(':').nth(1) {
            Some("album") => tr("Album"),
            Some("artist") => tr("Artist"),
            Some("show") => tr("Podcast"),
            Some("track") => tr("Song"),
            _ => tr("Playlist"),
        };
        let w = ui.available_width() - head_cover(ui.available_width()) - 24.;
        let about = (!h.text.is_empty() && kind == tr("Playlist")).then(|| clamp(ui, &h.text, 12.5, Weight::Regular, w, 2));
        let tall = about.as_ref().map_or(0., |l| l.size.y + 6.);
        let icon = if h.liked { Icon::Heart } else { Icon::Music };
        let b = self.poster(ui, (h.art, h.round, icon), kind, h.title, h.verified, 32. + tall);
        if let Some(l) = about {
            ui.painter().text(b.min + vec2(0., 4.), &l, muted_color())
        }
        let line = sub(b, 0., b.height() - 26., w, 24.);
        let mut x = 0.;
        let mixed = h.rows.own.filter(|_| self.mixes(uri));
        if mixed.is_some() && w > 210. {
            if let Some(Page::Profile(user)) = self.pages.get(&Route::Profile).cloned().as_deref() {
                let name = if user.display_name.is_empty() { tr("You") } else { &user.display_name };
                self.cover(ui, sub(line, 0., 0., 24., 24.), &user.avatar, true, Icon::User);
                let by = tr("Mixed by");
                let intro = ui.ctx.measure(by, 12.5, Weight::Regular).x + 5.;
                text(ui, sub(line, 28., 0., intro, 24.), by, 12.5, Weight::Regular, MUTED);
                let left = 28. + intro;
                let width = ui.ctx.measure(name, 12.5, Weight::Bold).x.min((w - left) * 0.6);
                if link_text_ex(ui, "mixer", sub(line, left, 0., width + 1., 24.), name, 12.5, Weight::Bold, WHITE).0 {
                    self.go(Route::User(format!("spotify:user:{}", user.username)));
                }
                x = left + width;
            }
        } else if !h.artists.is_empty() {
            let names: Vec<_> = h.artists.iter().map(|a| a.name.as_str()).collect();
            x = ui.ctx.measure(&names.join(", "), 12.5, Weight::Bold).x.min(w * 0.6);
            let t = Track { artists: h.artists.to_vec(), ..Default::default() };
            self.artist_line_in(ui, ui.make_id("by"), sub(line, 0., 0., x + 2., 24.), &t, 12.5, Weight::Bold, WHITE);
        } else if !h.owner.is_empty() {
            x = ui.ctx.measure(h.owner, 12.5, Weight::Bold).x.min(w * 0.6);
            if link_text_ex(ui, "owner", sub(line, 0., 0., x + 1., 24.), h.owner, 12.5, Weight::Bold, WHITE).0 {
                self.go(Route::User(format!("spotify:user:{}", h.owner_id)))
            }
        }
        let more = if x > 0. && !h.facts.is_empty() { " • " } else { "" };
        let facts = if let Some(list) = mixed {
            let secs = list.total_ms.saturating_add(500) / 1000;
            if (1..3600).contains(&secs) {
                let duration = tf("{m} min {s} sec", &[("m", &(secs / 60).to_string()), ("s", &(secs % 60).to_string())]);
                format!("{}, {duration}", h.facts[0])
            } else {
                h.facts.join(", ")
            }
        } else {
            h.facts.join(" • ")
        };
        text(ui, sub(line, x, 0., w - x, 24.), &format!("{more}{facts}"), 12.5, Weight::Regular, WHITE);
        ui.space(SIDE * 2.);
        let a = row(ui, 56.);
        self.v.head_actions = a;
        self.actions(ui, a, h, order);
        ui.space(12.)
    }
}

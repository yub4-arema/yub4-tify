//! Hero cover rendering and interactive zoom/pan artwork preview modal.
use super::*;

impl Desk {
    /// Where the cover of a page head is while the page is not scrolled.
    pub fn hero_slot(body: Rect, inset: f32) -> Rect {
        let w = body.width().min(PAGE);
        let z = if css::spotify() { spotify::head_cover(w) } else if w < TIGHT { TIGHT_HEAD } else { HEAD };
        rect(body.left(), body.top() + inset, z, z)
    }
    /// The cover of a page head, unless it is still on its way from the card that opened the page.
    pub fn hero_cover(&mut self, ui: &mut Ui, a: Rect, art: &ImageSet, round: bool, fallback: Icon) {
        if !self.v.rendering_old {
            self.v.hero_current = Some((self.route.clone(), a));
            if let Some(b) = self.v.morph_back.as_mut().filter(|b| b.dest == self.route && b.hero.is_none()) {
                b.hero = Some(a)
            }
        }
        if !self.morph_hides_hero(ui.ctx.time) {
            self.cover(ui, a, art, round, fallback);
            if !self.v.rendering_old {
                self.artwork_button(ui, a, art, round, false);
            }
        }
    }

    pub fn artwork_button(&mut self, ui: &mut Ui, a: Rect, art: &ImageSet, round: bool, gallery: bool) {
        if art.sources.is_empty() || !ui.clip.intersects(&a) {
            return;
        }
        let (r, hover) = hit(ui, "enlarge-artwork", a, tr("Enlarge artwork"));
        if hover > 0.01 || r.focused {
            let alpha = if r.focused { 1. } else { hover };
            let b = Rect::from_center_size(a.center(), Vec2::splat(42.));
            let mut p = ui.painter();
            p.fill(b, Corner::Capsule, Color::black(0.65 * alpha));
            p.icon(b.center(), 22., Icon::ArrowsOut, WHITE.fade(alpha));
        }
        if r.clicked() {
            self.open_artwork_preview(ui.ctx, a, art, round, gallery);
        }
    }

    pub(crate) fn download_artwork_button(&self, ui: &mut Ui, button: Rect, art: &ImageSet) {
        if icon(ui, "download-artwork", button, Icon::Download, tr("Download artwork"), false) {
            let name = self.audio.now_playing.as_ref()
                .filter(|track| track.art.pick_ref(u32::MAX) == art.pick_ref(u32::MAX))
                .map(mystify_core::downloads::export_file_base)
                .unwrap_or_else(|| "yub4-tify Artwork".into());
            self.jobs.download_artwork(art, self.download_dir(), name, self.v.offline);
        }
    }

    /// Opens the interactive zoom/pan artwork preview modal from `source`.
    pub fn open_artwork_preview(&mut self, ctx: &mut Context, source: Rect, art: &ImageSet, round: bool, gallery: bool) {
        if art.sources.is_empty() {
            return;
        }
        self.v.enlarged_art = Some(ArtworkPreview::new(art.clone(), source, round, gallery, ctx.time));
        ctx.set_focus(None);
        ctx.request_repaint();
    }

    pub fn artwork_view(&mut self, ctx: &mut Context) {
        let Some(mut view) = self.v.enlarged_art.take() else { return };
        // The first click opened the image preview, so it owns the second press.
        if !view.gallery && view.closing.is_none() && !self.v.expanded
            && self.route.uri().starts_with("spotify:album:") && self.audio.now_playing.is_some()
            && ctx.input.double_clicked && ctx.input.pointer.is_some_and(|p| view.source.contains(p))
            && (view.zoom - 1.0).abs() < 0.01
        {
            let side = artwork_lightbox_side(ctx.screen);
            let dest = Rect::from_center_size(ctx.screen.center() - vec2(0., 16.), Vec2::splat(side))
                .clamp_inside(ctx.screen.shrink2(vec2(42., 56.)));
            if !ctx.input.pointer.is_some_and(|p| dest.contains(p)) {
                self.expand_player();
                ctx.set_focus(None);
                ctx.request_repaint();
                return;
            }
        }
        let screen = ctx.screen;
        let now = ctx.time;
        let reduce = ctx.theme.reduce_motion;
        let t = match view.closing {
            Some((start, from)) => from * (1. - stage::phase(now, start, 0.20)),
            None if reduce => 1.,
            None => stage::phase(now, view.opened, 0.28),
        };
        if view.closing.is_some() && (reduce || t <= 0.001) {
            ctx.request_repaint();
            return;
        }
        if t < 1. || view.closing.is_some() {
            ctx.request_repaint();
        }
        let side = artwork_lightbox_side(screen);
        let dest = Rect::from_center_size(screen.center() - vec2(0., 16.), Vec2::splat(side))
            .clamp_inside(screen.shrink2(vec2(42., 56.)));
        let layer = ctx.layer(Id::new("artwork-view"), Order::Popup);
        let mut ui = Ui::new(ctx, layer, Id::new("photo"), screen);
        {
            let mut p = ui.painter();
            if !reduce && t > 0.01 {
                p.blur(screen, 0., 14. * t);
            }
            p.fill(screen, 0., Color::black(0.62 * t));
        }

        // Smooth zoom and spring-back tilt before painting.
        let old_zoom = view.zoom;
        if reduce {
            view.zoom = view.target_zoom;
        } else if (view.zoom - view.target_zoom).abs() > 0.002 {
            view.zoom += (view.target_zoom - view.zoom) * 0.26;
            ui.ctx.request_repaint();
        } else {
            view.zoom = view.target_zoom;
        }
        if view.target_zoom <= 1.001 && !view.dragging {
            if reduce || view.pan.length() < 0.35 {
                view.pan = Vec2::ZERO;
            } else {
                view.pan = view.pan * 0.76;
                ui.ctx.request_repaint();
            }
        } else if (view.zoom - old_zoom).abs() > 1e-4 {
            view.pan = clamp_artwork_pan(view.pan, dest, view.zoom);
        }
        if !view.dragging {
            if reduce || view.tilt.length() < 0.2 {
                view.tilt = Vec2::ZERO;
            } else {
                view.tilt = view.tilt * 0.78;
                ui.ctx.request_repaint();
            }
        }

        let area = self.preview_picture(&mut ui, &view, dest, t);
        let bar_w = 176.;
        let bar_h = 34.;
        let bar = rect(
            (area.center().x - bar_w * 0.5).clamp(screen.left() + 12., (screen.right() - bar_w - 12.).max(screen.left() + 12.)),
            (area.bottom() + 14.).min(screen.bottom() - bar_h - 12.),
            bar_w,
            bar_h,
        );
        let button = Rect::from_center_size(vec2(area.right() - 18., area.top() + 18.), Vec2::splat(32.));
        let download = button.translate(vec2(-38., 0.));
        let buttons = download.union(button);

        // Scroll-wheel zoom and keyboard shortcuts while open.
        let set_zoom = |view: &mut ArtworkPreview, next_zoom: f32, focus: Vec2| {
            if !next_zoom.is_finite() {
                return false;
            }
            let clamped = next_zoom.clamp(ARTWORK_MIN_ZOOM, ARTWORK_MAX_ZOOM);
            if (clamped - view.target_zoom).abs() > 1e-4 {
                view.pan = artwork_zoom_around(view.pan, area, view.target_zoom, clamped, focus);
                view.target_zoom = clamped;
                if clamped <= 1.001 {
                    view.pan = Vec2::ZERO;
                }
                true
            } else {
                false
            }
        };

        let mut close = false;
        if view.closing.is_none() {
            let scroll_y = ui.ctx.input.scroll.y;
            if scroll_y != 0. {
                let focus = ui.ctx.input.pointer.filter(|p| area.contains(*p)).unwrap_or(area.center());
                let factor = (1.0 + scroll_y / 280.0).clamp(0.75, 1.35);
                let next = view.target_zoom * factor;
                if set_zoom(&mut view, next, focus) {
                    ui.ctx.request_repaint();
                }
            }
            if ui.ctx.input.take_key(Key::Char('+')) || ui.ctx.input.take_key(Key::Char('=')) {
                let next = view.target_zoom + 0.35;
                if set_zoom(&mut view, next, area.center()) {
                    ui.ctx.request_repaint();
                }
            }
            if ui.ctx.input.take_key(Key::Char('-')) {
                let next = view.target_zoom - 0.35;
                if set_zoom(&mut view, next, area.center()) {
                    ui.ctx.request_repaint();
                }
            }
            if ui.ctx.input.take_key(Key::Char('0')) {
                view.target_zoom = 1.0;
                view.pan = Vec2::ZERO;
                ui.ctx.request_repaint();
            }
            if view.zoom > 1.01 {
                let step = 48.;
                let mut delta = Vec2::ZERO;
                if ui.ctx.input.take_key(Key::Left) { delta.x += step; }
                if ui.ctx.input.take_key(Key::Right) { delta.x -= step; }
                if ui.ctx.input.take_key(Key::Up) { delta.y += step; }
                if ui.ctx.input.take_key(Key::Down) { delta.y -= step; }
                if delta != Vec2::ZERO {
                    view.pan = clamp_artwork_pan(view.pan + delta, area, view.zoom);
                    ui.ctx.request_repaint();
                }
            }
        }

        // Interactive drag/pan/inspect and double-click zoom on the artwork surface.
        let art_r = ui.interact(ui.make_id("artwork-surface"), area, Sense::Drag);
        if view.closing.is_none() {
            if art_r.pressed {
                view.dragging = true;
                view.drag_moved = false;
            }
            if art_r.held {
                view.dragging = true;
                if art_r.delta.length() > 0.5 {
                    view.drag_moved = true;
                }
                if view.zoom > 1.01 {
                    view.pan = clamp_artwork_pan(view.pan + art_r.delta, area, view.zoom);
                }
                if !reduce {
                    let pull = if view.zoom > 1.01 { 0.08 } else { 0.24 };
                    view.tilt = vec2(
                        (view.tilt.x + art_r.delta.x * pull).clamp(-18., 18.),
                        (view.tilt.y + art_r.delta.y * pull).clamp(-18., 18.),
                    );
                }
                ui.ctx.cursor = rust_glass::context::Cursor::Grab;
                ui.ctx.request_repaint();
            } else {
                view.dragging = false;
                if art_r.hovered && !buttons.contains(ui.ctx.pointer_or(Vec2::ZERO)) {
                    ui.ctx.cursor = if view.zoom > 1.01 {
                        rust_glass::context::Cursor::Grab
                    } else {
                        rust_glass::context::Cursor::Pointer
                    };
                }
            }
            if art_r.double_clicked && !buttons.contains(ui.ctx.pointer_or(Vec2::ZERO)) {
                let focus = art_r.pointer.unwrap_or(area.center());
                let next = if view.target_zoom > 1.15 { 1.0 } else { ARTWORK_DOUBLE_CLICK_ZOOM };
                set_zoom(&mut view, next, focus);
                ui.ctx.request_repaint();
            }
        }

        // Floating zoom toolbar below the artwork.
        ui.opacity = t;
        {
            let mut p = ui.painter();
            p.fill(bar, Corner::Capsule, Color::black(0.76));
            p.stroke(bar, Corner::Capsule, 1., Color::white(0.16));
        }
        let can_out = view.target_zoom > ARTWORK_MIN_ZOOM + 0.01;
        let can_in = view.target_zoom < ARTWORK_MAX_ZOOM - 0.01;
        let out_rect = sub(bar, 4., 2., 34., bar_h - 4.);
        let in_rect = sub(bar, bar_w - 38., 2., 34., bar_h - 4.);
        let pct_rect = sub(bar, 40., 2., bar_w - 80., bar_h - 4.);
        let prev_op = ui.opacity;
        ui.opacity = prev_op * if can_out { 1. } else { 0.4 };
        if icon(&mut ui, "artwork-zoom-out", out_rect, Icon::Minus, tr("Zoom out"), false) && can_out {
            let next = view.target_zoom - 0.35;
            set_zoom(&mut view, next, area.center());
            ui.ctx.request_repaint();
        }
        ui.opacity = prev_op;
        let pct_label = format!("{}%", (view.target_zoom * 100.).round() as i32);
        let (pct_r, pct_h) = hit(&mut ui, "artwork-zoom-reset", pct_rect, tr("Reset zoom"));
        if pct_h > 0.01 && can_out {
            ui.painter().fill(pct_rect, Corner::Capsule, Color::white(0.12 * pct_h));
        }
        center(&mut ui, pct_rect, &pct_label, 12.5, Weight::Semibold, WHITE);
        if pct_r.clicked() && can_out {
            view.target_zoom = 1.0;
            view.pan = Vec2::ZERO;
            ui.ctx.request_repaint();
        }
        ui.opacity = prev_op * if can_in { 1. } else { 0.4 };
        if icon(&mut ui, "artwork-zoom-in", in_rect, Icon::Plus, tr("Zoom in"), false) && can_in {
            let next = view.target_zoom + 0.35;
            set_zoom(&mut view, next, area.center());
            ui.ctx.request_repaint();
        }
        ui.opacity = prev_op;

        // Top-right buttons on the artwork frame.
        ui.painter().fill(download, Corner::Capsule, Color::black(0.82));
        self.download_artwork_button(&mut ui, download, &view.art);
        ui.painter().fill(button, Corner::Capsule, Color::black(0.82));
        if icon(&mut ui, "close", button, Icon::Close, tr("Close artwork"), false) {
            close = true;
        }

        // Click outside artwork and zoom toolbar closes the preview.
        let outside_click = ui.ctx.input.pressed
            && ui.ctx.input.pointer.is_some_and(|p| !area.contains(p) && !bar.contains(p) && !buttons.contains(p));
        if view.closing.is_none() && (close || outside_click || ui.ctx.input.take_key(Key::Escape) || ui.ctx.input.take_back()) {
            view.closing = Some((now, t));
            view.dragging = false;
            ui.ctx.set_focus(None);
            ui.ctx.request_repaint();
        }
        self.v.enlarged_art = Some(view);
    }

}

pub const ARTWORK_MIN_ZOOM: f32 = 1.0;
pub const ARTWORK_MAX_ZOOM: f32 = 3.0;
pub const ARTWORK_DOUBLE_CLICK_ZOOM: f32 = 2.0;

pub fn artwork_lightbox_side(screen: Rect) -> f32 {
    (screen.height() * 0.68)
        .min(screen.width() - 96.)
        .min(screen.height() - 136.)
        .max(180.)
}

pub fn artwork_max_pan(frame: Rect, zoom: f32) -> Vec2 {
    if !zoom.is_finite() {
        return Vec2::ZERO;
    }
    let extra = (zoom - 1.0).max(0.0) * 0.5;
    let w = if frame.width().is_finite() { frame.width().max(0.0) } else { 0.0 };
    let h = if frame.height().is_finite() { frame.height().max(0.0) } else { 0.0 };
    vec2(w * extra, h * extra)
}

pub fn clamp_artwork_pan(pan: Vec2, frame: Rect, zoom: f32) -> Vec2 {
    if !zoom.is_finite() || zoom <= 1.0 {
        return Vec2::ZERO;
    }
    let lim = artwork_max_pan(frame, zoom);
    let px = if pan.x.is_finite() { pan.x } else { 0.0 };
    let py = if pan.y.is_finite() { pan.y } else { 0.0 };
    vec2(px.clamp(-lim.x, lim.x), py.clamp(-lim.y, lim.y))
}

pub fn artwork_zoom_around(pan: Vec2, frame: Rect, old_zoom: f32, new_zoom: f32, focus: Vec2) -> Vec2 {
    if !old_zoom.is_finite() || !new_zoom.is_finite() {
        return Vec2::ZERO;
    }
    let old_z = old_zoom.max(1.0);
    let new_z = new_zoom.clamp(ARTWORK_MIN_ZOOM, ARTWORK_MAX_ZOOM);
    if new_z <= 1.0 {
        return Vec2::ZERO;
    }
    let rel = focus - frame.center();
    let scale = new_z / old_z;
    let next = (pan - rel) * scale + rel;
    clamp_artwork_pan(next, frame, new_z)
}

pub fn artwork_uv(frame: Rect, aspect: f32, zoom: f32, pan: Vec2) -> Rect {
    let aspect = if aspect.is_finite() { aspect.max(0.01) } else { 1.0 };
    let fw = if frame.width().is_finite() { frame.width().max(0.0) } else { 0.0 };
    let fh = if frame.height().is_finite() { frame.height().max(1.0) } else { 1.0 };
    let ratio = (fw / fh).max(0.01);
    let base_w = (ratio / aspect).clamp(0.0, 1.0);
    let base_h = (aspect / ratio).clamp(0.0, 1.0);
    let z = if zoom.is_finite() {
        zoom.clamp(ARTWORK_MIN_ZOOM, ARTWORK_MAX_ZOOM)
    } else {
        ARTWORK_MIN_ZOOM
    };
    let w = base_w / z;
    let h = base_h / z;
    let clamped = clamp_artwork_pan(pan, frame, z);
    let dx = if fw > 1.0 { -clamped.x / (fw * z) * base_w } else { 0.0 };
    let dy = if fh > 1.0 { -clamped.y / (fh * z) * base_h } else { 0.0 };
    let min_x_lo = (1.0 - base_w) * 0.5;
    let min_y_lo = (1.0 - base_h) * 0.5;
    // Guard against f32 rounding where `(min_lo + base) - w` dips 1 ULP below `min_lo`
    // (which panics in `f32::clamp` with `min > max`).
    let min_x_hi = (min_x_lo + (base_w - w).max(0.0)).max(min_x_lo);
    let min_y_hi = (min_y_lo + (base_h - h).max(0.0)).max(min_y_lo);
    let min_x = if dx.is_finite() { (0.5 - w * 0.5 + dx).clamp(min_x_lo, min_x_hi) } else { min_x_lo };
    let min_y = if dy.is_finite() { (0.5 - h * 0.5 + dy).clamp(min_y_lo, min_y_hi) } else { min_y_lo };
    rect(min_x, min_y, w, h)
}


#[test]
fn artwork_preview_zoom_and_pan_stay_within_bounds() {
    let frame = rect(100., 100., 400., 400.);
    // At 1x zoom, pan is always zero and UV covers the full square image.
    assert_eq!(clamp_artwork_pan(vec2(50., -50.), frame, 1.0), Vec2::ZERO);
    let uv1 = artwork_uv(frame, 1.0, 1.0, vec2(80., 80.));
    assert!((uv1.min.x).abs() < 1e-5 && (uv1.width() - 1.0).abs() < 1e-5);

    // At 2x zoom, pan clamps to +/- 200px (half frame width) and UV is half-sized.
    assert_eq!(clamp_artwork_pan(vec2(500., -500.), frame, 2.0), vec2(200., -200.));
    let uv_center = artwork_uv(frame, 1.0, 2.0, Vec2::ZERO);
    assert!((uv_center.min.x - 0.25).abs() < 1e-5 && (uv_center.width() - 0.5).abs() < 1e-5);

    // Panning right reveals the left edge of the image (min_x == 0), never going negative.
    let uv_left = artwork_uv(frame, 1.0, 2.0, vec2(200., 0.));
    assert!(uv_left.min.x.abs() < 1e-5 && (uv_left.max.x - 0.5).abs() < 1e-5);

    // Zooming around an off-center point keeps it shifted in the expected direction and clamped.
    let p = artwork_zoom_around(Vec2::ZERO, frame, 1.0, 2.0, vec2(400., 300.));
    assert!((p.x + 100.).abs() < 1e-4 && p.y.abs() < 1e-4);
    assert_eq!(artwork_zoom_around(p, frame, 2.0, 1.0, frame.center()), Vec2::ZERO);

    // Non-square aspect/frame combinations at 1x and zoomed levels must never panic on f32 rounding (#87).
    for aspect_i in 50..150 {
        let aspect = aspect_i as f32 / 100.0;
        for ratio_i in 50..150 {
            let f = rect(0.0, 0.0, ratio_i as f32 * 4.0, 400.0);
            for z in [1.0, 1.01, 1.35, 2.0, 3.0] {
                let uv = artwork_uv(f, aspect, z, vec2(120.0, -80.0));
                assert!(uv.min.x.is_finite() && uv.min.y.is_finite());
                assert!(uv.min.x >= -1e-5 && uv.max.x <= 1.0 + 1e-5);
                assert!(uv.min.y >= -1e-5 && uv.max.y <= 1.0 + 1e-5);
            }
        }
    }
}

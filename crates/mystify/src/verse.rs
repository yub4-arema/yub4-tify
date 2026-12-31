//! The drawer and the stage share the playback timeline and highlight settings.
use super::*;
use rust_glass::{
    text::TextLayout,
    widgets::scroll::{scroll_to, set_scroll_offset},
};
use mystify_core::readings::{self, LineReading};
use std::rc::Rc;
use sung::{attached_supporting_words, focused_row, is_row_active, look_of, looks, next_lyric_transition, next_supporting_transition, rest, rows, Row};

/// Computes the repaint delay for synced lyrics so unfocused visible windows stay
/// in sync with lyric transitions instead of stalling for 1000 ms, while capping
/// continuous word/fill sweeps to 30 fps when unfocused, in Energy Saver, or on Low.
fn lyric_repaint_delay(ms: u64, focused: bool, eco: bool, quality: Quality) -> Option<Duration> {
    if focused && ms <= 8 && !eco && quality == Quality::Full {
        return None;
    }
    let floor = if !focused || eco || quality == Quality::Low {
        33
    } else if quality != Quality::Full {
        16
    } else {
        8
    };
    Some(Duration::from_millis(ms.max(floor)))
}

/// Scale multiplier for the Lyrics → Text size setting (Small / Normal / Large).
pub fn lyric_scale(size: usize) -> f32 {
    [0.78, 1.0, 1.32][size.min(2)]
}

/// Kana above the words, in em of the line.
const RUBY: f32 = 0.42;
/// Lines are this much further apart where kana stand between them.
const RUBY_LEADING: f32 = 1.5;

/// The player tells its position 40 times a second, which light that moves over a letter shows.
/// This goes on evenly in between.
fn clock(ui: &mut Ui, pos: u64, playing: bool) -> u64 {
    let (id, time) = (ui.make_id("clock"), ui.ctx.time);
    let ms = match ui.ctx.try_get::<(f64, f64)>(id) {
        Some((ms, at)) if playing => steady(ms, (time - at) * 1000., pos as f64),
        _ => pos as f64,
    };
    ui.ctx.set(id, (ms, time));
    ms as u64
}
fn steady(shown: f64, passed: f64, told: f64) -> f64 {
    let off = told - shown - passed;
    if off.abs() > 250. { told } else { (shown + passed + off * 0.12).max(shown) }
}

/// A line with what stands above and below it.
struct Stack {
    main: Rc<TextLayout>,
    /// Where what stands below begins.
    base: f32,
    /// First and last byte, where it goes, and the kana.
    ruby: Vec<(usize, usize, Vec2, Rc<TextLayout>)>,
    latin: Option<Rc<TextLayout>>,
    /// Vertical offset and layout for an optional translated line.
    translation: Option<(f32, Rc<TextLayout>)>,
    height: f32,
}
impl Stack {
    fn new(
        ui: &mut Ui,
        words: &str,
        translation_text: Option<&str>,
        reading: Option<&LineReading>,
        show: [bool; 2],
        style: &TextStyle,
    ) -> Self {
        let size = style.size;
        let kana = reading.map_or(&[][..], |r| if show[0] { &r.ruby } else { &[] });
        let main = ui.layout_text(words, &if kana.is_empty() { *style } else { style.leading(RUBY_LEADING) });
        let small = TextStyle::new(size * RUBY).weight(Weight::Bold);
        let mut ruby = Vec::with_capacity(kana.len());
        for r in kana {
            let Some((a, b)) = main.span(r.start, r.end) else { continue };
            let l = ui.layout_text(&r.text, &small);
            let (_, top, height) = main.caret(r.start);
            ruby.push((r.start, r.end, vec2((a + b - l.size.x) * 0.5, top + height * 0.5 - size * 0.46 - l.size.y), l))
        }
        let below = TextStyle { size: (size * 0.52).max(12.), weight: Weight::Semibold, ..*style };
        let latin = reading.filter(|r| show[1] && !r.roman.is_empty()).map(|r| ui.layout_text(&r.roman, &below));
        // The last line has no kana below it that need room.
        let base = main.size.y.max(size) - if ruby.is_empty() { 0. } else { size * 0.24 };
        let after_latin = base + latin.as_ref().map_or(0., |l| l.size.y);
        let tr_style = TextStyle { size: (size * 0.62).max(13.), weight: Weight::Medium, ..*style };
        let translation = translation_text
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| (after_latin + size * 0.14, ui.layout_text(t, &tr_style)));
        let height = translation
            .as_ref()
            .map_or(after_latin, |(y, l)| *y + l.size.y);
        Self { main, base, ruby, latin, translation, height }
    }
}


/// Three dots that light up one after the other until the singing goes on.
fn dots(ui: &mut Ui, ink: Color, at: Vec2, size: f32, part: f32, shown: f32, dim: Color, still: bool) {
    let r = size * 0.14;
    for k in 0..3 {
        let x = (part * 3. - k as f32).clamp(0., 1.);
        let hop = if still { 0. } else { (x * std::f32::consts::PI).sin() };
        let c = at + vec2((k as f32 - 1.) * size * 0.46, -hop * size * 0.14);
        let r = r * (1. + hop * 0.22) * shown;
        ui.painter().fill(Rect::from_center_size(c, Vec2::splat(r * 2.)), r, dim.lerp(ink, x * x * (3. - 2. * x)).fade(shown))
    }
}

/// A quiet switch below the lyrics.
fn chip(ui: &mut Ui, key: &str, a: Rect, label: &str, on: bool, ink: Color) -> bool {
    let (r, h) = hit(ui, key, a, label);
    let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SNAP).clamp(0., 1.);
    ui.painter().fill(a, a.height() * 0.5, ink.fade(0.08 + 0.07 * h + 0.17 * t));
    center(ui, a, label, 12., Weight::Semibold, ink.fade(0.62 + 0.38 * h.max(t)));
    r.clicked()
}

fn matches_lyric(words: &str, query: &str) -> bool {
    words.to_lowercase().contains(query)
}

fn lyric_position(start_ms: u64, offset: i64) -> u64 {
    start_ms.saturating_add_signed(-offset)
}

fn format_offset_seconds(ms: i32) -> String {
    if ms == 0 {
        "0.00 s".into()
    } else {
        format!("{:+.2} s", ms as f64 / 1000.)
    }
}

fn format_offset_input(ms: i32) -> String {
    if ms == 0 {
        "0.00".into()
    } else {
        format!("{:+.2}", ms as f64 / 1000.)
    }
}

fn parse_offset_seconds(raw: &str) -> Option<i32> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_suffix('s')
        .or_else(|| trimmed.strip_suffix('S'))
        .unwrap_or(trimmed)
        .trim()
        .replace(',', ".");
    if stripped.is_empty() {
        return None;
    }
    let val = stripped.parse::<f64>().ok()?;
    if !val.is_finite() {
        return None;
    }
    let ms = (val * 1000.).round();
    Some(ms.clamp(-Extras::MAX_TRACK_OFFSET_MS as f64, Extras::MAX_TRACK_OFFSET_MS as f64) as i32)
}

/// Zero-allocation check for whether `l` has any non-instrumental text worth copying.
fn has_copyable_lyrics(l: &lyrics::Lyrics) -> bool {
    l.lines.iter().any(|line| {
        let w = line.words.trim();
        !w.is_empty() && w != "♪" && w != "♫"
    })
}

/// Joins all non-empty lyric lines into clean plain text for copying, skipping instrumental markers.
pub fn format_lyrics_text(l: &lyrics::Lyrics) -> String {
    let mut out = Vec::with_capacity(l.lines.len());
    for line in &l.lines {
        let w = line.words.trim();
        if w.is_empty() || w == "♪" || w == "♫" {
            continue;
        }
        out.push(w);
        if let Some(tr) = line.translation.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            out.push(tr);
        }
    }
    out.join("\n")
}

#[test]
fn lyric_search_matches_unicode_and_respects_timing_adjustments() {
    assert!(matches_lyric("La VÍA", "vía"));
    assert!(!matches_lyric("La VÍA", "otra"));
    assert_eq!(lyric_position(250, 500), 0);
    assert_eq!(lyric_position(1000, -150), 1150);
}

#[test]
fn offset_seconds_formatting_and_parsing_roundtrip() {
    assert_eq!(format_offset_seconds(0), "0.00 s");
    assert_eq!(format_offset_seconds(250), "+0.25 s");
    assert_eq!(format_offset_seconds(-1500), "-1.50 s");
    assert_eq!(parse_offset_seconds("0"), Some(0));
    assert_eq!(parse_offset_seconds("+0.25 s"), Some(250));
    assert_eq!(parse_offset_seconds("-1,50S"), Some(-1500));
    assert_eq!(parse_offset_seconds("999"), Some(Extras::MAX_TRACK_OFFSET_MS));
    assert_eq!(parse_offset_seconds("-999"), Some(-Extras::MAX_TRACK_OFFSET_MS));
    assert_eq!(parse_offset_seconds(""), None);
    assert_eq!(parse_offset_seconds("abc"), None);
    assert_eq!(parse_offset_seconds("NaN"), None);
}

#[test]
fn format_lyrics_text_skips_blank_and_instrumental_lines() {
    let l = lyrics::Lyrics {
        sync_type: "LINE_SYNCED".into(),
        lines: vec![
            lyrics::LyricLine { words: "  First line  ".into(), ..Default::default() },
            lyrics::LyricLine { words: "   ".into(), ..Default::default() },
            lyrics::LyricLine { words: "♪".into(), ..Default::default() },
            lyrics::LyricLine { words: "Second line".into(), ..Default::default() },
        ],
        ..Default::default()
    };
    assert_eq!(format_lyrics_text(&l), "First line\nSecond line");
}

#[test]
fn a_song_keeps_its_own_timing() {
    let mut extra = Extras { offset: 200, ..Default::default() };
    extra.set_track_offset("spotify:track:a", -1500);
    extra.set_track_offset("spotify:track:b", 90_000);
    let again: Extras = serde_json::from_str(&serde_json::to_string(&extra).unwrap()).unwrap();
    assert_eq!(["a", "b", "c"].map(|n| again.effective_lyric_offset(&format!("spotify:track:{n}"))), [-1300, 30_200, 200]);
    extra.set_track_offset("spotify:track:a", 0);
    assert!(!extra.track_offsets.contains_key("spotify:track:a"));
}

impl Desk {
    /// A panel above its button that moves the lines of one song. The setting stays as it is for the others.
    fn song_offset_popup(&mut self, ui: &mut Ui, song: &Track, offset_btn: Rect) {
        let song_offset = self.extra.track_offset(&song.uri);
        let global_offset = self.extra.offset;
        let screen = ui.ctx.screen.shrink(12.);
        let button = |ctx: &mut Context, label: &str| (ctx.measure(label, 13., Weight::Semibold).x + 28.).max(68.);
        let (apply_w, reset_w) = (button(ui.ctx, tr("Apply")), button(ui.ctx, tr("Reset")));
        let pw = (apply_w + reset_w + 144.).max(316.).min(screen.width());
        let ph = if global_offset != 0 { 166. } else { 146. };
        let px = offset_btn.left().clamp(screen.left(), (screen.right() - pw).max(screen.left()));
        let py = (offset_btn.top() - ph - 8.).clamp(screen.top(), (screen.bottom() - ph).max(screen.top()));
        let popup_rect = rect(px, py, pw, ph);
        let mut close_popup = false;
        let mut new_offset: Option<i32> = None;
        let mut editing_now = false;
        Panel::new(("lyric-offset-popup", &song.uri), popup_rect)
            .order(Order::Popup)
            .padding(14.)
            .corner(18.)
            .show(ui.ctx, |ui| {
                let inner = ui.available();
                let w = inner.width();
                text(ui, sub(inner, 0., 0., w - 82., 24.), tr("Song lyric offset"), 14., Weight::Semibold, WHITE);
                right(
                    ui,
                    sub(inner, w - 80., 0., 80., 24.),
                    &format_offset_seconds(song_offset),
                    13.,
                    Weight::Semibold,
                    if song_offset != 0 { accent_color() } else { MUTED },
                );
                let mut y = 28.;
                if global_offset != 0 {
                    text(
                        ui,
                        sub(inner, 0., y, w, 18.),
                        &tf("Global: {offset}", &[("offset", &format_offset_seconds(global_offset))]),
                        11.5,
                        Weight::Regular,
                        MUTED,
                    );
                    y += 22.;
                }
                let step_gap = 6.;
                let step_w = (w - step_gap * 3.) / 4.;
                for (i, (label, delta)) in [
                    ("-0.5s", -500),
                    ("-0.05s", -50),
                    ("+0.05s", 50),
                    ("+0.5s", 500),
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = i as f32 * (step_w + step_gap);
                    if pill(ui, ("offset-step", i), sub(inner, bx, y, step_w, 30.), label, None, false) {
                        new_offset = Some((song_offset + delta).clamp(
                            -Extras::MAX_TRACK_OFFSET_MS,
                            Extras::MAX_TRACK_OFFSET_MS,
                        ));
                    }
                }
                y += 40.;
                let input_w = (w - reset_w - apply_w - 12.).max(60.);
                let r = ui.in_rect("offset-input", sub(inner, 0., y, input_w, 34.), |ui| {
                    ui.add(TextEdit::new(&mut self.v.collection_tools.lyrics.offset_input).hint("0.00").width(input_w))
                });
                if std::mem::take(&mut self.v.collection_tools.lyrics.offset_focus) {
                    ui.ctx.set_focus(Some(r.id));
                    ui.ctx.request_repaint();
                }
                editing_now = r.focused;
                let apply_enter = r.focused && ui.ctx.input.take_key(Key::Enter);
                if pill(ui, "offset-apply", sub(inner, input_w + 6., y, apply_w, 34.), tr("Apply"), None, false) || apply_enter {
                    if let Some(parsed) = parse_offset_seconds(&self.v.collection_tools.lyrics.offset_input) {
                        new_offset = Some(parsed);
                    }
                }
                if pill(ui, "offset-reset-song", sub(inner, input_w + apply_w + 12., y, reset_w, 34.), tr("Reset"), None, false) {
                    new_offset = Some(0);
                }
            });
        self.v.editing |= editing_now;
        if let Some(next_ms) = new_offset {
            self.extra.set_track_offset(&song.uri, next_ms);
            let formatted = format_offset_input(self.extra.track_offset(&song.uri));
            self.v.collection_tools.lyrics.offset_input = formatted;
            self.save();
            ui.ctx.request_repaint();
        }
        if ui.ctx.input.pressed
            && ui.ctx.input.pointer.is_some_and(|p| !popup_rect.contains(p) && !offset_btn.contains(p))
        {
            close_popup = true;
        }
        if close_popup {
            self.v.collection_tools.lyrics.offset_open = false;
            ui.ctx.set_focus(None);
            ui.ctx.request_repaint();
        }
    }
    /// Find in the current lyrics only. Never fetch a second copy or submit the query.
    fn find_lyrics(&mut self, ui: &mut Ui, b: Rect, song: &Track, l: &lyrics::Lyrics, synced: bool) -> bool {
        let search = &mut self.v.collection_tools.lyrics;
        if search.song != song.uri {
            *search = collection_tools::LyricSearch { song: song.uri.clone(), ..Default::default() };
        }
        let foot = rect(b.left(), b.bottom() + 2., b.width(), 36.);
        let toggle = sub(foot, 0., 0., 34., 36.);
        if !search.open {
            if icon(ui, "find-lyrics", toggle, Icon::Search, tr("Find in lyrics"), false) {
                search.open = true;
                search.focus = true;
                search.offset_open = false;
                ui.ctx.request_repaint();
            }
            if has_copyable_lyrics(l)
                && icon(ui, "copy-lyrics", sub(foot, 34., 0., 34., 36.), Icon::Copy, tr("Copy full lyrics"), false)
            {
                ui.ctx.copy_text(format_lyrics_text(l));
                ui.ctx.toast(Some(Icon::Check), tr("Copied lyrics"));
            }
            let song_offset = self.extra.track_offset(&song.uri);
            let offset_btn = sub(foot, 68., 0., 34., 36.);
            if synced && icon(ui, "lyric-offset", offset_btn, Icon::Clock, tr("Song lyric offset"), search.offset_open || song_offset != 0) {
                search.offset_open ^= true;
                search.offset_focus = search.offset_open;
                search.offset_input = format_offset_input(song_offset);
                ui.ctx.request_repaint();
            }
            if synced && search.offset_open {
                self.song_offset_popup(ui, song, offset_btn);
            }
            return false;
        }
        if icon(ui, "close-find-lyrics", toggle, Icon::Close, tr("Close"), false) {
            search.open = false;
            search.query.clear();
            ui.ctx.set_focus(None);
            ui.ctx.request_repaint();
            return false;
        }
        let w = (foot.width() - 40.).clamp(1., 440.);
        let hint = tr("Find in lyrics");
        let r = ui.in_rect("lyric-search", sub(foot, 40., 0., w, 36.), |ui| {
            ui.add(TextEdit::new(&mut search.query).search().hint(hint).width(w))
        });
        ui.ctx.access_label(r.id, hint);
        if std::mem::take(&mut search.focus) {
            ui.ctx.set_focus(Some(r.id));
            ui.ctx.request_repaint();
        }
        self.v.editing |= r.focused;
        let q = search.query.trim().to_lowercase();
        if q.is_empty() { return false; }
        let mut seek = None;
        let mut copy_menu: Option<String> = None;
        ui.in_rect(("lyric-results", &song.uri), b, |ui| {
            if r.changed { set_scroll_offset(ui, "matches", Vec2::ZERO); }
            ScrollArea::new().id("matches").height(b.height()).show(ui, |ui| {
                let timestamp = if synced { 55. } else { 0. };
                let style = TextStyle::new(17.).weight(Weight::Semibold)
                    .wrap((ui.available_width() - timestamp - 24.).max(1.))
                    .align(if l.is_rtl { TextAlign::Right } else { TextAlign::Left });
                let mut found = false;
                for (i, line) in l.lines.iter().enumerate().filter(|(_, line)| matches_lyric(&line.words, &q)) {
                    found = true;
                    let layout = ui.layout_text(&line.words, &style);
                    let a = row(ui, layout.size.y + 20.);
                    if !ui.clip.intersects(&a) { continue; }
                    let (response, h) = hit(ui, ("match", i), a, &line.words);
                    ui.painter().fill(a, 8., tone(h * 0.11));
                    if synced {
                        text(ui, sub(a, 8., 0., timestamp, a.height()), &format_ms(line.start_ms), 13., Weight::Medium, MUTED);
                        if response.clicked() { seek = Some(line.start_ms); }
                    }
                    if response.secondary_clicked {
                        copy_menu = Some(line.words.clone());
                    }
                    let x = if l.is_rtl { a.right() - layout.size.x - 12. } else { a.left() + timestamp + 12. };
                    ui.painter().text(vec2(x, a.top() + 10.), &layout, text_color());
                }
                if !found { center(ui, b, tr("No matching lines"), 16., Weight::Medium, MUTED); }
            });
        });
        if let Some(ms) = seek {
            search.open = false;
            search.query.clear();
            ui.ctx.set_focus(None);
            self.seek_active(lyric_position(ms, self.extra.effective_lyric_offset(&song.uri)));
            ui.ctx.request_repaint();
        } else if let Some(line) = copy_menu {
            self.popup(ui.ctx, menus::Menu::Lyric { line, full: format_lyrics_text(l) });
        }
        true
    }

    /// How the lines of a song are read, once that is worked out.
    fn readings(&mut self, uri: &str, l: &lyrics::Lyrics) -> Option<Arc<Vec<LineReading>>> {
        let (furigana, latin) = readings::wanted(l.lines.iter().map(|l| l.words.as_str()));
        if !(furigana && !self.extra.no_furigana || latin && self.extra.lyric_latin) {
            return None;
        }
        if let Some(found) = self.v.readings.get(uri) {
            return found.clone();
        }
        if self.v.readings.len() >= 60 {
            self.v.readings.clear()
        }
        self.v.readings.insert(uri.to_owned(), None);
        self.jobs.readings(uri.to_owned(), l.lines.iter().map(|l| l.words.clone()).collect());
        None
    }
    /// How the lyrics can be read, where there is a choice.
    fn verse_foot(&mut self, ui: &mut Ui, a: Rect, l: &lyrics::Lyrics, flat: bool, ink: Color) {
        let (furigana, latin) = readings::wanted(l.lines.iter().map(|l| l.words.as_str()));
        let chips = [(furigana, tr("Furigana"), &mut self.extra.no_furigana, false), (latin, tr("Romanization"), &mut self.extra.lyric_latin, true)];
        let chips: Vec<_> = chips.into_iter().filter(|c| c.0).map(|c| (c.1, ui.ctx.measure(c.1, 12., Weight::Semibold).x + 20., c.2, c.3)).collect();
        let mut taken = chips.iter().map(|c| c.1 + 6.).sum::<f32>();
        // Three buttons stand next to them.
        let tight = if taken > a.width() { 6. } else { 0. };
        taken -= tight * 2. * chips.len() as f32;
        let mut x = if flat { a.width() - taken } else { (a.width() - taken) * 0.5 };
        let mut pressed = false;
        for (label, w, flag, on) in chips {
            let w = w - tight * 2.;
            if chip(ui, label, sub(a, x + 6., a.height() * 0.5 - 12., w, 24.), label, *flag == on, ink) {
                *flag ^= true;
                pressed = true
            }
            x += w + 6.
        }
        if pressed {
            self.save()
        }
    }
    pub fn verse(&mut self, ui: &mut Ui, a: Rect, song: &Track, pos: u64, big: bool) {
        let key = Route::Lyrics(song.uri.clone());
        let is_local = local_files::is_local_uri(&song.uri);
        let has_lyrics_source =
            song.uri.starts_with("spotify:track:") || is_local;
        if has_lyrics_source && (is_local || !self.v.offline) {
            if song.uri.starts_with("spotify:track:") {
                if let Ok(mut map) = self.jobs.tracks.lock() {
                    if map.len() > 256 {
                        map.clear();
                    }
                    map.entry(song.uri.clone()).or_insert_with(|| song.clone());
                }
            }
            self.ensure(&key)
        }
        let page = self.pages.get(&key).cloned();
        let Some(Page::Lyrics(l)) = page.as_deref() else {
            if self.v.offline && !is_local {
                state(
                    ui,
                    Icon::Lyrics,
                    tr("Offline"),
                    tr("Lyrics require an internet connection."),
                    None,
                );
                return;
            }
            if self.loading.contains_key(&key) {
                spinner(ui, a.center(), 1.);
                return;
            }
            center(ui, a, tr("Lyrics unavailable"), 21., Weight::Bold, WHITE);
            if has_lyrics_source
                && pill(
                    ui,
                    "retry",
                    Rect::from_center_size(a.center() + vec2(0., 54.), vec2(112., 36.)),
                    tr("Retry"),
                    Some(Icon::Repeat),
                    false,
                )
            {
                self.reload(key)
            }
            return;
        };
        let found = self.readings(&song.uri, l);
        let show = [!self.extra.no_furigana, self.extra.lyric_latin];
        let synced = l.sync_type != "UNSYNCED"
            && !(l.lines.len() >= 2 && l.lines.iter().all(|line| line.start_ms == l.lines[0].start_ms));
        let playing = self.audio.is_playing();
        let width = a.width().min(1380.);
        // Left aligned on the color of the cover, and what is sung stays white.
        let flat = big && css::spotify();
        // Black text needs a cover that is bright enough, and the big player is dark at the bottom.
        let dark = self.v.expanded || portfolio::on() || self.cover_color(Some((&song.art, song.color))).luma() < 0.36;
        // Nothing there is painted in the color of the cover.
        let on_paper = portfolio::on() && css::light();
        let ink = if on_paper { text_color() } else { WHITE };
        let size = if flat {
            (width * 0.034).clamp(18., 48.)
        } else if big {
            (width * 0.045).clamp(20., 64.)
        } else {
            20.
        } * lyric_scale(self.extra.lyric_size);
        let centered = big && !flat;
        let wrap = width * if big { 0.83 } else { 0.90 };
        let style = TextStyle::new(size).weight(Weight::Bold).wrap(wrap).align(if centered {
            TextAlign::Center
        } else if l.is_rtl {
            TextAlign::Right
        } else {
            TextAlign::Left
        });
        let (furigana, latin) = readings::wanted(l.lines.iter().map(|l| l.words.as_str()));
        let b = rect(a.center().x - width * 0.5, a.top(), width, (a.height() - 40.).max(1.));
        if !l.lines.is_empty() && self.find_lyrics(ui, b, song, l, synced) { return; }
        let done = ui.in_rect(("verse", &song.uri, big), b, |ui| {
            let offset = self.extra.effective_lyric_offset(&song.uri);
            let now = clock(ui, pos, playing).saturating_add_signed(offset);
            let source = (Arc::as_ptr(page.as_ref().unwrap()) as usize, found.as_ref().map_or(0, |r| Arc::as_ptr(r) as usize));
            let id = ui.make_id(("metric", wrap.to_bits(), size.to_bits(), source, show, song.duration_ms));
            let pad = size * 0.78;
            let reading = |i: usize| found.as_ref().and_then(|r| r.get(i));
            let bg_style = TextStyle { size: (size * 0.68).max(13.), weight: Weight::Semibold, ..style };
            let bg_gap = (size * 0.22).max(5.);
            // The rows and how high they are while they are shown.
            let laid: Rc<(Vec<Row>, Vec<f32>)> = ui.ctx.try_get(id).unwrap_or_else(|| {
                let all = rows(l, song.duration_ms);
                let heights: Vec<f32> = all
                    .iter()
                    .map(|r| match r.line {
                        Some(i) => {
                            let lyric = &l.lines[i];
                            let row_style = if lyric.is_background { &bg_style } else { &style };
                            let mut h = Stack::new(ui, &lyric.words, lyric.translation.as_deref(), reading(i), show, row_style).height;
                            if !lyric.is_background {
                                if let Some(bg_text) = lyric.background_words.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                    h += bg_gap + ui.layout_text(bg_text, &bg_style).size.y;
                                }
                            }
                            h + if lyric.is_background { pad * 0.65 } else { pad }
                        }
                        None => size * 1.28 + pad,
                    })
                    .collect();
                let v = Rc::new((all, heights));
                ui.ctx.set(id, v.clone());
                v
            });
            if laid.0.is_empty() {
                return false;
            }
            let active = if synced { focused_row(&laid.0, l, now) } else { None };
            // The first line stands at the top until the song has got far enough to scroll.
            // Dots take no room before and after their time.
            let height = |n: usize| if laid.0[n].line.is_some() || active == Some(n) { laid.1[n] } else { 0. };
            let (lead, tail) = if synced { (size * 0.25, (b.height() - *laid.1.last().unwrap()).max(0.) * 0.5) } else { (0., 0.) };
            let manual = ui.make_id("manual");
            if ui.ctx.input.scroll.y != 0. && ui.ctx.input.pointer.is_some_and(|p| b.contains(p)) {
                ui.ctx.set(manual, ui.ctx.time + 3.)
            }
            let resume = ui.ctx.try_get::<f64>(manual).unwrap_or(0.);
            let n = active.unwrap_or(0);
            let last = ui.ctx.try_get::<usize>(id.with("last"));
            let follow = synced && ui.ctx.time >= resume && (last != Some(n) || resume > 0.);
            let mode = if self.extra.reduce { LyricMode::Line } else { self.extra.lyric_mode };
            let tint = song.color.map(Color::hex).unwrap_or(accent_color()).lerp(WHITE, 0.80);
            let mut next = next_lyric_transition(&laid.0, l, now);
            let mut wake = |ms: u64| next = Some(next.map_or(ms, |n| n.min(ms)));
            if let Some(ms) = next_supporting_transition(l, now) {
                wake(ms);
            }
            let fade = (b.height() * 0.22).min(size * 2.7);
            ScrollArea::new().id("lines").height(b.height()).fade(fade, fade).show(ui, |ui| {
                ui.spacing = 0.;
                ui.space(lead);
                for (n, (line, full)) in laid.0.iter().zip(laid.1.iter()).enumerate() {
                    let standalone_bg = line.line.is_some_and(|i| l.lines[i].is_background);
                    let on = synced && is_row_active(&laid.0, l, n, active, now);
                    let lit = ui.ctx.animate_bool(id.with(("focus", n)), on, Tuning::new(0.42, 0.86)).clamp(0., 1.);
                    let r = row(ui, if line.line.is_some() { *full } else { full * lit });
                    if !ui.clip.intersects(&r) {
                        continue;
                    }
                    let distance = ((r.center().y - b.center().y) / b.height()).abs();
                    let shade = |sung: bool, h: f32| {
                        if !synced {
                            ink
                        } else if on_paper {
                            ink.fade(if sung { 0.42 } else { 0.55 }).lerp(ink, h)
                        } else if flat {
                            match (sung, dark) {
                                (true, _) => Color::white(0.7),
                                (_, true) => Color::white(0.42),
                                _ => Color::black(0.62),
                            }
                            .lerp(ink, h)
                        } else {
                            tint.fade((0.43 - distance * 0.78).clamp(0.16, 0.43)).lerp(ink, h * 0.24)
                        }
                    };
                    // Lines grow from here.
                    let origin = vec2(
                        if centered {
                            b.center().x
                        } else if l.is_rtl {
                            b.right() - 8.
                        } else {
                            b.left() + 6.
                        },
                        r.center().y,
                    );
                    let Some(i) = line.line else {
                        if lit > 0.02 {
                            let side = if centered { 0. } else if l.is_rtl { -0.6 } else { 0.6 };
                            let part = now.saturating_sub(line.from) as f32 / (line.until - line.from).max(1) as f32;
                            dots(ui, ink, origin + vec2(side * size, 0.), size, part, lit, shade(false, 0.), self.extra.reduce);
                            if on {
                                wake(if self.extra.reduce { 100 } else { 0 })
                            }
                        }
                        continue;
                    };
                    let lyric = &l.lines[i];
                    let words = &lyric.words;
                    let (response, h) = hit(ui, i, r, words);
                    if response.clicked() && synced {
                        self.seek_active(lyric_position(line.from, offset));
                        ui.ctx.set(manual, 0.01f64)
                    } else if response.secondary_clicked {
                        self.popup(ui.ctx, menus::Menu::Lyric { line: words.clone(), full: format_lyrics_text(l) });
                    }
                    let row_style = if standalone_bg { &bg_style } else { &style };
                    let Stack { main, base, ruby, latin, translation, height: lead_h } =
                        Stack::new(ui, words, lyric.translation.as_deref(), reading(i), show, row_style);
                    let attached = if standalone_bg { None } else { attached_supporting_words(lyric) };
                    let bg_layout = attached.as_ref().map(|(bg_text, _, _)| ui.layout_text(bg_text, &bg_style));
                    let total_h = lead_h + bg_layout.as_ref().map_or(0., |bl| bg_gap + bl.size.y);
                    let left = |x: &TextLayout| origin.x - x.size.x * if centered { 0.5 } else if l.is_rtl { 1. } else { 0. };
                    let at = vec2(left(&main), r.center().y - total_h * 0.5);
                    let grow_factor = if standalone_bg { 0.04 } else if flat { 0.07 } else if big { 0.12 } else { 0.065 };
                    let scale = 1. + if self.extra.reduce { 0. } else { lit * grow_factor };
                    let sung = !on && (active.is_some_and(|x| n < x) || (synced && now >= line.until));
                    let base_dim = shade(sung, h);
                    let dim = if standalone_bg { base_dim.fade(0.78) } else { base_dim };
                    let peak = if standalone_bg { ink.fade(0.84) } else { ink };
                    let bright = dim.lerp(peak, if on { 1. } else { lit.max(if flat { 0. } else { h * 0.5 }) });
                    // The last letters settle while the next line begins.
                    if synced && mode != LyricMode::Line && (on || lit > 0.01) {
                        let glow = peak.fade(if on { 1. } else { lit });
                        let mut looks = looks(&line.words, words, &main, now, l.is_rtl, mode == LyricMode::Word, glow);
                        if !on {
                            for l in &mut looks {
                                (l.1.lift, l.1.grow) = (l.1.lift * lit, l.1.grow * lit)
                            }
                        }
                        ui.painter().text_sung(at, &main, [dim, bright], scale, origin, |byte| look_of(&looks, byte));
                        for (start, end, to, kana) in &ruby {
                            // Kana go with the kanji they stand over.
                            let word = &words[*start..*end];
                            let count = word.chars().count();
                            let below = |byte: usize| {
                                let x = kana.span(byte, byte + 1).map_or(0., |s| (s.0 + s.1) * 0.5 / kana.size.x.max(1.));
                                let n = ((x * count as f32) as usize).min(count - 1);
                                start + word.char_indices().nth(n).map_or(0, |c| c.0)
                            };
                            ui.painter().text_sung(at + *to, kana, [dim, bright], scale, origin, |byte| look_of(&looks, below(byte)).beside(to.x, RUBY))
                        }
                        if let Some(ms) = rest(&line.words, now).filter(|_| on) {
                            wake(ms)
                        }
                    } else {
                        ui.painter().text_scaled(at, &main, bright, scale, origin);
                        for (_, _, to, kana) in &ruby {
                            ui.painter().text_scaled(at + *to, kana, bright, scale, origin)
                        }
                    }
                    if let Some(l) = &latin {
                        ui.painter().text_scaled(vec2(left(l), at.y + base), l, dim.lerp(ink, lit).fade(0.72), scale, origin)
                    }
                    if let Some((tr_y, tr_layout)) = &translation {
                        ui.painter().text_scaled(vec2(left(tr_layout), at.y + *tr_y), tr_layout, dim.lerp(ink, lit).fade(0.76), scale, origin)
                    }
                    if let (Some((bg_text, bg_window, bg_words)), Some(bg_layout)) = (attached, bg_layout) {
                        let bg_y = at.y + lead_h + bg_gap;
                        let bg_at = vec2(left(&bg_layout), bg_y);
                        let bg_sounding = synced && bg_window.is_some_and(|(s, e)| now >= s && now < e);
                        let bg_dim = base_dim.fade(0.72);
                        let bg_peak = ink.fade(0.84);
                        let bg_lit = if bg_sounding { 1. } else if on { 0.85 } else { lit * 0.6 };
                        let bg_bright = bg_dim.lerp(bg_peak, bg_lit);
                        if synced && mode != LyricMode::Line && !bg_words.is_empty() && (on || lit > 0.01 || bg_sounding) {
                            let bg_glow = bg_peak.fade(if bg_sounding || on { 0.85 } else { lit * 0.7 });
                            let mut bg_looks = looks(&bg_words, bg_text, &bg_layout, now, l.is_rtl, mode == LyricMode::Word, bg_glow);
                            if !bg_sounding && !on {
                                for l in &mut bg_looks {
                                    (l.1.lift, l.1.grow) = (l.1.lift * lit, l.1.grow * lit)
                                }
                            }
                            ui.painter().text_sung(bg_at, &bg_layout, [bg_dim, bg_bright], scale, origin, |byte| look_of(&bg_looks, byte));
                            if let Some(ms) = rest(&bg_words, now).filter(|_| bg_sounding || on) {
                                wake(ms);
                            }
                        } else {
                            ui.painter().text_scaled(bg_at, &bg_layout, bg_bright, scale, origin);
                        }
                    }
                }
                ui.space(tail);
            });
            if let Some(ms) = next.filter(|_| synced && playing) {
                match lyric_repaint_delay(ms, ui.ctx.input.focused, self.extra.eco, ui.ctx.quality) {
                    None => ui.ctx.request_repaint(),
                    Some(delay) => ui.ctx.request_repaint_after(delay),
                }
            }
            if follow {
                let y = (lead + (0..n).map(height).sum::<f32>() + (height(n) - b.height()) * 0.5).max(0.);
                if last.is_none() {
                    set_scroll_offset(ui, "lines", vec2(0., y));
                    ui.ctx.request_repaint()
                } else {
                    scroll_to(ui, "lines", vec2(0., y))
                }
                ui.ctx.set(id.with("last"), n);
                ui.ctx.set(manual, 0f64)
            }
            true
        });
        if !done {
            center(ui, a, tr("Instrumental"), 22., Weight::Bold, MUTED);
            return;
        }
        let foot = &self.v.collection_tools.lyrics;
        if (furigana || latin) && !foot.open {
            self.verse_foot(ui, rect(b.left() + 102., b.bottom() + 6., (width - 102.).max(1.), 26.), l, flat, ink)
        }
    }
}

#[test]
fn lyric_scale_is_strictly_increasing() {
    assert!(lyric_scale(0) < lyric_scale(1) && lyric_scale(1) < lyric_scale(2));
    assert_eq!(lyric_scale(99), lyric_scale(2));
}

#[test]
fn unfocused_lyrics_wake_for_transitions_without_1s_stall() {
    // Active word/fill sweep while unfocused caps smoothly at ~30 fps instead of 1 fps.
    assert_eq!(lyric_repaint_delay(0, false, false, Quality::Full), Some(Duration::from_millis(33)));
    assert_eq!(lyric_repaint_delay(12, false, true, Quality::Reduced), Some(Duration::from_millis(33)));
    // Upcoming line transitions wake on time instead of waiting 1000 ms.
    assert_eq!(lyric_repaint_delay(180, false, false, Quality::Reduced), Some(Duration::from_millis(180)));
    assert_eq!(lyric_repaint_delay(2400, false, true, Quality::Low), Some(Duration::from_millis(2400)));
    // Focused Full quality keeps immediate display-paced repaints during active sweeps.
    assert_eq!(lyric_repaint_delay(4, true, false, Quality::Full), None);
    assert_eq!(lyric_repaint_delay(4, true, false, Quality::Reduced), Some(Duration::from_millis(16)));
    assert_eq!(lyric_repaint_delay(4, true, true, Quality::Full), Some(Duration::from_millis(33)));
}

#[test]
fn the_clock_runs_evenly_and_jumps_with_a_seek() {
    // Told every 25 ms, shown every 7.
    let (mut shown, mut steps) = (1000f64, Vec::new());
    for n in 1..200 {
        let told = 1000. + ((n * 7) / 25 * 25) as f64;
        let next = steady(shown, 7., told);
        steps.push(next - shown);
        shown = next
    }
    assert!((shown - 2393.).abs() < 25., "{shown}");
    assert!(steps[20..].iter().all(|s| (4. ..10.).contains(s)), "{steps:?}");
    assert_eq!(steady(5000., 7., 90_000.), 90_000.);
    assert_eq!(steady(5000., 7., 4900.), 5000., "never backwards for a little");
}

#[test]
#[ignore = "requires a graphics adapter"]
fn render_lyric_progress() {
    struct Demo;
    impl App for Demo {
        fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
            let a = ctx.screen;
            ctx.background().fill(a, 0., Color::hex(0x191927));
            region(ctx, "steps", a, |ui| {
                let line = lyrics::LyricLine { words: "yub4-tify".into(), ..Default::default() };
                let words = sung::words(&line, 1000);
                let layout = ui.layout_text(&line.words, &TextStyle::new(44.).weight(Weight::Bold));
                for (i, ms) in [0, 250, 500, 2000].into_iter().enumerate() {
                    let p = vec2(236., 92. + 65. * i as f32);
                    let looks = looks(&words, &line.words, &layout, ms, false, false, WHITE);
                    ui.painter().text_sung(p - layout.size * 0.5, &layout, [WHITE.fade(0.39), WHITE], 1., p, |byte| look_of(&looks, byte));
                }
            });
        }
    }
    let mut host = rust_glass::headless::Headless::new(472, 340, 1.).unwrap();
    host.settle(&mut Demo, 0.5);
    let frame = host.pixels();
    if let Some(path) = std::env::var_os("MYSTIFY_TEST_PREVIEW") {
        image::save_buffer(path, &frame, 472, 340, image::ColorType::Rgba8).unwrap();
    }
    let light = |y: usize| {
        frame[472 * 4 * y..472 * 4 * (y + 60)]
            .chunks_exact(4)
            .map(|p| p[0] as u64)
            .sum::<u64>()
    };
    assert!(light(62) < light(127) && light(127) < light(192) && light(192) < light(257));
}

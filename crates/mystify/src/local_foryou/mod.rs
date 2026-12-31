//! The For you tab of the Local files view: mixes made from what the listener plays to the end and
//! what they skip, in the way of the mixes of the online home page.
mod mixes;
mod stats;

use super::*;

pub(crate) use stats::observe;

/// Width of a mix on the tab, and the gap between two.
const TILE: f32 = 176.;
const GAP: f32 = 14.;
/// Text on the colored label of a mix.
const LABEL_INK: u32 = 0x16161d;

fn day() -> u64 {
    stats::now() / 86_400
}

impl Desk {
    /// The songs of one mix, as indices into `ts`. Empty when the name is not a mix any more.
    pub(crate) fn local_mix_songs(&self, name: &str, ts: &[Track]) -> Vec<usize> {
        mixes::build(ts, &stats::snapshot(), day()).into_iter().find(|m| m.name == name).map(|m| m.songs).unwrap_or_default()
    }

    /// Feeds the counts of plays and skips. Called every frame.
    pub(crate) fn observe_local_listening(&self) {
        observe(self.audio.now_playing.as_ref().map(|t| t.uri.as_str()), self.audio.position_ms, self.audio.duration_ms);
    }

    pub(crate) fn local_for_you(&mut self, ui: &mut Ui, ts: &[Track]) {
        let list = mixes::build(ts, &stats::snapshot(), day());
        if list.is_empty() {
            state(ui, Icon::Music, tr("Nothing to mix yet"), tr("Play a few songs. yub4-tify learns what you finish and what you skip."), None);
            return;
        }
        let w = ui.available_width();
        let cols = (((w + GAP) / (TILE + GAP)).floor() as usize).clamp(1, 8);
        let tile = (w + GAP) / cols as f32 - GAP;
        let mut chosen: Option<String> = None;
        for (i, a) in cells(ui, list.len(), cols, vec2(GAP, GAP), tile + 44.) {
            if self.mix_tile(ui, ts, &list[i], i, sub(a, 0., 0., tile, tile + 44.)) {
                chosen = Some(list[i].name.clone());
            }
        }
        if let Some(name) = chosen {
            self.v.local_focus = LocalMusicFocus::Mix(name);
            ui.ctx.request_repaint();
        }
    }

    /// One mix: a cover, its name on a colored label, and the artists below.
    fn mix_tile(&mut self, ui: &mut Ui, ts: &[Track], m: &mixes::Mix, key: usize, a: Rect) -> bool {
        let size = a.width();
        let (hit_area, h) = hit(ui, ("local-mix", key), a, &m.name);
        let grow = h * 4.;
        let cover = Rect { min: vec2(a.min.x - grow, a.min.y - grow), max: vec2(a.min.x + size + grow, a.min.y + size + grow) };
        self.cover(ui, cover, &ts[m.songs[0]].art, false, Icon::Music);

        // The name wraps at about 18 letters, over up to three lines.
        let mut lines: Vec<String> = Vec::new();
        for word in m.name.split_whitespace() {
            match lines.last_mut() {
                Some(line) if line.chars().count() + 1 + word.chars().count() <= 18 => {
                    line.push(' ');
                    line.push_str(word);
                }
                _ => lines.push(word.to_owned()),
            }
        }
        lines.truncate(3);
        let label_h = lines.len() as f32 * 18. + 10.;
        let label_w = (lines.iter().map(|l| l.chars().count()).max().unwrap_or(4) as f32 * 7.8 + 22.).min(size - 12.);
        let label = rect(a.left() + 6., a.top() + size - label_h - 6., label_w, label_h);
        ui.painter().fill(label, 9., Color::hex(m.color));
        for (n, line) in lines.iter().enumerate() {
            text(ui, sub(label, 10., 5. + n as f32 * 18., label_w - 12., 18.), line, 13., Weight::Bold, Color::hex(LABEL_INK));
        }
        let artists = fitted(ui, &m.line, &TextStyle::new(12.5), size - 4.);
        text(ui, sub(a, 2., size + 10., size - 4., 20.), artists.as_deref().map_or(m.line.as_str(), |s| s.as_str()), 12.5, Weight::Regular, MUTED);
        hit_area.clicked()
    }
}

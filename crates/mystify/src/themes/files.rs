//! Themes that listeners make: one CSS file each, in the `themes` folder next to the settings.
//! `docs/themes.md` tells how to write one, and [`super::editor`] writes them without code.
use super::*;
use std::{ops::Range, time::SystemTime};

/// Starts the address of a picture in the folder of themes.
pub const PICTURE: &str = "mystify-theme:";
/// Starts the id of a theme that is a file.
const OWN: &str = "file:";
const LARGEST: u64 = 256 << 10;
const MOST: usize = 100;
const DIM: u8 = 45;

pub fn folder() -> PathBuf {
    user_data::data_dir().join("themes")
}
/// Whether this is a theme that brings a background of its own.
pub fn is_own(id: &str) -> bool {
    id == "custom" || id.starts_with(OWN) || gallery::is_shipped(id)
}

#[derive(Clone, Debug, PartialEq)]
pub enum ThemeSettingKind {
    Slider {
        min: f32,
        max: f32,
        default: f32,
        unit: String,
    },
    Toggle {
        default: bool,
    },
    Color {
        default: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThemeSetting {
    pub key: String,
    pub label: String,
    pub kind: ThemeSettingKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: String,
    pub file: String,
    pub source: String,
    pub name: String,
    pub author: String,
    /// What it is like, in a sentence.
    pub about: String,
    pub update_url: String,
    /// The version of the interface it is made for. Without one it leaves the choice alone.
    pub layout: Option<Skin>,
    pub font: Option<String>,
    pub title_font: Option<String>,
    /// Name of a picture next to the file, and how much it is darkened.
    pub wallpaper: Option<String>,
    pub dim: u8,
    pub colors: CustomTheme,
    /// Named color scheme CSS sections declared via `/* @scheme Name */`.
    pub schemes: Vec<(String, String)>,
    /// Declarative theme controls declared via `/* @setting key: ... */`.
    pub settings: Vec<ThemeSetting>,
    /// JavaScript that changes the look while the app runs.
    pub script: Option<String>,
    stamp: Option<(SystemTime, u64)>,
}

impl Theme {
    pub fn parse(file: &str, source: String) -> Self {
        let value = |name: &str| variable(&source, name).map(|at| unquote(&source[at]).to_owned()).filter(|v| !v.is_empty());
        let picture = |v: String| {
            let inside = v.strip_prefix("url(").and_then(|v| v.strip_suffix(')')).map_or(v.as_str(), unquote);
            plain_name(inside).then(|| inside.to_owned())
        };
        let about = |key: &str| about(&source, key).map(|at| source[at].to_owned()).filter(|v| !v.is_empty());
        let (base_css, schemes) = parse_schemes(&source);
        let settings = parse_theme_settings(&source);
        let update_url = about("updateurl")
            .or_else(|| about("update-url"))
            .filter(|u| u.starts_with("https://"))
            .unwrap_or_default();
        let colors = style(&base_css);
        Self {
            id: format!("{OWN}{file}"),
            file: file.to_owned(),
            name: about("name").unwrap_or_else(|| file.trim_end_matches(".css").to_owned()),
            author: about("author").unwrap_or_default(),
            about: about("about").unwrap_or_default(),
            update_url,
            layout: about("layout").and_then(|l| match l.to_ascii_lowercase().as_str() {
                "glass" => Some(Skin::Glass),
                "spotify" => Some(Skin::Spotify),
                _ => None,
            }),
            font: value("--font"),
            title_font: value("--title-font"),
            wallpaper: value("--wallpaper").and_then(picture),
            dim: value("--wallpaper-dim").and_then(|v| css::parse_opacity(&v)).map_or(DIM, |v| (v * 100.).round() as u8),
            colors,
            schemes,
            settings,
            script: script(&source).map(|at| source[at].trim().to_owned()).filter(|s| !s.is_empty()),
            stamp: None,
            source,
        }
    }
    /// Resolves base CSS plus selected `@scheme` and `@setting` overrides.
    pub fn resolved_colors(
        &self,
        scheme: Option<&str>,
        overrides: Option<&HashMap<String, String>>,
    ) -> CustomTheme {
        if self.schemes.is_empty() && self.settings.is_empty() {
            return self.colors;
        }
        let (base_css, _) = parse_schemes(&self.source);
        let mut combined = base_css;
        if let Some((_, css_part)) = scheme
            .and_then(|name| self.schemes.iter().find(|(n, _)| n == name))
            .or_else(|| self.schemes.first())
        {
            combined.push('\n');
            combined.push_str(css_part);
        }
        if !self.settings.is_empty() {
            combined.push_str("\n:root {\n");
            for s in &self.settings {
                let val = overrides
                    .and_then(|m| m.get(&s.key))
                    .cloned()
                    .unwrap_or_else(|| match &s.kind {
                        ThemeSettingKind::Slider { default, unit, .. } => format!("{default}{unit}"),
                        ThemeSettingKind::Toggle { default } => if *default { "1" } else { "0" }.to_owned(),
                        ThemeSettingKind::Color { default } => default.clone(),
                    });
                combined.push_str(&format!("  --{}: {val};\n", s.key));
            }
            combined.push_str("}\n");
        }
        style(&combined)
    }
    /// Whether the file says anything that is understood here.
    fn is_empty(&self) -> bool {
        self.colors == CustomTheme::default()
            && self.script.is_none()
            && self.font.is_none()
            && self.wallpaper.is_none()
            && self.schemes.is_empty()
    }
    /// Sets a variable and leaves the rest of the file as it is.
    pub fn set(&mut self, name: &str, value: &str) {
        let wanted = css::from_vars([&[(name.trim_start_matches('-').to_owned(), value.to_owned())].into()].into_iter());
        let mut source = self.source.clone();
        if let Some(at) = variable(&source, name) {
            source.replace_range(at, value);
        }
        // It is new, or something further down the file overrides it.
        if variable(&source, name).is_none() || wanted.over(style(&source)) != style(&source) {
            source.truncate(source.trim_end().len());
            source.push_str(&format!("\n\n:root {{\n  {name}: {value};\n}}\n"));
        }
        self.replace(source);
    }
    pub fn rename(&mut self, name: &str) {
        self.tell("name", name);
    }
    /// Sets one of the lines at the top.
    pub fn tell(&mut self, key: &str, value: &str) {
        let value: String = value.chars().filter(|c| !c.is_control()).take(60).collect::<String>().replace("*/", "");
        let mut source = self.source.clone();
        match about(&source, key) {
            Some(at) => source.replace_range(at, &value),
            None => source.insert_str(0, &format!("/*\n * @{key} {value}\n */\n")),
        }
        self.replace(source);
    }
    fn replace(&mut self, source: String) {
        *self = Self { stamp: self.stamp, ..Self::parse(&self.file, source) };
    }
}

/// The script of a new theme, which does nothing until somebody changes it.
const STARTER: &str = r#"
<script>
// This runs while the theme is chosen. README.md in this folder explains what you can use.
const { theme, Player } = Mystify;

function paint() {
    const cover = Player.data?.item?.color;
    // Take the slashes away and the buttons follow the cover:
    // if (cover) theme.set({ accent: theme.shade(cover, 0.7) });
}

Player.addEventListener("colorchange", paint);
paint();
</script>
"#;

/// Where the code between `<script>` and `</script>` is.
fn script(source: &str) -> Option<Range<usize>> {
    let start = source.find("<script>")? + "<script>".len();
    Some(start..start + source[start..].find("</script>")?)
}
/// `source` with spaces where the script is, so that nothing in there is taken for CSS.
fn without_script(source: &str) -> String {
    let Some(at) = script(source) else { return source.to_owned() };
    let all = at.start - "<script>".len()..at.end + "</script>".len();
    format!("{}{}{}", &source[..all.start], " ".repeat(all.len()), &source[all.end..])
}
fn style(source: &str) -> CustomTheme {
    css::parse_css_with_stats(&without_script(source)).0
}

/// The theme in a text without the marks that chats put around code.
fn pasted(text: &str) -> &str {
    let text = text.trim().trim_start_matches('\u{feff}');
    let Some(code) = text.strip_prefix("```").and_then(|t| t.strip_suffix("```")) else { return text };
    code.strip_prefix("css").unwrap_or(code).trim()
}
/// A file name without a way out of the folder.
fn plain_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.contains(['/', '\\', ':']) && [".png", ".jpg", ".jpeg", ".webp"].iter().any(|e| lower.len() > e.len() && lower.ends_with(e))
}
fn unquote(s: &str) -> &str {
    let s = s.trim();
    ['"', '\''].iter().find_map(|q| s.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(s)
}
/// Where the value of `@key value` is, in the comments at the top.
fn about(source: &str, key: &str) -> Option<Range<usize>> {
    let top = source.find('{').unwrap_or(source.len());
    let mut start = 0;
    for line in source[..top].split_inclusive('\n') {
        let said = line.trim_start_matches(['/', '*', ' ', '\t']);
        let rest = said.strip_prefix('@').and_then(|l| {
            l.get(..key.len())
                .filter(|p| p.eq_ignore_ascii_case(key))
                .map(|_| &l[key.len()..])
        });
        if let Some(rest) = rest.filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
            let value = rest.split("*/").next().unwrap_or_default().trim();
            let at = start + line.len() - rest.trim_start_matches([' ', '\t']).len();
            return Some(at..at + value.len());
        }
        start += line.len();
    }
    None
}
/// Where the value of the last `--name: value` is, not looking into comments.
fn variable(source: &str, name: &str) -> Option<Range<usize>> {
    let source = &*without_script(source);
    let mut code = source.as_bytes().to_vec();
    let mut from = 0;
    while let Some(open) = source[from..].find("/*").map(|n| from + n) {
        let end = source[open + 2..].find("*/").map_or(source.len(), |n| open + n + 4);
        code[open..end].fill(b' ');
        from = end;
    }
    let code = String::from_utf8(code).ok()?;
    let inside = |c: char| c == '-' || c == '_' || c.is_ascii_alphanumeric();
    let (at, _) = code.rmatch_indices(name).find(|(at, _)| {
        !code[..*at].ends_with(inside) && code[at + name.len()..].trim_start().starts_with(':')
    })?;
    let start = at + code[at..].find(':')? + 1;
    let end = code[start..].find([';', '}']).map_or(code.len(), |n| start + n);
    let value = &code[start..end];
    let start = start + value.len() - value.trim_start().len();
    Some(start..start + value.trim().len())
}

/// The listener's themes.
#[derive(Default)]
pub struct Library {
    pub list: Vec<Theme>,
    scanned: Option<Instant>,
    /// When the theme with this id was changed in Settings and is not in its file yet.
    unsaved: Option<(String, Instant)>,
}

impl Library {
    pub fn read() -> Self {
        let mut all = Self::default();
        all.scan(&folder());
        all
    }
    /// One of the listener's, or one that comes with the app.
    pub fn find(&self, id: &str) -> Option<&Theme> {
        self.own(id).or_else(|| gallery::find(id))
    }
    /// The layout that comes with a theme. Those of the listener are for the Mystify layout.
    pub fn layout(&self, id: &str) -> Option<Skin> {
        if self.own(id).is_some() { Some(Skin::Spotify) } else { self.find(id)?.layout }
    }
    pub fn own(&self, id: &str) -> Option<&Theme> {
        self.list.iter().find(|t| t.id == id)
    }
    pub fn base(&self, id: &str, palette: Palette) -> Base {
        self.base_with(id, palette, None, None)
    }
    pub fn base_with(
        &self,
        id: &str,
        palette: Palette,
        scheme: Option<&str>,
        overrides: Option<&HashMap<String, String>>,
    ) -> Base {
        if id == "custom" {
            Base::Palette(palette)
        } else if let Some(theme) = self.find(id) {
            Base::File(theme.resolved_colors(scheme, overrides))
        } else {
            super::find(id).map_or(Base::Plain, Base::Preset)
        }
    }
    /// Reads files that are new or have changed.
    pub fn scan(&mut self, dir: &std::path::Path) {
        self.scanned = Some(Instant::now());
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")));
        files.sort();
        files.truncate(MOST);
        let mut old = std::mem::take(&mut self.list);
        for path in files {
            let Some(file) = path.file_name().and_then(|n| n.to_str()) else { continue };
            let known = old.iter().position(|t| t.file == file).map(|n| old.swap_remove(n));
            let Some(stamp) = std::fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= LARGEST).and_then(|m| Some((m.modified().ok()?, m.len()))) else {
                continue;
            };
            // An editor can empty a file before it writes to it.
            match known {
                Some(theme) if theme.stamp == Some(stamp) || stamp.1 == 0 => self.list.push(theme),
                _ => {
                    let Ok(raw) = std::fs::read(&path) else { continue };
                    let source = String::from_utf8_lossy(&raw).trim_start_matches('\u{feff}').to_owned();
                    self.list.push(Theme { stamp: Some(stamp), ..Theme::parse(file, source) });
                }
            }
        }
        self.list.sort_by_key(|t| (t.name.to_lowercase(), t.file.clone()));
    }
    pub fn change(&mut self, id: &str, change: impl FnOnce(&mut Theme)) {
        if let Some(theme) = self.list.iter_mut().find(|t| t.id == id) {
            change(theme);
            self.unsaved = Some((id.to_owned(), Instant::now()));
        }
    }
    fn write(&mut self, dir: &std::path::Path) {
        let Some((id, _)) = self.unsaved.take() else { return };
        if let Some(theme) = self.find(&id) {
            mystify_core::util::replace_file(&dir.join(&theme.file), &theme.source);
        }
        self.scan(dir);
    }
    /// Makes a theme file and returns its id.
    fn create(&mut self, dir: &std::path::Path, title: &str, colors: &CustomTheme) -> std::io::Result<String> {
        let source = format!("/*\n * @name {title}\n * @layout spotify\n */\n\n:root {{\n{}}}\n{STARTER}", editor::written(colors));
        self.create_from(dir, title, source)
    }
    /// The same with everything that is in `source`.
    fn create_from(&mut self, dir: &std::path::Path, title: &str, source: String) -> std::io::Result<String> {
        std::fs::create_dir_all(dir)?;
        let numbered = |usual: &str, between: &str, n: u32| if n == 1 { usual.to_owned() } else { format!("{usual}{between}{n}") };
        let file = (1..).map(|n| numbered("my-theme", "-", n) + ".css").find(|f| !dir.join(f).exists()).expect("numbers do not end");
        let name = (1..).map(|n| numbered(title, " ", n)).find(|name| self.list.iter().all(|t| t.name != *name)).expect("numbers do not end");
        let mut theme = Theme::parse(&file, source);
        theme.rename(&name);
        std::fs::write(dir.join(&file), &theme.source)?;
        self.scan(dir);
        Ok(format!("{OWN}{file}"))
    }
    /// Copies a theme into the folder, with its picture when that is next to it.
    fn add(&mut self, from: &std::path::Path, dir: &std::path::Path) -> Option<String> {
        let source = std::fs::metadata(from).ok().filter(|m| m.len() <= LARGEST).and_then(|_| std::fs::read(from).ok())?;
        let theme = Theme::parse("", String::from_utf8_lossy(&source).into_owned());
        if theme.is_empty() {
            return None;
        }
        let file = extensions::install(from, dir).ok()?;
        if let Some(picture) = theme.wallpaper.map(|p| from.with_file_name(p)).filter(|p| p.is_file()) {
            let _ = extensions::install(&picture, dir);
        }
        self.scan(dir);
        Some(format!("{OWN}{file}"))
    }
    /// Takes a theme off the list. Its file gets another ending and stays.
    fn remove(&mut self, id: &str, dir: &std::path::Path) -> bool {
        self.write(dir);
        let Some(file) = self.find(id).map(|t| t.file.clone()) else { return false };
        let done = std::fs::rename(dir.join(&file), dir.join(format!("{file}.bak"))).is_ok();
        self.scan(dir);
        done
    }
}

impl Desk {
    /// Follows the theme files and puts the chosen theme below everything else.
    pub fn theme_step(&mut self, ctx: &mut Context) {
        let watch = self.effective_theme().starts_with(OWN) || self.route == Route::Settings;
        if watch && self.themes.unsaved.is_none() && self.themes.scanned.is_none_or(|at| at.elapsed() >= Duration::from_millis(500)) {
            self.themes.scan(&folder());
        }
        if self.themes.unsaved.as_ref().is_some_and(|(_, at)| !ctx.input.down && at.elapsed() >= Duration::from_millis(400)) {
            self.themes.write(&folder());
        }
        if watch {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        css::set_base(self.theme_base());
        let theme = css::active();
        let shape = [theme.panel_radius, theme.gap, theme.row_height, theme.cover_size];
        if std::mem::replace(&mut self.v.theme_shape, shape) != shape {
            self.look = Look::of(self.extra.skin.unwrap_or_default()).themed(&theme);
        }
        if std::mem::replace(&mut self.v.backdrop, css::blurs()) != css::blurs() {
            self.art.clear(ctx);
        }
        let own = self.themes.find(self.effective_theme());
        let font = own.and_then(|t| t.font.as_deref());
        let title = own.and_then(|t| t.title_font.as_deref()).or(font).unwrap_or(TITLE_FONT);
        let font = font.unwrap_or(FONT);
        if ctx.text.sans != font || ctx.text.title != title {
            portfolio::add_font(ctx, font);
            (ctx.text.sans, ctx.text.title) = (font.to_owned(), title.to_owned());
            // Forgets text laid out in the font before.
            ctx.text.add_font(Vec::new());
        }
    }
    /// The picture behind the app and how much it is darkened, in percent.
    pub fn background_picture(&self) -> Option<(ImageSet, u8)> {
        if let Some(path) = &self.extra.custom_background {
            return Some((custom_background_art(path), self.extra.custom_background_dim));
        }
        let theme = self.themes.find(self.effective_theme())?;
        let path = folder().join(theme.wallpaper.as_ref()?);
        let source = ImageSource { url: format!("{PICTURE}{}", path.display()), width: Some(1920), height: Some(1080) };
        Some((ImageSet { sources: vec![source] }, theme.dim))
    }
    pub fn has_background(&self) -> bool {
        self.extra.desktop.on || self.background_picture().is_some() || self.cover_backdrop()
    }
    /// Whether the theme puts the cover behind the panels, and the listener allows such things.
    pub fn cover_backdrop(&self) -> bool {
        css::backdrop() && self.extra.graphics != Graphics::Off && !self.extra.plain
    }
    pub fn install_theme(&mut self, ctx: &mut Context, path: &std::path::Path) {
        match self.themes.add(path, &folder()) {
            Some(id) => {
                self.set_theme(ctx, &id);
                ctx.toast(Some(Icon::Check), tr("Theme added"))
            }
            None => ctx.toast(Some(Icon::Warning), tr("This file has no yub4-tify theme in it")),
        }
    }
    /// Adds a theme that was pasted as text. Returns whether `text` is one.
    pub fn paste_theme(&mut self, ctx: &mut Context, text: &str) -> bool {
        let source = pasted(text);
        let theme = Theme::parse("", source.to_owned());
        if source.len() as u64 > LARGEST || about(source, "name").is_none() || theme.is_empty() {
            return false;
        }
        if let Ok(id) = self.themes.create_from(&folder(), &theme.name, theme.source) {
            self.set_theme(ctx, &id);
            ctx.toast(Some(Icon::Check), tr("Theme added"))
        }
        true
    }
    /// Makes a theme that starts with the look of now.
    pub fn new_theme(&mut self, ctx: &mut Context) {
        let title = tr("My theme");
        let made = self.themes.create(&folder(), title, &css::active());
        self.edit_new(ctx, made);
    }
    /// Copies a theme that comes with the app, so that it can be changed.
    pub fn copy_theme(&mut self, ctx: &mut Context, id: &str) {
        let Some(theme) = self.themes.find(id).cloned() else { return };
        let mut mine = theme.clone();
        mine.tell("author", "");
        mine.tell("layout", "spotify");
        let title = tf("My {name}", &[("name", &theme.name)]);
        let made = self.themes.create_from(&folder(), &title, mine.source);
        self.edit_new(ctx, made);
    }
    fn edit_new(&mut self, ctx: &mut Context, made: std::io::Result<String>) {
        match made {
            Ok(id) => {
                self.set_theme(ctx, &id);
            }
            Err(_) => ctx.toast(Some(Icon::Warning), tr("Couldn’t save the theme. Check disk space and permissions.")),
        }
    }
    pub fn remove_theme(&mut self, ctx: &mut Context, id: &str) {
        if self.themes.remove(id, &folder()) {
            self.set_theme(ctx, "");
            ctx.toast(Some(Icon::Check), tr("Theme removed. Its file stays in the folder as a backup."));
        }
    }
}

fn parse_schemes(source: &str) -> (String, Vec<(String, String)>) {
    let body = without_script(source);
    let mut base = String::new();
    let mut schemes: Vec<(String, String)> = Vec::new();
    let mut current: Option<(String, String)> = None;
    for line in body.lines() {
        let trimmed = line.trim();
        let marker = trimmed
            .strip_prefix("/*")
            .and_then(|s| s.strip_suffix("*/"))
            .map(str::trim)
            .and_then(|s| s.strip_prefix("@scheme"))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(name) = marker {
            if let Some(prev) = current.take() {
                schemes.push(prev);
            }
            current = Some((name.chars().take(48).collect(), String::new()));
            continue;
        }
        if let Some((_, ref mut buf)) = current {
            buf.push_str(line);
            buf.push('\n');
        } else {
            base.push_str(line);
            base.push('\n');
        }
    }
    if let Some(last) = current {
        schemes.push(last);
    }
    (base, schemes)
}

fn pretty_key(key: &str) -> String {
    let mut out = String::new();
    for (i, word) in key.split(['-', '_']).filter(|w| !w.is_empty()).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            if i == 0 {
                out.extend(first.to_uppercase());
            } else {
                out.push(first);
            }
            out.extend(chars);
        }
    }
    if out.is_empty() { key.to_owned() } else { out }
}

fn parse_theme_settings(source: &str) -> Vec<ThemeSetting> {
    let mut out = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        let Some(spec) = trimmed
            .strip_prefix("/*")
            .and_then(|s| s.strip_suffix("*/"))
            .map(str::trim)
            .and_then(|s| s.strip_prefix("@setting"))
            .map(str::trim)
        else {
            continue;
        };
        let Some((key_raw, rest_raw)) = spec.split_once(':') else { continue };
        let key: String = key_raw
            .trim()
            .trim_start_matches('-')
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if key.is_empty() || out.iter().any(|s: &ThemeSetting| s.key == key) {
            continue;
        }
        let rest = rest_raw.trim();
        let kind = if let Some(s) = rest.strip_prefix("slider") {
            let Some((range_part, def_part)) = s.split_once('=') else { continue };
            let Some((min_s, max_s)) = range_part.trim().split_once("..") else { continue };
            let Ok(min) = min_s.trim().parse::<f32>() else { continue };
            let Ok(max) = max_s.trim().parse::<f32>() else { continue };
            if !(min.is_finite() && max.is_finite() && max > min) {
                continue;
            }
            let def_trim = def_part.trim();
            let num_len = def_trim
                .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
                .unwrap_or(def_trim.len());
            let Ok(default) = def_trim[..num_len].parse::<f32>() else { continue };
            let unit = def_trim[num_len..].trim().to_owned();
            ThemeSettingKind::Slider { min, max, default: default.clamp(min, max), unit }
        } else if let Some(s) = rest.strip_prefix("toggle") {
            let Some((_, def_part)) = s.split_once('=') else { continue };
            let d = def_part.trim().eq_ignore_ascii_case("true") || def_part.trim() == "1";
            ThemeSettingKind::Toggle { default: d }
        } else if let Some(s) = rest.strip_prefix("color") {
            let Some((_, def_part)) = s.split_once('=') else { continue };
            let val = def_part.trim();
            if css::parse_color(val).is_none() {
                continue;
            }
            ThemeSettingKind::Color { default: val.to_owned() }
        } else {
            continue;
        };
        out.push(ThemeSetting {
            label: pretty_key(&key),
            key,
            kind,
        });
        if out.len() >= 24 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEON: &str = include_str!("../../../../docs/examples/neon-night.css");

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mystify-themes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_says_what_it_is_and_changes_more_than_colors() {
        let t = Theme::parse("a.css", "/* @name Two  words\n * @author Me */\n/* @layout Spotify */ :root { --font: \"Segoe UI\"; --wallpaper: url('sea.jpg'); --wallpaper-dim: 30%; --gap: 99px; --row-height: 40px }".into());
        assert_eq!((t.name.as_str(), t.author.as_str(), t.layout), ("Two  words", "Me", Some(Skin::Spotify)));
        assert_eq!((t.font.as_deref(), t.wallpaper.as_deref(), t.dim), (Some("Segoe UI"), Some("sea.jpg"), 30));
        assert_eq!((t.colors.gap, t.colors.row_height), (Some(28.), Some(40.)), "kept to what pages have room for");
        assert_eq!(Theme::parse("bare.css", String::new()).name, "bare");
        for bad in ["../sea.jpg", "C:\\sea.jpg", "https://a.b/c.png", "notes.txt", ".png"] {
            assert_eq!(Theme::parse("a.css", format!(":root {{ --wallpaper: url({bad}) }}")).wallpaper, None, "{bad}");
        }
    }
    #[test]
    fn a_change_leaves_the_rest_of_the_file_alone() {
        let source = "/* --accent: #111111; ü */\n:root {\n  --accent : #222222; /* mine */\n  --accent-color2: x;\n}\n";
        let mut t = Theme::parse("a.css", source.into());
        t.set("--accent", "#abcdef");
        assert_eq!(t.source, source.replace("#222222", "#abcdef"));
        t.set("--gap", "6px");
        assert!(t.source.starts_with(&source.replace("#222222", "#abcdef").trim_end().to_owned()));
        assert_eq!((t.colors.accent, t.colors.gap), (Some(Color::hex(0xabcdef)), Some(6.)));
        t.rename("New */ name");
        assert_eq!(t.name, "New  name");
        t.rename("Other");
        assert_eq!((t.name.as_str(), t.source.matches("@name").count()), ("Other", 1));
        // Another name for the same color further down wins, so the new one goes below it.
        let mut t = Theme::parse("a.css", ":root { --text: #111111; } body { color: #222222; }".into());
        for color in [0x333333, 0x444444] {
            t.set("--text", &format!("#{color:06x}"));
            assert_eq!(t.colors.text, Some(Color::hex(color)));
        }
        assert_eq!(t.source.matches("--text").count(), 2);
    }
    #[test]
    fn a_script_is_kept_apart_from_the_colors() {
        let source = "/* @name Live */\n:root { --accent: #111111; }\n\n<script>\nconst x = { '--accent': 1 }; // --accent: #222222; }\n</script>\n";
        let mut t = Theme::parse("a.css", source.into());
        assert_eq!((t.colors.accent, t.script.as_deref()), (Some(Color::hex(0x111111)), Some("const x = { '--accent': 1 }; // --accent: #222222; }")));
        let script = t.script.clone();
        t.set("--accent", "#abcdef");
        t.set("--gap", "6px");
        assert_eq!((t.colors.accent, t.colors.gap, t.script.clone()), (Some(Color::hex(0xabcdef)), Some(6.), script));
        assert_eq!(Theme::parse("a.css", "<script>\n</script>".into()).script, None);
        assert_eq!(Theme::parse("a.css", ":root { --gap: 5px } <script> never closed".into()).script, None);
    }
    #[test]
    fn a_theme_is_found_in_what_was_pasted() {
        let theme = "/*\n * @name Sea\n */\n:root { --accent: #00aaff }";
        for text in [theme.to_owned(), format!("  {theme}\n"), format!("```css\n{theme}\n```"), format!("```\n{theme}\n```\n")] {
            assert_eq!(pasted(&text), theme);
        }
        assert_eq!(pasted("Just words"), "Just words");
    }
    #[test]
    fn themes_come_change_and_go_with_their_files() {
        let (dir, elsewhere) = (temp("own"), temp("from"));
        let mut all = Library::default();
        let id = all.create(&dir, "My theme", &CustomTheme { accent: Some(Color::hex(0xff8800)), gap: Some(6.), ..Default::default() }).unwrap();
        let second = all.create(&dir, "My theme", &CustomTheme::default()).unwrap();
        assert_eq!((all.find(&id).unwrap().name.as_str(), all.find(&second).unwrap().name.as_str()), ("My theme", "My theme 2"));
        assert!(all.base(&id, Palette::default()) != Base::Plain);
        assert_eq!([&id, &second].map(|id| all.find(id).unwrap().layout), [Some(Skin::Spotify); 2]);
        assert!(all.find(&id).unwrap().script.as_ref().is_some_and(|s| s.contains("colorchange")), "it starts with a script to change");
        assert_eq!((all.find(&id).unwrap().colors.accent, all.find(&id).unwrap().colors.gap), (Some(Color::hex(0xff8800)), Some(6.)));

        all.change(&id, |t| t.set("--accent", "#00ff00"));
        all.write(&dir);
        let mut again = Library::default();
        again.scan(&dir);
        assert_eq!(again.find(&id).unwrap().colors.accent, Some(Color::hex(0x00ff00)), "it is in the file");
        std::fs::write(dir.join("my-theme.css"), ":root { --accent: #0000ff }").unwrap();
        all.scan(&dir);
        assert_eq!(all.find(&id).unwrap().colors.accent, Some(Color::hex(0x0000ff)), "a change from outside is seen");

        std::fs::write(elsewhere.join("neon-night.css"), NEON.replace("--font", "--wallpaper: url(\"sky.png\");\n  --font")).unwrap();
        std::fs::write(elsewhere.join("sky.png"), "picture").unwrap();
        let added = all.add(&elsewhere.join("neon-night.css"), &dir).unwrap();
        assert!(all.find(&added).is_some() && dir.join("sky.png").is_file());
        std::fs::write(elsewhere.join("page.css"), "p { margin: 0 }").unwrap();
        assert_eq!(all.add(&elsewhere.join("page.css"), &dir), None);

        assert!(all.remove(&added, &dir) && all.find(&added).is_none());
        assert!(dir.join("neon-night.css.bak").is_file(), "nobody's work is deleted");
        assert!(all.base(&added, Palette::default()) == Base::Plain);
        for d in [dir, elsewhere] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }
    #[test]
    fn the_example_of_the_guide_is_a_whole_theme() {
        let t = Theme::parse("neon-night.css", NEON.into());
        assert_eq!((t.name.as_str(), t.font.is_some()), ("Neon night", true));
        let c = t.colors;
        assert!([c.bg_top, c.bg_bottom, c.accent, c.text, c.muted, c.panel, c.raised, c.hover, c.popup].iter().all(Option::is_some));
        assert!([c.panel_radius, c.card_radius, c.button_radius, c.cover_radius, c.gap, c.row_height, c.cover_size].iter().all(Option::is_some));
        let full = Base::File(c).colors(Skin::Spotify);
        assert_eq!((full.button_bg, full.play_bg), (c.raised, c.accent), "the rest comes from the main colors");
    }
    #[test]
    fn parses_update_url_schemes_settings_and_contrast_ratio() {
        let src = r#"/*
 * @name Multi
 * @updateURL https://raw.githubusercontent.com/a/b/main/multi.css
 */
/* @setting panel-radius: slider 0..24 = 12px */
/* @setting accent: color = #ff5500 */
/* @setting compact: toggle = false */
:root { --panel: #101010; }
/* @scheme Mocha */
:root { --accent: #cba6f7; }
/* @scheme Latte */
:root { --accent: #8839ef; --panel: #eff1f5; }
"#;
        let t = Theme::parse("multi.css", src.into());
        assert_eq!(t.update_url, "https://raw.githubusercontent.com/a/b/main/multi.css");
        assert_eq!(t.schemes.len(), 2);
        assert_eq!(t.schemes[0].0, "Mocha");
        assert_eq!(t.schemes[1].0, "Latte");
        assert_eq!(t.settings.len(), 3);
        let mocha = t.resolved_colors(Some("Mocha"), None);
        assert_eq!(mocha.panel_radius, Some(12.));
        assert_eq!(mocha.accent, Some(Color::hex(0xff5500)));
        let mut overrides = HashMap::new();
        overrides.insert("accent".into(), "#123456".into());
        let latte = t.resolved_colors(Some("Latte"), Some(&overrides));
        assert_eq!(latte.panel, Some(Color::hex(0xeff1f5)));
        assert_eq!(latte.accent, Some(Color::hex(0x123456)));
        assert!(editor::contrast_ratio(Color::WHITE, Color::BLACK) > 20.0);
        assert!((editor::contrast_ratio(Color::hex(0x444444), Color::hex(0x444444)) - 1.0).abs() < 1e-4);
    }
}

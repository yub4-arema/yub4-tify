//! Whole themes that come with the app. They are files in the `themes` folder of the repository,
//! written like those of listeners, and `docs/themes.md` tells how to add one.
use super::*;
use files::Theme;
use std::sync::OnceLock;

/// Starts the id of one of them.
const SHIPPED: &str = "gallery:";

macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_str!(concat!("../../../../themes/", $name, ".css")))),*] };
}
/// In the order in which they are shown.
const FILES: &[(&str, &str)] = files! {
    "portfolio" "dynamic" "chameleon" "daylight" "spectrum" "aurora" "terminal" "vinyl" "arcade" "bubblegum" "blueprint" "dusk" "compact" "adwaita" "adwaita-light"
};

pub fn all() -> &'static [Theme] {
    static ALL: OnceLock<Vec<Theme>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .iter()
            .map(|(name, source)| {
                let mut theme = Theme::parse(&format!("{name}.css"), (*source).to_owned());
                theme.id = format!("{SHIPPED}{name}");
                theme
            })
            .collect()
    })
}
pub fn is_shipped(id: &str) -> bool {
    id.starts_with(SHIPPED)
}
pub fn find(id: &str) -> Option<&'static Theme> {
    is_shipped(id).then(|| all().iter().find(|t| t.id == id)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::tests::contrast;

    #[test]
    fn every_file_of_the_folder_is_a_whole_theme_in_the_app() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../themes");
        let mut there: Vec<String> = std::fs::read_dir(folder).unwrap().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".css").map(str::to_owned)).collect();
        let mut known: Vec<&str> = FILES.iter().map(|f| f.0).collect();
        there.sort();
        known.sort();
        assert_eq!(there, known, "add the name of a new file to FILES");
        let mut names: Vec<&str> = all().iter().map(|t| t.name.as_str()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), FILES.len());
        for t in all() {
            assert!(!t.author.is_empty() && !t.about.is_empty() && t.layout.is_some(), "{}: author, about and layout", t.file);
            assert!(t.wallpaper.is_none(), "{}: pictures don't come with the app", t.file);
            let c = t.colors;
            let color = |name: &str, c: Option<Color>| c.unwrap_or_else(|| panic!("{}: {name} is missing", t.file)).to_hex();
            let (panel, raised, hover) = (color("--panel", c.panel), color("--raised", c.raised), color("--hover", c.hover));
            let (text, muted, accent) = (color("--text", c.text), color("--muted", c.muted), color("--accent", c.accent));
            let ink = color("--bg-bottom", c.ink.or(c.bg_bottom));
            color("--bg-top", c.bg_top);
            for (what, a, b, least) in [
                ("text on cards", text, raised, 7.),
                ("text under the pointer", text, hover, 4.5),
                ("grey text on panels", muted, panel, 4.5),
                ("grey text on cards", muted, raised, 4.5),
                ("accent on panels", accent, panel, 4.5),
                ("icon on the play button", ink, accent, 4.5),
            ] {
                let found = contrast(a, b);
                assert!(found >= least, "{}: {what} is {found:.2}:1 and needs {least}:1", t.file);
            }
        }
    }
}

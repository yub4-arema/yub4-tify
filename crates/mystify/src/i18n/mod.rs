//! UI language: system detection, persistence and a small JSON catalog.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    Russian,
    Polish,
    German,
    Spanish,
    Indonesian,
    French,
    Portuguese,
    Italian,
    Turkish,
    Hindi,
    Chinese,
    Japanese,
    Arabic,
}

impl Language {
    /// The most widely spoken ones first.
    pub const ALL: [Self; 14] = [
        Self::English,
        Self::Chinese,
        Self::Hindi,
        Self::Spanish,
        Self::Arabic,
        Self::French,
        Self::Portuguese,
        Self::Russian,
        Self::Indonesian,
        Self::German,
        Self::Japanese,
        Self::Turkish,
        Self::Italian,
        Self::Polish,
    ];

    /// As in the languages of the web.
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
            Self::Polish => "pl",
            Self::German => "de",
            Self::Spanish => "es",
            Self::Indonesian => "id",
            Self::French => "fr",
            Self::Portuguese => "pt",
            Self::Italian => "it",
            Self::Turkish => "tr",
            Self::Hindi => "hi",
            Self::Chinese => "zh",
            Self::Japanese => "ja",
            Self::Arabic => "ar",
        }
    }
    /// Name shown in the language picker, always in that language.
    pub fn native_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Russian => "Русский",
            Self::Polish => "Polski",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
            Self::Indonesian => "Bahasa Indonesia",
            Self::French => "Français",
            Self::Portuguese => "Português (Brasil)",
            Self::Italian => "Italiano",
            Self::Turkish => "Türkçe",
            Self::Hindi => "हिन्दी",
            Self::Chinese => "简体中文",
            Self::Japanese => "日本語",
            Self::Arabic => "العربية",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|l| *l == self).unwrap_or_default()
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or_default()
    }

    #[cfg(any(not(windows), test))]
    pub fn from_locale(locale: &str) -> Self {
        let code = locale
            .trim()
            .split(['_', '-', '.', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match code.as_str() {
            "ru" | "be" | "kk" => Self::Russian,
            "pl" => Self::Polish,
            "de" => Self::German,
            "es" | "ca" | "gl" => Self::Spanish,
            "id" | "in" => Self::Indonesian,
            "fr" => Self::French,
            "pt" => Self::Portuguese,
            "it" => Self::Italian,
            "tr" => Self::Turkish,
            "hi" => Self::Hindi,
            "zh" => Self::Chinese,
            "ja" => Self::Japanese,
            "ar" => Self::Arabic,
            _ => Self::English,
        }
    }

    /// Best-effort system UI locale on a first launch.
    pub fn detect() -> Self {
        if cfg!(test) {
            return Self::English;
        }
        #[cfg(windows)]
        {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetUserDefaultUILanguage() -> u16;
            }
            let lang = unsafe { GetUserDefaultUILanguage() };
            return match lang & 0x03ff {
                0x19 => Self::Russian,
                0x15 => Self::Polish,
                0x07 => Self::German,
                0x0a => Self::Spanish,
                0x21 => Self::Indonesian,
                0x0c => Self::French,
                0x16 => Self::Portuguese,
                0x10 => Self::Italian,
                0x1f => Self::Turkish,
                0x39 => Self::Hindi,
                0x04 => Self::Chinese,
                0x11 => Self::Japanese,
                0x01 => Self::Arabic,
                _ => Self::English,
            };
        }
        #[cfg(not(windows))]
        {
            let env = ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"]
                .iter()
                .find_map(|k| std::env::var(k).ok())
                .unwrap_or_default();
            let locale = if env.is_empty() || env == "C" || env == "POSIX" {
                #[cfg(target_os = "macos")]
                {
                    std::process::Command::new("defaults")
                        .args(["read", "-g", "AppleLocale"])
                        .output()
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                        .unwrap_or_default()
                }
                #[cfg(not(target_os = "macos"))]
                String::new()
            } else {
                env
            };
            Self::from_locale(&locale)
        }
    }
}

type Catalog = HashMap<String, String>;

fn catalog(lang: Language) -> Option<&'static Catalog> {
    static OPEN: [OnceLock<Catalog>; Language::ALL.len()] = [const { OnceLock::new() }; Language::ALL.len()];
    let gz: &'static [u8] = match lang {
        Language::English => return None,
        Language::Russian => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/ru.json.gz")),
        Language::Polish => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/pl.json.gz")),
        Language::German => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/de.json.gz")),
        Language::Spanish => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/es.json.gz")),
        Language::Indonesian => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/id.json.gz")),
        Language::French => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/fr.json.gz")),
        Language::Portuguese => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/pt.json.gz")),
        Language::Italian => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/it.json.gz")),
        Language::Turkish => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/tr.json.gz")),
        Language::Hindi => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/hi.json.gz")),
        Language::Chinese => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/zh.json.gz")),
        Language::Japanese => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/ja.json.gz")),
        Language::Arabic => include_bytes!(concat!(env!("OUT_DIR"), "/i18n/ar.json.gz")),
    };
    Some(OPEN[lang.index()].get_or_init(|| {
        let mut decoder = flate2::read::GzDecoder::new(gz);
        serde_json::from_reader(&mut decoder).expect("language catalog")
    }))
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Language {
    Language::from_index(CURRENT.load(Ordering::Relaxed) as usize)
}

pub fn set(language: Language) {
    CURRENT.store(language.index() as u8, Ordering::Relaxed);
    let tag = match language {
        Language::English => "en-US,en;q=0.9",
        Language::Russian => "ru-RU,ru;q=0.9,en;q=0.8",
        Language::Polish => "pl-PL,pl;q=0.9,en;q=0.8",
        Language::German => "de-DE,de;q=0.9,en;q=0.8",
        Language::Spanish => "es-ES,es;q=0.9,en;q=0.8",
        Language::Indonesian => "id-ID,id;q=0.9,en;q=0.8",
        Language::French => "fr-FR,fr;q=0.9,en;q=0.8",
        Language::Portuguese => "pt-BR,pt;q=0.9,en;q=0.8",
        Language::Italian => "it-IT,it;q=0.9,en;q=0.8",
        Language::Turkish => "tr-TR,tr;q=0.9,en;q=0.8",
        Language::Hindi => "hi-IN,hi;q=0.9,en;q=0.8",
        Language::Chinese => "zh-CN,zh;q=0.9,en;q=0.8",
        Language::Japanese => "ja-JP,ja;q=0.9,en;q=0.8",
        Language::Arabic => "ar-SA,ar;q=0.9,en;q=0.8",
    };
    mystify_core::client::set_accept_language(Some(tag.to_string()));
}

pub fn lookup(language: Language, key: &str) -> Option<&'static str> {
    catalog(language)?.get(key).map(String::as_str)
}

/// Translates a static UI key in the current language.
pub fn tr<'a>(key: &'a str) -> &'a str {
    match lookup(current(), key) {
        Some(s) => s,
        // Named apart from the pages of the same name, for the languages that need another word.
        None => match key {
            "Queue tab" => "Queue",
            "Lyrics tab" => "Lyrics",
            "Details tab" => "Details",
            _ => key,
        },
    }
}

/// Translates a template key containing `{name}` placeholders and fills them.
pub fn tf(pattern: &str, args: &[(&str, &str)]) -> String {
    let mut out = tr(pattern).to_owned();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Translates a generic label that `mystify_core` produces in English in place
/// of Spotify metadata. Any other text is a real name and stays untouched.
pub fn label(text: &str) -> &str {
    match text {
        "Album" | "Artist" | "Audiobook" | "Author" | "Chapter" | "Collection" | "Compilation"
        | "EP" | "Episode" | "Genre" | "Item" | "Listen now" | "Other" | "Playlist" | "Podcast"
        | "Profile" | "Show" | "Single" | "Track" | "Unavailable" | "Unknown"
        | "Unknown artist" | "You" => tr(text),
        _ => text,
    }
}

/// Translates the generic part of a card subtitle: `Album`, `Track · Artist`,
/// `2024 · Single`, or `2024-11-08 · Single`.
pub fn subtitle(text: &str) -> String {
    match text.split_once(" · ") {
        Some((date, kind)) if is_iso_release_date(date) => {
            format!("{} · {}", release_date(date, true), label(kind))
        }
        Some((kind, detail)) => format!("{} · {detail}", label(kind)),
        None if is_iso_release_date(text) => release_date(text, true),
        None => label(text).to_owned(),
    }
}

/// Groups thousands the way the current language does.
pub fn format_count(n: u64) -> String {
    let text = mystify_core::catalog::format_count(n);
    match current() {
        Language::English | Language::Hindi | Language::Chinese | Language::Japanese | Language::Arabic => text,
        // Spanish and Polish leave four-digit numbers ungrouped.
        Language::Spanish | Language::Polish if n < 10_000 => n.to_string(),
        Language::German | Language::Spanish | Language::Indonesian | Language::Portuguese
        | Language::Italian | Language::Turkish => text.replace(',', "."),
        Language::Russian | Language::Polish | Language::French => text.replace(',', "\u{a0}"),
    }
}

/// The mark between whole numbers and tenths.
pub fn decimal_mark() -> char {
    match current() {
        Language::English | Language::Hindi | Language::Chinese | Language::Japanese | Language::Arabic => '.',
        _ => ',',
    }
}

fn parse_iso_date(raw: &str) -> Option<(i64, Option<u32>, Option<u32>)> {
    let date = raw.split('T').next()?;
    let mut parts = date.split('-');
    let ys = parts.next()?;
    if ys.len() != 4 || !ys.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i64 = ys.parse().ok()?;
    let month = match parts.next() {
        Some(ms) if ms.len() == 2 && ms.bytes().all(|b| b.is_ascii_digit()) => {
            let m: u32 = ms.parse().ok()?;
            if (1..=12).contains(&m) { Some(m) } else { return None }
        }
        Some(_) => return None,
        None => None,
    };
    let day = match parts.next() {
        Some(ds) if month.is_some() && ds.len() == 2 && ds.bytes().all(|b| b.is_ascii_digit()) => {
            let d: u32 = ds.parse().ok()?;
            if (1..=31).contains(&d) { Some(d) } else { return None }
        }
        Some(_) => return None,
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((year, month, day))
}

fn is_iso_release_date(s: &str) -> bool {
    parse_iso_date(s).is_some()
}

fn numeric_date_for(lang: Language, year: Option<i64>, month: u32, day: u32) -> String {
    let mark = match lang {
        Language::Chinese | Language::Japanese => {
            return year.map(|y| format!("{y}/")).unwrap_or_default() + &format!("{month}/{day}");
        }
        Language::Russian | Language::Polish | Language::German | Language::Turkish => '.',
        _ => '/',
    };
    format!("{day:02}{mark}{month:02}") + &year.map(|y| format!("{mark}{y}")).unwrap_or_default()
}

fn release_date_for(lang: Language, raw: &str, short_month: bool) -> String {
    const FULL: [&str; 12] = [
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December",
    ];
    const SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun",
        "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let Some((year, month, day)) = parse_iso_date(raw) else {
        return raw.to_owned();
    };
    match (month, day) {
        (Some(m), Some(d)) => {
            if lang == Language::English {
                let name = if short_month { SHORT } else { FULL }[(m - 1) as usize];
                format!("{name} {d}, {year}")
            } else {
                numeric_date_for(lang, Some(year), m, d)
            }
        }
        (Some(m), None) => match lang {
            Language::English => {
                let name = if short_month { SHORT } else { FULL }[(m - 1) as usize];
                format!("{name} {year}")
            }
            Language::Chinese | Language::Japanese => format!("{year}/{m}"),
            Language::Russian | Language::Polish | Language::German | Language::Turkish => {
                format!("{m:02}.{year}")
            }
            _ => format!("{m:02}/{year}"),
        },
        (None, _) => year.to_string(),
    }
}

/// Formats an ISO release date (`YYYY-MM-DD`, `YYYY-MM`, or `YYYY`) for the current language.
pub fn release_date(raw: &str, short_month: bool) -> String {
    release_date_for(current(), raw, short_month)
}

/// A day in numbers, in the order the language writes it. The year may be left out.
pub fn numeric_date(year: Option<i64>, month: u32, day: u32) -> String {
    numeric_date_for(current(), year, month, day)
}

pub fn format_duration_long(ms: u64) -> String {
    let minutes = ms / 60_000;
    let (h, m) = ((minutes / 60).to_string(), (minutes % 60).to_string());
    if minutes >= 60 {
        tf("{h} hr {m} min", &[("h", &h), ("m", &m)])
    } else {
        tf("{m} min", &[("m", &m)])
    }
}

fn stored_language() -> Option<Language> {
    let path = mystify_core::user_data::data_dir().join("interface.json");
    let bytes = std::fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    serde_json::from_value(value.get("language")?.clone()).ok()
}

/// Called once when the app starts, before the login screen is drawn.
pub fn init_for_launch() -> Language {
    let language = stored_language().unwrap_or_else(Language::detect);
    set(language);
    language
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales_map_to_supported_languages() {
        assert_eq!(Language::from_locale("ru_RU.UTF-8"), Language::Russian);
        assert_eq!(Language::from_locale("pl-PL"), Language::Polish);
        assert_eq!(Language::from_locale("de_DE"), Language::German);
        assert_eq!(Language::from_locale("es_ES"), Language::Spanish);
        assert_eq!(Language::from_locale("id_ID"), Language::Indonesian);
        assert_eq!(Language::from_locale("in_ID"), Language::Indonesian);
        assert_eq!(Language::from_locale("fr_FR"), Language::French);
        assert_eq!(Language::from_locale("en_US"), Language::English);
        assert_eq!(Language::from_locale("ja_JP"), Language::Japanese);
        assert_eq!(Language::from_locale("pt-BR"), Language::Portuguese);
        assert_eq!(Language::from_locale("zh_CN.UTF-8"), Language::Chinese);
        assert_eq!(Language::from_locale("ar_SA.UTF-8"), Language::Arabic);
        assert_eq!(Language::from_locale("sv_SE"), Language::English);
    }

    #[test]
    fn native_names_and_indices_round_trip() {
        assert_eq!(Language::Russian.native_name(), "Русский");
        assert_eq!(Language::Polish.native_name(), "Polski");
        for (i, language) in Language::ALL.into_iter().enumerate() {
            assert_eq!(language.index(), i);
            assert_eq!(Language::from_index(i), language);
        }
    }

    #[test]
    fn every_language_has_translations() {
        let base = catalog(Language::Russian).expect("catalog");
        for language in Language::ALL {
            if language == Language::English {
                continue;
            }
            let map = catalog(language).expect("catalog");
            assert!(map.len() > 100, "{language:?} catalog too small");
            assert_eq!(map.len(), base.len(), "{language:?} key count");
            for (key, translation) in base {
                let value = map
                    .get(key)
                    .unwrap_or_else(|| panic!("{language:?} missing {key:?}"));
                assert!(!value.trim().is_empty(), "{language:?} empty {key:?}");
                let placeholders = |s: &str| {
                    let mut found: Vec<String> = s
                        .split('{')
                        .skip(1)
                        .filter_map(|p| p.split('}').next().map(str::to_owned))
                        .collect();
                    found.sort();
                    found
                };
                assert_eq!(
                    placeholders(key),
                    placeholders(translation),
                    "{language:?} placeholders for {key:?}"
                );
            }
        }
    }

    #[test]
    fn generic_labels_are_translated_but_names_are_not() {
        for language in Language::ALL.into_iter().skip(1) {
            for key in [
                "Album",
                "Artist",
                "Audiobook",
                "Author",
                "Chapter",
                "Collection",
                "Compilation",
                "EP",
                "Episode",
                "Genre",
                "Item",
                "Listen now",
                "Other",
                "Playlist",
                "Podcast",
                "Profile",
                "Show",
                "Single",
                "Track",
                "Unavailable",
                "Unknown",
                "Unknown artist",
                "You",
            ] {
                assert!(lookup(language, key).is_some(), "{language:?} {key:?}");
            }
        }
        // Tests run in English, so this checks the shape is preserved.
        for text in ["Track · Rock", "2024 · Single", "Rock", "Profile · bob", ""] {
            assert_eq!(subtitle(text), text);
        }
        assert_eq!(format_duration_long(3_720_000), "1 hr 2 min");
        assert_eq!(format_duration_long(120_000), "2 min");
        assert_eq!(format_count(1_234_567), "1,234,567");
    }

    #[test]
    fn translates_core_labels_and_templates() {
        assert_eq!(lookup(Language::Russian, "Settings"), Some("Настройки"));
        assert_eq!(lookup(Language::Polish, "Language"), Some("Język"));
        assert_eq!(lookup(Language::German, "Settings"), Some("Einstellungen"));
        assert_eq!(lookup(Language::Spanish, "Settings"), Some("Ajustes"));
        assert_eq!(lookup(Language::Indonesian, "Settings"), Some("Pengaturan"));
        assert_eq!(lookup(Language::Indonesian, "Now Playing"), Some("Sedang Diputar"));
        assert_eq!(lookup(Language::French, "Settings"), Some("Réglages"));
        let map = catalog(Language::Russian).expect("catalog");
        assert_eq!(
            map["Welcome to yub4-tify"],
            lookup(Language::Russian, "Welcome to yub4-tify").unwrap()
        );
    }

    #[test]
    fn formats_release_dates_and_subtitles() {
        assert_eq!(release_date_for(Language::English, "1997-05-21", false), "May 21, 1997");
        assert_eq!(release_date_for(Language::English, "2024-11-08", true), "Nov 8, 2024");
        assert_eq!(release_date_for(Language::English, "2024-11", false), "November 2024");
        assert_eq!(release_date_for(Language::English, "2024-11", true), "Nov 2024");
        assert_eq!(release_date_for(Language::English, "2024", false), "2024");
        assert_eq!(release_date_for(Language::German, "2024-11-08", false), "08.11.2024");
        assert_eq!(release_date_for(Language::German, "2024-11", false), "11.2024");
        assert_eq!(release_date_for(Language::Japanese, "2024-11-08", false), "2024/11/8");
        assert_eq!(release_date_for(Language::Japanese, "2024-11", false), "2024/11");
        assert_eq!(release_date_for(Language::Spanish, "2024-11-08", false), "08/11/2024");
        assert_eq!(release_date_for(Language::Spanish, "2024-11", false), "11/2024");
        assert_eq!(release_date_for(Language::English, "bad-date", false), "bad-date");
        assert_eq!(subtitle("2024-11-08 · Single"), "Nov 8, 2024 · Single");
        assert_eq!(subtitle("2024-11 · Album"), "Nov 2024 · Album");
        assert_eq!(subtitle("2024 · Single"), "2024 · Single");
    }
}

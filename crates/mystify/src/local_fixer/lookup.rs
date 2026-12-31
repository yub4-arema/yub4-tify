//! Where the fixer asks: iTunes first, Deezer when iTunes is not sure, LRCLIB and lyrics.ovh for
//! lyrics, and Wikipedia for the photo of an artist.
use super::*;
use std::time::Duration;

/// A candidate has to reach this score before it is believed: a wrong tag is worse than none.
const SURE_WITH_ARTIST: f32 = 2.2;
const SURE_WITHOUT_ARTIST: f32 = 1.6;

pub(super) fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// A title as people upload it: without "(Official Video)" and the like.
pub(super) fn clean_title(s: &str) -> String {
    const NOISE: [&str; 12] = ["official", "video", "audio", "lyrics", "lyric", "visualizer", "hd", "4k", "remaster", "music video", "hq", "mv"];
    let mut out = String::new();
    let mut group = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '(' | '[' => {
                depth += 1;
                if depth == 1 {
                    group.clear();
                    continue;
                }
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if !NOISE.iter().any(|n| group.to_lowercase().contains(n)) {
                        out.push('(');
                        out.push_str(group.trim());
                        out.push(')');
                    }
                    continue;
                }
            }
            _ => {}
        }
        if depth > 0 {
            group.push(c)
        } else {
            out.push(c)
        }
    }
    let out = out
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let out = out.trim().trim_end_matches(" - Topic").trim().to_owned();
    if out.is_empty() { s.trim().to_owned() } else { out }
}

/// "Artist - Song" into its two halves, when it looks like that.
pub(super) fn split_artist_title(s: &str) -> Option<(String, String)> {
    let (a, b) = s.split_once(" - ")?;
    (!a.trim().is_empty() && !b.trim().is_empty()).then(|| (a.trim().to_owned(), b.trim().to_owned()))
}

fn client() -> Result<reqwest::Client, String> {
    mystify_core::proxy::init_tls();
    reqwest::Client::builder().timeout(Duration::from_secs(20)).user_agent("yub4-tify").build().map_err(|e| e.to_string())
}

/// What to search for: the artist and the cleaned title, taken from the tags or the file name.
fn query_of(title: &str, artist: &str) -> (String, String) {
    let (artist, title) = match split_artist_title(title) {
        Some(halves) if artist.is_empty() => halves,
        _ => (artist.to_owned(), title.to_owned()),
    };
    (clean_title(&title), artist)
}

/// How well a candidate fits what was asked: up to 2 for the title and 1 for the artist.
fn score(want_title: &[String], want_artist: &[String], got_title: &str, got_artist: &str) -> f32 {
    let got = words(got_title);
    if got.is_empty() || want_title.is_empty() {
        return 0.;
    }
    let common = want_title.iter().filter(|w| got.contains(w)).count() as f32;
    let mut s = 2. * common / want_title.len().max(got.len()) as f32;
    if !want_artist.is_empty() {
        let by = words(got_artist);
        s += want_artist.iter().filter(|w| by.contains(w)).count() as f32 / want_artist.len() as f32;
    }
    s
}

fn sure(score: f32, has_artist: bool) -> bool {
    score >= if has_artist { SURE_WITH_ARTIST } else { SURE_WITHOUT_ARTIST }
}

/// iTunes first. When it has no sure match, Deezer is asked.
pub(super) fn song(title: &str, artist: &str) -> Result<Option<Meta>, String> {
    let first = itunes_song(title, artist);
    if let Ok(Some(m)) = &first {
        return Ok(Some(m.clone()));
    }
    match deezer_song(title, artist) {
        Some(m) => Ok(Some(m)),
        None => first,
    }
}

fn itunes_song(title: &str, artist: &str) -> Result<Option<Meta>, String> {
    let (title, artist) = query_of(title, artist);
    let term = format!("{title} {artist}");
    let v: serde_json::Value = crate::block_on(async {
        client()?
            .get("https://itunes.apple.com/search")
            .query(&[("term", term.trim()), ("media", "music"), ("entity", "song"), ("limit", "10")])
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())
    })?;
    let (want_title, want_artist) = (words(&title), words(&artist));
    let mut best: Option<(f32, Meta)> = None;
    for r in v["results"].as_array().into_iter().flatten() {
        let (name, by) = (r["trackName"].as_str().unwrap_or(""), r["artistName"].as_str().unwrap_or(""));
        let s = score(&want_title, &want_artist, name, by);
        let number = |key: &str| r[key].as_u64().map(|n| n as u32).filter(|n| *n > 0);
        let meta = Meta {
            title: name.to_owned(),
            artist: by.to_owned(),
            album: r["collectionName"].as_str().unwrap_or("").to_owned(),
            year: r["releaseDate"].as_str().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()),
            genre: r["primaryGenreName"].as_str().unwrap_or("").to_owned(),
            track: number("trackNumber"),
            track_count: number("trackCount"),
            disc: number("discNumber"),
            cover_url: r["artworkUrl100"].as_str().map(|u| u.replace("100x100bb", "1000x1000bb")),
            lyrics: String::new(),
        };
        if best.as_ref().map_or(true, |(b, _)| s > *b) {
            best = Some((s, meta));
        }
    }
    Ok(best.filter(|(s, _)| sure(*s, !want_artist.is_empty())).map(|(_, m)| m))
}

fn deezer_song(title: &str, artist: &str) -> Option<Meta> {
    let (title, artist) = query_of(title, artist);
    let term = format!("{title} {artist}");
    let v: serde_json::Value = crate::block_on(async {
        client().ok()?.get("https://api.deezer.com/search").query(&[("q", term.trim()), ("limit", "8")]).send().await.ok()?.json().await.ok()
    })?;
    let (want_title, want_artist) = (words(&title), words(&artist));
    let mut best: Option<(f32, Meta)> = None;
    for r in v["data"].as_array()? {
        let (name, by) = (r["title"].as_str().unwrap_or(""), r["artist"]["name"].as_str().unwrap_or(""));
        let s = score(&want_title, &want_artist, name, by);
        let meta = Meta {
            title: name.to_owned(),
            artist: by.to_owned(),
            album: r["album"]["title"].as_str().unwrap_or("").to_owned(),
            cover_url: r["album"]["cover_xl"].as_str().map(str::to_owned),
            ..Meta::default()
        };
        if best.as_ref().map_or(true, |(b, _)| s > *b) {
            best = Some((s, meta));
        }
    }
    best.filter(|(s, _)| sure(*s, !want_artist.is_empty())).map(|(_, m)| m)
}

/// The cover as bytes, when what comes back really is a JPEG or a PNG.
pub(super) fn cover(url: &str) -> Option<Vec<u8>> {
    let bytes = crate::block_on(async {
        client().ok()?.get(url).send().await.ok()?.bytes().await.ok()
    })?;
    let image = bytes.starts_with(&[0xff, 0xd8]) || bytes.starts_with(&[0x89, b'P', b'N', b'G']);
    (image && bytes.len() > 1_000 && bytes.len() < 8_000_000).then(|| bytes.to_vec())
}

/// Synced and plain lyrics, in that order of preference: LRCLIB by details, LRCLIB search, lyrics.ovh.
pub(super) fn lyrics(title: &str, artist: &str, album: &str, seconds: Option<f64>) -> Option<(String, String)> {
    crate::block_on(async {
        let c = client().ok()?;
        let pick = |v: &serde_json::Value| {
            let synced = v["syncedLyrics"].as_str().unwrap_or("").to_owned();
            let plain = v["plainLyrics"].as_str().unwrap_or("").to_owned();
            (!synced.is_empty() || !plain.is_empty()).then_some((synced, plain))
        };
        let mut q = vec![("track_name", title.to_owned()), ("artist_name", artist.to_owned())];
        if !album.is_empty() {
            q.push(("album_name", album.to_owned()));
        }
        if let Some(d) = seconds {
            q.push(("duration", (d.round() as u64).to_string()));
        }
        let exact = match c.get("https://lrclib.net/api/get").query(&q).send().await {
            Ok(r) => match r.error_for_status() {
                Ok(r) => r.json::<serde_json::Value>().await.ok(),
                Err(_) => None,
            },
            Err(_) => None,
        };
        if let Some(found) = exact.as_ref().and_then(pick) {
            return Some(found);
        }
        let term = format!("{title} {artist}");
        let list = match c.get("https://lrclib.net/api/search").query(&[("q", term.as_str())]).send().await {
            Ok(r) => r.json::<serde_json::Value>().await.ok(),
            Err(_) => None,
        };
        if let Some(found) = list.as_ref().and_then(|l| l.as_array()).and_then(|l| l.iter().find_map(pick)) {
            return Some(found);
        }
        let ovh: serde_json::Value = c.get(format!("https://api.lyrics.ovh/v1/{}/{}", artist.replace('/', " "), title.replace('/', " "))).send().await.ok()?.json().await.ok()?;
        let plain = ovh["lyrics"].as_str()?.trim().to_owned();
        (!plain.is_empty()).then_some((String::new(), plain))
    })
}

/// The artist as iTunes spells the name, and the genre. Only an exact match by words counts.
pub(super) fn artist(name: &str) -> Option<(String, String)> {
    let v: serde_json::Value = crate::block_on(async {
        client().ok()?.get("https://itunes.apple.com/search").query(&[("term", name), ("media", "music"), ("entity", "musicArtist"), ("limit", "5")]).send().await.ok()?.json().await.ok()
    })?;
    let want = words(name);
    v["results"].as_array()?.iter().find_map(|r| {
        let got = r["artistName"].as_str()?;
        (words(got) == want).then(|| (got.to_owned(), r["primaryGenreName"].as_str().unwrap_or("").to_owned()))
    })
}

/// A picture of the artist from Wikipedia, when the page is about a musician or a band.
pub(super) fn artist_photo(name: &str) -> Option<String> {
    let title = name.replace(' ', "_");
    let v: serde_json::Value = crate::block_on(async {
        client().ok()?.get(format!("https://en.wikipedia.org/api/rest_v1/page/summary/{title}")).send().await.ok()?.error_for_status().ok()?.json().await.ok()
    })?;
    let about = v["description"].as_str().unwrap_or("").to_lowercase();
    if !["singer", "rapper", "band", "musician", "producer", "dj", "duo", "composer"].iter().any(|k| about.contains(k)) {
        return None;
    }
    v["thumbnail"]["source"].as_str().or(v["originalimage"]["source"].as_str()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_in_brackets_goes_and_real_brackets_stay() {
        assert_eq!(clean_title("Song (Official Video)"), "Song");
        assert_eq!(clean_title("Song [HD] (feat. Someone)"), "Song (feat. Someone)");
        assert_eq!(clean_title("Artist - Topic"), "Artist");
    }

    #[test]
    fn artist_and_title_split_on_the_dash() {
        assert_eq!(split_artist_title("Daft Punk - One More Time"), Some(("Daft Punk".into(), "One More Time".into())));
        assert_eq!(split_artist_title("No dash here"), None);
    }

    #[test]
    fn the_artist_in_the_file_name_is_used_only_when_the_tags_have_none() {
        assert_eq!(query_of("Daft Punk - One More Time", ""), ("One More Time".into(), "Daft Punk".into()));
        assert_eq!(query_of("Daft Punk - One More Time", "Someone"), ("Daft Punk - One More Time".into(), "Someone".into()));
    }

    #[test]
    fn a_wrong_song_is_not_a_match() {
        let (t, a) = (words("One More Time"), words("Daft Punk"));
        assert!(sure(score(&t, &a, "One More Time", "Daft Punk"), true));
        assert!(!sure(score(&t, &a, "One More Night", "Maroon 5"), true));
    }
}

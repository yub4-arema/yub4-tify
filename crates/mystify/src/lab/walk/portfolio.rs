//! The look of yub4-arema.dev on the pages that differ from other flat themes.
use super::{own_themes::seconds, *};
use crate::portfolio;

async fn dressed(size: (u32, u32), dark: bool) -> Walk {
    let mut w = Walk::playing(size).await;
    add_fonts(&mut w.host.ctx);
    i18n::set(i18n::Language::Japanese);
    w.app.0.set_theme(&mut w.host.ctx, portfolio::THEME);
    seconds(&mut w, 1.).await;
    if dark {
        // The theme extension reports its button when its script has run. That is not tied to
        // page loading, so a fixed second made this walk depend on the speed of the machine.
        let start = Instant::now();
        while w.node("Dark colors").is_none() {
            assert!(start.elapsed().as_secs() < 10, "the Portfolio theme button did not appear");
            w.frames(1);
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        w.click("Dark colors");
        seconds(&mut w, 1.5).await;
        assert!(!css::light());
    }
    assert!(portfolio::on() && w.host.ctx.text.sans == portfolio::FONT);
    w
}

async fn pages(size: (u32, u32), dark: bool, tag: &str) {
    let mut w = dressed(size, dark).await;
    w.go(Route::home()).await;
    w.save(&format!("{tag}-home"));
    let at = w.host.ctx.screen.center();
    w.at(at);
    w.events(&[E::Scroll(vec2(0., -300.))]);
    w.wait().await;
    w.save(&format!("{tag}-home-scrolled"));
    w.at(Vec2::ZERO);
    for (name, route) in [("playlist", list("m_road")), ("artist", Route::item("spotify:artist:juno")), ("search", Route::Search("vera".into())), ("settings", Route::Settings)] {
        w.go(route).await;
        w.save(&format!("{tag}-{name}"));
    }
    w.go(list("m_road")).await;
    // The small window shows no song without scrolling.
    let song = w.desk().v.right_targets.iter().find(|(_, m)| matches!(m, menus::Menu::Song(..))).map(|t| vec2(t.0.left() + 240., t.0.center().y));
    if let Some(at) = song.filter(|_| size != SMALL) {
        w.at(at);
        w.events(&[E::SecondaryDown]);
        seconds(&mut w, 0.6).await;
        w.save(&format!("{tag}-menu"));
        w.events(&[E::Key(Key::Escape)]);
        seconds(&mut w, 0.6).await;
    }
    w.go(Route::home()).await;
    w.desk().v.pane = Pane::Queue;
    seconds(&mut w, 0.6).await;
    w.save(&format!("{tag}-queue"));
    w.desk().v.pane = Pane::Lyrics;
    seconds(&mut w, 1.).await;
    w.save(&format!("{tag}-lyrics"));
    w.desk().v.pane = Pane::None;
    w.desk().expand_player();
    seconds(&mut w, 1.5).await;
    w.save(&format!("{tag}-stage"));
    w.desk().show_mode(1);
    seconds(&mut w, 1.5).await;
    w.save(&format!("{tag}-stage-lyrics"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn portfolio_light() {
    pages(NORMAL, false, "light").await
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn portfolio_dark() {
    pages(NORMAL, true, "dark").await
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn portfolio_small() {
    pages(SMALL, false, "small").await
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn portfolio_wide() {
    pages(WIDE, false, "wide").await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MYSTIFY_FIXTURE and a GPU"]
async fn portfolio_library_search_keeps_filters_visible() {
    let mut w = dressed(NORMAL, false).await;
    w.click(tr("Search in Library"));
    w.text("vera");
    w.wait().await;
    w.click(tr("Playlists"));
    w.wait().await;
    assert_eq!(w.desk().v.kind, Some(0), "filters stay usable while the library search is open");
}

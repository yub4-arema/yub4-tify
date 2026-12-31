//! Network and blocking work live outside the render loop. Each signed-in
//! session owns a separate channel, so a late reply cannot reach a new account.
use super::*;
use mystify_core::cast;
use native::decode_canvas;
use std::sync::atomic::{AtomicBool, Ordering};

pub enum DownloadOutcome {
    Done(Box<OfflinePlaylist>),
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct ExportSummary {
    pub saved: usize,
    pub failed: usize,
    pub last: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetSignal {
    pub stop: bool,
    pub paused: bool,
    pub probe_seq: u64,
}

pub enum ExportOutcome {
    Done(ExportSummary),
    Cancelled,
    Failed(String),
}

pub enum Event {
    Outputs(Vec<(String, String)>),
    Account(String, String),
    Saved(String, u64, bool),
    Page(Route, u64, Result<Arc<Page>, &'static str>),
    PlaylistSignal(String, u64, Result<Arc<Page>, discover_weekly::UpdateError>),
    /// The page as it was the last time, from the disk.
    Known(Route, u64, Page),
    /// `Err(true)` if the server does not have the picture. The bool is true
    /// when the bytes came from a local/disk cache and should show without a fade.
    Art(String, Result<(u32, u32, Vec<u8>, u32, Vec<u8>), bool>, bool),
    ArtworkDownloaded(Result<String, &'static str>),
    SearchMore(Route, SearchGroup, u64, Result<SearchData, &'static str>),
    Canvas(String, u64, Result<Option<canvas::CanvasInfo>, ()>),
    Movie(String, u64, (u32, u32), Vec<Arc<Vec<u8>>>),
    History(Option<Vec<RecentItem>>),
    HistoryArt(Vec<String>, Vec<(String, ImageSet)>),
    Changed(Result<Option<String>, &'static str>),
    Picked(Option<String>),
    Scanned(bool),
    CacheBreakdown(CacheBreakdown),
    ArtistYear(String, Option<u32>),
    DjAccess(Option<bool>),
    /// Genres and moods of songs, and whether these are the last. `None` when it failed.
    Tags(Option<HashMap<String, Vec<String>>>, bool),
    /// Songs for the round of Quick discover with this number.
    Discover(u64, Result<Vec<Track>, &'static str>),
    Radio(String, String, u64, Result<Vec<Track>, &'static str>),
    PlaylistRecommendations(String, u64, Result<Vec<Track>, ()>),
    LibraryFolder(String, u64, Result<Vec<LibraryItem>, &'static str>),
    Credits(String, Result<TrackCredits, &'static str>),
    Readings(String, Vec<mystify_core::readings::LineReading>),
    ConnectTracks(Vec<String>, Vec<Track>),
    DownloadProgress(String, String, usize, usize),
    DownloadDone(String, DownloadOutcome),
    ExportProgress(u64, String, usize, usize),
    ExportDone(u64, ExportOutcome),
    ProfileSaved(String, String, Result<(), ()>),
    PickedDownloadFolder(Option<String>),
    PickedExtension(Option<String>),
    PickedBackground(Option<String>),
    PickedTheme(Option<String>),
    UrlInstalled {
        is_theme: bool,
        update_file: Option<String>,
        result: Result<(String, bool), String>,
    },
    PickedImportAudio(Vec<menus::ImportDraft>),
    ImportTooManyFiles,
    PickedImportCover(usize, Option<(Arc<Vec<u8>>, ImageSet)>),
    ImportQuota(Option<mystify_core::cloud_import::ImportQuota>),
    ImportProgress(String),
    ImportBatchDone(usize, usize, Option<String>),
    ImportDeleted(String, String, Result<(), String>),
    ImportRefresh,
    /// The Google Cast devices on the network.
    Speakers(Vec<cast::Speaker>),
    /// Spotify runs on the Cast device with this id, or it does not.
    CastStarted(String, Result<(), cast::Problem>),
    UpnpDevices(Vec<cast::upnp::soap::UpnpDevice>),
    UpnpStopped(u64, Option<String>),
    PictureShared(listening::picture::Shared),
    /// Songs played before a restart, the latest first.
    Earlier(Vec<Track>),
    /// The listener's playlists for the menu of a heart, what is in one of them, and the end of it.
    SaveLists(u64, Vec<LibraryItem>),
    SaveContents(String, save_menu::Contents),
    SaveLoaded(u64),
    /// Songs for an extension: its run, its request, and what they are for.
    ExtensionTracks(u64, u64, Vec<Track>, extensions::TrackUse),
    /// Friend Activity feed entries (or a short error message).
    Friends(Result<Vec<mystify_core::friends::FriendActivity>, String>),
    /// Spotify reachability changed (`true` = online, `false` = offline).
    Connectivity(bool),
    /// Native Spotify Jam state updates and command results.
    JamPush(mystify_core::jam::JamUpdate),
    JamCurrent(Result<Option<mystify_core::jam::JamSession>, String>),
    JamStarted(Result<(mystify_core::jam::JamSession, Option<String>), (bool, String)>),
    JamPreview(String, Result<mystify_core::jam::JamSession, String>),
    JamJoined(Result<mystify_core::jam::JamJoinOutcome, String>),
    JamEnded(Result<(), String>),
    JamLeft(Result<(), String>),
    JamKicked(String, Result<(), String>),
    JamQueueOnly(bool, Result<(), String>),
    JamInviteLink(Option<String>),
}
#[derive(Clone)]
pub struct Jobs {
    pub api: ApiClient,
    pub user: String,
    pub tx: mpsc::Sender<Event>,
    /// The window knows that there is something to receive.
    pub woken: Arc<AtomicBool>,
    pub limit: Arc<tokio::sync::Semaphore>,
    pub tracks: Arc<std::sync::Mutex<HashMap<String, Track>>>,
    pub show_sort: Arc<std::sync::Mutex<HashMap<String, EpisodeSort>>>,
    pub cache: AudioCache,
    /// Last connectivity state reported to the UI (`true` = online).
    pub net_online: Arc<AtomicBool>,
}
impl Jobs {
    pub fn send(&self, event: Event) {
        // One wake for all that comes before the next frame.
        if self.tx.send(event).is_ok() && !self.woken.swap(true, Ordering::AcqRel) {
            crate::tray::wake()
        }
    }
    /// Reports a connectivity state change to the UI, deduplicating repeated states.
    pub fn report_connectivity(&self, online: bool) {
        if self.net_online.swap(online, Ordering::AcqRel) != online {
            self.send(Event::Connectivity(online));
        }
    }
    /// Runs a one-shot connectivity check and reports the result.
    pub fn check_connectivity(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            let online = j.api.probe_connectivity().await;
            j.report_connectivity(online);
        });
    }
    pub fn jam_refresh(&self, local_device_id: Option<String>, connection_id: Option<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            let res = client
                .current_session(local_device_id.as_deref(), connection_id.as_deref())
                .await
                .map_err(|e| e.to_string());
            j.send(Event::JamCurrent(res));
        });
    }
    pub fn jam_start(&self, local_device_id: String, connection_id: Option<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            match client
                .start_session(&local_device_id, connection_id.as_deref())
                .await
            {
                Ok(session) => {
                    let link = client.generate_invite_link(&session).await;
                    j.send(Event::JamStarted(Ok((session, link))));
                }
                Err(mystify_core::jam::JamError::PremiumRequired) => {
                    j.send(Event::JamStarted(Err((
                        true,
                        "Starting a Jam requires Spotify Premium. Free accounts can still join a friend's Jam.".into(),
                    ))));
                }
                Err(e) => j.send(Event::JamStarted(Err((false, e.to_string())))),
            }
        });
    }
    pub fn jam_preview(&self, input: String, connection_id: Option<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let token = match mystify_core::jam::resolve_jam_token(&input).await {
                Ok(t) => t,
                Err(e) => {
                    j.send(Event::JamPreview(String::new(), Err(e.to_string())));
                    return;
                }
            };
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            let res = client
                .session_info(&token, connection_id.as_deref())
                .await
                .map_err(|e| e.to_string());
            j.send(Event::JamPreview(token, res));
        });
    }
    pub fn jam_join(
        &self,
        token: String,
        local_device_id: String,
        mode: mystify_core::jam::JamJoinMode,
        connection_id: Option<String>,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            let res = client
                .join_session(&token, &local_device_id, mode, connection_id.as_deref())
                .await
                .map_err(|e| e.to_string());
            j.send(Event::JamJoined(res));
        });
    }
    pub fn jam_end(&self, session_id: String, local_device_id: Option<String>, connection_id: Option<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            let res = client
                .end_session(&session_id, local_device_id.as_deref(), connection_id.as_deref())
                .await
                .map_err(|e| e.to_string());
            j.send(Event::JamEnded(res));
        });
    }
    pub fn jam_leave(&self, session_id: String, local_device_id: Option<String>, connection_id: Option<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            let res = client
                .leave_session(&session_id, local_device_id.as_deref(), connection_id.as_deref())
                .await
                .map_err(|e| e.to_string());
            j.send(Event::JamLeft(res));
        });
    }
    pub fn jam_kick(
        &self,
        session_id: String,
        member_id: String,
        local_device_id: Option<String>,
        connection_id: Option<String>,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            let res = client
                .kick_member(
                    &session_id,
                    &member_id,
                    local_device_id.as_deref(),
                    connection_id.as_deref(),
                )
                .await
                .map_err(|e| e.to_string());
            j.send(Event::JamKicked(member_id, res));
        });
    }
    pub fn jam_set_queue_only(&self, queue_only: bool, connection_id: Option<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            let res = client
                .set_queue_only_mode(queue_only, connection_id.as_deref())
                .await
                .map_err(|e| e.to_string());
            j.send(Event::JamQueueOnly(queue_only, res));
        });
    }
    pub fn jam_invite_link(&self, session: mystify_core::jam::JamSession) {
        let j = self.clone();
        tokio::spawn(async move {
            let client = mystify_core::jam::JamClient::new(j.api.clone());
            let link = client.generate_invite_link(&session).await;
            j.send(Event::JamInviteLink(link));
        });
    }
    /// Watches Spotify reachability in the background and notifies the UI whenever
    /// connectivity transitions between online and offline. Pauses completely while
    /// the window is minimized/hidden so idle memory and wakeups stay at zero.
    pub fn spawn_connectivity_monitor(
        &self,
        mut rx: tokio::sync::watch::Receiver<NetSignal>,
    ) -> tokio::task::JoinHandle<()> {
        let j = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                res = rx.changed() => {
                    if res.is_err() || rx.borrow().stop {
                        return;
                    }
                }
            }
            let mut offline_step: u32 = 0;
            let mut last_seq = rx.borrow().probe_seq;
            loop {
                let sig = *rx.borrow_and_update();
                if sig.stop {
                    break;
                }
                if sig.paused {
                    if rx.changed().await.is_err() {
                        break;
                    }
                    continue;
                }
                if sig.probe_seq != last_seq {
                    last_seq = sig.probe_seq;
                    offline_step = 0;
                }
                let online = j.api.probe_connectivity().await;
                if rx.borrow().stop {
                    break;
                }
                j.report_connectivity(online);
                let delay = if online {
                    offline_step = 0;
                    Duration::from_secs(30)
                } else {
                    let secs = match offline_step {
                        0 => 3,
                        1 => 5,
                        2 => 10,
                        _ => 15,
                    };
                    offline_step = offline_step.saturating_add(1);
                    Duration::from_secs(secs)
                };
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    res = rx.changed() => {
                        if res.is_err() {
                            break;
                        }
                    }
                }
            }
        })
    }
    /// Changes the display name of the signed-in listener.
    pub fn set_profile_name(&self, username: String, name: String) {
        let j = self.clone();
        tokio::spawn(async move {
            let sp = SpClient::new(j.api.clone());
            let res = sp.edit_profile_name(&username, &name).await.map_err(|_| ());
            j.send(Event::ProfileSaved(username, name, res));
        });
    }
    pub fn episode_sort(&self, uri: &str) -> EpisodeSort {
        self.show_sort
            .lock()
            .ok()
            .and_then(|sorts| sorts.get(uri).copied())
            .unwrap_or_default()
    }
    pub fn dj_access(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            let available = mystify_core::dj::available(&j.api).await;
            j.send(Event::DjAccess(available))
        });
    }
    pub fn load_friends(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = mystify_core::friends::load_friend_activity(&j.api)
                .await
                .map_err(|e| e.to_string());
            j.send(Event::Friends(result));
        });
    }
    pub fn artist_year(&self, uri: String, total: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let year = mystify_core::catalog::load_artist_first_year(&pf, &uri, total).await;
            j.send(Event::ArtistYear(uri, year));
        });
    }
    /// Fetches cover/avatar artwork on demand for tracks, artists, and playlists
    /// displayed in the History tab.
    pub fn load_history_art(&self, uris: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let requested = uris.clone();
            let mut tracks = Vec::new();
            let mut artists = Vec::new();
            let mut playlists = Vec::new();
            for uri in uris {
                if uri.starts_with("spotify:track:") {
                    tracks.push(uri);
                } else if uri.starts_with("spotify:artist:") {
                    artists.push(uri);
                } else if uri.starts_with("spotify:playlist:") {
                    playlists.push(uri);
                }
            }
            let mut out = Vec::new();
            if !tracks.is_empty() {
                let loaded = mystify_core::catalog::load_tracks(&j.api, &tracks).await;
                if let Ok(mut cache) = j.tracks.lock() {
                    remember_tracks(&mut cache, loaded.iter().cloned(), false);
                }
                for t in loaded {
                    if !t.art.sources.is_empty() {
                        out.push((t.uri, t.art));
                    }
                }
            }
            let pf = Pathfinder::new(j.api.clone());
            for chunk in artists.chunks(4) {
                let mut set = tokio::task::JoinSet::new();
                for uri in chunk {
                    let pf = pf.clone();
                    let uri = uri.clone();
                    set.spawn(async move {
                        let art = mystify_core::catalog::load_artist_art(&pf, &uri).await;
                        (uri, art)
                    });
                }
                while let Some(Ok((uri, Some(art)))) = set.join_next().await {
                    out.push((uri, art));
                }
            }
            for chunk in playlists.chunks(4) {
                let mut set = tokio::task::JoinSet::new();
                for uri in chunk {
                    let pf = pf.clone();
                    let uri = uri.clone();
                    set.spawn(async move {
                        let art = mystify_core::catalog::load_playlist_art(&pf, &uri).await;
                        (uri, art)
                    });
                }
                while let Some(Ok((uri, Some(art)))) = set.join_next().await {
                    out.push((uri, art));
                }
            }
            j.send(Event::HistoryArt(requested, out));
        });
    }
    /// `known` asks for the page as it was the last time too, until the current one is there.
    pub fn load(&self, r: Route, id: u64, known: bool) {
        let j = self.clone();
        if known {
            let (j, r) = (self.clone(), r.clone());
            tokio::task::spawn_blocking(move || {
                if let Some(page) = page_cache::load(&j.user, &r) {
                    j.send(Event::Known(r, id, page))
                }
            });
        }
        if r == Route::Profile {
            let profile = self.clone();
            tokio::spawn(async move {
                if let Ok((plan, market)) = actions::account_summary(&profile.api).await {
                    profile.send(Event::Account(plan, market))
                }
            });
        }
        tokio::spawn(async move {
            let data = tokio::time::timeout(Duration::from_secs(40), j.fetch(&r))
                .await
                .map_err(|_| tr("Request timed out. Try again."))
                .and_then(|x| x.map(Arc::new).map_err(|e| friendly(&e.to_string())));
            j.send(Event::Page(r, id, data));
        });
    }
    /// Apply a Discover Weekly choice, then load the complete updated playlist.
    /// Retry only the read after Spotify already acknowledged the signal.
    pub fn playlist_signal(&self, uri: String, id: u64, identifier: String, emit: bool) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if let Some(result) = lab::fixture::weekly_signal(&uri, emit.then_some(identifier.as_str())).await {
                j.send(Event::PlaylistSignal(uri, id, result.map(Arc::new).map_err(|e| discover_weekly::UpdateError {
                    message: friendly(&e.to_string()), applied: false,
                })));
                return;
            }
            let result = async {
                if emit {
                    tokio::time::timeout(
                        Duration::from_secs(40),
                        mystify_core::playlist_signals::emit_playlist_signal(&j.api, &uri, &identifier),
                    ).await
                        .map_err(|_| discover_weekly::UpdateError { message: tr("Request timed out. Try again."), applied: false })?
                        .map_err(|e| discover_weekly::UpdateError { message: friendly(&e.to_string()), applied: false })?;
                }
                let route = Route::item(&uri);
                let page = tokio::time::timeout(Duration::from_secs(40), j.fetch_online(&route)).await
                    .map_err(|_| discover_weekly::UpdateError { message: tr("Request timed out. Try again."), applied: true })?
                    .map_err(|e| discover_weekly::UpdateError { message: friendly(&e.to_string()), applied: true })?;
                if !matches!(&page, Page::List(list) if discover_weekly::confirms(list, &identifier)) {
                    return Err(discover_weekly::UpdateError {
                        message: tr("Couldn’t refresh. Showing the previous result."), applied: true,
                    });
                }
                let (user, copy) = (j.user.clone(), page.clone());
                tokio::task::spawn_blocking(move || page_cache::store(&user, &route, &copy));
                Ok(Arc::new(page))
            }.await;
            j.send(Event::PlaylistSignal(uri, id, result));
        });
    }
    pub fn search_more(&self, r: Route, query: String, group: SearchGroup, offset: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let data = tokio::time::timeout(
                Duration::from_secs(40),
                load_search_page(&pf, &query, group, offset),
            )
            .await
            .map_err(|_| tr("Request timed out. Try again."))
            .and_then(|x| x.map_err(|e| friendly(&e.to_string())));
            j.send(Event::SearchMore(r, group, offset, data));
        });
    }
    pub(crate) async fn cached_page(&self, r: &Route) -> Option<Page> {
        let user = self.user.clone();
        let route = r.clone();
        tokio::task::spawn_blocking(move || page_cache::load(&user, &route))
            .await
            .ok()
            .flatten()
    }

    pub(crate) async fn fetch(&self, r: &Route) -> Result<Page, SpotifyError> {
        #[cfg(feature = "lab")]
        if let Some(page) = lab::fixture::page(r).await {
            return page.map(|mut page| {
                if let Page::Show(show, tracks) = &mut page {
                    if show.show.is_podcast && self.episode_sort(&show.show.uri) == EpisodeSort::Newest {
                        show.episodes.reverse();
                        tracks.reverse();
                    }
                }
                page
            });
        }
        match self.fetch_online(r).await {
            Ok(page) => {
                let used_network = !matches!(
                    r,
                    Route::Files
                        | Route::Search(_)
                        | Route::Lyrics(_)
                ) || match r {
                    Route::Search(q) => !q.is_empty(),
                    Route::Lyrics(u) => !local_files::is_local_uri(u),
                    _ => false,
                };
                if used_network {
                    self.report_connectivity(true);
                }
                let (user, r, copy) = (self.user.clone(), r.clone(), page.clone());
                // Not awaited: the page is to be seen first.
                tokio::task::spawn_blocking(move || page_cache::store(&user, &r, &copy));
                Ok(page)
            }
            Err(e) => {
                if e.is_network() {
                    self.report_connectivity(false);
                }
                let offline = OfflineManifest::load_default();
                match r {
                    Route::Item(u, _) => offline
                        .get(u)
                        .map(|p| Page::List(p.to_page()))
                        .ok_or(e),
                    Route::Library(f) if f.is_empty() && !offline.is_empty() => {
                        Ok(Page::Library(offline.library()))
                    }
                    _ => Err(e),
                }
            }
        }
    }

    async fn fetch_online(&self, r: &Route) -> Result<Page, SpotifyError> {
        let api = &self.api;
        let pf = Pathfinder::new(api.clone());
        let sp = SpClient::new(api.clone());
        let user = (!self.user.is_empty()).then_some(self.user.as_str());
        Ok(match r {
            Route::Home(f) => Page::Home(load_home(&pf, f).await?),
            Route::Search(q) if q.is_empty() => Page::Browse(Vec::new()),
            Route::Search(q) => {
                Page::Search(load_search(&pf, q).await?)
            }
            Route::Library(f) => Page::Library(if f.is_empty() {
                load_library_v3(&pf, user).await?
            } else {
                load_library_folder(&pf, user, Some(f)).await?
            }),
            Route::Item(u, offset) => match u.split(':').nth(1) {
                Some("album") => Page::Album(load_album(&pf, u).await?),
                Some("artist") => Page::Artist(load_artist(&pf, u).await?),
                Some("show") => {
                    let p = match self.episode_sort(u) {
                        EpisodeSort::Oldest => podcast::load_show_oldest(&pf, u, *offset, 40).await?,
                        EpisodeSort::Newest => podcast::load_show(&pf, u, *offset, 40).await?,
                    };
                    let tracks = p.episodes.iter().map(|e| e.as_track()).collect();
                    Page::Show(p, tracks)
                }
                Some("episode") => Page::Episode(podcast::load_episode(&pf, u).await?),
                Some("track") => Page::Track(load_track(&pf, u).await?),
                Some("collection") if u == LIKED => {
                    Page::List(load_liked_songs_for(&sp, api, user).await?)
                }
                _ => Page::List(load_playlist_for(&sp, api, u, user).await?),
            },
            Route::User(u) => {
                let (profile, follow) = tokio::join!(
                    load_user_profile(&sp, u),
                    actions::is_following_users(api, std::slice::from_ref(u))
                );
                let mut profile = profile?;
                if let Ok(f) = follow {
                    if let Some((_, on)) = f.first() {
                        profile.is_following = *on;
                    }
                }
                if profile.is_current_user {
                    if let Ok(top) = load_user_top_artists(&pf, 10).await {
                        profile.top_artists = top;
                    }
                }
                Page::User(profile)
            }
            Route::Recents(n) => Page::Recent(load_recents(&pf, *n, 50).await?),
            Route::Releases => {
                let since = session::iso(session::now_ms().saturating_sub(90 * 86_400_000));
                let cards = mystify_core::releases::load_new_releases(&pf, user, &since).await?;
                Page::Cards(CardPage { title: "New releases".into(), subtitle: String::new(), cards })
            }
            Route::Profile | Route::Settings => Page::Profile(actions::load_profile(api).await?),
            Route::Files => Page::Files(
                tokio::task::spawn_blocking(local_files::all_tracks)
                    .await
                    .unwrap_or_default(),
            ),
            Route::Lyrics(u) if local_files::is_local_uri(u) => {
                let uri = u.clone();
                let found = tokio::task::spawn_blocking(move || local_files::load_local_lyrics(&uri))
                    .await
                    .ok()
                    .flatten();
                match found {
                    Some(l) => Page::Lyrics(l),
                    None => {
                        return Err(SpotifyError::Status {
                            status: 404,
                            body: "no local lyrics".into(),
                        });
                    }
                }
            }
            Route::Lyrics(u) => {
                let hint = self.tracks.lock().ok().and_then(|m| m.get(u).cloned());
                Page::Lyrics(lyrics::load_lyrics_with_track(api, u, hint.as_ref()).await?)
            }
            Route::Cards(_) | Route::Listening | Route::Discover | Route::Extensions(_) | Route::CustomPage(_) | Route::LikedBy(_) => {
                return Err(SpotifyError::Status {
                    status: 200,
                    body: "local page".into(),
                });
            }
        })
    }

    fn is_local_art(url: &str) -> bool {
        url.starts_with(local_files::LOCAL_ART_PREFIX)
            || url.starts_with("mystify-import-art:")
            || url.starts_with("mystify-cover:")
            || url.starts_with("mystify-ext-asset:")
            || url.starts_with(themes::PICTURE)
    }

    fn disk_art(url: &str) -> Option<Vec<u8>> {
        if Self::is_local_art(url) {
            use std::path::Component;
            if let Some(uri) = url.strip_prefix(local_files::LOCAL_ART_PREFIX) {
                let path = local_files::path_for_uri(uri)?;
                return local_files::cover_art_for_path(&path);
            }
            if let Some(raw) = url.strip_prefix("mystify-import-art:") {
                let path = std::path::Path::new(raw);
                if local_files::is_audio_file(path) {
                    return local_files::cover_art_for_path(path);
                }
                return std::fs::read(path).ok().filter(|b| !b.is_empty());
            }
            let (raw, root) = if let Some(raw) = url.strip_prefix("mystify-cover:") {
                (raw, mystify_core::user_data::data_dir().join("covers"))
            } else if let Some(raw) = url.strip_prefix("mystify-ext-asset:") {
                (raw, mystify_core::user_data::data_dir().join("extensions"))
            } else if let Some(raw) = url.strip_prefix(themes::PICTURE) {
                (raw, themes::folder())
            } else {
                return None;
            };
            let path = PathBuf::from(raw);
            if !path.is_absolute()
                || !path.starts_with(&root)
                || path.components().any(|c| c == Component::ParentDir)
            {
                return None;
            }
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if !meta.file_type().is_file() || meta.len() > 16 * 1024 * 1024 {
                return None;
            }
            std::fs::read(&path).ok()
        } else {
            cover_cache::load(url)
        }
    }

    /// Validate the source but keep its original bytes, independent of display quality and zoom.
    async fn original_artwork(api: &ApiClient, art: &ImageSet, offline: bool) -> Option<(Vec<u8>, &'static str)> {
        fn checked(bytes: Vec<u8>) -> Option<(Vec<u8>, &'static str)> {
            let format = image::guess_format(&bytes).ok()?;
            let ext = match format {
                image::ImageFormat::Jpeg => "jpg",
                image::ImageFormat::Png => "png",
                _ => return None,
            };
            image::load_from_memory_with_format(&bytes, format).ok()?;
            Some((bytes, ext))
        }

        let listed = art.pick(u32::MAX);
        let best = art.best_url().filter(|u| Some(u) != listed.as_ref());
        for url in best.into_iter().chain(listed) {
            let key = url.clone();
            let cached = tokio::task::spawn_blocking(move || checked(Self::disk_art(&key)?)).await;
            if let Ok(Some(image)) = cached {
                return Some(image);
            }
            if offline || !(url.starts_with("https://") || url.starts_with("http://")) {
                continue;
            }
            let request = api.get_public_bytes_limited(&url, &[], 16 * 1024 * 1024);
            let Ok(Ok(bytes)) = tokio::time::timeout(Duration::from_secs(14), request).await else { continue };
            if let Ok(Some(image)) = tokio::task::spawn_blocking(move || checked(bytes)).await {
                return Some(image);
            }
        }
        None
    }

    pub fn download_artwork(&self, art: &ImageSet, folder: PathBuf, name: String, offline: bool) {
        let art = art.clone();
        let j = self.clone();
        tokio::spawn(async move {
            let Some((bytes, ext)) = Self::original_artwork(&j.api, &art, offline).await else {
                j.send(Event::ArtworkDownloaded(Err(tr("Couldn't save the download."))));
                return;
            };
            let saved = tokio::task::spawn_blocking(move || save_artwork(&folder, &name, ext, &bytes)).await;
            let result = match saved {
                Ok(Ok(file)) => Ok(file),
                _ => Err(tr("Couldn’t save the picture. Check disk space and permissions.")),
            };
            j.send(Event::ArtworkDownloaded(result));
        });
    }

    /// `full` keeps up to 1920 pixels instead of [`COVER_PX`].
    pub fn image(&self, url: String, avatar: bool, full: bool) {
        let j = self.clone();
        let flat = !css::blurs();
        let lift = !portfolio::on();
        tokio::spawn(async move {
            let decode = move |data: Vec<u8>, store_url: Option<&str>| {
                let img = image::load_from_memory(&data).ok()?;
                let (avg, backdrop) = if flat {
                    let avg = img.thumbnail_exact(1, 1).to_rgb8().get_pixel(0, 0).0;
                    (avg, vec![0; 4])
                } else {
                    let small = img.thumbnail_exact(48, 48);
                    let avg = small.thumbnail_exact(1, 1).to_rgb8().get_pixel(0, 0).0;
                    let mut backdrop = small.blur(2.0).to_rgba8().into_raw();
                    // Lift dark covers and preserve the original hue under the contrast scrim.
                    for px in backdrop.chunks_exact_mut(4).filter(|_| lift) {
                        let l = (px[0] as f32 + px[1] as f32 + px[2] as f32) / 3.;
                        for c in &mut px[..3] {
                            *c = (l * 1.12 + (*c as f32 - l) * 1.62).clamp(0., 255.) as u8
                        }
                    }
                    (avg, backdrop)
                };
                if let Some(store_url) = store_url {
                    cover_cache::store(store_url, &data);
                }
                drop(data);
                // Full-size previews and custom wallpapers stay crisp up to 1920 px.
                // Avatars are drawn at 30-42 pt, so 256 px is already ~6x supersampled.
                let most = if full {
                    1920
                } else if avatar {
                    256
                } else {
                    COVER_PX
                };
                let img = if img.width().max(img.height()) > most {
                    img.resize(most, most, image::imageops::FilterType::Triangle)
                } else {
                    img
                };
                Some((
                    img.width(),
                    img.height(),
                    img.into_rgba8().into_raw(),
                    u32::from_be_bytes([0, avg[0], avg[1], avg[2]]),
                    backdrop,
                ))
            };
            if Self::is_local_art(&url) {
                static LOCAL_ART_LIMIT: std::sync::OnceLock<tokio::sync::Semaphore> =
                    std::sync::OnceLock::new();
                let limit = LOCAL_ART_LIMIT.get_or_init(|| tokio::sync::Semaphore::new(4));
                let Ok(_permit) = limit.acquire().await else {
                    return;
                };
                let disk_url = url.clone();
                let local_result = tokio::task::spawn_blocking(move || {
                    let bytes = Self::disk_art(&disk_url)?;
                    decode(bytes, None)
                })
                .await
                .ok()
                .flatten();
                // Missing local covers must never fall through to HTTP or keep retrying.
                j.send(Event::Art(url, local_result.ok_or(true), true));
                return;
            }
            let disk_url = url.clone();
            // Load and decode a cached cover in a single blocking job to avoid an extra thread hop.
            let cached_result = tokio::task::spawn_blocking(move || {
                let bytes = cover_cache::load(&disk_url)?;
                Some(decode(bytes, None))
            })
            .await
            .ok()
            .flatten();
            if let Some(img) = cached_result {
                j.send(Event::Art(url, img.ok_or(false), true));
                return;
            }
            // The profile photo has its own slot, even while Home is fetching covers.
            let slot = if avatar {
                None
            } else {
                let Ok(slot) = j.limit.acquire().await else {
                    return;
                };
                Some(slot)
            };
            let data = tokio::time::timeout(
                Duration::from_secs(14),
                j.api
                    .get_public_bytes(&url, &[("User-Agent", "Spotify/1.3.14.3042")]),
            )
            .await;
            drop(slot);
            let gone = matches!(&data, Ok(Err(SpotifyError::Status { status: 404, .. })));
            let data = data.ok().and_then(Result::ok);
            #[cfg(feature = "lab")]
            let data = data.or_else(|| lab::fixture::image(&url));
            let store_url = url.clone();
            let img = tokio::task::spawn_blocking(move || {
                let data = data?;
                decode(data, Some(&store_url))
            })
            .await
            .ok()
            .flatten();
            j.send(Event::Art(url, img.ok_or(gone), false));
        });
    }
    pub fn tempos(&self, uris: Vec<String>, tx: mpsc::Sender<mixer::Loaded>) {
        let sp = SpClient::new(self.api.clone());
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                let _ = tx.send(mixer::Loaded::Tempos(Some(lab::fixture::tempos(&uris))));
                return;
            }
            // What has arrived stays, also when a later request of a long list fails.
            for batch in uris.chunks(mystify_core::mix::TEMPO_BATCH) {
                let tempos = sp.tempos(batch).await.ok();
                let failed = tempos.is_none();
                let _ = tx.send(mixer::Loaded::Tempos(tempos));
                if failed {
                    break;
                }
            }
        });
    }
    pub fn tags(&self, uris: Vec<String>) {
        let j = self.clone();
        let sp = SpClient::new(self.api.clone());
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return j.send(Event::Tags(Some(lab::fixture::tags(&uris)), true));
            }
            let mut batches = uris.chunks(mystify_core::tags::TAG_BATCH).peekable();
            while let Some(batch) = batches.next() {
                let tags = sp.tags(batch).await.ok();
                let last = tags.is_none() || batches.peek().is_none();
                j.send(Event::Tags(tags, last));
                if last {
                    break;
                }
            }
        });
    }
    pub fn grid(&self, uri: String, tx: mpsc::Sender<mixer::Loaded>) {
        let sp = SpClient::new(self.api.clone());
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                let grid = lab::fixture::grid(&uri);
                let _ = tx.send(mixer::Loaded::Grid(uri, Some(grid)));
                return;
            }
            let grid = sp.grid(&uri).await.ok();
            let _ = tx.send(mixer::Loaded::Grid(uri, grid));
        });
    }
    pub fn outputs(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Outputs(Player::outputs())));
    }
    pub fn scan(&self, dirs: Vec<String>) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let paths: Vec<_> = dirs.into_iter().map(PathBuf::from).collect();
            j.send(Event::Scanned(
                local_files::scan_and_register(&paths).is_ok(),
            ));
        });
    }
    pub fn pick_folder(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Picked(native::pick_folder())));
    }
    pub fn pick_download_folder(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::PickedDownloadFolder(native::pick_folder())));
    }
    pub fn pick_extension(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::PickedExtension(native::pick_extension())));
    }
    pub fn pick_theme(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::PickedTheme(native::pick_theme())));
    }
    pub fn pick_import_audio(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let paths: Vec<PathBuf> = native::pick_audio_files()
                .into_iter()
                .map(PathBuf::from)
                .filter(|p| local_files::is_audio_file(p))
                .collect();
            if paths.len() > crate::session::MAX_IMPORT_BATCH {
                j.send(Event::ImportTooManyFiles);
                return;
            }
            let drafts: Vec<menus::ImportDraft> = paths
                .into_iter()
                .map(|path| {
                    let meta = mystify_core::cloud_import::probe_import_metadata(&path);
                    let cover_bytes = local_files::cover_art_for_path(&path).map(Arc::new);
                    let cover_art = if cover_bytes.is_some() {
                        ImageSet {
                            sources: vec![mystify_core::catalog::ImageSource {
                                url: format!("mystify-import-art:{}", path.display()),
                                width: None,
                                height: None,
                            }],
                        }
                    } else {
                        ImageSet::default()
                    };
                    menus::ImportDraft {
                        path,
                        title: meta.title,
                        artist: meta.artist,
                        album: meta.album,
                        description: meta.description.unwrap_or_default(),
                        duration_ms: meta.duration_ms,
                        is_explicit: meta.is_explicit,
                        cover_bytes,
                        cover_art,
                    }
                })
                .collect();
            j.send(Event::PickedImportAudio(drafts));
        });
    }
    pub fn pick_import_cover(&self, idx: usize) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let picked = native::pick_image().and_then(|p| {
                let path = PathBuf::from(&p);
                let bytes = std::fs::read(&path).ok()?;
                if bytes.is_empty() {
                    return None;
                }
                let art = ImageSet {
                    sources: vec![mystify_core::catalog::ImageSource {
                        url: format!("mystify-import-art:{p}"),
                        width: None,
                        height: None,
                    }],
                };
                Some((Arc::new(bytes), art))
            });
            j.send(Event::PickedImportCover(idx, picked));
        });
    }
    pub fn fetch_import_quota(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            let q = mystify_core::cloud_import::fetch_quota(&j.api).await.ok();
            j.send(Event::ImportQuota(q));
        });
    }
    pub fn import_local_batch(&self, items: Vec<menus::ImportDraft>) {
        let j = self.clone();
        tokio::spawn(async move {
            let total = items.len();
            let mut succeeded = 0usize;
            let mut last_err: Option<String> = None;
            for (i, item) in items.into_iter().enumerate() {
                let title = if item.title.trim().is_empty() {
                    item.path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Untitled")
                        .to_string()
                } else {
                    item.title.trim().to_string()
                };
                let prefix = if total > 1 {
                    format!("({}/{}) {title}", i + 1, total)
                } else {
                    title.clone()
                };
                let meta = mystify_core::cloud_import::ImportMetadata {
                    title,
                    artist: item.artist.trim().to_string(),
                    album: item.album.trim().to_string(),
                    duration_ms: item.duration_ms,
                    is_explicit: item.is_explicit,
                    description: (!item.description.trim().is_empty())
                        .then(|| item.description.trim().to_string()),
                };
                let j_prog = j.clone();
                let j_pub = j.clone();
                let cover_bytes = item
                    .cover_bytes
                    .map(|arc| Arc::try_unwrap(arc).unwrap_or_else(|a| (*a).clone()));
                let res = mystify_core::cloud_import::import_local_file(
                    &j.api,
                    &item.path,
                    &meta,
                    cover_bytes,
                    move |stage| {
                        j_prog.send(Event::ImportProgress(format!("{prefix}: {stage}")));
                    },
                    move || {
                        j_pub.send(Event::ImportRefresh);
                    },
                )
                .await
                .map_err(|e| e.to_string());
                match res {
                    Ok(_) => succeeded += 1,
                    Err(e) => last_err = Some(e),
                }
            }
            j.send(Event::ImportBatchDone(succeeded, total, last_err));
            if succeeded > 0 {
                let q = mystify_core::cloud_import::fetch_quota(&j.api).await.ok();
                j.send(Event::ImportQuota(q));
                tokio::time::sleep(Duration::from_secs(3)).await;
                j.send(Event::ImportRefresh);
            }
        });
    }
    pub fn delete_imported_audio(&self, episode_uri: String, title: String) {
        let j = self.clone();
        tokio::spawn(async move {
            let res = mystify_core::cloud_import::delete_imported_episode(&j.api, &episode_uri)
                .await
                .map_err(|e| e.to_string());
            let ok = res.is_ok();
            j.send(Event::ImportDeleted(episode_uri, title, res));
            if ok {
                let q = mystify_core::cloud_import::fetch_quota(&j.api).await.ok();
                j.send(Event::ImportQuota(q));
                tokio::time::sleep(Duration::from_secs(3)).await;
                j.send(Event::ImportRefresh);
            }
        });
    }
    /// Looks for Google Cast devices until `stop`.
    pub fn find_speakers(&self, stop: Arc<AtomicBool>, before: Vec<cast::Speaker>) {
        let j = self.clone();
        std::thread::spawn(move || cast::search(&stop, before, |found| j.send(Event::Speakers(found))));
    }
    pub fn find_upnp_devices(&self, stop: Arc<AtomicBool>, before: Vec<cast::upnp::soap::UpnpDevice>) {
        let j = self.clone();
        std::thread::spawn(move || cast::upnp::discovery::search(&stop, before, |found| j.send(Event::UpnpDevices(found))));
    }
    pub fn start_upnp_session(
        &self,
        session_id: u64,
        device: cast::upnp::soap::UpnpDevice,
        rx: tokio::sync::mpsc::UnboundedReceiver<upnp_cast::UpnpCmd>,
        updates: mpsc::Sender<upnp_cast::UpnpSnapshot>,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = upnp_cast::run_upnp_worker(&j, &device, rx, updates).await;
            let error = result.err().map(|e| format!("{}: {e}", device.name));
            j.send(Event::UpnpStopped(session_id, error));
        });
    }
    pub fn start_cast(&self, speaker: cast::Speaker) {
        let j = self.clone();
        tokio::spawn(async move {
            let id = speaker.id.clone();
            let result = cast::start(&j.api, speaker).await;
            j.send(Event::CastStarted(id, result))
        });
    }
    pub fn pick_background(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::PickedBackground(native::pick_image())));
    }
    pub fn export_tracks(
        &self,
        id: u64,
        tracks: Vec<Track>,
        folder: String,
        cancel: Arc<AtomicBool>,
        quality: AudioQuality,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = export_tracks_job(&j, id, tracks, &folder, &cancel, quality).await;
            j.send(Event::ExportDone(id, result));
        });
    }
    pub fn apply_cache_limits(&self, limit_bytes: u64, cover_budget: u64) {
        let page_budget = (limit_bytes / 32).min(page_cache::DEFAULT_BUDGET);
        cover_cache::set_budget(cover_budget);
        page_cache::set_budget(page_budget);
        self.cache.set_max_bytes(limit_bytes);
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            cover_cache::prune_now();
            page_cache::prune_now();
            j.cache.prune();
            let bd = measure_cache_breakdown(&j.cache, &j.user);
            j.send(Event::CacheBreakdown(bd));
        });
    }
    pub fn cache(&self, clear: bool) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            if clear {
                clear_audio_cache_dir(&j.cache);
                let _ = cover_cache::clear();
                page_cache::clear();
            }
            let bd = measure_cache_breakdown(&j.cache, &j.user);
            j.send(Event::CacheBreakdown(bd));
        });
    }
    pub fn clear_audio_cache(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            clear_audio_cache_dir(&j.cache);
            j.send(Event::CacheBreakdown(measure_cache_breakdown(&j.cache, &j.user)));
        });
    }
    pub fn clear_cover_cache(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let _ = cover_cache::clear();
            j.send(Event::CacheBreakdown(measure_cache_breakdown(&j.cache, &j.user)));
        });
    }
    pub fn clear_page_cache(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            page_cache::clear();
            j.send(Event::CacheBreakdown(measure_cache_breakdown(&j.cache, &j.user)));
        });
    }
    pub fn history(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let searches = tokio::time::timeout(Duration::from_secs(40), load_recent_searches(&pf))
                .await
                .ok()
                .and_then(Result::ok);
            j.send(Event::History(searches));
        });
    }
    pub fn remove_recent_searches(&self, uris: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let _ = remove_recent_searches(&pf, &uris).await;
        });
    }
    pub fn save_recent_search(&self, uri: String) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let _ = save_recent_searches(&pf, &[uri]).await;
        });
    }
    pub fn radio(
        &self,
        label: String,
        context: String,
        seed: String,
        selected: Option<Track>,
        request: u64,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = async {
                let mut tracks = j.similar(&context, seed.clone()).await?;
                if context.starts_with("spotify:track:") {
                    let seed_uri = if seed.is_empty() {
                        context.as_str()
                    } else {
                        seed.as_str()
                    };
                    if !radio_seed_first(&mut tracks, seed_uri, selected) {
                        let fetched = j.tracks_of(&[seed_uri.to_owned()]).await.into_iter().next();
                        radio_seed_first(&mut tracks, seed_uri, fetched);
                    }
                }
                Ok::<_, SpotifyError>(tracks)
            }
            .await
            .map_err(|_| tr("Couldn't start radio. Try again."));
            j.send(Event::Radio(label, context, request, result));
        });
    }
    pub fn discover(&self, seed: discover::Seed, request: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(40), j.similar(&seed.context, seed.track)).await;
            let result = result.ok().and_then(Result::ok).ok_or(tr("Couldn’t find similar songs. Try again."));
            j.send(Event::Discover(request, result));
        });
    }
    /// Songs similar to a song, an artist or a playlist. `seed` is a song of it, if one is known.
    async fn similar(&self, context: &str, mut seed: String) -> Result<Vec<Track>, SpotifyError> {
        #[cfg(feature = "lab")]
        if lab::fixture::active() {
            return Ok(lab::fixture::similar());
        }
        let sp = SpClient::new(self.api.clone());
        let pf = Pathfinder::new(self.api.clone());
        if seed.is_empty() && context.starts_with("spotify:artist:") {
            if let Ok(artist) = load_artist(&pf, context).await {
                seed = artist.top_tracks.first().map(|t| t.uri.clone()).unwrap_or_default();
            }
        } else if seed.is_empty() && context.starts_with("spotify:playlist:") {
            if let Ok(list) = load_playlist_for(&sp, &self.api, context, None).await {
                let songs: Vec<_> = list.tracks.iter().filter(|t| t.uri.starts_with("spotify:track:")).collect();
                if !songs.is_empty() {
                    seed = songs[session::now_ms() as usize % songs.len()].uri.clone();
                }
            }
        }
        if seed.is_empty() {
            seed = context.to_owned();
        }
        load_autoplay(&sp, &self.api, context, &seed).await
    }
    pub fn playlist_recommendations(&self, playlist_uri: String, seed: String, seq: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = j.similar(&playlist_uri, seed).await.map_err(|_| ());
            j.send(Event::PlaylistRecommendations(playlist_uri, seq, result));
        });
    }
    pub fn library_folder(&self, folder: String, request: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let user = (!j.user.is_empty()).then_some(j.user.as_str());
            let result = tokio::time::timeout(
                Duration::from_secs(40),
                load_library_folder(&pf, user, Some(&folder)),
            )
            .await
            .map_err(|_| tr("Request timed out. Try again."))
            .and_then(|x| {
                x.map(|library| library.items)
                    .map_err(|_| tr("Couldn't load this folder."))
            });
            j.send(Event::LibraryFolder(folder, request, result));
        });
    }
    pub fn readings(&self, uri: String, lines: Vec<String>) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Readings(uri, mystify_core::readings::read(&lines))));
    }
    pub fn credits(&self, uri: String) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let result = tokio::time::timeout(
                Duration::from_secs(40),
                load_track_credits(&pf, &uri),
            )
            .await
            .map_err(|_| tr("Request timed out. Try again."))
            .and_then(|x| x.map_err(|_| tr("Couldn't load credits.")));
            j.send(Event::Credits(uri, result));
        });
    }
    /// What Previous goes back to after a restart: `here` and what the account played elsewhere.
    pub fn earlier(&self, here: Vec<RecentItem>) {
        const SONGS: usize = 20;
        let j = self.clone();
        tokio::spawn(async move {
            let page = j.fetch(&Route::Recents(0)).await;
            let account = match &page {
                Ok(Page::Recent(r)) => r.items.as_slice(),
                _ => &[],
            };
            let mut uris: Vec<String> = sidebar::merge_played(&here, account).into_iter().map(|i| i.uri).collect();
            uris.retain(|u| u.starts_with("spotify:track:"));
            uris.truncate(SONGS);
            let mut found = j.tracks_of(&uris).await;
            found.sort_by_key(|t| uris.iter().position(|u| *u == t.uri));
            // Without a connection the songs played here have to do.
            if !found.is_empty() {
                j.send(Event::Earlier(found))
            }
        });
    }
    /// Finds out what is in the listener's playlists in `library`, also in those of its folders.
    /// No menu waits for `request` 0; background scans run gently and back off on HTTP 429.
    pub fn saved_in(&self, request: u64, library: Vec<LibraryItem>) {
        let background = request == 0;
        let at_once = if background { 2 } else { 6 };
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let user = (!j.user.is_empty()).then_some(j.user.as_str());
            let mut lists: Vec<LibraryItem> = Vec::new();
            let mut todo = library;
            let mut folders = 0;
            while let Some(item) = todo.pop() {
                if save_menu::own_playlist(&item) {
                    if !lists.iter().any(|l| l.uri == item.uri) {
                        lists.push(item);
                    }
                } else if item.kind == LibraryKind::Folder && folders < 50 {
                    folders += 1;
                    if let Ok(folder) = load_library_folder(&pf, user, Some(&item.uri)).await {
                        todo.extend(folder.items);
                    }
                }
            }
            let uris: Vec<String> = lists.iter().map(|l| l.uri.clone()).collect();
            j.send(Event::SaveLists(request, lists));
            let rate_limited = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let mut running = tokio::task::JoinSet::new();
            for uri in uris {
                if background && rate_limited.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                if running.len() >= at_once {
                    running.join_next().await;
                }
                if background {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                }
                let j = j.clone();
                let limited = rate_limited.clone();
                running.spawn(async move {
                    if background && limited.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                    match tokio::time::timeout(Duration::from_secs(10), j.contents(&uri)).await {
                        Ok(Ok(Some(contents))) => j.send(Event::SaveContents(uri, contents)),
                        Ok(Err(SpotifyError::Status { status: 429, .. })) => {
                            limited.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        _ => {}
                    }
                });
            }
            while running.join_next().await.is_some() {}
            j.send(Event::SaveLoaded(request));
        });
    }
    /// The addresses in a playlist, which is one small request however long it is.
    async fn contents(&self, uri: &str) -> Result<Option<save_menu::Contents>, SpotifyError> {
        #[cfg(feature = "lab")]
        if lab::fixture::active() {
            let Ok(Page::List(l)) = self.fetch(&Route::item(uri)).await else { return Ok(None) };
            return Ok(Some(save_menu::Contents { uris: l.tracks.iter().map(|t| t.uri.clone()).collect(), total: l.total_tracks, complete: true, updated: 0 }));
        }
        let v = SpClient::new(self.api.clone()).playlist_v2_json(uri).await?;
        Ok(playlist_contents(&v))
    }
    pub fn connect_tracks(&self, uris: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let out = j.tracks_of(&uris).await;
            j.send(Event::ConnectTracks(uris, out));
        });
    }
    pub fn extension_tracks(&self, run: u64, id: u64, uris: Vec<String>, to: extensions::TrackUse) {
        let j = self.clone();
        tokio::spawn(async move {
            let mut found = j.tracks_of(&uris).await;
            found.sort_by_key(|t| uris.iter().position(|u| *u == t.uri));
            j.send(Event::ExtensionTracks(run, id, found, to));
        });
    }
    /// The songs and episodes of `uris` that can be played.
    async fn tracks_of(&self, uris: &[String]) -> Vec<Track> {
        #[cfg(feature = "lab")]
        if lab::fixture::active() {
            return lab::fixture::all_tracks().into_iter().filter(|t| uris.contains(&t.uri)).collect();
        }
        let mut out = Vec::new();
        let tracks: Vec<String> = uris
            .iter()
            .filter(|u| u.starts_with("spotify:track:"))
            .cloned()
            .collect();
        if !tracks.is_empty() {
            out.extend(
                load_tracks(&self.api, &tracks)
                    .await
                    .into_iter()
                    .filter(|t| t.playable && t.title != "Unavailable track"),
            );
        }
        let pf = Pathfinder::new(self.api.clone());
        for uri in uris.iter().filter(|u| u.starts_with("spotify:episode:")) {
            if let Ok(ep) = podcast::load_episode(&pf, uri).await {
                out.push(ep.as_track());
            }
        }
        if let Ok(mut cache) = self.tracks.lock() {
            remember_tracks(&mut cache, out.iter().cloned(), true);
        }
        out
    }
    pub fn canvas_meta(&self, u: String, token: u64) -> tokio::task::JoinHandle<()> {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let result = canvas::load_canvas(&pf, &u).await.map_err(|_| ());
            j.send(Event::Canvas(u, token, result));
        })
    }
    pub fn movie(
        &self,
        u: String,
        info: canvas::CanvasInfo,
        token: u64,
    ) -> tokio::task::JoinHandle<()> {
        let j = self.clone();
        tokio::spawn(async move {
            let frames = async {
                let bytes = canvas::download_canvas(&j.api, &info).await.ok()?;
                if bytes.len() > 24 * 1024 * 1024 {
                    return None;
                }
                tokio::task::spawn_blocking(move || decode_canvas(bytes))
                    .await
                    .ok()?
            }
            .await
            .unwrap_or_default();
            j.send(Event::Movie(u, token, (VW, VH), frames));
        })
    }
    pub fn ext_cover_video(
        &self,
        uri: String,
        url: String,
        token: u64,
    ) -> tokio::task::JoinHandle<()> {
        let j = self.clone();
        tokio::spawn(async move {
            let frames = tokio::task::spawn_blocking(move || {
                let bytes = extensions::fetch_remote_bytes(&url, 16 * 1024 * 1024).ok()?;
                native::decode_canvas_sized(bytes, 384, 384)
            })
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
            j.send(Event::Movie(uri, token, (384, 384), frames));
        })
    }
    pub fn install_from_url(&self, url: String, is_theme: bool, update_file: Option<String>) {
        let j = self.clone();
        let update_for_task = update_file.clone();
        tokio::spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let text = extensions::fetch_remote_text(&url, 256 * 1024)?;
                if is_theme {
                    let parsed = themes::files::Theme::parse("", text.clone());
                    if parsed.colors == css::CustomTheme::default()
                        && parsed.script.is_none()
                        && parsed.font.is_none()
                        && parsed.wallpaper.is_none()
                        && parsed.schemes.is_empty()
                    {
                        return Err("That file does not look like a yub4-tify theme.".into());
                    }
                    extensions::write_downloaded_file(
                        &url,
                        ".css",
                        &text,
                        &themes::files::folder(),
                        update_for_task.as_deref(),
                    )
                } else {
                    extensions::write_downloaded_file(
                        &url,
                        ".js",
                        &text,
                        &extensions::folder(),
                        update_for_task.as_deref(),
                    )
                }
            })
            .await
            .unwrap_or_else(|_| Err("Install task failed.".into()));
            j.send(Event::UrlInstalled { is_theme, update_file, result });
        });
    }
    pub fn download_playlist(
        &self,
        uri: String,
        snapshot: Option<OfflinePlaylist>,
        cancel: Arc<AtomicBool>,
        quality: AudioQuality,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let cache = AudioCache::default_dir();
            let result = download_playlist_job(&j, &uri, snapshot, &cache, &cancel, quality).await;
            if matches!(result, DownloadOutcome::Cancelled | DownloadOutcome::Failed(_)) {
                OfflineManifest::cleanup_unsaved(&OfflineManifest::default_path(), &cache);
            }
            j.send(Event::DownloadDone(uri, result));
        });
    }
}

/// Keep the selected song even if radio omits it or a metadata request would fail.
/// Returns whether the seed is present, so the caller only fetches it when needed.
fn radio_seed_first(tracks: &mut Vec<Track>, seed_uri: &str, selected: Option<Track>) -> bool {
    let first = selected
        .filter(|t| t.uri == seed_uri && t.is_playable())
        .or_else(|| {
            let pos = tracks.iter().position(|t| t.uri == seed_uri)?;
            Some(tracks.remove(pos))
        });
    let Some(first) = first else { return false };
    tracks.retain(|t| t.uri != seed_uri);
    tracks.insert(0, first);
    true
}

async fn wait_or_cancel<F: std::future::Future>(
    fut: F,
    cancel: &AtomicBool,
) -> Option<F::Output> {
    tokio::pin!(fut);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        tokio::select! {
            out = &mut fut => return Some(out),
            _ = tokio::time::sleep(Duration::from_millis(120)) => {}
        }
    }
}

async fn download_playlist_job(
    j: &Jobs,
    uri: &str,
    snapshot: Option<OfflinePlaylist>,
    cache: &AudioCache,
    cancel: &AtomicBool,
    quality: AudioQuality,
) -> DownloadOutcome {
    let playlist = match snapshot {
        Some(p) => p,
        None => {
            let sp = SpClient::new(j.api.clone()).with_quality(quality);
            let viewer = (!j.user.is_empty()).then_some(j.user.as_str());
            let loaded = wait_or_cancel(
                async {
                    if uri == LIKED {
                        load_liked_songs_for(&sp, &j.api, viewer).await
                    } else {
                        load_playlist_for(&sp, &j.api, uri, viewer).await
                    }
                },
                cancel,
            )
            .await;
            match loaded {
                None => return DownloadOutcome::Cancelled,
                Some(Ok(page)) => OfflinePlaylist::from(&page),
                Some(Err(e)) => return DownloadOutcome::Failed(download_error(&e)),
            }
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return DownloadOutcome::Cancelled;
    }
    let uris = playlist.download_uris();
    if uris.is_empty() {
        return DownloadOutcome::Failed(tr("No playable tracks in this playlist.").into());
    }
    let total = uris.len();
    j.send(Event::DownloadProgress(
        playlist.uri.clone(),
        playlist.title.clone(),
        0,
        total,
    ));
    let sp = SpClient::new(j.api.clone()).with_quality(quality);
    for (idx, track_uri) in uris.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return DownloadOutcome::Cancelled;
        }
        if !cache.is_pinned(track_uri) {
            let result = wait_or_cancel(download_track(&sp, cache, track_uri), cancel).await;
            match result {
                None => return DownloadOutcome::Cancelled,
                Some(Err(e)) => {
                    if cancel.load(Ordering::Relaxed) {
                        return DownloadOutcome::Cancelled;
                    }
                    return DownloadOutcome::Failed(download_error(&e));
                }
                Some(Ok(())) => {}
            }
        }
        j.send(Event::DownloadProgress(
            playlist.uri.clone(),
            playlist.title.clone(),
            idx + 1,
            total,
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return DownloadOutcome::Cancelled;
    }
    DownloadOutcome::Done(Box::new(playlist))
}

async fn export_tracks_job(
    j: &Jobs,
    id: u64,
    tracks: Vec<Track>,
    folder: &str,
    cancel: &AtomicBool,
    quality: AudioQuality,
) -> ExportOutcome {
    let dir = PathBuf::from(folder);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return ExportOutcome::Failed(tf(
            "Couldn't create the download folder: {error}",
            &[("error", &e.to_string())],
        ));
    }
    let sp = SpClient::new(j.api.clone()).with_quality(quality);
    let cache = AudioCache::default_dir();
    let total = tracks.len();
    let mut saved = 0usize;
    let mut failed = 0usize;
    let mut last_error = None;
    let mut last_saved = String::new();
    let first = tracks.first().map_or_else(String::new, |t| t.title.clone());
    j.send(Event::ExportProgress(id, first, 0, total));
    for (idx, track) in tracks.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return ExportOutcome::Cancelled;
        }
        let title = track.title.clone();
        if idx > 0 {
            j.send(Event::ExportProgress(id, title.clone(), idx, total));
        }
        match wait_or_cancel(export_track(&sp, &cache, &track, &dir), cancel).await {
            None => return ExportOutcome::Cancelled,
            Some(Ok(_)) => {
                saved += 1;
                last_saved = title.clone();
            }
            Some(Err(e)) => {
                failed += 1;
                if last_error.is_none() {
                    last_error = Some(export_error(&e));
                }
            }
        }
        j.send(Event::ExportProgress(id, title, idx + 1, total));
    }
    if saved == 0 && failed > 0 {
        ExportOutcome::Failed(last_error.unwrap_or_else(|| {
            tr("Couldn't download this track. Check your connection and try again.").into()
        }))
    } else {
        ExportOutcome::Done(ExportSummary {
            saved,
            failed,
            last: last_saved,
        })
    }
}

fn save_artwork(folder: &std::path::Path, name: &str, ext: &str, bytes: &[u8]) -> std::io::Result<String> {
    use std::io::{ErrorKind, Write};
    std::fs::create_dir_all(folder)?;
    let mut number = 1;
    loop {
        let filename = if number == 1 { format!("{name}.{ext}") } else { format!("{name} ({number}).{ext}") };
        let path = folder.join(&filename);
        match std::fs::File::create_new(&path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes) {
                    drop(file);
                    let _ = std::fs::remove_file(path);
                    return Err(e);
                }
                return Ok(filename);
            }
        }
    }
}

#[tokio::test]
async fn artwork_download_preserves_the_largest_local_file_and_existing_downloads() {
    let dir = std::env::temp_dir().join(format!("mystify-art-{}", uuid::Uuid::new_v4()));
    let data = include_bytes!("../../../assets/icon-64.png");
    let source = |name: &str, width| ImageSource {
        url: format!("mystify-import-art:{}", dir.join(name).display()), width: Some(width), height: None,
    };
    let art = ImageSet { sources: vec![source("source.jpg", 64), source("thumb.jpg", 16)] };
    let api = ApiClient::new("");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("source.jpg"), data).unwrap();
    std::fs::write(dir.join("cover.png"), b"existing").unwrap();
    let (bytes, ext) = Jobs::original_artwork(&api, &art, true).await.unwrap();
    assert!(save_artwork(&dir.join("cover.png"), "cover", ext, &bytes).is_err());
    let name = save_artwork(&dir, "cover", ext, &bytes).unwrap();
    assert_eq!(name, "cover (2).png");
    assert_eq!(std::fs::read(dir.join(name)).unwrap(), data);
    assert_eq!(std::fs::read(dir.join("cover.png")).unwrap(), b"existing");
    std::fs::write(dir.join("source.jpg"), &data[..16]).unwrap();
    assert!(Jobs::original_artwork(&api, &art, true).await.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

async fn export_track(
    sp: &SpClient,
    cache: &AudioCache,
    track: &Track,
    dir: &std::path::Path,
) -> Result<PathBuf, SpotifyError> {
    if !track.playable
        || track.uri.is_empty()
        || !track.uri.starts_with("spotify:")
        || mystify_core::local_files::is_local_uri(&track.uri)
    {
        return Err(SpotifyError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "track is not downloadable",
        )));
    }
    let resolved = sp
        .resolved_track_uri(&track.uri)
        .await
        .unwrap_or_else(|| track.uri.clone());
    let cached = cache
        .get(&track.uri)
        .or_else(|| (resolved != track.uri).then(|| cache.get(&resolved)).flatten());
    let (format, data) = match cached {
        Some(v) => v,
        None => sp.fetch_decrypted_ogg(&resolved).await?,
    };
    let (export_format, export_bytes) =
        mystify_core::downloads::prepare_export_audio(format, &data)?;
    let path = mystify_core::downloads::export_file_path(dir, track, export_format);
    let ext = mystify_core::downloads::audio_extension(export_format);
    let tmp = path.with_extension(format!("{ext}.part"));
    std::fs::write(&tmp, export_bytes)?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(path)
}

fn export_error(e: &SpotifyError) -> String {
    let s = e.to_string();
    if s.contains("http status 429") || s.contains("rate-limited") {
        tr("Spotify rate limit reached. Wait a minute and try again.").into()
    } else if s.contains("http status 403") {
        tr("Some tracks can't be downloaded on your account.").into()
    } else {
        tr("Couldn't download this track. Check your connection and try again.").into()
    }
}

async fn download_track(
    sp: &SpClient,
    cache: &AudioCache,
    track_uri: &str,
) -> Result<(), SpotifyError> {
    let resolved = sp
        .resolved_track_uri(track_uri)
        .await
        .unwrap_or_else(|| track_uri.to_string());
    if let Some((format, data)) = cache.get(track_uri) {
        return cache.put_pinned(track_uri, format, &data);
    }
    if resolved != track_uri {
        if let Some((format, data)) = cache.get(&resolved) {
            return cache.put_pinned(track_uri, format, &data);
        }
    }
    let (format, data) = sp.fetch_decrypted_ogg(&resolved).await?;
    cache.put_pinned(track_uri, format, &data)
}

fn download_error(e: &SpotifyError) -> String {
    let s = e.to_string();
    if s.contains("http status 429") || s.contains("rate-limited") {
        tr("Spotify rate limit reached. Wait a minute and try again.").into()
    } else if s.contains("http status 403") {
        tr("Some tracks can’t be downloaded on your account.").into()
    } else {
        tr("Couldn't download this playlist. Check your connection and try again.").into()
    }
}

const MAX_TRACK_CACHE: usize = 4_000;
const TRACK_CACHE_KEEP: usize = 3_000;

fn remember_tracks(
    cache: &mut HashMap<String, Track>,
    tracks: impl IntoIterator<Item = Track>,
    overwrite: bool,
) {
    for t in tracks {
        if t.uri.is_empty() {
            continue;
        }
        if overwrite {
            cache.insert(t.uri.clone(), t);
        } else {
            cache.entry(t.uri.clone()).or_insert(t);
        }
    }
    if cache.len() > MAX_TRACK_CACHE {
        let drop_n = cache.len().saturating_sub(TRACK_CACHE_KEEP);
        let keys: Vec<String> = cache.keys().take(drop_n).cloned().collect();
        for key in keys {
            cache.remove(&key);
        }
        cache.shrink_to_fit();
    }
}

fn clear_audio_cache_dir(cache: &AudioCache) {
    if let Ok(read) = std::fs::read_dir(cache.dir()) {
        for entry in read.flatten() {
            let p = entry.path();
            let ext = p.extension().and_then(|x| x.to_str());
            if matches!(ext, Some("ogg" | "fmt" | "tmp")) {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

fn dir_bytes(path: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let Ok(read) = std::fs::read_dir(path) else { return 0 };
    for entry in read.flatten() {
        let p = entry.path();
        if let Ok(ft) = entry.file_type() {
            if ft.is_file() {
                total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            } else if ft.is_dir() {
                total = total.saturating_add(dir_bytes(&p));
            }
        }
    }
    total
}

fn measure_cache_breakdown(cache: &AudioCache, user: &str) -> CacheBreakdown {
    let mut audio = 0u64;
    if let Ok(read) = std::fs::read_dir(cache.dir()) {
        for entry in read.flatten() {
            let p = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_file())
                && p.extension().and_then(|x| x.to_str()) == Some("ogg")
            {
                audio = audio.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    let covers = cover_cache::bytes().unwrap_or(0);
    let pages = page_cache::bytes();
    let downloads = dir_bytes(&cache.pinned_dir());
    let history = if user.trim().is_empty() {
        0
    } else {
        let path = mystify_core::user_data::data_dir()
            .join("listening")
            .join(format!("{}.jsonl", listening::account_key(user)));
        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    };
    CacheBreakdown { audio, downloads, covers, pages, history }
}

// Only short public Canvas clips. No audio, network protocols or persistent files.
// Native NV12 uploads reuse one GPU texture for the whole loop.
pub const VW: u32 = 288;
pub const VH: u32 = 512;
pub const FPS: f64 = 20.;

fn playlist_contents(v: &serde_json::Value) -> Option<save_menu::Contents> {
    let number = |v: &serde_json::Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
    let total = v.get("length").and_then(number)?;
    let items = v.pointer("/contents/items").and_then(|i| i.as_array()).map_or(&[][..], |i| i);
    Some(save_menu::Contents {
        uris: items.iter().filter_map(|i| i.get("uri")?.as_str().map(str::to_owned)).collect(),
        total,
        complete: items.len() as u64 >= total,
        updated: v.get("timestamp").and_then(number).unwrap_or_default(),
    })
}

#[test]
fn a_shortened_playlist_is_not_taken_for_all_of_it() {
    let list = |length: u64| serde_json::json!({ "length": length, "timestamp": "1700000000000", "contents": { "items": [{ "uri": "spotify:track:a" }] } });
    let all = playlist_contents(&list(1)).unwrap();
    assert!(all.complete && all.uris.contains("spotify:track:a") && all.updated == 1_700_000_000_000);
    assert!(!playlist_contents(&list(200)).unwrap().complete);
    assert!(playlist_contents(&serde_json::json!({})).is_none());
}

#[cfg(test)]
mod radio_tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            uri: format!("spotify:track:{id}"),
            title: id.into(),
            playable: true,
            ..Default::default()
        }
    }

    fn titles(tracks: &[Track]) -> Vec<&str> {
        tracks.iter().map(|t| t.title.as_str()).collect()
    }

    #[test]
    fn selected_seed_omitted_from_radio_needs_no_metadata_fetch() {
        let selected = track("seed");
        let mut tracks = vec![track("a"), track("b")];
        assert!(radio_seed_first(
            &mut tracks,
            "spotify:track:seed",
            Some(selected)
        ));
        assert_eq!(titles(&tracks), ["seed", "a", "b"]);
    }

    #[test]
    fn selected_seed_is_the_only_seed_and_preserves_recommendation_order() {
        let mut selected = track("seed");
        selected.title = "Selected song".into();
        let mut tracks = vec![
            track("a"),
            track("seed"),
            track("b"),
            track("seed"),
            track("a"),
        ];
        assert!(radio_seed_first(
            &mut tracks,
            "spotify:track:seed",
            Some(selected)
        ));
        assert_eq!(titles(&tracks), ["Selected song", "a", "b", "a"]);
    }

    #[test]
    fn returned_seed_is_moved_first_without_a_selection() {
        for position in 0..=2 {
            let mut tracks = vec![track("a"), track("b")];
            tracks.insert(position, track("seed"));
            tracks.push(track("seed"));
            assert!(radio_seed_first(&mut tracks, "spotify:track:seed", None));
            assert_eq!(titles(&tracks), ["seed", "a", "b"]);
        }
    }

    #[test]
    fn missing_seed_requests_a_fetch_then_accepts_the_fetched_seed() {
        let mut tracks = vec![track("a"), track("b")];
        assert!(!radio_seed_first(&mut tracks, "spotify:track:seed", None));
        assert_eq!(titles(&tracks), ["a", "b"]);
        assert!(radio_seed_first(
            &mut tracks,
            "spotify:track:seed",
            Some(track("seed"))
        ));
        assert_eq!(titles(&tracks), ["seed", "a", "b"]);
    }

    #[test]
    fn unrelated_or_unplayable_selection_is_not_used_as_the_seed() {
        let mut unavailable = track("seed");
        unavailable.playable = false;
        for selected in [track("other"), unavailable] {
            let mut tracks = vec![track("a"), track("b")];
            assert!(!radio_seed_first(
                &mut tracks,
                "spotify:track:seed",
                Some(selected.clone())
            ));
            assert_eq!(titles(&tracks), ["a", "b"]);
            tracks.push(track("seed"));
            assert!(radio_seed_first(
                &mut tracks,
                "spotify:track:seed",
                Some(selected)
            ));
            assert_eq!(titles(&tracks), ["seed", "a", "b"]);
        }
    }

    #[test]
    fn empty_radio_keeps_the_selected_song() {
        let mut tracks = Vec::new();
        assert!(radio_seed_first(
            &mut tracks,
            "spotify:track:seed",
            Some(track("seed"))
        ));
        assert_eq!(titles(&tracks), ["seed"]);
    }
}

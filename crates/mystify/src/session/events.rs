//! What the background jobs have to say, and what becomes of it.
use super::*;

impl Desk {
    pub(super) fn handle(&mut self, ctx: &mut Context, event: Event) {
        match event {
            Event::Outputs(list) => self.v.outputs = Some(list),
            Event::Account(plan, market) => {
                let free = plan.eq_ignore_ascii_case("free") || plan.eq_ignore_ascii_case("open");
                mystify_core::spclient::set_account_free(free);
                self.v.plan = plan;
                self.v.market = market;
                if self.dj_access != Some(true) && !cfg!(test) {
                    self.jobs.dj_access()
                }
            }
            Event::DjAccess(Some(allowed)) => self.set_dj_access(allowed),
            Event::DjAccess(None) => (),
            Event::Saved(u, rev, value) => {
                if rev == self.v.revision {
                    self.v.membership.insert(u, value);
                }
            }
            Event::SearchMore(r, group, offset, result) => self.search_more_loaded(ctx, r, group, offset, result),
            Event::Known(r, id, page) => self.page_known(ctx, r, id, page),
            Event::Page(r, id, result) => self.page_loaded(ctx, r, id, result),
            Event::PlaylistSignal(uri, id, result) => {
                let route = Route::item(&uri);
                if self.v.weekly.accepts(&uri, id) {
                    if self.loading.get(&route) == Some(&id) {
                        self.v.weekly.finish(&uri, id, result.as_ref().err());
                        if result.is_ok() {
                            self.weekly_rows_changed(&uri);
                        }
                        self.page_loaded(ctx, route, id, result.map_err(|e| e.message));
                    } else {
                        // Language/cover changes can invalidate page requests. Release
                        // the signal too, without installing its now-outdated page.
                        self.v.weekly.finish(&uri, id, None);
                        if self.route == route && !self.v.offline && !self.loading.contains_key(&route) {
                            self.reload(route);
                        }
                    }
                    ctx.request_repaint();
                }
            }
            Event::Tags(tags, last) => self.v.moods.loaded(tags, last),
            Event::Art(u, img, cached) => self.art.insert_with(ctx, u, img, cached),
            Event::ArtworkDownloaded(Ok(name)) => ctx.toast(Some(Icon::Check), tf("Downloaded {name}", &[("name", &name)])),
            Event::ArtworkDownloaded(Err(message)) => ctx.toast(Some(Icon::Warning), message),
            Event::Canvas(u, token, result) => self.canvas_found(ctx, &u, token, result),
            Event::Movie(u, token, size, frames) => self.canvas_decoded(ctx, &u, token, size, frames),
            Event::History(searches) => {
                if let Some(s) = searches {
                    self.v.history_searches = s;
                }
                self.v.history_loading = false;
                self.v.history_at = ctx.time;
            }
            Event::HistoryArt(requested, items) => {
                let mut got_any = false;
                let mut received = HashSet::with_capacity(items.len());
                for (uri, art) in items {
                    if !art.sources.is_empty() {
                        received.insert(uri.clone());
                        self.v.listening.art_requested.remove(&uri);
                        self.v.listening.insert_art(uri, art);
                        got_any = true;
                    }
                }
                for uri in requested {
                    if !received.contains(&uri) {
                        self.v.listening.mark_art_retry(uri, ctx.time + 60., ctx.time);
                    }
                }
                if got_any {
                    ctx.request_repaint();
                }
            }
            Event::Changed(result) => self.finish_change(ctx, result),
            Event::Picked(Some(path)) => self.add_folder(path),
            Event::Picked(None) => (),
            Event::Scanned(ok) => self.scanned(ctx, ok),
            Event::CacheBreakdown(bd) => {
                self.v.cache_breakdown = Some(bd);
                self.v.cache_bytes = Some(bd.total());
            }
            Event::ArtistYear(uri, year) => {
                self.v.artist_years.insert(uri, year);
            }
            Event::Radio(label, context, request, result) => self.radio_loaded(ctx, &label, &context, request, result),
            Event::PlaylistRecommendations(uri, seq, result) => {
                let blocked: HashSet<String> = self.extra.blocked_artists.iter().cloned().collect();
                let existing: HashSet<String> = self
                    .pages
                    .get(&Route::item(&uri))
                    .and_then(|p| match p.as_ref() {
                        Page::List(l) => Some(l.tracks.iter().map(|t| t.uri.clone()).collect()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let existing_refs: HashSet<&str> = existing.iter().map(String::as_str).collect();
                if let Some(entry) = self.v.playlist_recs.get_mut(&uri) {
                    if entry.seq == seq {
                        entry.loading = false;
                        match result {
                            Ok(tracks) => {
                                entry.ingest(tracks, &existing_refs, |t| {
                                    t.artists.iter().any(|a| !a.uri.is_empty() && blocked.contains(&a.uri))
                                });
                                entry.failed = entry.shown.is_empty();
                            }
                            Err(()) => {
                                entry.failed = entry.shown.is_empty();
                            }
                        }
                        ctx.request_repaint();
                    }
                }
            }
            Event::Discover(request, result) => self.discover_loaded(ctx, request, result),
            Event::LibraryFolder(folder, request, result) => self.folder_loaded(ctx, &folder, request, result),
            Event::Readings(uri, found) => {
                self.v.readings.insert(uri, Some(Arc::new(found)));
                ctx.request_repaint()
            }
            Event::Credits(uri, result) => self.credits_loaded(ctx, &uri, result),
            Event::ConnectTracks(requested, tracks) => self.remote_tracks_loaded(requested, tracks),
            Event::Earlier(tracks) => self.player.send(PlayerCommand::SetEarlier(tracks)),
            Event::SaveLists(request, lists) => self.save_lists_found(request, lists),
            Event::SaveContents(uri, contents) => {
                self.v.list_contents.insert(uri, contents);
            }
            Event::SaveLoaded(request) => self.save_lists_loaded(request),
            Event::ExtensionTracks(run, id, tracks, to) => self.extension_tracks(run, id, tracks, to),
            Event::PickedExtension(Some(path)) => self.install_extension(ctx, std::path::Path::new(&path)),
            Event::PickedExtension(None) => (),
            Event::PickedBackground(Some(path)) => self.set_custom_background(ctx, Some(&path)),
            Event::PickedBackground(None) => (),
            Event::PickedTheme(Some(path)) => self.install_theme(ctx, std::path::Path::new(&path)),
            Event::PickedTheme(None) => (),
            Event::UrlInstalled { is_theme, update_file, result } => {
                match result {
                    Ok((name, changed)) => {
                        if is_theme {
                            self.themes.scan(&themes::files::folder());
                        } else {
                            self.extensions.scanned = None;
                        }
                        let msg = if update_file.is_some() && !changed {
                            tf("{name} is already up to date", &[("name", &name)])
                        } else if update_file.is_some() {
                            tf("Updated {name}", &[("name", &name)])
                        } else {
                            tf("Installed {name}", &[("name", &name)])
                        };
                        ctx.toast(Some(Icon::Check), msg);
                    }
                    Err(err) => {
                        ctx.toast(Some(Icon::Warning), err);
                    }
                }
                ctx.request_repaint();
            }
            Event::ImportTooManyFiles => {
                ctx.toast(
                    Some(Icon::Warning),
                    tr("You can only import up to 10 files at a time."),
                );
                ctx.request_repaint();
            }
            Event::PickedImportAudio(drafts) => {
                if !drafts.is_empty() {
                    if let Some(menus::Menu::ImportModal { items, index }) = &mut self.v.menu {
                        if items.len() + drafts.len() > crate::session::MAX_IMPORT_BATCH {
                            ctx.toast(
                                Some(Icon::Warning),
                                tr("You can only import up to 10 files at a time."),
                            );
                        } else {
                            let was_empty = items.is_empty();
                            items.extend(drafts);
                            if was_empty && !items.is_empty() {
                                *index = 0;
                            }
                        }
                    } else {
                        self.open_import_modal(ctx, drafts);
                    }
                    ctx.request_repaint();
                }
            }
            Event::PickedImportCover(idx, picked) => {
                if let (Some((bytes, art)), Some(menus::Menu::ImportModal { items, .. })) =
                    (picked, &mut self.v.menu)
                {
                    if let Some(item) = items.get_mut(idx) {
                        item.cover_bytes = Some(bytes);
                        item.cover_art = art;
                    }
                    ctx.request_repaint();
                }
            }
            Event::ImportQuota(q) => {
                self.v.import_quota_loading = false;
                if q.is_some() {
                    self.v.import_quota = q;
                }
                ctx.request_repaint();
            }
            Event::ImportProgress(status) => {
                self.v.import_status = status;
                ctx.request_repaint();
            }
            Event::ImportBatchDone(succeeded, total, last_err) => {
                self.v.importing_local = false;
                self.v.import_status.clear();
                if succeeded > 0 {
                    let msg = if total == 1 {
                        tr("Imported to Spotify").to_string()
                    } else if succeeded == total {
                        tf(
                            "Imported {count} files to Spotify",
                            &[("count", &succeeded.to_string())],
                        )
                    } else {
                        tf(
                            "Imported {done} of {total} files to Spotify",
                            &[
                                ("done", &succeeded.to_string()),
                                ("total", &total.to_string()),
                            ],
                        )
                    };
                    ctx.toast(Some(Icon::Check), &msg);
                    self.reload(Route::library());
                    let cloud_uri = self
                        .extra
                        .cloud_local_playlist
                        .as_ref()
                        .map(|c| c.uri.as_str())
                        .unwrap_or(mystify_core::cloud_import::CLOUD_LOCAL_FILES_PLAYLIST_URI)
                        .to_string();
                    self.reload(Route::item(&cloud_uri));
                } else if let Some(err) = last_err {
                    ctx.toast(
                        Some(Icon::Warning),
                        &tf("Import failed: {err}", &[("err", &err)]),
                    );
                }
                ctx.request_repaint();
            }
            Event::ImportDeleted(uri, title, result) => {
                match result {
                    Ok(()) => {
                        ctx.toast(
                            Some(Icon::Check),
                            &tf("Deleted {name}", &[("name", &title)]),
                        );
                        let cloud_uri = self
                            .extra
                            .cloud_local_playlist
                            .as_ref()
                            .map(|c| c.uri.as_str())
                            .unwrap_or(mystify_core::cloud_import::CLOUD_LOCAL_FILES_PLAYLIST_URI)
                            .to_string();
                        let route = Route::item(&cloud_uri);
                        if let Some(page) = self.pages.get_mut(&route) {
                            if let Page::List(l) = Arc::make_mut(page) {
                                if let Some(idx) = l.tracks.iter().position(|t| t.uri == uri) {
                                    let removed = l.tracks.remove(idx);
                                    if idx < l.uids.len() {
                                        l.uids.remove(idx);
                                    }
                                    l.total_ms = l.total_ms.saturating_sub(removed.duration_ms);
                                    l.total_tracks = l.tracks.len() as u64;
                                }
                            }
                        }
                        self.reload(route);
                    }
                    Err(err) => {
                        ctx.toast(
                            Some(Icon::Warning),
                            &tf("Could not delete {name}: {err}", &[("name", &title), ("err", &err)]),
                        );
                    }
                }
                ctx.request_repaint();
            }
            Event::ImportRefresh => {
                if !self.v.offline {
                    let cloud_uri = self
                        .extra
                        .cloud_local_playlist
                        .as_ref()
                        .map(|c| c.uri.as_str())
                        .unwrap_or(mystify_core::cloud_import::CLOUD_LOCAL_FILES_PLAYLIST_URI)
                        .to_string();
                    self.reload(Route::item(&cloud_uri));
                }
            }
            Event::Speakers(found) => self.v.casting.speakers = found,
            Event::CastStarted(id, result) => self.cast_started(ctx, &id, result),
            Event::UpnpDevices(found) => self.v.casting.upnp.devices = found,
            Event::UpnpStopped(id, error) => self.upnp_stopped(ctx, id, error),
            Event::PictureShared(result) => self.picture_shared(ctx, result),
            Event::DownloadProgress(uri, title, done, total) => self.download_progress(ctx, &uri, &title, done, total),
            Event::DownloadDone(uri, outcome) => self.download_done(ctx, &uri, outcome),
            Event::ExportProgress(id, title, done, total) => self.export_progress(ctx, id, &title, done, total),
            Event::ExportDone(id, outcome) => self.export_done(ctx, id, outcome),
            Event::PickedDownloadFolder(path) => self.picked_download_folder(ctx, path),
            Event::ProfileSaved(username, name, result) => self.profile_saved(ctx, &username, &name, result),
            Event::Friends(result) => {
                self.friends_loading = false;
                self.friends_loaded_at = Some(Instant::now());
                match result {
                    Ok(list) => {
                        self.friends = Arc::new(list);
                        self.friends_error = None;
                    }
                    Err(err) => {
                        self.friends_error = Some(err);
                    }
                }
                ctx.request_repaint();
            }
            Event::Connectivity(online) => self.set_connectivity(ctx, online),
            Event::JamPush(update) => self.on_jam_push(ctx, update),
            Event::JamCurrent(res) => self.on_jam_current(ctx, res),
            Event::JamStarted(res) => self.on_jam_started(ctx, res),
            Event::JamPreview(token, res) => self.on_jam_preview(ctx, token, res),
            Event::JamJoined(res) => self.on_jam_joined(ctx, res),
            Event::JamEnded(res) => self.on_jam_ended(ctx, res),
            Event::JamLeft(res) => self.on_jam_left(ctx, res),
            Event::JamKicked(member_id, res) => self.on_jam_kicked(ctx, member_id, res),
            Event::JamQueueOnly(queue_only, res) => self.on_jam_queue_only(ctx, queue_only, res),
            Event::JamInviteLink(link) => self.on_jam_invite_link(link),
        }
    }

    fn set_connectivity(&mut self, ctx: &mut Context, online: bool) {
        let want_offline = !online;
        if self.v.offline == want_offline {
            return;
        }
        self.v.offline = want_offline;
        crate::crash::record("net", if want_offline { "offline mode" } else { "back online" });
        if want_offline {
            let lib_route = Route::library();
            if self.v.online_library.is_none() {
                if let Some(page) = self.pages.get(&lib_route) {
                    self.v.online_library = Some(page.clone());
                }
            }
            self.pages.insert(
                lib_route,
                Arc::new(Page::Library(self.downloads.library())),
            );
            self.v.found = Default::default();
            self.dj.cancel();
            self.dj_close();
            self.friends_loading = false;
            self.friends_error = None;
            self.loading.retain(|r, _| !matches!(r, Route::Lyrics(u) if !local_files::is_local_uri(u)));
            ctx.toast(Some(Icon::WarningCircle), tr("Offline mode — showing downloads"));
        } else {
            let lib_route = Route::library();
            if let Some(saved) = self.v.online_library.take() {
                self.pages.insert(lib_route.clone(), saved);
            }
            self.v.found = Default::default();
            self.errors.clear();
            self.v.search_errors.clear();
            let current = self.route.clone();
            let mut to_reload = vec![
                lib_route,
                Route::home(),
                Route::Profile,
                Route::item(LIKED),
            ];
            if current.loads() && !to_reload.contains(&current) {
                to_reload.push(current);
            }
            for route in to_reload {
                self.reload(route);
            }
            if self.v.pane == Pane::Friends {
                self.refresh_friends(true);
            }
            self.connect.refresh();
            ctx.toast(Some(Icon::Check), tr("Back online"));
        }
        ctx.request_repaint();
    }

    fn search_more_loaded(
        &mut self,
        ctx: &mut Context,
        r: Route,
        group: SearchGroup,
        offset: u64,
        result: Result<SearchData, &'static str>,
    ) {
        let key = (r, group);
        self.v.search_loading.remove(&key);
        match result {
            Ok(more) => {
                // Skip a reply for a page that was loaded again since.
                if let Some(page) = self.pages.get_mut(&key.0).filter(|p| {
                    matches!(p.as_ref(), Page::Search(s) if s.next.get(&group) == Some(&offset))
                }) {
                    let page = Arc::make_mut(page);
                    if let Page::Search(s) = page {
                        s.extend(group, more);
                        if group == SearchGroup::Playlists {
                            apply_playlist_covers(page, &self.extra.playlist_covers);
                        }
                    }
                }
            }
            Err(e) => {
                crate::crash::record_error("search", format!("{group:?}: {e}"));
                self.v.search_errors.insert(key, e);
            }
        }
        ctx.request_repaint();
    }

    /// An earlier copy of a page, shown until the current one is here.
    fn page_known(&mut self, ctx: &mut Context, r: Route, id: u64, page: Page) {
        if self.loading.get(&r) != Some(&id) || self.pages.contains_key(&r) {
            return;
        }
        match &page {
            Page::Profile(user) => self.art.preload_avatar(ctx, &self.jobs, &user.avatar, self.extra.artwork),
            Page::Home(home) => self.detect_cloud_local_from_home(home),
            Page::List(l) => {
                if r.uri() == LIKED {
                    self.remember_likes(l);
                }
                self.detect_cloud_local_from_playlist(l);
                if !self.v.offline
                    && l.uri.starts_with("spotify:playlist:37i9dQZE")
                    && l.title.eq_ignore_ascii_case("Local Files")
                    && self.v.import_quota.is_none()
                {
                    self.ensure_import_quota();
                }
            }
            _ => (),
        }
        self.v.stale.insert(r.clone());
        self.show_page(ctx, r, Arc::new(page));
        ctx.request_repaint();
    }

    fn page_loaded(
        &mut self,
        ctx: &mut Context,
        r: Route,
        id: u64,
        result: Result<Arc<Page>, &'static str>,
    ) {
        if self.loading.get(&r) != Some(&id) {
            return;
        }
        self.loading.remove(&r);
        let foreseen = self.v.foreseen.remove(&r);
        let stale = self.v.stale.remove(&r);
        match result {
            Ok(page) if r == self.route && matches!(r, Route::Home(_)) && self.pages.contains_key(&r) && !stale => {
                self.v.loading_since = None;
                // Keep the cards where they are, but let the time of day catch up.
                if let (Some(Page::Home(current)), Page::Home(fresh)) = (self.pages.get(&r).map(AsRef::as_ref), page.as_ref()) {
                    if current.greeting != fresh.greeting {
                        let mut updated = current.clone();
                        updated.greeting = fresh.greeting.clone();
                        self.pages.insert(r.clone(), Arc::new(Page::Home(updated)));
                        ctx.request_repaint();
                    }
                }
            }
            Ok(page) => self.page_ready(ctx, r, page),
            Err(e) => self.page_failed(ctx, r, e, foreseen, stale),
        }
    }

    fn page_ready(&mut self, ctx: &mut Context, r: Route, page: Arc<Page>) {
        match page.as_ref() {
            Page::Artist(_) | Page::Album(_) | Page::Show(..) | Page::Episode(_) => self.check_saved(r.uri()),
            Page::Library(l) => {
                // Whose playlists they are is known only with the user.
                if r == Route::library() && !self.v.offline && !self.jobs.user.is_empty() && !self.v.lists_asked {
                    self.v.lists_asked = true;
                    self.jobs.saved_in(0, l.items.clone());
                }
                if r == Route::library()
                    && !self.v.offline
                    && self.extra.cloud_local_playlist.is_none()
                {
                    self.ensure(&Route::home());
                }
            }
            Page::Home(home) => self.detect_cloud_local_from_home(home),
            Page::List(l) => {
                self.v.weekly.refreshed(&l.uri);
                if is_refreshable_playlist(&r) {
                    self.v.playlist_refreshed.insert(r.clone(), Instant::now());
                }
                if l.owner != "You" && l.uri != LIKED {
                    self.check_saved(&l.uri)
                }
                if r.uri() == LIKED {
                    self.remember_likes(l)
                }
                self.detect_cloud_local_from_playlist(l);
                if !self.v.offline
                    && l.uri.starts_with("spotify:playlist:37i9dQZE")
                    && l.title.eq_ignore_ascii_case("Local Files")
                    && self.v.import_quota.is_none()
                {
                    self.ensure_import_quota();
                }
                if !self.v.offline && self.is_downloaded(&l.uri) {
                    self.sync_download_page(ctx, l, false);
                }
            }
            Page::Profile(user) => {
                self.art.preload_avatar(ctx, &self.jobs, &user.avatar, self.extra.artwork);
                if self.jobs.user != user.username && !user.username.is_empty() {
                    self.jobs.user = user.username.clone();
                    self.v.list_contents.clear();
                    self.v.lists_asked = false;
                    self.v.list_order = None;
                    self.extra.hidden_tracks.configure_player(&self.player, &self.jobs.user);
                    self.reload(Route::library())
                }
            }
            _ => (),
        }
        self.forget_old_pages();
        if self.route == r && self.v.edit_when_ready.as_deref() == Some(r.uri()) {
            self.v.edit_when_ready = None;
            if let Page::List(l) = page.as_ref() {
                if l.owner == "You" {
                    self.popup(
                        ctx,
                        menus::Menu::Edit {
                            uri: l.uri.clone(),
                            name: l.title.clone(),
                            desc: l.description.clone(),
                            folder: false,
                        },
                    );
                }
            }
        }
        self.show_page(ctx, r, page);
    }

    fn page_failed(&mut self, ctx: &mut Context, r: Route, error: &'static str, foreseen: bool, stale: bool) {
        if self.v.edit_when_ready.as_deref() == Some(r.uri()) {
            self.v.edit_when_ready = None;
        }
        // Home does without them.
        if r == Route::Releases {
            return;
        }
        let current = r == self.route;
        let shown = self.pages.contains_key(&r);
        if shown && (current || !stale) && !self.v.offline {
            ctx.toast(
                Some(Icon::Warning),
                tr("Couldn’t refresh. Showing the previous result."),
            )
        }
        if current {
            self.v.loading_out_from = self.spinner_opacity(ctx.time);
            self.v.loading_since = None;
            self.v.loading_done = Some(ctx.time);
        }
        // A page nobody asked for yet gets another try when it is opened.
        let unasked = foreseen && !current && self.v.pending_play.as_ref() != Some(&r);
        if !unasked {
            crate::crash::record_error("page", format!("{}: {error}", r.kind_label()));
        }
        if let Route::Lyrics(ref uri) = r {
            if self.extensions.has_lyrics_provider() {
                if let Some(track) = self.audio.now_playing.as_ref().filter(|t| &t.uri == uri).cloned() {
                    if self.extensions.request_lyrics(uri, &track) {
                        return;
                    }
                }
            }
        }
        if !shown && !unasked {
            self.errors.insert(r, error);
        }
    }

    fn show_page(&mut self, ctx: &Context, r: Route, mut page: Arc<Page>) {
        self.arrives(ctx.time, &r);
        if !self.extra.playlist_covers.is_empty() {
            apply_playlist_covers(Arc::make_mut(&mut page), &self.extra.playlist_covers);
        }
        let library = matches!(r, Route::Library(_));
        let redirect = self.check_song_release_redirect(&r, &page);
        self.pages.insert(r.clone(), page);
        self.touch_page(&r);
        self.evict_pages();
        self.own_sections(&r);
        if library {
            // A search shows folders too, so any of them can change it.
            self.v.found = Default::default();
            self.mark_played()
        }
        if let Some(track_route) = redirect {
            self.switch(track_route);
        }
    }

    /// The page of `r` is about to be there. The first time it comes in with a motion.
    fn arrives(&mut self, now: f64, r: &Route) {
        if *r != self.route {
            return;
        }
        if !self.pages.contains_key(r) {
            self.v.loading_out_from = self.spinner_opacity(now);
            self.v.entered = now;
            self.v.page_in_at = now;
            self.v.loading_done = Some(now);
        }
        self.v.loading_since = None;
    }

    /// How far the loading spinner has faded in.
    fn spinner_opacity(&self, now: f64) -> f32 {
        self.v.loading_since.map_or(0., |t| {
            let v = ((now - t) / SPINNER_FADE).clamp(0., 1.) as f32;
            1. - (1. - v).powi(3)
        })
    }

    /// Keeps only pages the listener is likely to see again once there are many.
    fn forget_old_pages(&mut self) {
        if self.pages.len() <= 12 {
            return;
        }
        let active_lyrics = self
            .audio
            .now_playing
            .as_ref()
            .map(|t| t.uri.as_str());
        let local_lyrics = self
            .local
            .now_playing
            .as_ref()
            .map(|t| t.uri.as_str());
        self.pages.retain(|k, _| {
            *k == self.route
                || matches!(k, Route::Profile | Route::Home(_) | Route::Library(_) | Route::Releases)
                || matches!(k, Route::Lyrics(u) if active_lyrics == Some(u.as_str()) || local_lyrics == Some(u.as_str()))
                || k.uri() == LIKED
                || (matches!(k, Route::Search(_)) && (self.v.past.contains(k) || self.v.forward.contains(k)))
                || Some(k) == self.v.restore.as_ref()
                || Some(k) == self.v.pending_play.as_ref()
        });
    }

    /// Drops non-essential cached pages when the window is minimized or hidden.
    pub fn trim_idle_pages(&mut self) {
        let active_lyrics = self.audio.now_playing.as_ref().map(|t| t.uri.as_str());
        let local_lyrics = self.local.now_playing.as_ref().map(|t| t.uri.as_str());
        self.pages.retain(|k, _| {
            *k == self.route
                || matches!(k, Route::Profile | Route::Home(_) | Route::Library(_) | Route::Releases)
                || matches!(k, Route::Lyrics(u) if active_lyrics == Some(u.as_str()) || local_lyrics == Some(u.as_str()))
                || k.uri() == LIKED
        });
        self.pages.shrink_to_fit();
        self.v.online_library = None;
    }

    fn remember_likes(&mut self, list: &PlaylistPage) {
        let mut likes = HashSet::with_capacity(list.tracks.len());
        for t in &list.tracks {
            likes.insert(t.uri.clone());
            if local_files::is_local_uri(&t.uri) {
                likes.insert(local_files::spotify_playlist_uri(t));
                if let Some(file) = local_files::file_for_uri(&t.uri) {
                    likes.insert(file.uri);
                }
            }
        }
        self.likes = likes;
    }

    fn remember_cloud_local_playlist(&mut self, item: LibraryItem) {
        let unchanged = self.extra.cloud_local_playlist.as_ref().is_some_and(|cur| {
            cur.uri == item.uri
                && cur.name == item.name
                && cur.art.sources.len() == item.art.sources.len()
                && cur.count == item.count
        });
        if unchanged {
            return;
        }
        self.extra.cloud_local_playlist = Some(item);
        self.v.found = Default::default();
        self.save();
    }

    fn detect_cloud_local_from_home(&mut self, home: &HomeData) {
        for section in &home.sections {
            for card in &section.cards {
                if card.kind == EntityKind::Playlist
                    && card.uri.starts_with("spotify:playlist:37i9dQZE")
                    && card.title.eq_ignore_ascii_case("Local Files")
                {
                    let count = self
                        .extra
                        .cloud_local_playlist
                        .as_ref()
                        .filter(|c| c.uri == card.uri)
                        .and_then(|c| c.count);
                    self.remember_cloud_local_playlist(LibraryItem {
                        uri: card.uri.clone(),
                        name: card.title.clone(),
                        kind: LibraryKind::Playlist,
                        subtitle: "You".into(),
                        art: card.art.clone(),
                        color: card.color,
                        count,
                        ..Default::default()
                    });
                    return;
                }
            }
        }
    }

    fn detect_cloud_local_from_playlist(&mut self, list: &PlaylistPage) {
        if list.uri.starts_with("spotify:playlist:37i9dQZE")
            && list.title.eq_ignore_ascii_case("Local Files")
        {
            self.remember_cloud_local_playlist(LibraryItem {
                uri: list.uri.clone(),
                name: list.title.clone(),
                kind: LibraryKind::Playlist,
                subtitle: "You".into(),
                art: list.art.clone(),
                color: list.color,
                count: Some(list.tracks.len() as u64),
                ..Default::default()
            });
        }
    }

    fn canvas_found(&mut self, ctx: &Context, uri: &str, token: u64, result: Result<Option<canvas::CanvasInfo>, ()>) {
        if self.movie.uri != uri || self.movie.token != token || self.movie.meta_task.take().is_none() {
            return;
        }
        match result {
            Ok(Some(info)) => self.movie.meta_loaded(info),
            Ok(None) => self.movie.meta_missing(),
            Err(()) => self.movie.meta_failed(ctx.time),
        }
    }

    fn canvas_decoded(&mut self, ctx: &Context, uri: &str, token: u64, size: (u32, u32), frames: Vec<Arc<Vec<u8>>>) {
        if self.movie.uri != uri || self.movie.token != token || self.movie.task.take().is_none() {
            return;
        }
        if frames.is_empty() {
            self.movie.video_failed(ctx.time);
        } else {
            self.movie.video_loaded(ctx.time, frames, size.0, size.1);
        }
    }

    fn scanned(&mut self, ctx: &mut Context, ok: bool) {
        self.v.scanning = false;
        if std::mem::take(&mut self.v.rescan) {
            self.scan()
        } else if ok {
            self.art.clear_local_failures();
            if let Some(liked) = self
                .pages
                .get(&Route::item(LIKED))
                .and_then(|p| match p.as_ref() {
                    Page::List(l) => Some(l.clone()),
                    _ => None,
                })
            {
                self.remember_likes(&liked);
            }
            self.reload(Route::Files);
            ctx.toast(Some(Icon::Check), tr("Local files updated"))
        } else {
            ctx.toast(
                Some(Icon::Warning),
                tr("Scan failed. Check your music folders."),
            )
        }
    }

    fn radio_loaded(&mut self, ctx: &mut Context, label: &str, context: &str, request: u64, result: Result<Vec<Track>, &'static str>) {
        if request != self.v.radio_seq {
            return;
        }
        match result {
            Ok(mut tracks) => {
                if context.starts_with("spotify:track:")
                    && tracks.first().is_none_or(|t| t.uri != context)
                {
                    let seed = self
                        .audio
                        .now_playing
                        .as_ref()
                        .filter(|t| t.uri == context)
                        .cloned()
                        .or_else(|| {
                            self.pages.values().find_map(|p| {
                                p.playback().and_then(|(_, _, list)| {
                                    list.iter().find(|t| t.uri == context).cloned()
                                })
                            })
                        });
                    if let Some(seed) = seed {
                        tracks.retain(|t| t.uri != context);
                        tracks.insert(0, seed);
                    }
                }
                tracks.retain(|t| !self.track_blocked(t));
                if tracks.is_empty() {
                    ctx.toast(Some(Icon::Warning), tr("No playable tracks for this radio."));
                } else {
                    self.start_collection(label, context, &tracks, None);
                }
            }
            Err(message) => ctx.toast(Some(Icon::Warning), message),
        }
    }

    fn folder_loaded(&mut self, ctx: &mut Context, folder: &str, request: u64, result: Result<Vec<LibraryItem>, &'static str>) {
        let Some(menus::Submenu::Pick(pick)) = self.v.submenu.as_mut() else { return };
        if pick.request != request || pick.folder.as_ref().is_none_or(|f| f.uri != folder) {
            return;
        }
        pick.loading = false;
        pick.error = result.as_ref().err().copied();
        if let Some(message) = pick.error {
            ctx.toast(Some(Icon::Warning), message);
        }
        pick.items = result.ok();
    }

    fn credits_loaded(&mut self, ctx: &mut Context, uri: &str, result: Result<TrackCredits, &'static str>) {
        if self.v.side_credits.0 == uri {
            self.v.side_credits.1 = result.as_ref().ok().cloned();
            ctx.request_repaint()
        }
        if let Some(m) = self.v.credits.as_mut().filter(|m| m.track.uri == uri) {
            match result {
                Ok(data) => m.data = Some(data),
                Err(_) => m.error = true,
            }
            ctx.request_repaint();
        }
    }

    fn remote_tracks_loaded(&mut self, requested: Vec<String>, tracks: Vec<Track>) {
        self.v.connect_fetching.clear();
        for track in tracks {
            self.v.remote_tracks.insert(track.uri.clone(), track);
        }
        for uri in requested {
            if !self.v.remote_tracks.contains_key(&uri) {
                self.v.connect_skipped.insert(uri);
            }
        }
        if self.v.remote_tracks.len() > 400 {
            self.v.remote_tracks.clear();
        }
    }

    fn profile_saved(&mut self, ctx: &mut Context, username: &str, name: &str, result: Result<(), ()>) {
        ctx.request_repaint();
        if result.is_err() {
            if let Some(menus::Menu::ProfileEdit { saving, error, .. }) = self.v.menu.as_mut() {
                *saving = false;
                *error = true;
            }
            return;
        }
        for page in self.pages.values_mut() {
            match Arc::make_mut(page) {
                Page::User(u) if u.is_current_user || u.username == username => u.display_name = name.into(),
                Page::Profile(p) if p.username == username || p.username.is_empty() => p.display_name = name.into(),
                _ => {}
            }
        }
        self.v.menu = None;
        self.v.menu_exit = None;
        ctx.set_focus(None);
        ctx.toast(Some(Icon::Check), tr("Profile updated"));
    }
}

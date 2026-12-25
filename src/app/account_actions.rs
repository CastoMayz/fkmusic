use super::{
    App, Message,
    accounts::{Action, action, merge_library_page},
    catalogue,
};
#[cfg(any(windows, target_os = "macos"))]
use crate::desktop;
use crate::{
    keyring::{self, AccountKind},
    model::{
        BrowseSource, Page, Platform, SOUNDCLOUD_OWNER, Track, WaveSource, YOUTUBE_OWNER,
        deduplicate_tracks,
    },
    source::soundcloud,
    youtube,
};
use iced::Task;
use std::collections::HashMap;

impl App {
    pub(super) fn connect(&mut self, qr: bool) -> Task<Message> {
        if self.source.online() || self.login.busy() || (!qr && self.login.active()) {
            return Task::none();
        }
        if !qr && !self.login.has_credentials() {
            self.accounts.vk_error = Some("Введи логин и пароль ВК".into());
            return Task::none();
        }
        self.accounts.vk_auth_status = None;
        self.accounts.vk_error = None;
        self.accounts.vk_profile = None;
        self.login.start(self.source.clone(), qr)
    }

    pub(super) fn cancel_auth(&mut self) {
        self.login.cancel();
        self.accounts.vk_auth_status = None;
    }

    pub(super) fn restore_youtube(&mut self) -> Task<Message> {
        self.accounts.youtube_busy = true;
        self.accounts.youtube_error = None;
        Task::perform(
            async {
                match keyring::load(AccountKind::YouTube).await? {
                    Some(headers) => youtube::restore(headers).await.map(Some),
                    None => Ok(None),
                }
            },
            |result| action(Action::YouTubeRestored(result)),
        )
    }

    pub(super) fn restore_soundcloud(&mut self) -> Task<Message> {
        self.accounts.soundcloud_busy = true;
        self.accounts.soundcloud_error = None;
        let source = self.source.clone();
        Task::perform(
            async move {
                match keyring::load(AccountKind::SoundCloud).await? {
                    Some(session) => source.soundcloud_restore(session).await.map(Some),
                    None => Ok(None),
                }
            },
            |result| action(Action::SoundCloudRestored(result)),
        )
    }

    pub(super) fn accounts_action(&mut self, message: Action) -> Task<Message> {
        match message {
            Action::Open => {
                return self.open_settings_window(Some(crate::model::SettingsTab::Accounts));
            }
            Action::VkProfile(generation, result) if generation == self.login.generation() => {
                match result {
                    Ok(profile) => self.accounts.vk_profile = Some(profile),
                    Err(error) => {
                        if !self.source.online() {
                            self.accounts.vk_profile = None;
                        }
                        self.accounts.vk_error = Some(error);
                    }
                }
            }
            Action::ReloadVk => return self.load_vk_profile(),
            Action::YouTubeBrowser if !self.accounts.youtube_busy && !self.source.is_demo() => {
                self.accounts.youtube_busy = true;
                self.accounts.youtube_error = None;
                let reset_profile = self.accounts.youtube.is_some();
                return Task::perform(
                    async move {
                        if reset_profile {
                            let _ = youtube::forget_login_profile().await;
                        }
                        youtube::browser_login().await
                    },
                    |result| action(Action::YouTubeConnected(result)),
                );
            }
            #[cfg(any(windows, target_os = "macos"))]
            Action::YouTubeGuide => {
                if std::process::Command::new(desktop::OPEN_URL)
                    .arg("https://ytmusicapi.readthedocs.io/en/stable/setup/browser.html#copy-authentication-headers")
                    .spawn()
                    .is_err()
                {
                    self.accounts.youtube_error =
                        Some("Не удалось открыть инструкцию в браузере".into());
                }
            }
            #[cfg(any(windows, target_os = "macos"))]
            Action::YouTubeClipboard if !self.accounts.youtube_busy && !self.source.is_demo() => {
                self.accounts.youtube_busy = true;
                self.accounts.youtube_error = None;
                return iced::clipboard::read().map(|value| action(Action::YouTubeHeaders(value)));
            }
            #[cfg(any(windows, target_os = "macos"))]
            Action::YouTubeHeaders(value) if self.accounts.youtube_busy => {
                let Some(raw) = value else {
                    self.accounts.youtube_busy = false;
                    self.accounts.youtube_error = Some("Буфер обмена пуст".into());
                    return Task::none();
                };
                return Task::perform(youtube::connect(raw), |result| {
                    action(Action::YouTubeConnected(result.map(Some)))
                });
            }
            Action::RetryYouTubeRestore if !self.accounts.youtube_busy => {
                return self.restore_youtube();
            }
            Action::YouTubeRestored(result) => {
                self.accounts.youtube_busy = false;
                self.accounts.youtube_restore_failed = result.is_err();
                match result {
                    Ok(connection) => {
                        self.accounts.clear_youtube_data();
                        self.source.invalidate_wave_settings(Platform::YouTube);
                        self.wave_tuning.invalidate(WaveSource::YouTube);
                        self.accounts.youtube = connection;
                        return Task::batch([
                            self.load_visible_accounts_page(),
                            self.load_youtube_likes(),
                        ]);
                    }
                    Err(error) => {
                        if !self.youtube_session_rejected(&error) {
                            self.accounts.youtube_error = Some(error);
                        }
                    }
                }
            }
            Action::YouTubeConnected(result) => {
                self.accounts.youtube_busy = false;
                match result {
                    Ok(Some(connection)) => {
                        self.accounts.youtube_busy = true;
                        self.accounts.youtube_error = None;
                        self.accounts.youtube_restore_failed = false;
                        self.accounts.youtube_forget_failed = false;
                        self.accounts.clear_youtube_data();
                        self.source.invalidate_wave_settings(Platform::YouTube);
                        self.wave_tuning.invalidate(WaveSource::YouTube);
                        let headers = connection.headers.clone();
                        self.accounts.youtube = Some(connection);
                        let save = Task::perform(
                            async move { keyring::save(AccountKind::YouTube, &headers).await },
                            |result| action(Action::YouTubeSaved(result)),
                        );
                        return Task::batch([
                            save,
                            self.open_current_youtube_collection(),
                            self.load_youtube_likes(),
                        ]);
                    }
                    Ok(None) => {}
                    Err(error) => self.accounts.youtube_error = Some(error),
                }
            }
            Action::YouTubeSaved(result) => {
                self.accounts.youtube_busy = false;
                if let Err(error) = result {
                    self.accounts.youtube_error =
                        Some(format!("Вход действует до закрытия. {error}"));
                }
            }
            Action::YouTubeDisconnect if !self.accounts.youtube_busy => {
                self.accounts.youtube_busy = true;
                self.accounts.youtube_error = None;
                self.accounts.youtube = None;
                self.accounts.clear_youtube_data();
                self.source.invalidate_wave_settings(Platform::YouTube);
                self.wave_tuning.invalidate(WaveSource::YouTube);
                return Task::batch([
                    self.open_current_youtube_collection(),
                    self.forget_youtube(),
                ]);
            }
            Action::YouTubeForgotten(result) => {
                self.accounts.youtube_busy = false;
                self.accounts.youtube_forget_failed = result.is_err();
                self.accounts.youtube_error = result.err();
            }
            Action::Library(offset) => {
                let Some(headers) = self.accounts.headers() else {
                    return Task::none();
                };
                let feed = &mut self.accounts.library;
                return feed.request(|generation| Task::perform(
                    async move { youtube::library(headers, offset).await },
                    move |result| action(Action::LibraryLoaded(generation, offset, result)),
                ));
            }
            Action::LibraryLoaded(generation, offset, result)
                if self.accounts.library.accepts(generation) =>
            {
                if matches!(&result, Err(error) if self.youtube_session_rejected(error)) {
                    return Task::none();
                }
                let mut result = result;
                if let Ok(page) = &mut result {
                    page.tracks.retain(|track| {
                        !self.is_suppressed_track(track)
                            && self.accounts.youtube_ratings.known_like(&track.id)
                                != Some(false)
                    });
                    for track in &page.tracks {
                        self.accounts.youtube_ratings.import_like(track.id.clone());
                    }
                    self.import_remote_favorites(&page.tracks);
                }
                self.accounts.library.complete(result, |listing, page| merge_library_page(listing, page, offset));
            }
            Action::Playlists => {
                let Some(headers) = self.accounts.headers() else {
                    return Task::none();
                };
                let feed = &mut self.accounts.playlists;
                return feed.request(|generation| Task::perform(
                    async move { youtube::playlists(headers).await },
                    move |result| action(Action::PlaylistsLoaded(generation, result)),
                ));
            }
            Action::PlaylistsLoaded(generation, result)
                if self.accounts.playlists.accepts(generation) =>
            {
                if matches!(&result, Err(error) if self.youtube_session_rejected(error)) {
                    return Task::none();
                }
                let feed = &mut self.accounts.playlists;
                feed.complete(result, |listing, page| *listing = Some(page));
            }
            Action::SongLikeLoaded(generation, id, desired_liked, result)
                if generation == self.accounts.youtube_generation =>
            {
                let key = format!("{YOUTUBE_OWNER}_{id}");
                let current_local = self.ratings.liked_key(&key);
                let confirmed = result.as_ref().ok().copied().filter(|&liked| liked == current_local);
                self.accounts.youtube_ratings.finish_like(&id, confirmed);
                match result {
                    Ok(false) if !current_local => self.set_suppressed_like(&key, false),
                    Ok(_) => {}
                    Err(error) => {
                        if !self.youtube_session_rejected(&error) {
                            if !desired_liked && !current_local {
                                self.set_suppressed_like(&key, true);
                            }
                            self.note(format!("Изменено локально (YouTube: {error})"));
                        }
                    }
                }
            }
            Action::SongDislikeLoaded(generation, id, desired_disliked, result)
                if generation == self.accounts.youtube_generation =>
            {
                self.accounts.youtube_ratings.finish_youtube_dislike(&id, matches!(result, Ok(true)));
                if let Err(error) = &result {
                    self.youtube_session_rejected(error);
                }
                return self.finish_dislike(format!("{YOUTUBE_OWNER}_{id}"), desired_disliked, result);
            }
            Action::LikedIdsLoaded(generation, result)
                if generation == self.accounts.youtube_generation =>
            {
                match result {
                    Ok(ids) => {
                        for id in ids {
                            let key = format!("{YOUTUBE_OWNER}_{id}");
                            if self.ratings.suppressed_key(&key) {
                                continue;
                            }
                            self.accounts.youtube_ratings.import_like(id);
                        }
                    }
                    Err(error) => {
                        self.youtube_session_rejected(&error);
                    }
                }
            }
            Action::SoundCloudBrowser
                if !self.accounts.soundcloud_busy && !self.source.is_demo() =>
            {
                self.accounts.soundcloud_busy = true;
                self.accounts.soundcloud_error = None;
                let source = self.source.clone();
                let reset_profile = self.accounts.soundcloud.is_some();
                return Task::perform(
                    async move {
                        if reset_profile {
                            let _ = source.forget_soundcloud_profile().await;
                        }
                        source.soundcloud_connect(None).await
                    },
                    |result| action(Action::SoundCloudConnected(result)),
                );
            }
            Action::SoundCloudClipboard
                if !self.accounts.soundcloud_busy && !self.source.is_demo() =>
            {
                self.accounts.soundcloud_busy = true;
                self.accounts.soundcloud_error = None;
                return iced::clipboard::read()
                    .map(|value| action(Action::SoundCloudTokenInput(value)));
            }
            Action::SoundCloudTokenInput(value) if self.accounts.soundcloud_busy => {
                let Some(raw) = value else {
                    self.accounts.soundcloud_busy = false;
                    self.accounts.soundcloud_error = Some("Буфер обмена пуст".into());
                    return Task::none();
                };
                let source = self.source.clone();
                return Task::perform(
                    async move { source.soundcloud_connect(Some(raw)).await },
                    |result| action(Action::SoundCloudConnected(result)),
                );
            }
            Action::RetrySoundCloudRestore if !self.accounts.soundcloud_busy => {
                return self.restore_soundcloud();
            }
            Action::SoundCloudRestored(result) => {
                self.accounts.soundcloud_busy = false;
                self.accounts.soundcloud_restore_failed = result.is_err();
                match result {
                    Ok(connection) => {
                        self.accounts.clear_soundcloud_data();
                        self.wave_tuning.invalidate(WaveSource::SoundCloud);
                        self.source.set_soundcloud_token(
                            connection
                                .as_ref()
                                .and_then(|conn| conn.token().map(str::to_owned)),
                        );
                        self.accounts.soundcloud = connection;
                        return Task::batch([
                            self.load_visible_accounts_page(),
                            self.load_soundcloud_likes(),
                        ]);
                    }
                    Err(error) => {
                        if !self.soundcloud_session_rejected(&error) {
                            self.accounts.soundcloud_error = Some(error);
                        }
                    }
                }
            }
            Action::SoundCloudConnected(result) => {
                self.accounts.soundcloud_busy = false;
                match result {
                    Ok(Some(connection)) => {
                        self.accounts.soundcloud_busy = true;
                        self.accounts.soundcloud_error = None;
                        self.accounts.soundcloud_restore_failed = false;
                        self.accounts.soundcloud_forget_failed = false;
                        self.accounts.clear_soundcloud_data();
                        self.wave_tuning.invalidate(WaveSource::SoundCloud);
                        let session = connection.session.clone();
                        self.source
                            .set_soundcloud_token(connection.token().map(str::to_owned));
                        self.accounts.soundcloud = Some(connection);
                        let save = Task::perform(
                            async move { keyring::save(AccountKind::SoundCloud, &session).await },
                            |result| action(Action::SoundCloudSaved(result)),
                        );
                        return Task::batch([
                            save,
                            self.load_visible_accounts_page(),
                            self.load_soundcloud_likes(),
                        ]);
                    }
                    Ok(None) => {}
                    Err(error) => self.accounts.soundcloud_error = Some(error),
                }
            }
            Action::SoundCloudSaved(result) => {
                self.accounts.soundcloud_busy = false;
                if let Err(error) = result {
                    self.accounts.soundcloud_error =
                        Some(format!("Вход действует до закрытия. {error}"));
                }
            }
            Action::SoundCloudDisconnect if !self.accounts.soundcloud_busy => {
                self.accounts.soundcloud_busy = true;
                self.accounts.soundcloud_error = None;
                self.accounts.soundcloud = None;
                self.source.set_soundcloud_token(None);
                self.accounts.clear_soundcloud_data();
                self.wave_tuning.invalidate(WaveSource::SoundCloud);
                return Task::batch([
                    self.load_visible_accounts_page(),
                    self.forget_soundcloud(),
                ]);
            }
            Action::SoundCloudForgotten(result) => {
                self.accounts.soundcloud_busy = false;
                self.accounts.soundcloud_forget_failed = result.is_err();
                self.accounts.soundcloud_error = result.err();
            }
            Action::SoundCloudLibrary(offset) => {
                let Some(user_id) = self.accounts.soundcloud_user_id() else {
                    return Task::none();
                };
                let feed = &mut self.accounts.soundcloud_library;
                let source = self.source.clone();
                return feed.request(|generation| Task::perform(
                    async move { source.soundcloud_library(user_id, offset).await },
                    move |result| {
                        action(Action::SoundCloudLibraryLoaded(generation, offset, result))
                    },
                ));
            }
            Action::SoundCloudLibraryLoaded(generation, offset, result)
                if self.accounts.soundcloud_library.accepts(generation) =>
            {
                if matches!(&result, Err(error) if self.soundcloud_session_rejected(error)) {
                    return Task::none();
                }
                let mut result = result;
                if let Ok(page) = &mut result {
                    page.tracks
                        .retain(|track| !self.is_suppressed_track(track));
                    for track in &page.tracks {
                        self.accounts.soundcloud_likes.insert(track.id.clone());
                    }
                    self.import_remote_favorites(&page.tracks);
                }
                self.accounts.soundcloud_library.complete(result, |listing, page| merge_library_page(listing, page, offset));
            }
            Action::SoundCloudPlaylists => {
                let Some(user_id) = self.accounts.soundcloud_user_id() else {
                    return Task::none();
                };
                let feed = &mut self.accounts.soundcloud_playlists;
                let source = self.source.clone();
                return feed.request(|generation| Task::perform(
                    async move { source.soundcloud_playlists(user_id).await },
                    move |result| action(Action::SoundCloudPlaylistsLoaded(generation, result)),
                ));
            }
            Action::SoundCloudPlaylistsLoaded(generation, result)
                if self.accounts.soundcloud_playlists.accepts(generation) =>
            {
                if matches!(&result, Err(error) if self.soundcloud_session_rejected(error)) {
                    return Task::none();
                }
                let feed = &mut self.accounts.soundcloud_playlists;
                feed.complete(result, |listing, page| *listing = Some(page));
            }
            Action::SoundCloudLikedIdsLoaded(generation, result)
                if generation == self.accounts.soundcloud_generation =>
            {
                match result {
                    Ok(ids) => {
                        for id in ids {
                            let key = format!("{SOUNDCLOUD_OWNER}_{id}");
                            if !self.ratings.suppressed_key(&key) {
                                self.accounts.soundcloud_likes.insert(id);
                            }
                        }
                    }
                    Err(error) => {
                        self.soundcloud_session_rejected(&error);
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn youtube_session_rejected(&mut self, error: &str) -> bool {
        if error != youtube::LOGIN_REQUIRED {
            return false;
        }
        self.accounts.youtube = None;
        self.accounts.clear_youtube_data();
        self.accounts.youtube_error = Some(error.into());
        self.accounts.youtube_restore_failed = false;
        true
    }

    pub(super) fn soundcloud_session_rejected(&mut self, error: &str) -> bool {
        if error != soundcloud::LOGIN_REQUIRED {
            return false;
        }
        self.accounts.soundcloud = None;
        self.source.set_soundcloud_token(None);
        self.accounts.clear_soundcloud_data();
        self.accounts.soundcloud_error = Some(error.into());
        self.accounts.soundcloud_restore_failed = false;
        true
    }

    fn load_soundcloud_likes(&self) -> Task<Message> {
        if !self.source.has_soundcloud() {
            return Task::none();
        }
        let generation = self.accounts.soundcloud_generation;
        let source = self.source.clone();
        Task::perform(
            async move { source.soundcloud_liked_ids().await },
            move |result| action(Action::SoundCloudLikedIdsLoaded(generation, result)),
        )
    }

    fn forget_soundcloud(&self) -> Task<Message> {
        let source = self.source.clone();
        Task::perform(
            async move {
                let (credentials, profile) = tokio::join!(
                    keyring::clear(AccountKind::SoundCloud),
                    source.forget_soundcloud_profile()
                );
                credentials.and(profile)
            },
            |result| action(Action::SoundCloudForgotten(result)),
        )
    }

    fn load_youtube_likes(&self) -> Task<Message> {
        let Some(headers) = self.accounts.headers() else {
            return Task::none();
        };
        let generation = self.accounts.youtube_generation;
        Task::perform(youtube::liked_ids(headers), move |result| {
            action(Action::LikedIdsLoaded(generation, result))
        })
    }

    fn open_current_youtube_collection(&mut self) -> Task<Message> {
        if self.catalogue.has_personal_youtube_playlist() {
            self.playlists_source = BrowseSource::YouTube;
            return self.handle(Message::Page(Page::Playlists));
        }
        self.load_visible_accounts_page()
    }

    fn forget_youtube(&self) -> Task<Message> {
        Task::perform(
            async {
                let (credentials, profile) = tokio::join!(
                    keyring::clear(AccountKind::YouTube),
                    youtube::forget_login_profile()
                );
                credentials.and(profile)
            },
            |result| action(Action::YouTubeForgotten(result)),
        )
    }

    pub(super) fn load_vk_profile(&mut self) -> Task<Message> {
        self.accounts.vk_error = None;
        if self.source.is_demo() || !self.source.online() {
            return Task::none();
        }
        let source = self.source.clone();
        let generation = self.login.generation();
        Task::perform(async move { source.vk_profile().await }, move |result| {
            action(Action::VkProfile(generation, result))
        })
    }

    pub(super) fn load_visible_accounts_page(&mut self) -> Task<Message> {
        match self.page {
            Page::Home => {
                let mut tasks = Vec::new();
                if self.source.has_vk_library() {
                    if self.vk_library.listing.is_none() {
                        tasks.push(self.load_vk_library(0));
                    }
                    if !self.catalogue.has_playlists() {
                        tasks.push(self.catalogue_action(catalogue::Action::Playlists(0)));
                    }
                }
                if self.accounts.youtube.is_some() {
                    if !self.accounts.library.is_loaded() {
                        tasks.push(self.accounts_action(Action::Library(0)));
                    }
                    if !self.accounts.playlists.is_loaded() {
                        tasks.push(self.accounts_action(Action::Playlists));
                    }
                }
                if self.accounts.soundcloud.is_some() {
                    if !self.accounts.soundcloud_library.is_loaded() {
                        tasks.push(self.accounts_action(Action::SoundCloudLibrary(0)));
                    }
                    if !self.accounts.soundcloud_playlists.is_loaded() {
                        tasks.push(self.accounts_action(Action::SoundCloudPlaylists));
                    }
                }
                Task::batch(tasks)
            }
            Page::Music if self.library_source.is_youtube() => {
                if !self.accounts.library.is_loaded() {
                    return self.accounts_action(Action::Library(0));
                }
                Task::none()
            }
            Page::Music if self.library_source.is_soundcloud() => {
                if !self.accounts.soundcloud_library.is_loaded() {
                    return self.accounts_action(Action::SoundCloudLibrary(0));
                }
                Task::none()
            }
            Page::Playlists if self.playlists_source.is_youtube() => {
                if !self.accounts.playlists.is_loaded() {
                    return self.accounts_action(Action::Playlists);
                }
                Task::none()
            }
            Page::Playlists if self.playlists_source.is_soundcloud() => {
                if !self.accounts.soundcloud_playlists.is_loaded() {
                    return self.accounts_action(Action::SoundCloudPlaylists);
                }
                Task::none()
            }
            Page::Music if self.library_source.is_fk() => {
                self.refresh_library();
                let mut tasks = Vec::new();
                if self.source.has_vk_library() && self.vk_library.listing.is_none() {
                    tasks.push(self.load_vk_library(0));
                }
                if self.accounts.youtube.is_some() && !self.accounts.library.is_loaded() {
                    tasks.push(self.accounts_action(Action::Library(0)));
                }
                if self.accounts.soundcloud.is_some()
                    && !self.accounts.soundcloud_library.is_loaded()
                {
                    tasks.push(self.accounts_action(Action::SoundCloudLibrary(0)));
                }
                Task::batch(tasks)
            }
            Page::Playlists if self.playlists_source.is_fk() => {
                self.refresh_library();
                let mut tasks = Vec::new();
                if self.source.has_vk_library() && !self.catalogue.has_playlists() {
                    tasks.push(self.catalogue_action(catalogue::Action::Playlists(0)));
                }
                if self.accounts.youtube.is_some() && !self.accounts.playlists.is_loaded() {
                    tasks.push(self.accounts_action(Action::Playlists));
                }
                if self.accounts.soundcloud.is_some()
                    && !self.accounts.soundcloud_playlists.is_loaded()
                {
                    tasks.push(self.accounts_action(Action::SoundCloudPlaylists));
                }
                Task::batch(tasks)
            }
            _ => self.load_visible_vk_page(),
        }
    }

    pub(super) fn refresh_fk_music(&mut self) -> Task<Message> {
        self.refresh_library();
        let mut tasks = Vec::new();
        if self.source.has_vk_library() {
            self.clear_vk_library();
            tasks.push(self.load_vk_library(0));
        }
        if self.accounts.youtube.is_some() {
            self.accounts.library.cancel();
            tasks.push(self.accounts_action(Action::Library(0)));
        }
        if self.accounts.soundcloud.is_some() {
            self.accounts.soundcloud_library.cancel();
            tasks.push(self.accounts_action(Action::SoundCloudLibrary(0)));
        }
        Task::batch(tasks)
    }

    pub(super) fn refresh_fk_playlists(&mut self) -> Task<Message> {
        self.refresh_library();
        let mut tasks = Vec::new();
        if self.source.has_vk_library() {
            self.catalogue.clear_vk_playlists();
            tasks.push(self.catalogue_action(catalogue::Action::Playlists(0)));
        }
        if self.accounts.youtube.is_some() {
            self.accounts.playlists.cancel();
            tasks.push(self.accounts_action(Action::Playlists));
        }
        if self.accounts.soundcloud.is_some() {
            self.accounts.soundcloud_playlists.cancel();
            tasks.push(self.accounts_action(Action::SoundCloudPlaylists));
        }
        Task::batch(tasks)
    }

    fn music_track_visible(&self, track: &Track) -> bool {
        !self.is_suppressed_track(track)
            && !(track.platform().is_vk() && self.is_vk_confirmed_unliked(track))
            && !(track.is_youtube()
                && self.accounts.youtube_ratings.known_like(&track.id) == Some(false))
    }

    pub(super) fn platform_music_tracks(&self, platform: Platform) -> Vec<Track> {
        if platform.is_vk()
            && self.source.has_vk_library()
            && let Some(page) = &self.vk_library.listing
        {
            return page
                .tracks
                .iter()
                .filter(|track| self.music_track_visible(track))
                .cloned()
                .collect();
        }

        let mut tracks = Vec::new();
        let mut seen_keys = HashMap::new();
        for track in self
            .ratings
            .rows()
            .favorites
            .iter()
            .filter(|track| track.platform() == platform)
        {
            if !self.music_track_visible(track) {
                continue;
            }
            let key = track.vk_key();
            if let std::collections::hash_map::Entry::Vacant(entry) = seen_keys.entry(key) {
                entry.insert(tracks.len());
                tracks.push(track.clone());
            }
        }
        let live_tracks: &[Track] = match platform {
            Platform::YouTube if self.accounts.youtube.is_some() => self.accounts.library.tracks(),
            Platform::SoundCloud if self.accounts.soundcloud.is_some() => {
                self.accounts.soundcloud_library.tracks()
            }
            _ => &[],
        };
        for track in live_tracks {
            if !self.music_track_visible(track) {
                continue;
            }
            let key = track.vk_key();
            if let Some(&idx) = seen_keys.get(&key) {
                tracks[idx].enrich(track);
                continue;
            }
            seen_keys.insert(key, tracks.len());
            tracks.push(track.clone());
        }
        tracks
    }

    pub(super) fn music_tracks_for(&self, source: BrowseSource) -> Vec<Track> {
        match source {
            BrowseSource::Fk => self.unified_music_tracks(),
            BrowseSource::Vk => self.platform_music_tracks(Platform::Vk),
            BrowseSource::YouTube => self.platform_music_tracks(Platform::YouTube),
            BrowseSource::SoundCloud => self.platform_music_tracks(Platform::SoundCloud),
        }
    }

    pub(super) fn unified_music_tracks(&self) -> Vec<Track> {
        let mut combined: Vec<Track> = self
            .ratings
            .rows()
            .favorites
            .iter()
            .filter(|track| self.music_track_visible(track))
            .cloned()
            .collect();
        let vk_tracks = self.platform_music_tracks(Platform::Vk);
        let yt_tracks = self.platform_music_tracks(Platform::YouTube);
        let sc_tracks = self.platform_music_tracks(Platform::SoundCloud);
        let max_len = vk_tracks.len().max(yt_tracks.len()).max(sc_tracks.len());
        for idx in 0..max_len {
            if let Some(track) = vk_tracks.get(idx) {
                combined.push(track.clone());
            }
            if let Some(track) = yt_tracks.get(idx) {
                combined.push(track.clone());
            }
            if let Some(track) = sc_tracks.get(idx) {
                combined.push(track.clone());
            }
        }
        combined.extend(self.entries.iter().map(|entry| entry.track.clone()));
        deduplicate_tracks(combined, &Platform::ALL)
    }
}

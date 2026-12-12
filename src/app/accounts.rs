use std::collections::{HashMap, HashSet};

use iced::{Task, task::Handle};
use tokio::sync::mpsc;

#[cfg(target_os = "macos")]
use crate::desktop;
use crate::{
    keyring::{self, AccountKind},
    model::{
        AccountProfile, BrowseSource, LibraryPage, Page, Platform, PlaylistPage, SOUNDCLOUD_OWNER,
        Track, VkPlaylist, WaveSource, YOUTUBE_OWNER, deduplicate_tracks,
    },
    source::soundcloud,
    youtube::{self, Connection},
};

use super::{App, AuthJob, Message, catalogue};

#[derive(Default)]
pub struct Accounts {
    pub vk_profile: Option<AccountProfile>,
    pub vk_error: Option<String>,
    pub youtube: Option<Connection>,
    pub youtube_busy: bool,
    pub youtube_error: Option<String>,
    pub youtube_restore_failed: bool,
    pub youtube_forget_failed: bool,
    pub youtube_generation: u64,
    pub youtube_likes: HashMap<String, Option<bool>>,
    pub youtube_like_requests: HashSet<String>,
    pub youtube_dislike_requests: HashSet<String>,
    pub library: Feed<LibraryPage>,
    pub playlists: Feed<PlaylistPage>,
    pub soundcloud: Option<soundcloud::Connection>,
    pub soundcloud_busy: bool,
    pub soundcloud_error: Option<String>,
    pub soundcloud_restore_failed: bool,
    pub soundcloud_forget_failed: bool,
    pub soundcloud_generation: u64,
    pub soundcloud_likes: HashSet<String>,
    pub soundcloud_library: Feed<LibraryPage>,
    pub soundcloud_playlists: Feed<PlaylistPage>,
}

pub struct Feed<T> {
    listing: Option<T>,
    request: Option<Handle>,
    error: Option<String>,
    generation: u64,
}

impl<T> Default for Feed<T> {
    fn default() -> Self {
        Self {
            listing: None,
            request: None,
            error: None,
            generation: 0,
        }
    }
}

impl<T> Feed<T> {
    pub fn is_loaded(&self) -> bool {
        self.listing.is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn is_loading(&self) -> bool {
        self.request.is_some()
    }

    pub fn cancel(&mut self) {
        if let Some(request) = self.request.take() {
            request.abort();
        }
        let generation = self.generation.wrapping_add(1);
        *self = Self {
            generation,
            ..Self::default()
        };
    }
}

impl Feed<LibraryPage> {
    pub fn tracks(&self) -> &[Track] {
        self.listing
            .as_ref()
            .map_or(&[], |page| page.tracks.as_slice())
    }

    pub fn total(&self) -> Option<u32> {
        self.listing.as_ref().and_then(|page| page.total)
    }

    pub fn next_offset(&self) -> Option<u32> {
        self.listing.as_ref().and_then(|page| page.next_offset)
    }

    pub(super) fn retain_tracks(&mut self, mut keep: impl FnMut(&Track) -> bool) {
        if let Some(listing) = &mut self.listing {
            listing.tracks.retain(|track| keep(track));
        }
    }
}

impl Feed<PlaylistPage> {
    pub fn items(&self) -> &[VkPlaylist] {
        self.listing
            .as_ref()
            .map_or(&[], |page| page.items.as_slice())
    }

    pub fn total(&self) -> Option<u32> {
        self.listing.as_ref().and_then(|page| page.total)
    }
}

#[derive(Clone)]
pub enum Action {
    Open,
    VkProfile(u64, Result<AccountProfile, String>),
    ReloadVk,
    YouTubeBrowser,
    #[cfg(target_os = "macos")]
    YouTubeGuide,
    #[cfg(target_os = "macos")]
    YouTubeClipboard,
    #[cfg(target_os = "macos")]
    YouTubeHeaders(Option<String>),
    YouTubeConnected(Result<Option<Connection>, String>),
    RetryYouTubeRestore,
    YouTubeRestored(Result<Option<Connection>, String>),
    YouTubeSaved(Result<(), String>),
    YouTubeDisconnect,
    YouTubeForgotten(Result<(), String>),
    Library(u32),
    LibraryLoaded(u64, u32, Result<LibraryPage, String>),
    Playlists,
    PlaylistsLoaded(u64, Result<PlaylistPage, String>),
    SongLikeLoaded(u64, String, bool, Result<bool, String>),
    SongDislikeLoaded(u64, String, bool, Result<bool, String>),
    LikedIdsLoaded(u64, Result<Vec<String>, String>),
    SoundCloudBrowser,
    SoundCloudClipboard,
    SoundCloudTokenInput(Option<String>),
    SoundCloudConnected(Result<Option<soundcloud::Connection>, String>),
    RetrySoundCloudRestore,
    SoundCloudRestored(Result<Option<soundcloud::Connection>, String>),
    SoundCloudSaved(Result<(), String>),
    SoundCloudDisconnect,
    SoundCloudForgotten(Result<(), String>),
    SoundCloudLibrary(u32),
    SoundCloudLibraryLoaded(u64, u32, Result<LibraryPage, String>),
    SoundCloudPlaylists,
    SoundCloudPlaylistsLoaded(u64, Result<PlaylistPage, String>),
    SoundCloudLikedIdsLoaded(u64, Result<Vec<String>, String>),
}

impl Accounts {
    pub fn headers(&self) -> Option<serde_json::Value> {
        self.youtube.as_ref().map(|account| account.headers.clone())
    }

    pub fn soundcloud_user_id(&self) -> Option<String> {
        self.soundcloud
            .as_ref()
            .map(|account| account.user_id.clone())
    }

    fn clear_youtube_data(&mut self) {
        self.youtube_generation = self.youtube_generation.wrapping_add(1);
        self.youtube_likes.clear();
        self.youtube_like_requests.clear();
        self.youtube_dislike_requests.clear();
        self.library.cancel();
        self.playlists.cancel();
    }

    fn clear_soundcloud_data(&mut self) {
        self.soundcloud_generation = self.soundcloud_generation.wrapping_add(1);
        self.soundcloud_likes.clear();
        self.soundcloud_library.cancel();
        self.soundcloud_playlists.cancel();
    }
}

fn action(action: Action) -> Message {
    Message::Accounts(action)
}

pub(super) fn merge_library_page(
    listing: &mut Option<LibraryPage>,
    page: LibraryPage,
    offset: u32,
) {
    if let Some(current) = listing.as_mut()
        && offset != 0
    {
        let mut seen: HashSet<_> = current
            .tracks
            .iter()
            .map(|track| (track.owner.clone(), track.id.clone()))
            .collect();
        current.tracks.extend(
            page.tracks
                .into_iter()
                .filter(|track| seen.insert((track.owner.clone(), track.id.clone()))),
        );
        current.next_offset = page.next_offset;
        current.total = page.total.or(current.total);
    } else {
        *listing = Some(page);
    }
}

impl App {
    pub(super) fn connect(&mut self, qr: bool) -> Task<Message> {
        if self.source.online()
            || self.restoring_session
            || self.forgetting_session
            || (!qr && self.auth.is_some())
        {
            return Task::none();
        }
        let login = self.username.trim().to_owned();
        if !qr && (login.is_empty() || self.password.is_empty()) {
            self.fail("Введи логин и пароль ВК");
            return Task::none();
        }
        self.cancel_auth();
        self.accounts.vk_error = None;
        self.accounts.vk_profile = None;
        let password = std::mem::take(&mut self.password);
        let source = self.source.clone();
        let generation = self.auth_generation;
        let (answers, input) = mpsc::channel(1);
        let (task, handle) = Task::run(
            iced::stream::channel(8, move |events| async move {
                source
                    .authenticate(qr, login, password, input, events)
                    .await;
            }),
            move |event| Message::Auth(generation, event),
        )
        .abortable();
        self.auth = Some(AuthJob { handle, answers });
        self.note("Вход в ВК…");
        task
    }

    pub(super) fn cancel_auth(&mut self) {
        if let Some(job) = self.auth.take() {
            job.handle.abort();
        }
        self.auth_generation = self.auth_generation.wrapping_add(1);
        self.challenge = None;
        self.qr_code = None;
        self.qr_expires = None;
        self.answer.clear();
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
            Action::VkProfile(generation, result) if generation == self.auth_generation => {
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
            #[cfg(target_os = "macos")]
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
            #[cfg(target_os = "macos")]
            Action::YouTubeClipboard if !self.accounts.youtube_busy && !self.source.is_demo() => {
                self.accounts.youtube_busy = true;
                self.accounts.youtube_error = None;
                return iced::clipboard::read().map(|value| action(Action::YouTubeHeaders(value)));
            }
            #[cfg(target_os = "macos")]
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
                if feed.request.is_some() {
                    return Task::none();
                }
                feed.generation = feed.generation.wrapping_add(1);
                let generation = feed.generation;
                feed.error = None;
                let (task, handle) = Task::perform(
                    async move { youtube::library(headers, offset).await },
                    move |result| action(Action::LibraryLoaded(generation, offset, result)),
                )
                .abortable();
                feed.request = Some(handle);
                return task;
            }
            Action::LibraryLoaded(generation, offset, result)
                if generation == self.accounts.library.generation =>
            {
                if matches!(&result, Err(error) if self.youtube_session_rejected(error)) {
                    return Task::none();
                }
                self.accounts.library.request = None;
                match result {
                    Ok(mut page) => {
                        page.tracks.retain(|track| {
                            !self.is_suppressed_track(track)
                                && self.accounts.youtube_likes.get(&track.id).copied().flatten()
                                    != Some(false)
                        });
                        for track in &page.tracks {
                            self.accounts
                                .youtube_likes
                                .entry(track.id.clone())
                                .or_insert(Some(true));
                        }
                        self.import_remote_favorites(&page.tracks);
                        merge_library_page(&mut self.accounts.library.listing, page, offset);
                    }
                    Err(error) => self.accounts.library.error = Some(error),
                }
            }
            Action::Playlists => {
                let Some(headers) = self.accounts.headers() else {
                    return Task::none();
                };
                let feed = &mut self.accounts.playlists;
                if feed.request.is_some() {
                    return Task::none();
                }
                feed.generation = feed.generation.wrapping_add(1);
                let generation = feed.generation;
                feed.error = None;
                let (task, handle) = Task::perform(
                    async move { youtube::playlists(headers).await },
                    move |result| action(Action::PlaylistsLoaded(generation, result)),
                )
                .abortable();
                feed.request = Some(handle);
                return task;
            }
            Action::PlaylistsLoaded(generation, result)
                if generation == self.accounts.playlists.generation =>
            {
                if matches!(&result, Err(error) if self.youtube_session_rejected(error)) {
                    return Task::none();
                }
                let feed = &mut self.accounts.playlists;
                feed.request = None;
                match result {
                    Ok(page) => feed.listing = Some(page),
                    Err(error) => feed.error = Some(error),
                }
            }
            Action::SongLikeLoaded(generation, id, desired_liked, result)
                if generation == self.accounts.youtube_generation =>
            {
                self.accounts.youtube_like_requests.remove(&id);
                let key = format!("{YOUTUBE_OWNER}_{id}");
                let current_local = self.local_favorites.contains(&key);
                match result {
                    Ok(confirmed) => {
                        if current_local == confirmed {
                            self.accounts
                                .youtube_likes
                                .insert(id.clone(), Some(confirmed));
                            if !confirmed {
                                self.set_suppressed_like(&key, false);
                            }
                        }
                    }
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
                self.accounts.youtube_dislike_requests.remove(&id);
                match result {
                    Ok(true) => {
                        self.accounts.youtube_likes.insert(id, Some(false));
                    }
                    Ok(false) => {}
                    Err(error) => {
                        if !self.youtube_session_rejected(&error) {
                            let label = if desired_disliked {
                                "Скрыто локально"
                            } else {
                                "Убрано локально"
                            };
                            self.note(format!("{label} (YouTube: {error})"));
                        }
                    }
                }
            }
            Action::LikedIdsLoaded(generation, result)
                if generation == self.accounts.youtube_generation =>
            {
                match result {
                    Ok(ids) => {
                        for id in ids {
                            let key = format!("{YOUTUBE_OWNER}_{id}");
                            if self.suppressed_likes.contains(&key) {
                                continue;
                            }
                            let liked = self.accounts.youtube_likes.entry(id).or_default();
                            if liked.is_none() {
                                *liked = Some(true);
                            }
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
                if feed.request.is_some() {
                    return Task::none();
                }
                feed.generation = feed.generation.wrapping_add(1);
                let generation = feed.generation;
                feed.error = None;
                let source = self.source.clone();
                let (task, handle) = Task::perform(
                    async move { source.soundcloud_library(user_id, offset).await },
                    move |result| {
                        action(Action::SoundCloudLibraryLoaded(generation, offset, result))
                    },
                )
                .abortable();
                feed.request = Some(handle);
                return task;
            }
            Action::SoundCloudLibraryLoaded(generation, offset, result)
                if generation == self.accounts.soundcloud_library.generation =>
            {
                if matches!(&result, Err(error) if self.soundcloud_session_rejected(error)) {
                    return Task::none();
                }
                self.accounts.soundcloud_library.request = None;
                match result {
                    Ok(mut page) => {
                        page.tracks
                            .retain(|track| !self.is_suppressed_track(track));
                        for track in &page.tracks {
                            self.accounts.soundcloud_likes.insert(track.id.clone());
                        }
                        self.import_remote_favorites(&page.tracks);
                        merge_library_page(&mut self.accounts.soundcloud_library.listing, page, offset);
                    }
                    Err(error) => self.accounts.soundcloud_library.error = Some(error),
                }
            }
            Action::SoundCloudPlaylists => {
                let Some(user_id) = self.accounts.soundcloud_user_id() else {
                    return Task::none();
                };
                let feed = &mut self.accounts.soundcloud_playlists;
                if feed.request.is_some() {
                    return Task::none();
                }
                feed.generation = feed.generation.wrapping_add(1);
                let generation = feed.generation;
                feed.error = None;
                let source = self.source.clone();
                let (task, handle) = Task::perform(
                    async move { source.soundcloud_playlists(user_id).await },
                    move |result| action(Action::SoundCloudPlaylistsLoaded(generation, result)),
                )
                .abortable();
                feed.request = Some(handle);
                return task;
            }
            Action::SoundCloudPlaylistsLoaded(generation, result)
                if generation == self.accounts.soundcloud_playlists.generation =>
            {
                if matches!(&result, Err(error) if self.soundcloud_session_rejected(error)) {
                    return Task::none();
                }
                let feed = &mut self.accounts.soundcloud_playlists;
                feed.request = None;
                match result {
                    Ok(page) => feed.listing = Some(page),
                    Err(error) => feed.error = Some(error),
                }
            }
            Action::SoundCloudLikedIdsLoaded(generation, result)
                if generation == self.accounts.soundcloud_generation =>
            {
                match result {
                    Ok(ids) => {
                        for id in ids {
                            let key = format!("{SOUNDCLOUD_OWNER}_{id}");
                            if !self.suppressed_likes.contains(&key) {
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

    pub(super) fn youtube_set_like(&mut self, id: String, liked: bool) -> Task<Message> {
        if self.accounts.youtube_busy {
            return Task::none();
        }
        let Some(headers) = self.accounts.headers() else {
            return Task::none();
        };
        if !self.accounts.youtube_like_requests.insert(id.clone()) {
            return Task::none();
        }
        let generation = self.accounts.youtube_generation;
        Task::perform(
            youtube::set_song_like(headers, id.clone(), liked),
            move |result| {
                action(Action::SongLikeLoaded(
                    generation,
                    id.clone(),
                    liked,
                    result,
                ))
            },
        )
    }

    pub(super) fn youtube_set_dislike(&mut self, id: String, disliked: bool) -> Task<Message> {
        if self.accounts.youtube_busy {
            return Task::none();
        }
        let Some(headers) = self.accounts.headers() else {
            return Task::none();
        };
        if !self.accounts.youtube_dislike_requests.insert(id.clone()) {
            return Task::none();
        }
        let generation = self.accounts.youtube_generation;
        Task::perform(
            youtube::set_song_dislike(headers, id.clone(), disliked),
            move |result| {
                action(Action::SongDislikeLoaded(
                    generation,
                    id.clone(),
                    disliked,
                    result,
                ))
            },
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
        let generation = self.auth_generation;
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
                && self
                    .accounts
                    .youtube_likes
                    .get(&track.id)
                    .copied()
                    .flatten()
                    == Some(false))
    }

    pub(super) fn platform_music_tracks(&self, platform: Platform) -> Vec<Track> {
        let mut tracks = Vec::new();
        let mut seen_keys = HashMap::new();
        for track in self
            .favorite_entries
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
            Platform::Vk if self.source.has_vk_library() => self
                .vk_library
                .listing
                .as_ref()
                .map_or(&[], |page| page.tracks.as_slice()),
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
            let release_seen = if platform.is_vk() {
                track
                    .release_id
                    .as_ref()
                    .and_then(|release| seen_keys.get(release).copied())
            } else {
                None
            };
            if let Some(idx) = release_seen {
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
            .favorite_entries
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

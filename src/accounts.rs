use std::collections::{HashMap, HashSet};

use iced::{Task, task::Handle};

use crate::{
    App, Message, Page, catalogue,
    keyring::{self, AccountKind},
    source::{AccountProfile, LibraryPage, PlaylistPage},
    youtube::{self, Connection},
};

#[derive(Default)]
pub struct Accounts {
    pub window: Option<iced::window::Id>,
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
    pub library: Feed<LibraryPage>,
    pub playlists: Feed<PlaylistPage>,
}

pub struct Feed<T> {
    pub listing: Option<T>,
    pub request: Option<Handle>,
    pub error: Option<String>,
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
    LikedIdsLoaded(u64, Result<Vec<String>, String>),
}

impl Accounts {
    pub fn headers(&self) -> Option<serde_json::Value> {
        self.youtube.as_ref().map(|account| account.headers.clone())
    }
}

fn action(action: Action) -> Message {
    Message::Accounts(action)
}

impl App {
    pub fn restore_youtube(&mut self) -> Task<Message> {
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

    pub fn accounts_action(&mut self, message: Action) -> Task<Message> {
        match message {
            Action::Open => {
                if let Some(id) = self.accounts.window {
                    return iced::window::gain_focus(id);
                }
                let (id, task) = iced::window::open(iced::window::Settings {
                    size: iced::Size::new(575., 620.),
                    min_size: Some(iced::Size::new(425., 370.)),
                    position: iced::window::Position::Centered,
                    icon: crate::brand::window_icon(),
                    exit_on_close_request: false,
                    ..Default::default()
                });
                self.accounts.window = Some(id);
                return task.discard();
            }
            Action::VkProfile(generation, result) if generation == self.auth_generation => {
                match result {
                    Ok(profile) => self.accounts.vk_profile = Some(profile),
                    Err(error) => self.accounts.vk_error = Some(error),
                }
            }
            Action::ReloadVk => return self.load_vk_profile(),
            Action::YouTubeBrowser if !self.accounts.youtube_busy && !self.source.is_demo() => {
                self.accounts.youtube_busy = true;
                self.accounts.youtube_error = None;
                return Task::perform(youtube::browser_login(), |result| {
                    action(Action::YouTubeConnected(result))
                });
            }
            #[cfg(target_os = "macos")]
            Action::YouTubeGuide => {
                if std::process::Command::new(crate::desktop::OPEN_URL)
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
                let feed = &mut self.accounts.library;
                feed.request = None;
                match result {
                    Ok(page) => crate::merge_library_page(&mut feed.listing, page, offset),
                    Err(error) => feed.error = Some(error),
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
            Action::SongLikeLoaded(generation, id, toggled, result)
                if generation == self.accounts.youtube_generation =>
            {
                self.accounts.youtube_like_requests.remove(&id);
                match result {
                    Ok(liked) => {
                        self.accounts.youtube_likes.insert(id, Some(liked));
                        if toggled {
                            self.note(if liked {
                                "Лайк поставлен"
                            } else {
                                "Лайк снят"
                            });
                            if self.catalogue.detail().is_some_and(|detail| {
                                matches!(&detail.target, catalogue::Target::Playlist(playlist)
                                    if playlist.is_youtube() && matches!(playlist.id.as_str(), "LM" | "VLLM"))
                            }) {
                                return self.catalogue_action(catalogue::Action::Tracks(0));
                            }
                        }
                    }
                    Err(error) => {
                        if !self.youtube_session_rejected(&error) && toggled {
                            self.fail(error);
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
            _ => {}
        }
        Task::none()
    }

    pub fn youtube_session_rejected(&mut self, error: &str) -> bool {
        if error != youtube::LOGIN_REQUIRED {
            return false;
        }
        self.accounts.youtube = None;
        self.accounts.clear_youtube_data();
        self.accounts.youtube_error = Some(error.into());
        self.accounts.youtube_restore_failed = false;
        true
    }

    pub fn youtube_like(&mut self, id: String, toggle: bool) -> Task<Message> {
        if toggle && self.accounts.youtube_busy {
            return Task::none();
        }
        let Some(headers) = self.accounts.headers() else {
            return Task::none();
        };
        if !self.accounts.youtube_like_requests.insert(id.clone()) {
            return Task::none();
        }
        self.accounts
            .youtube_likes
            .entry(id.clone())
            .or_insert(None);
        let generation = self.accounts.youtube_generation;
        Task::perform(
            youtube::song_like(headers, id.clone(), toggle),
            move |result| {
                action(Action::SongLikeLoaded(
                    generation,
                    id.clone(),
                    toggle,
                    result,
                ))
            },
        )
    }

    pub fn sync_youtube_like(&mut self) -> Task<Message> {
        let Some(track) = self.player_track().filter(|track| track.is_youtube()) else {
            return Task::none();
        };
        if self.accounts.youtube_likes.contains_key(&track.id) {
            return Task::none();
        }
        self.youtube_like(track.id.clone(), false)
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
            self.playlists_source = crate::Platform::YouTube;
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

    pub fn load_vk_profile(&mut self) -> Task<Message> {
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

    pub fn load_visible_accounts_page(&mut self) -> Task<Message> {
        match self.page {
            Page::Music if self.library_source.is_youtube() => {
                if self.accounts.library.listing.is_none() {
                    return self.accounts_action(Action::Library(0));
                }
            }
            Page::Playlists if self.playlists_source.is_youtube() => {
                if self.accounts.playlists.listing.is_none() {
                    return self.accounts_action(Action::Playlists);
                }
            }
            _ => return self.load_visible_vk_page(),
        }
        Task::none()
    }
}

impl Accounts {
    fn clear_youtube_data(&mut self) {
        self.youtube_generation = self.youtube_generation.wrapping_add(1);
        self.youtube_likes.clear();
        self.youtube_like_requests.clear();
        self.library.cancel();
        self.playlists.cancel();
    }
}

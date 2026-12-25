mod account_actions;
pub mod accounts;
mod artwork;
pub mod catalogue;
mod favorites;
mod library;
mod playback;
pub mod playlists;
mod ratings;
pub mod settings;
mod shortcuts;
#[cfg(test)]
mod tests;
pub mod transition;
mod view_model;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{Subscription, Task, task::Handle};

#[cfg(target_os = "linux")]
use tokio::sync::watch;

use crate::{
    artwork::{Artwork, ArtworkKind},
    audio::Audio,
    desktop,
    library::{Entry, LastPlayback, Library, SavedVolume},
    lyrics,
    model::{
        AppSettings, BrowseSource, CloseBehavior, FavoriteChange, LibraryPage, Page,
        Platform, PlaybackCollection, PlayerScreen, PlaylistPrompt, SearchKind,
        SearchResults, SkipDirection, Track, WaveSource, canonical_track_key,
    },
    queue::Queue,
    search::SearchSections,
    source::{AuthEvent, Session, Source},
    tray,
};

use accounts::{LoginInput, merge_library_page};
use catalogue::Detail;
pub use playback::WaveAction;
use playback::{AdjacentPreparations, Mix, WaveTuning};
pub use shortcuts::Shortcut;
use shortcuts::shortcut_from_event;
use transition::{
    OutgoingPage, PLAYLIST_CARD_ROW_HEIGHT, PageTransition, PlayerTransition, TRACK_ROW_HEIGHT,
    TrackSlide, playlist_grid_columns, track_list_id,
};
pub use view_model::{LibraryView, WaveView};

#[derive(Clone)]
pub enum Message {
    Page(Page),
    OpenLibrary(Platform),
    OpenPlaylists(Platform),
    PlayPlatformLibrary(Platform, Option<usize>),
    Catalogue(catalogue::Action),
    Accounts(accounts::Action),
    Settings(settings::Action),
    Wave(WaveAction),
    SourceChanged(Page, BrowseSource),
    User(String),
    Password(String),
    Connect,
    ConnectQr,
    CancelAuth,
    Disconnect,
    SavedSessionLoaded(Result<Option<Session>, String>),
    SessionSaved(u64, Result<bool, String>),
    SessionForgotten(Result<(), String>),
    Auth(u64, AuthEvent),
    Answer(String),
    SubmitAnswer,
    Query(String),
    ExpandSearch(SearchKind),
    Search,
    CancelSearch,
    SearchResult(u64, usize, SearchKind, Result<SearchResults, String>),
    LoadVkLibrary(u32),
    RefreshFkMusic,
    RefreshFkPlaylists,
    VkLibraryResult(u64, u32, Result<LibraryPage, String>),
    LibraryQuery(String),
    PlayList(Page, Option<usize>),
    Enqueue(Track),
    PlayQueued(usize),
    RemoveQueued(usize),
    PlayerScreen(PlayerScreen),
    BackFromPlayer,
    Shortcut(iced::window::Id, Shortcut),
    LyricsLoaded(u64, Arc<lyrics::Lookup>),
    RetryLyrics,
    ToggleLyricsFollow,
    PauseLyricsFollow,
    SeekLyric(u64),
    OpenGenius,
    GeniusOpened(bool),
    Shuffle,
    Repeat,
    MixResult(u64, Option<Track>, bool, Result<Vec<Track>, String>),
    TrackScroll(Page, f32, f32),
    PlayerQueueScroll(f32, f32),
    ArtworkLoaded(ArtworkKind, String, Option<iced::widget::image::Handle>),
    Previous,
    Next,
    Stop,
    Toggle,
    Seek(f32),
    SeekHover(Option<f32>),
    CommitSeek,
    Volume(f32),
    CommitVolume,
    ToggleMute,
    DismissNotice,
    Tick(Instant),
    SidebarFrame(Instant),
    Close(iced::window::Id),
    Resized(iced::window::Id, iced::Size),
    Activate,
    Tray(tray::Event),
    Media(desktop::media::MediaEvent),
    #[cfg(any(windows, target_os = "macos"))]
    StartTray,
    TrackDetails(u64, Track),
    StreamEnded(u64, Result<(), String>),
    StreamPrepared,
    Favorite(Track),
    FavoriteResult(u64, Track, Result<FavoriteChange, String>),
    ShowDislikes(bool),
    ClearDislikes,
    Dislike(Track),
    DislikeResult(u64, Track, bool, Result<bool, String>),
    Playlist(playlists::Action),
}

#[derive(Default)]
struct VkLibrary {
    listing: Option<LibraryPage>,
    request: Option<Handle>,
    generation: u64,
    error: Option<String>,
}

#[derive(Default)]
struct VkFavorites {
    request: Option<Handle>,
    generation: u64,
    dislike_generation: u64,
    confirmed: HashMap<String, (bool, Option<String>)>,
}

pub struct Notice {
    pub text: String,
    pub error: bool,
    expires: Instant,
}

pub struct App {
    window: Option<iced::window::Id>,
    window_size: iced::Size,
    sidebar_slide: Option<transition::SidebarSlide>,
    tray_available: bool,
    #[cfg(target_os = "linux")]
    tray_playback: Option<watch::Sender<tray::Playback>>,
    #[cfg(target_os = "linux")]
    media_state: Option<watch::Sender<desktop::media::MediaState>>,
    #[cfg(any(windows, target_os = "macos"))]
    native_tray: Option<tray::native::Tray>,
    #[cfg(any(windows, target_os = "macos"))]
    native_media: Option<desktop::media::MediaControls>,
    media_seek_generation: u64,
    source: Source,
    accounts: accounts::Accounts,
    settings: AppSettings,
    settings_ui: settings::SettingsUi,
    wave_source: WaveSource,
    wave_tuning: WaveTuning,
    search_source: BrowseSource,
    library_source: BrowseSource,
    playlists_source: BrowseSource,
    remote_playlist_name: String,
    remote_playlist_track: Option<Track>,
    remote_playlist_busy: bool,
    playlist_prompt: Option<PlaylistPrompt>,
    library: Option<Library>,
    page: Page,
    login: accounts::VkLogin,
    query: String,
    library_query: String,
    search: Option<Handle>,
    search_generation: u64,
    results: SearchSections,
    searched: bool,
    vk_library: VkLibrary,
    catalogue: catalogue::Catalogue,
    vk_favorites: VkFavorites,
    entries: Vec<Entry>,
    ratings: ratings::Ratings,
    dislikes: favorites::Dislikes,
    playlists: Vec<(i64, String)>,
    playlist_name: String,
    queue: Queue,
    player_screen: PlayerScreen,
    player_transition: Option<PlayerTransition>,
    page_transition: Option<PageTransition<Detail>>,
    lyrics: lyrics::State,
    mix: Mix,
    artwork: Artwork,
    track_viewport: (usize, usize),
    player_queue_viewport: (usize, usize),
    track: Option<Track>,
    track_slide: Option<TrackSlide>,
    playback_collection: Option<PlaybackCollection>,
    last_playback: Option<LastPlayback>,
    sleep_timer: Option<(u8, Instant)>,
    checkpoint_at: Instant,
    audio: Option<Audio>,
    stream: playback::StreamSession,
    preparations: AdjacentPreparations,
    wave_signal_recorded: bool,
    seek_preview: Option<f32>,
    seek_hover: Option<f32>,
    levels: SavedVolume,
    saved_volume: SavedVolume,
    notice: Option<Notice>,
}

impl App {
    pub fn boot(
        demo: bool,
        activations: Option<desktop::ActivationReceiver>,
    ) -> (Self, Task<Message>) {
        let mut app = Self::new(demo);
        let initial_icon = app.resolved_icon_variant();
        desktop::apply_runtime_icon(initial_icon);
        let window = app.show_window();
        let restore = if demo {
            app.load_visible_accounts_page()
        } else {
            app.login.restore(app.source.clone())
        };
        let youtube = if demo {
            Task::none()
        } else {
            app.restore_youtube()
        };
        let soundcloud = if demo {
            Task::none()
        } else {
            app.restore_soundcloud()
        };
        let activations = activations.map_or_else(Task::none, |receiver| {
            let events = iced::futures::stream::unfold(receiver, |mut receiver| async move {
                receiver.recv().await.map(|()| ((), receiver))
            });
            Task::run(events, |()| Message::Activate)
        });
        let startup = Task::batch([window, restore, youtube, soundcloud, activations]);
        #[cfg(target_os = "linux")]
        let startup = {
            let (sender, receiver) =
                watch::channel(app.tray_snapshot(app.resolved_icon_variant()));
            app.tray_playback = Some(sender);
            let (media_sender, media_receiver) = watch::channel(app.media_snapshot());
            app.media_state = Some(media_sender);
            Task::batch([
                startup,
                app.sync_launcher_icon(),
                tray::start(receiver).map(Message::Tray),
                desktop::media::start(media_receiver).map(Message::Media),
            ])
        };
        (app, startup)
    }

    pub(crate) fn new(demo: bool) -> Self {
        let library = if demo {
            Library::demo().map_err(|error| error.to_string())
        } else {
            desktop::data_dir()
                .and_then(|path| Library::open(&path).map_err(|error| error.to_string()))
        };
        Self::with_library(demo, library)
    }

    pub(super) fn with_library(demo: bool, library: Result<Library, String>) -> Self {
        let problem = library.as_ref().err().cloned();
        let settings = library
            .as_ref()
            .ok()
            .and_then(|library| library.settings().ok().flatten())
            .unwrap_or_default();
        let last_playback = if settings.restore_last_track {
            library
                .as_ref()
                .ok()
                .and_then(|library| library.last_playback().ok().flatten())
        } else {
            None
        };
        let saved_volume = library
            .as_ref()
            .ok()
            .and_then(|library| library.volume().ok().flatten())
            .unwrap_or_default();
        let (wave_source, search_source, library_source, playlists_source) = if demo {
            (
                WaveSource::Fk,
                BrowseSource::Fk,
                BrowseSource::Fk,
                BrowseSource::Fk,
            )
        } else {
            (
                settings
                    .last_wave_source
                    .unwrap_or_else(|| settings.default_source.into()),
                settings
                    .last_search_source
                    .unwrap_or(settings.default_source),
                settings
                    .last_library_source
                    .unwrap_or(settings.default_source),
                settings
                    .last_playlists_source
                    .unwrap_or(settings.default_source),
            )
        };
        let mut app = Self {
            window: None,
            window_size: iced::Size::new(1100., 730.),
            sidebar_slide: None,
            tray_available: false,
            #[cfg(target_os = "linux")]
            tray_playback: None,
            #[cfg(target_os = "linux")]
            media_state: None,
            #[cfg(any(windows, target_os = "macos"))]
            native_tray: None,
            #[cfg(any(windows, target_os = "macos"))]
            native_media: None,
            media_seek_generation: 0,
            source: if demo { Source::Demo } else { Source::vk() },
            accounts: accounts::Accounts::default(),
            settings,
            settings_ui: settings::SettingsUi::default(),
            wave_source,
            wave_tuning: WaveTuning::default(),
            search_source,
            library_source,
            playlists_source,
            remote_playlist_name: String::new(),
            remote_playlist_track: None,
            remote_playlist_busy: false,
            playlist_prompt: None,
            library: library.ok(),
            page: Page::Home,
            login: Default::default(),
            query: String::new(),
            library_query: String::new(),
            search: None,
            search_generation: 0,
            results: SearchSections::default(),
            searched: false,
            vk_library: VkLibrary::default(),
            catalogue: catalogue::Catalogue::default(),
            vk_favorites: VkFavorites::default(),
            entries: Vec::new(),
            ratings: Default::default(),
            dislikes: Default::default(),
            playlists: Vec::new(),
            playlist_name: String::new(),
            queue: Queue::default(),
            player_screen: PlayerScreen::Library,
            player_transition: None,
            page_transition: None,
            lyrics: lyrics::State::default(),
            mix: Mix::default(),
            artwork: Artwork::default(),
            track_viewport: (0, 0),
            player_queue_viewport: (0, 0),
            track: None,
            track_slide: None,
            playback_collection: None,
            last_playback,
            sleep_timer: None,
            checkpoint_at: Instant::now(),
            audio: None,
            stream: Default::default(),
            preparations: AdjacentPreparations::default(),
            wave_signal_recorded: false,
            seek_preview: None,
            seek_hover: None,
            levels: saved_volume,
            saved_volume,
            notice: None,
        };
        if let Some(problem) = problem {
            eprintln!("Библиотека недоступна: {problem}");
            app.fail("Не удалось открыть библиотеку. Проверь доступ к папке данных приложения и свободное место на диске.");
        }
        app.wave_tuning.ensure_fk();
        app.refresh_library();
        app
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let timer = if self
            .audio
            .as_ref()
            .is_some_and(|audio| !audio.paused() || audio.buffering())
        {
            iced::time::every(Duration::from_millis(100)).map(Message::Tick)
        } else if self.audio.is_some()
            || self.login.active()
            || self.sleep_timer.is_some()
            || self.notice.is_some()
        {
            iced::time::every(Duration::from_secs(1)).map(Message::Tick)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            timer,
            if self.sidebar_slide.is_some() {
                iced::window::frames().map(Message::SidebarFrame)
            } else {
                Subscription::none()
            },
            #[cfg(any(windows, target_os = "macos"))]
            iced::window::open_events().map(|_| Message::StartTray),
            iced::window::close_requests().map(Message::Close),
            iced::window::resize_events().map(|(id, size)| Message::Resized(id, size)),
            iced::event::listen_with(|event, status, id| {
                shortcut_from_event(&event, status).map(|shortcut| Message::Shortcut(id, shortcut))
            }),
        ])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        if matches!(message, Message::SidebarFrame(_)) {
            return self.handle(message);
        }
        let skip_artwork = matches!(
            message,
            Message::Tick(_)
                | Message::Seek(..)
                | Message::SeekHover(..)
                | Message::Volume(..)
                | Message::CommitVolume
                | Message::ToggleMute
                | Message::Close(..)
                | Message::ToggleLyricsFollow
                | Message::PauseLyricsFollow
        );
        let playback = self.stream.generation();
        let task = self.handle(message);
        let task = Task::batch([task, self.sync_lyrics()]);
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.tray_playback {
            let icon = self.resolved_icon_variant();
            tray.send_if_modified(|current| {
                let snapshot = self.tray_snapshot(icon);
                if *current == snapshot {
                    return false;
                }
                *current = snapshot;
                true
            });
        }
        #[cfg(target_os = "linux")]
        if let Some(media) = &self.media_state {
            media.send_if_modified(|current| {
                let snapshot = self.media_snapshot();
                if !current.needs_sync(&snapshot) {
                    return false;
                }
                *current = snapshot;
                true
            });
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            let playback = self.tray_snapshot(self.resolved_icon_variant());
            if let Some(tray) = &mut self.native_tray {
                tray.update(playback);
            }
            if self.native_media.is_some() {
                let snapshot = self.media_snapshot();
                if let Some(media) = &mut self.native_media {
                    media.update(snapshot);
                }
            }
        }
        if self.window.is_none() && self.settings_ui.window.is_none()
            || skip_artwork && playback == self.stream.generation()
        {
            return task;
        }
        Task::batch([task, self.load_artwork()])
    }

    pub(crate) fn handle(&mut self, message: Message) -> Task<Message> {
        self.cancel_stale_removals();
        match message {
            Message::OpenLibrary(platform) => {
                let source: BrowseSource = platform.into();
                self.library_source = source;
                self.record_source_preference(Page::Music, source);
                return self.handle(Message::Page(Page::Music));
            }
            Message::OpenPlaylists(platform) => {
                let source: BrowseSource = platform.into();
                self.playlists_source = source;
                self.record_source_preference(Page::Playlists, source);
                return self.handle(Message::Page(Page::Playlists));
            }
            Message::PlayPlatformLibrary(platform, index) => {
                let tracks = self.platform_music_tracks(platform);
                return self.play_tracks(tracks, index, None);
            }
            Message::Page(page) => {
                self.dislikes.visible = false;
                let prev = self.page;
                self.show_player_screen(PlayerScreen::Library);
                if self.page == Page::Detail {
                    self.catalogue.close_details();
                }
                self.page_transition = if self.player_transition.is_none() {
                    match (prev, page) {
                        (
                            Page::Playlists | Page::Search | Page::Library(None),
                            Page::Library(Some(_)),
                        ) => Some(PageTransition::fade(OutgoingPage::Page(prev))),
                        (Page::Library(Some(id)), Page::Playlists | Page::Library(None)) => {
                            self.exit_local_playlist(id)
                        }
                        (Page::Playlists | Page::Search, Page::Library(None)) => {
                            Some(PageTransition::push(OutgoingPage::Page(prev)))
                        }
                        (Page::Library(None), Page::Playlists) => {
                            Some(PageTransition::pop(OutgoingPage::Page(prev)))
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                self.playlist_prompt = None;
                self.page = page;
                self.library_query.clear();
                self.track_viewport = (0, 0);
                self.refresh_library();
                return self.load_visible_accounts_page();
            }
            Message::Catalogue(action) => {
                if matches!(action, catalogue::Action::Open(_) | catalogue::Action::Back) {
                    self.playlist_prompt = None;
                }
                if self.player_screen != PlayerScreen::Library
                    && matches!(action, catalogue::Action::Open(_))
                {
                    self.show_player_screen(PlayerScreen::Library);
                }
                return self.catalogue_action(action);
            }
            Message::Accounts(action) => return self.accounts_action(action),
            Message::Settings(action) => {
                let reload = matches!(action, settings::Action::SetDefaultSource(_))
                    && !self.source.is_demo();
                let task = self.settings_action(action);
                if reload {
                    return Task::batch([task, self.load_visible_accounts_page()]);
                }
                return task;
            }
            Message::Wave(action) => return self.wave_action(action),
            Message::SourceChanged(page, source) if page == self.page => {
                let current = match page {
                    Page::Search => &mut self.search_source,
                    Page::Music => &mut self.library_source,
                    Page::Playlists => &mut self.playlists_source,
                    _ => return Task::none(),
                };
                if *current == source {
                    return Task::none();
                }
                *current = source;
                self.record_source_preference(page, source);
                self.track_viewport = (0, 0);
                if page == Page::Search {
                    let rerun = self.searched && !self.query.trim().is_empty();
                    self.clear_search();
                    self.results = SearchSections::default();
                    self.searched = false;
                    if rerun {
                        return self.start_search();
                    }
                }
                return Task::batch([
                    self.load_visible_accounts_page(),
                    iced::widget::operation::snap_to(
                        track_list_id(self.page),
                        iced::widget::scrollable::RelativeOffset::START,
                    ),
                ]);
            }
            Message::SourceChanged(..) => {}
            Message::User(value) => self.login.edit(LoginInput::Username(value)),
            Message::Password(value) => self.login.edit(LoginInput::Password(value)),
            Message::Connect => return self.connect(false),
            Message::ConnectQr => return self.connect(true),
            Message::CancelAuth => {
                self.cancel_auth();
            }
            Message::Disconnect if !self.login.busy() => {
                self.cancel_auth();
                if self.search_source.is_vk() {
                    self.clear_search();
                    self.results = SearchSections::default();
                    self.searched = false;
                }
                self.clear_vk_library();
                self.catalogue.clear_vk();
                self.accounts.vk_profile = None;
                self.accounts.vk_error = None;
                self.clear_vk_favorites();
                self.wave_tuning.clear_source(WaveSource::Vk);
                if self.mix.source.is_vk() {
                    self.clear_mix();
                }
                if self
                    .track
                    .as_ref()
                    .is_some_and(|track| track.platform().is_vk())
                {
                    self.preparations.clear();
                    self.stop();
                }
                self.queue.retain(|track| !track.platform().is_vk());
                self.source.disconnect();
                self.note("Выходим из ВК…");
                return self.login.forget(self.source.clone());
            }
            Message::Disconnect => {}
            Message::SessionForgotten(result) => {
                self.login.finish_forgetting(&result);
                match result {
                    Ok(()) => self.note("Сессия ВК завершена"),
                    Err(error) => self.accounts.vk_error = Some(error),
                }
            }
            Message::SavedSessionLoaded(result) => {
                self.login.finish_restore();
                match result {
                    Ok(Some(session)) => {
                        self.source.finish_auth(session);
                        return Task::batch([
                            self.load_visible_accounts_page(),
                            self.load_vk_profile(),
                        ]);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        self.accounts.vk_error = Some(format!("{error}. Можно войти по QR."))
                    }
                }
            }
            Message::SessionSaved(generation, result) if generation == self.login.generation() => {
                match result {
                    Ok(true)
                        if self.notice.as_ref().is_some_and(|n| n.text == "Вход в ВК выполнен") =>
                    {
                        self.note("Вход в ВК сохранён")
                    }
                    Ok(_) => {}
                    Err(error) => self.note(format!("Вход в ВК действует до закрытия. {error}.")),
                }
            }
            Message::SessionSaved(..) => {}
            Message::Auth(generation, event) if generation == self.login.generation() => match event {
                AuthEvent::Qr { url, expires_in } => match iced::widget::qr_code::Data::new(url) {
                    Ok(data) => {
                        self.login.show_qr(data, Instant::now() + Duration::from_secs(expires_in));
                        self.accounts.vk_auth_status = None;
                    }
                    Err(_) => {
                        self.cancel_auth();
                        self.accounts.vk_error = Some("Не удалось показать QR-код ВК".into());
                    }
                },
                AuthEvent::Status(message) => self.accounts.vk_auth_status = Some(message),
                AuthEvent::Challenge(prompt) => {
                    self.login.edit(LoginInput::Challenge(prompt));
                    self.accounts.vk_auth_status = None;
                }
                AuthEvent::Done(result) => {
                    self.accounts.vk_auth_status = None;
                    self.login.finish(result.is_ok());
                    match result {
                        Ok(session) => {
                            self.clear_vk_library();
                            self.catalogue.clear_vk();
                            self.clear_vk_favorites();
                            self.source.finish_auth(session);
                            self.note("Вход в ВК выполнен");
                            let source = self.source.clone();
                            let save = Task::perform(
                                async move { source.save_current_session().await },
                                move |result| Message::SessionSaved(generation, result),
                            );
                            return Task::batch([
                                save,
                                self.load_visible_accounts_page(),
                                self.load_vk_profile(),
                            ]);
                        }
                        Err(error) => self.accounts.vk_error = Some(error),
                    }
                }
            },
            Message::Auth(..) => {}
            Message::Answer(value) => self.login.edit(LoginInput::Answer(value)),
            Message::SubmitAnswer => {
                if self.login.submit_answer() {
                    self.accounts.vk_auth_status = Some("Проверяем код…".into());
                }
            }
            Message::Query(value) => {
                self.query = value;
            }
            Message::ExpandSearch(kind) => self.results.toggle(kind),
            Message::Search => return self.start_search(),
            Message::CancelSearch => {
                self.clear_search();
                self.note("Поиск отменён");
            }
            Message::SearchResult(id, slot, kind, result) if id == self.search_generation => {
                self.results.complete_slot(slot, kind, result, &Platform::ALL);
                if !self.results.pending() {
                    self.search = None;
                }
            }
            Message::SearchResult(..) => {}
            Message::LoadVkLibrary(offset) => {
                if offset == 0 && self.vk_favorites.request.is_none() {
                    self.vk_favorites.confirmed.clear();
                }
                return self.load_vk_library(offset);
            }
            Message::RefreshFkMusic => return self.refresh_fk_music(),
            Message::RefreshFkPlaylists => return self.refresh_fk_playlists(),
            Message::VkLibraryResult(id, offset, result) if id == self.vk_library.generation => {
                self.vk_library.request = None;
                match result {
                    Ok(mut page) if self.source.has_vk_library() => {
                        page.tracks.retain(|track| {
                            !self.is_suppressed_track(track) && !self.is_vk_confirmed_unliked(track)
                        });
                        self.import_remote_favorites(&page.tracks);
                        merge_library_page(&mut self.vk_library.listing, page, offset);
                    }
                    Ok(_) => self.clear_vk_library(),
                    Err(error) if !self.source.has_vk_library() => {
                        self.clear_vk_library();
                        self.fail(error);
                    }
                    Err(error) => self.vk_library.error = Some(error),
                }
            }
            Message::VkLibraryResult(..) => {}
            Message::LibraryQuery(value) => {
                self.library_query = value;
                self.track_viewport.0 = 0;
                return iced::widget::operation::snap_to(
                    track_list_id(self.page),
                    iced::widget::scrollable::RelativeOffset::START,
                );
            }
            Message::PlayList(page, index) if page == self.page => {
                if page == Page::Detail {
                    return self.play_catalogue_list(index);
                }
                return self.play_page(index);
            }
            Message::PlayList(..) => {}
            Message::Enqueue(track) => {
                self.queue.enqueue(track, self.page_collection());
                self.note("Добавлено в очередь");
            }
            Message::PlayQueued(index) => {
                if self
                    .queue
                    .tracks()
                    .nth(index)
                    .is_some_and(|track| !self.can_play(track))
                {
                    self.fail("Подключи ВК в настройках, чтобы слушать этот трек");
                    return Task::none();
                }
                self.record_track_signal(false);
                if let Some(track) = self.queue.play(index) {
                    self.mix.waiting = false;
                    return self.play_and_refill(track, Some(SkipDirection::Forward));
                }
            }
            Message::RemoveQueued(index) => self.queue.remove(index),
            Message::PlayerScreen(screen) => self.show_player_screen(screen),
            Message::Shortcut(id, shortcut)
                if self.window == Some(id)
                    || (shortcut.is_media_key() && self.settings_ui.window == Some(id)) =>
            {
                return self.handle_shortcut(shortcut);
            }
            Message::Shortcut(..) => {}
            Message::BackFromPlayer => {
                let screen = match self.player_screen {
                    PlayerScreen::Queue { from_track: true }
                    | PlayerScreen::Lyrics { from_track: true } => PlayerScreen::Track,
                    _ => PlayerScreen::Library,
                };
                self.show_player_screen(screen);
            }
            Message::LyricsLoaded(generation, result) => self.lyrics.complete(generation, result),
            Message::RetryLyrics => {
                if let Some(track) = self.player_track().cloned() {
                    return self
                        .lyrics
                        .refresh(&self.source, track)
                        .map(|(generation, result)| Message::LyricsLoaded(generation, result));
                }
            }
            Message::ToggleLyricsFollow => self.lyrics.toggle_follow(),
            Message::PauseLyricsFollow => self.lyrics.pause_follow(),
            Message::SeekLyric(ms) => {
                if let Some(track) = self.player_track() {
                    self.seek_preview = Some((ms as f32 / 1000.).min(track.seconds as f32));
                    return self.handle(Message::CommitSeek);
                }
            }
            Message::OpenGenius => {
                if let Some(track) = self.player_track() {
                    let url = self.lyrics.genius_url(track);
                    return Task::perform(
                        async move {
                            tokio::process::Command::new(desktop::OPEN_URL)
                                .arg(url.as_str())
                                .stdin(std::process::Stdio::null())
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .status()
                                .await
                                .is_ok_and(|status| status.success())
                        },
                        Message::GeniusOpened,
                    );
                }
            }
            Message::GeniusOpened(false) => self.fail("Не удалось открыть Genius в браузере"),
            Message::GeniusOpened(true) => {}
            Message::Shuffle => self.queue.toggle_shuffle(),
            Message::Repeat => self.queue.change_repeat(crate::queue::RepeatChange::Cycle),
            Message::MixResult(generation, seed, start, result)
                if generation == self.mix.generation =>
            {
                return self.finish_mix(seed, start, result);
            }
            Message::MixResult(..) => {}
            Message::TrackScroll(page, offset, height) if page == self.page => {
                if page == Page::Playlists {
                    let cols = playlist_grid_columns(self.page_size().width);
                    let first_row = (offset / PLAYLIST_CARD_ROW_HEIGHT) as usize;
                    let visible_rows = (height / PLAYLIST_CARD_ROW_HEIGHT).ceil() as usize + 1;
                    self.track_viewport = (first_row * cols, visible_rows * cols);
                } else {
                    self.track_viewport = (
                        (offset / TRACK_ROW_HEIGHT) as usize,
                        (height / TRACK_ROW_HEIGHT).ceil() as usize,
                    );
                }
            }
            Message::TrackScroll(..) => {}
            Message::PlayerQueueScroll(offset, height) => {
                self.player_queue_viewport = (
                    (offset / TRACK_ROW_HEIGHT) as usize,
                    (height / TRACK_ROW_HEIGHT).ceil() as usize,
                );
            }
            Message::ArtworkLoaded(kind, url, image) => self.artwork.complete(kind, url, image),
            Message::Previous => return self.previous(),
            Message::Next => {
                self.catalogue.cancel_play();
                return self.next(false);
            }
            Message::Stop => {
                self.catalogue.cancel_play();
                self.clear_mix();
                self.preparations.clear();
                self.stop();
                self.queue.discard_current();
                self.note("Воспроизведение остановлено");
            }
            Message::Toggle => {
                if let Some(audio) = &self.audio {
                    audio.toggle();
                    self.checkpoint_playback(true);
                } else if let Some(saved) = self.last_playback.clone() {
                    if !self.can_play(&saved.track) {
                        return self.accounts_action(accounts::Action::Open);
                    }
                    self.queue
                        .start(vec![saved.track.clone()], 0, saved.collection);
                    self.clear_mix();
                    return self.play(saved.track, saved.position, false, None);
                }
            }
            Message::Volume(volume) => self.set_volume(volume),
            Message::CommitVolume => self.persist_volume(),
            Message::ToggleMute => {
                let volume = if self.levels.volume == 0. {
                    self.levels.last_audible
                } else {
                    0.
                };
                self.set_volume(volume);
                self.persist_volume();
            }
            Message::Seek(position) => self.seek_preview = Some(position),
            Message::SeekHover(position) => self.seek_hover = position,
            Message::CommitSeek => return self.commit_seek(),
            Message::Close(id) if self.settings_ui.window == Some(id) => {
                self.settings_ui.window = None;
                self.cancel_auth();
                self.login.edit(LoginInput::Password(String::new()));
                return if self.window.is_some() || self.tray_available {
                    iced::window::close(id)
                } else {
                    iced::exit()
                };
            }
            Message::Close(id) if self.window == Some(id) => {
                self.checkpoint_playback(true);
                self.persist_volume();
                self.window = None;
                self.player_transition = None;
                let keep_in_tray = self.tray_available
                    && self.settings.close_behavior == CloseBehavior::MinimizeToTray;
                return if keep_in_tray {
                    iced::window::close(id)
                } else {
                    iced::exit()
                };
            }
            Message::Resized(id, size) if self.window == Some(id) => {
                self.window_size = size;
            }
            Message::Close(_) | Message::Resized(..) => {}
            Message::Activate => return self.show_window(),
            #[cfg(any(windows, target_os = "macos"))]
            Message::StartTray => {
                let mut tasks = Vec::new();
                if self.native_tray.is_none()
                    && let Some((tray, events)) =
                        tray::native::Tray::start(self.resolved_icon_variant())
                {
                    self.native_tray = Some(tray);
                    tasks.push(events.map(Message::Tray));
                }
                if self.native_media.is_none() {
                    let (media, events) =
                        desktop::media::MediaControls::start(self.media_snapshot());
                    self.native_media = Some(media);
                    tasks.push(events.map(Message::Media));
                }
                return Task::batch(tasks);
            }
            Message::Media(event) => return self.handle_media(event),
            Message::Tray(event) => match event {
                tray::Event::Availability(available) => {
                    self.tray_available = available;
                    if !available && self.window.is_none() {
                        return self.show_window();
                    }
                }
                tray::Event::Show => return self.show_window(),
                tray::Event::Toggle => return self.handle(Message::Toggle),
                tray::Event::Previous => return self.handle(Message::Previous),
                tray::Event::Next => return self.handle(Message::Next),
                tray::Event::Quit => {
                    self.checkpoint_playback(true);
                    self.persist_volume();
                    return iced::exit();
                }
            },
            Message::SidebarFrame(now) => {
                self.advance_sidebar(now);
                if self.sidebar_slide.is_none() {
                    return self.load_artwork();
                }
            }
            Message::DismissNotice => self.notice = None,
            Message::Tick(now) => {
                if self.notice.as_ref().is_some_and(|n| now >= n.expires) {
                    self.notice = None;
                }
                self.checkpoint_playback(false);
                if self.login.expired(now) {
                    self.cancel_auth();
                    self.fail("QR-код истёк. Нажми «Войти по QR», чтобы получить новый.");
                }
                if self.sleep_timer.is_some_and(|(_, deadline)| now >= deadline) {
                    self.sleep_timer = None;
                    return self.handle(Message::Stop);
                }
                return self.poll_playback();
            }
            Message::StreamPrepared => {}
            Message::TrackDetails(id, details) if id == self.stream.generation() => {
                if let Some(track) = &mut self.track {
                    track.enrich(&details);
                }
                if let Some(library) = &self.library
                    && library.enrich(&details).is_ok_and(|rows| rows > 0)
                {
                    self.refresh_library();
                }
                self.results.tracks.enrich_items(|track| {
                    if track.same(&details) {
                        track.enrich(&details);
                    }
                });
                for track in self
                    .vk_library
                    .listing
                    .iter_mut()
                    .flat_map(|page| &mut page.tracks)
                    .filter(|track| track.same(&details))
                {
                    track.enrich(&details);
                }
                self.catalogue.update_track(&details);
            }
            Message::TrackDetails(..) => {}
            Message::StreamEnded(id, result) => return self.stream_ended(id, result),
            Message::Favorite(track) => return self.toggle_favorite(track),
            Message::FavoriteResult(generation, track, result)
                if generation == self.vk_favorites.generation =>
            {
                return self.finish_favorite(track, result);
            }
            Message::FavoriteResult(..) => {}
            Message::ShowDislikes(show) => {
                self.dislikes.visible = show;
                self.track_viewport = (0, 0);
                return iced::widget::operation::snap_to(
                    track_list_id(Page::Music),
                    iced::widget::scrollable::RelativeOffset::START,
                );
            }
            Message::ClearDislikes => return self.remove_dislikes(None),
            Message::Dislike(track) => return self.toggle_dislike(track),
            Message::DislikeResult(generation, track, disliked, result)
                if generation == self.vk_favorites.dislike_generation =>
            {
                return self.finish_vk_dislike(track, disliked, result);
            }
            Message::DislikeResult(..) => {}
            Message::Playlist(action) => return self.playlist_action(action),
        }
        Task::none()
    }

    fn show_window(&mut self) -> Task<Message> {
        if let Some(id) = self.window {
            return Task::batch([
                iced::window::minimize(id, false),
                iced::window::gain_focus(id),
            ]);
        }
        let (id, task) = iced::window::open(iced::window::Settings {
            size: self.window_size,
            min_size: Some(iced::Size::new(870., 460.)),
            position: iced::window::Position::Centered,
            icon: desktop::window_icon(self.resolved_icon_variant()),
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: desktop::APP_ID.into(),
                ..Default::default()
            },
            exit_on_close_request: false,
            ..Default::default()
        });
        self.window = Some(id);
        task.discard()
    }

    pub(super) fn persist_settings(&self) {
        if let Some(library) = &self.library {
            let _ = library.save_settings(&self.settings);
        }
    }

    pub(super) fn youtube_headers(&self) -> Option<serde_json::Value> {
        self.accounts.headers()
    }

    pub(super) fn soundcloud_user_id(&self) -> Option<String> {
        self.accounts.soundcloud_user_id()
    }

    pub(super) fn known_library_keys(&self) -> HashSet<String> {
        let mut keys = HashSet::new();
        for track in self
            .entries
            .iter()
            .map(|entry| &entry.track)
            .chain(self.ratings.rows().favorites)
            .chain(
                self.vk_library
                    .listing
                    .iter()
                    .flat_map(|page| &page.tracks),
            )
            .chain(self.accounts.library.tracks())
            .chain(self.accounts.soundcloud_library.tracks())
        {
            keys.insert(track.vk_key());
            let canonical = canonical_track_key(track);
            if !canonical.is_empty() {
                keys.insert(canonical);
            }
        }
        keys
    }

    fn page_collection(&self) -> Option<PlaybackCollection> {
        match self.page {
            Page::Detail => match &self.catalogue.detail()?.target {
                catalogue::Target::Playlist(playlist) => {
                    Some(PlaybackCollection::Online(Box::new(playlist.clone())))
                }
                _ => None,
            },
            Page::Library(Some(id)) => Some(PlaybackCollection::Local(id)),
            _ => None,
        }
    }

    pub(super) fn play_page(&mut self, index: Option<usize>) -> Task<Message> {
        let tracks: Vec<_> = if self.page == Page::Music && !self.dislikes.visible {
            self.music_tracks_for(self.library_source)
        } else {
            self.page_tracks().cloned().collect()
        };
        self.play_tracks(tracks, index, self.page_collection())
    }

    pub(super) fn page_tracks(&self) -> impl Iterator<Item = &Track> + '_ {
        let visible: Box<dyn Iterator<Item = &Track>> = match self.page {
            Page::Search => Box::new(self.results.tracks.visible(usize::MAX).iter()),
            Page::Music if self.dislikes.visible => {
                Box::new(self.ratings.rows().dislikes.iter().map(|entry| &entry.track))
            }
            Page::Home | Page::Music | Page::Playlists => Box::new(std::iter::empty()),
            Page::Detail => Box::new(
                self.catalogue
                    .detail()
                    .into_iter()
                    .flat_map(|detail| detail.tracks()),
            ),
            Page::Library(_) => Box::new(self.filtered_entries().map(|entry| &entry.track)),
        };
        visible
    }

    pub(super) fn note(&mut self, value: impl Into<String>) {
        self.notify(value.into(), false);
    }

    pub(super) fn fail(&mut self, value: impl Into<String>) {
        self.notify(value.into(), true);
    }

    fn notify(&mut self, text: String, error: bool) {
        self.notice = (!text.is_empty()).then(|| Notice {
            text,
            error,
            expires: Instant::now() + Duration::from_secs(if error { 7 } else { 3 }),
        });
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.persist_volume();
    }
}

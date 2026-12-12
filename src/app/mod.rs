pub mod accounts;
mod artwork;
pub mod catalogue;
mod library;
mod playback;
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
use tokio::sync::mpsc;

#[cfg(target_os = "linux")]
use tokio::sync::watch;

use crate::{
    artwork::{Artwork, ArtworkKind},
    audio::Audio,
    desktop,
    library::{Entry, FAVORITES, LastPlayback, Library, SavedVolume},
    lyrics,
    model::{
        AppSettings, BrowseSource, CloseBehavior, DislikedTrack, FavoriteChange, LibraryPage, Page,
        Platform, PlaybackCollection, PlayerScreen, PlaylistChange, PlaylistPrompt, SearchKind,
        SearchResults, SkipDirection, Track, VkPlaylist, WaveSource, canonical_track_key,
        normalize_artist, tracks_equivalent,
    },
    queue::Queue,
    search::SearchSections,
    source::{AuthEvent, Session, Source},
    tray, youtube,
};

use accounts::merge_library_page;
use catalogue::Detail;
pub use playback::WaveAction;
use playback::{AdjacentPreparations, Mix, WaveTuning};
pub use shortcuts::Shortcut;
pub use view_model::WaveView;
use shortcuts::shortcut_from_event;
use transition::{
    OutgoingPage, PLAYLIST_CARD_ROW_HEIGHT, PageTransition, PlayerTransition, TRACK_ROW_HEIGHT,
    TrackSlide, playlist_grid_columns, track_list_id,
};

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
    Tick,
    Close(iced::window::Id),
    Resized(iced::window::Id, iced::Size),
    Activate,
    Tray(tray::Event),
    Media(desktop::media::MediaEvent),
    #[cfg(target_os = "macos")]
    StartTray,
    TrackDetails(u64, Track),
    StreamEnded(u64, Result<(), String>),
    StreamPrepared,
    Favorite(Track),
    FavoriteResult(u64, Track, Result<FavoriteChange, String>),
    Dislike(Track),
    DislikeResult(u64, Track, bool, Result<bool, String>),
    PlaylistName(String),
    CreatePlaylist,
    RemotePlaylistName(String),
    CreateRemotePlaylist,
    ChooseRemotePlaylist(Track),
    CancelRemotePlaylist,
    AddRemotePlaylist(VkPlaylist),
    RemotePlaylistChanged(Platform, u64, PlaylistChange, Result<(), String>),
    StartRenameLocalPlaylist(i64),
    StartDeleteLocalPlaylist(i64),
    StartRenameRemotePlaylist(VkPlaylist),
    StartDeleteRemotePlaylist(VkPlaylist),
    PlaylistPromptInput(String),
    ConfirmPlaylistPrompt,
    CancelPlaylistPrompt,
    RemoveRemoteTrack(VkPlaylist, Track),
    AddCurrent(i64),
    AddToLocalPlaylist(i64),
    RemoveFrom(i64, i64),
}

struct AuthJob {
    handle: Handle,
    answers: mpsc::Sender<String>,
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

pub struct App {
    window: Option<iced::window::Id>,
    window_size: iced::Size,
    tray_available: bool,
    #[cfg(target_os = "linux")]
    tray_playback: Option<watch::Sender<tray::Playback>>,
    #[cfg(target_os = "linux")]
    media_state: Option<watch::Sender<desktop::media::MediaState>>,
    #[cfg(target_os = "macos")]
    macos_tray: Option<tray::macos::Tray>,
    #[cfg(target_os = "macos")]
    macos_media: Option<desktop::media::macos::MediaControls>,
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
    username: String,
    password: String,
    auth: Option<AuthJob>,
    auth_generation: u64,
    restoring_session: bool,
    forgetting_session: bool,
    forget_failed: bool,
    challenge: Option<String>,
    qr_code: Option<iced::widget::qr_code::Data>,
    qr_expires: Option<Instant>,
    answer: String,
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
    favorite_entries: Vec<Track>,
    local_favorites: HashSet<String>,
    suppressed_likes: HashSet<String>,
    disliked_entries: Vec<DislikedTrack>,
    disliked_keys: HashSet<String>,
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
    checkpoint_at: Instant,
    audio: Option<Audio>,
    stream_task: Option<Handle>,
    preparations: AdjacentPreparations,
    wave_signal_recorded: bool,
    playback_generation: u64,
    seek_preview: Option<f32>,
    seek_hover: Option<f32>,
    volume: f32,
    last_audible_volume: f32,
    saved_volume: SavedVolume,
    status: String,
    error: bool,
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
            app.restoring_session = true;
            let source = app.source.clone();
            Task::perform(
                async move { source.restore_saved_session().await },
                Message::SavedSessionLoaded,
            )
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
            tray_available: false,
            #[cfg(target_os = "linux")]
            tray_playback: None,
            #[cfg(target_os = "linux")]
            media_state: None,
            #[cfg(target_os = "macos")]
            macos_tray: None,
            #[cfg(target_os = "macos")]
            macos_media: None,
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
            username: String::new(),
            password: String::new(),
            auth: None,
            auth_generation: 0,
            restoring_session: false,
            forgetting_session: false,
            forget_failed: false,
            challenge: None,
            qr_code: None,
            qr_expires: None,
            answer: String::new(),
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
            favorite_entries: Vec::new(),
            local_favorites: HashSet::new(),
            suppressed_likes: HashSet::new(),
            disliked_entries: Vec::new(),
            disliked_keys: HashSet::new(),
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
            checkpoint_at: Instant::now(),
            audio: None,
            stream_task: None,
            preparations: AdjacentPreparations::default(),
            wave_signal_recorded: false,
            playback_generation: 0,
            seek_preview: None,
            seek_hover: None,
            volume: saved_volume.volume,
            last_audible_volume: saved_volume.last_audible,
            saved_volume,
            status: String::new(),
            error: false,
        };
        if let Some(problem) = problem {
            app.fail(format!("Библиотека недоступна: {problem}"));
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
            iced::time::every(Duration::from_millis(100)).map(|_| Message::Tick)
        } else if self.audio.is_some() || self.auth.is_some() {
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            timer,
            #[cfg(target_os = "macos")]
            iced::window::open_events().map(|_| Message::StartTray),
            iced::window::close_requests().map(Message::Close),
            iced::window::resize_events().map(|(id, size)| Message::Resized(id, size)),
            iced::event::listen_with(|event, status, id| {
                shortcut_from_event(&event, status).map(|shortcut| Message::Shortcut(id, shortcut))
            }),
        ])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let skip_artwork = matches!(
            message,
            Message::Tick
                | Message::Seek(..)
                | Message::SeekHover(..)
                | Message::Volume(..)
                | Message::CommitVolume
                | Message::ToggleMute
                | Message::Close(..)
                | Message::ToggleLyricsFollow
                | Message::PauseLyricsFollow
        );
        let playback = self.playback_generation;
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
        #[cfg(target_os = "macos")]
        {
            let playback = self.tray_snapshot(self.resolved_icon_variant());
            if let Some(tray) = &mut self.macos_tray {
                tray.update(playback);
            }
            if self.macos_media.is_some() {
                let snapshot = self.media_snapshot();
                if let Some(media) = &mut self.macos_media {
                    media.update(snapshot);
                }
            }
        }
        if self.window.is_none() && self.settings_ui.window.is_none()
            || skip_artwork && playback == self.playback_generation
        {
            return task;
        }
        Task::batch([task, self.load_artwork()])
    }

    pub(crate) fn handle(&mut self, message: Message) -> Task<Message> {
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
                let prev = self.page;
                self.show_player_screen(PlayerScreen::Library);
                self.playlist_prompt = None;
                if self.page == Page::Detail {
                    self.catalogue.close_details();
                }
                self.page_transition = if self.player_transition.is_none() {
                    match (prev, page) {
                        (Page::Playlists, Page::Library(_))
                        | (Page::Search, Page::Library(_))
                        | (Page::Library(None), Page::Library(Some(_))) => {
                            Some(PageTransition::push(OutgoingPage::Page(prev)))
                        }
                        (Page::Library(Some(_)), Page::Library(None))
                        | (Page::Library(_), Page::Playlists) => {
                            Some(PageTransition::pop(OutgoingPage::Page(prev)))
                        }
                        _ => None,
                    }
                } else {
                    None
                };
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
                if let settings::Action::RemoveDislikedTrack(key) = action {
                    return self.remove_disliked_by_key(&key);
                }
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
            Message::User(value) => self.username = value,
            Message::Password(value) => self.password = value,
            Message::Connect => return self.connect(false),
            Message::ConnectQr => return self.connect(true),
            Message::CancelAuth => {
                self.cancel_auth();
                self.note("Вход отменён");
            }
            Message::Disconnect if !self.forgetting_session && !self.restoring_session => {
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
                self.forgetting_session = true;
                self.note("Выходим из ВК…");
                let source = self.source.clone();
                return Task::perform(
                    async move { source.forget_saved_session().await },
                    Message::SessionForgotten,
                );
            }
            Message::Disconnect => {}
            Message::SessionForgotten(result) => {
                self.forgetting_session = false;
                self.forget_failed = result.is_err();
                match result {
                    Ok(()) => self.note("Сессия ВК завершена"),
                    Err(error) => self.fail(error),
                }
            }
            Message::SavedSessionLoaded(result) => {
                self.restoring_session = false;
                match result {
                    Ok(Some(session)) => {
                        self.source.finish_auth(session);
                        self.note("Сохранённый вход в ВК восстановлен");
                        return Task::batch([
                            self.load_visible_accounts_page(),
                            self.load_vk_profile(),
                        ]);
                    }
                    Ok(None) => {}
                    Err(error) => self.note(format!("{error}. Можно войти по QR.")),
                }
            }
            Message::SessionSaved(generation, result) if generation == self.auth_generation => {
                match result {
                    Ok(true) if self.status == "Вход в ВК выполнен" => {
                        self.note("Вход в ВК сохранён")
                    }
                    Ok(_) => {}
                    Err(error) => self.note(format!("Вход в ВК действует до закрытия. {error}.")),
                }
            }
            Message::SessionSaved(..) => {}
            Message::Auth(generation, event) if generation == self.auth_generation => match event {
                AuthEvent::Qr { url, expires_in } => match iced::widget::qr_code::Data::new(url) {
                    Ok(data) => {
                        self.qr_code = Some(data);
                        self.qr_expires =
                            Some(Instant::now() + Duration::from_secs(expires_in));
                        self.note("Открой сканер QR в приложении ВК на телефоне");
                    }
                    Err(_) => {
                        self.cancel_auth();
                        self.fail("Не удалось показать QR-код ВК");
                    }
                },
                AuthEvent::Status(message) => self.note(message),
                AuthEvent::Challenge(prompt) => {
                    self.challenge = Some(prompt);
                    self.note("");
                }
                AuthEvent::Done(result) => {
                    self.auth = None;
                    self.qr_code = None;
                    self.qr_expires = None;
                    self.challenge = None;
                    self.answer.clear();
                    match result {
                        Ok(session) => {
                            self.clear_vk_library();
                            self.catalogue.clear_vk();
                            self.clear_vk_favorites();
                            self.source.finish_auth(session);
                            self.forget_failed = false;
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
                        Err(error) => self.fail(error),
                    }
                }
            },
            Message::Auth(..) => {}
            Message::Answer(value) => self.answer = value,
            Message::SubmitAnswer => {
                if self.challenge.is_some()
                    && !self.answer.trim().is_empty()
                    && let Some(auth) = &self.auth
                {
                    let answer = std::mem::take(&mut self.answer);
                    if auth.answers.try_send(answer).is_ok() {
                        self.challenge = None;
                        self.note("Проверка кода…");
                    }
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
            Message::Repeat => self.queue.cycle_repeat(),
            Message::MixResult(generation, seed, start, result)
                if generation == self.mix.generation =>
            {
                return self.finish_mix(seed, start, result);
            }
            Message::MixResult(..) => {}
            Message::TrackScroll(page, offset, height) if page == self.page => {
                if page == Page::Playlists {
                    let cols = playlist_grid_columns(self.window_size.width);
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
                let volume = if self.volume == 0. {
                    self.last_audible_volume
                } else {
                    0.
                };
                self.set_volume(volume);
                self.persist_volume();
            }
            Message::Seek(position) => self.seek_preview = Some(position),
            Message::SeekHover(position) => self.seek_hover = position,
            Message::CommitSeek => {
                if let Some(position) = self.seek_preview.take() {
                    let position = Duration::from_secs_f32(position);
                    if let (Some(track), Some(audio)) = (self.track.clone(), &self.audio) {
                        let paused = audio.paused();
                        let hover = self.seek_hover;
                        self.media_seek_generation = self.media_seek_generation.wrapping_add(1);
                        let task = self.play(track, position, paused, None);
                        self.seek_hover = hover;
                        return task;
                    }
                    if let Some(saved) = self.last_playback.as_ref() {
                        let duration = Duration::from_secs(saved.track.seconds.into());
                        self.media_seek_generation = self.media_seek_generation.wrapping_add(1);
                        self.save_playback(LastPlayback::new(
                            saved.track.clone(),
                            position.min(duration.saturating_sub(Duration::from_millis(100))),
                            saved.collection.clone(),
                        ));
                    }
                }
            }
            Message::Close(id) if self.settings_ui.window == Some(id) => {
                self.settings_ui.window = None;
                self.cancel_auth();
                self.password.clear();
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
                self.player_screen = PlayerScreen::Library;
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
            #[cfg(target_os = "macos")]
            Message::StartTray => {
                let mut tasks = Vec::new();
                if self.macos_tray.is_none()
                    && let Some((tray, events)) =
                        tray::macos::Tray::start(self.resolved_icon_variant())
                {
                    self.macos_tray = Some(tray);
                    tasks.push(events.map(Message::Tray));
                }
                if self.macos_media.is_none() {
                    let (media, events) =
                        desktop::media::macos::MediaControls::start(self.media_snapshot());
                    self.macos_media = Some(media);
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
            Message::Tick => {
                self.checkpoint_playback(false);
                if self
                    .qr_expires
                    .is_some_and(|deadline| Instant::now() >= deadline)
                {
                    self.cancel_auth();
                    self.fail("QR-код истёк. Нажми «Войти по QR», чтобы получить новый.");
                }
                if self.stream_task.is_none() && self.audio.as_ref().is_some_and(Audio::finished) {
                    return self.next(true);
                }
                return self.prepare_adjacent_streams();
            }
            Message::StreamPrepared => {}
            Message::TrackDetails(id, details) if id == self.playback_generation => {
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
            Message::StreamEnded(id, result) if id == self.playback_generation => {
                self.stream_task = None;
                if let Err(error) = result {
                    let failed = self.track.as_ref().map(|track| track.title.clone());
                    self.stop();
                    self.queue.discard_current();
                    if let Some(track) = self.advance_playable(false) {
                        let task =
                            self.play(track, Duration::ZERO, false, Some(SkipDirection::Forward));
                        if let Some(failed) = failed {
                            self.fail(format!("{failed} пропущен. {error}"));
                        }
                        return task;
                    }
                    self.clear_mix();
                    self.fail(error);
                }
            }
            Message::StreamEnded(..) => {}
            Message::Favorite(track) => return self.toggle_favorite(track),
            Message::FavoriteResult(generation, track, result)
                if generation == self.vk_favorites.generation =>
            {
                return self.finish_favorite(track, result);
            }
            Message::FavoriteResult(..) => {}
            Message::Dislike(track) => return self.toggle_dislike(track),
            Message::DislikeResult(generation, track, disliked, result)
                if generation == self.vk_favorites.dislike_generation =>
            {
                return self.finish_vk_dislike(track, disliked, result);
            }
            Message::DislikeResult(..) => {}
            Message::PlaylistName(name) => self.playlist_name = name,
            Message::CreatePlaylist => {
                let name = self.playlist_name.trim();
                if !name.is_empty()
                    && let Some(library) = &self.library
                {
                    match library.create_playlist(name) {
                        Ok(id) => {
                            let prev = self.page;
                            self.playlist_name.clear();
                            if matches!(prev, Page::Library(None) | Page::Playlists) {
                                self.page_transition =
                                    Some(PageTransition::push(OutgoingPage::Page(prev)));
                            }
                            self.playlists_source = BrowseSource::Fk;
                            self.page = Page::Library(Some(id));
                            self.library_query.clear();
                            self.track_viewport = (0, 0);
                            self.refresh_library();
                        }
                        Err(error) => self.fail(format!("Не удалось создать плейлист: {error}")),
                    }
                }
            }
            Message::RemotePlaylistName(name) => self.remote_playlist_name = name,
            Message::CreateRemotePlaylist => {
                let name = self.remote_playlist_name.trim();
                if let Some(platform) = self.playlists_source.platform()
                    && !name.is_empty()
                    && name.chars().count() <= 150
                {
                    return self.change_remote_playlist(
                        platform,
                        PlaylistChange::Create(name.into()),
                    );
                }
            }
            Message::ChooseRemotePlaylist(track) if !self.remote_playlist_busy => {
                let platform = track.platform();
                self.remote_playlist_track = Some(track);
                self.show_player_screen(PlayerScreen::Library);
                if !self.playlists_source.is_fk() {
                    self.playlists_source = platform.into();
                }
                return self.handle(Message::Page(Page::Playlists));
            }
            Message::ChooseRemotePlaylist(_) => {}
            Message::CancelRemotePlaylist if !self.remote_playlist_busy => {
                self.remote_playlist_track = None;
            }
            Message::CancelRemotePlaylist => {}
            Message::AddRemotePlaylist(playlist) => {
                if let Some(track) = self.remote_playlist_track.clone()
                    && self.can_add_to_remote_playlist(&playlist, &track)
                {
                    let platform = playlist.platform();
                    let (playlist_id, track_id) = match platform {
                        Platform::YouTube | Platform::SoundCloud => (playlist.id, track.id),
                        Platform::Vk => (
                            format!("{}_{}", playlist.owner, playlist.id),
                            track.vk_key(),
                        ),
                    };
                    return self.change_remote_playlist(
                        platform,
                        PlaylistChange::Add {
                            playlist_id,
                            track_id,
                        },
                    );
                }
            }
            Message::StartRenameLocalPlaylist(id) if id != FAVORITES => {
                if let Some((_, current)) = self.playlists.iter().find(|(key, _)| *key == id) {
                    self.playlist_prompt = Some(PlaylistPrompt::RenameLocal {
                        id,
                        name: current.clone(),
                    });
                }
            }
            Message::StartRenameLocalPlaylist(_) => {}
            Message::StartDeleteLocalPlaylist(id) if id != FAVORITES => {
                self.playlist_prompt = Some(PlaylistPrompt::DeleteLocal { id });
            }
            Message::StartDeleteLocalPlaylist(_) => {}
            Message::StartRenameRemotePlaylist(playlist) if !self.remote_playlist_busy => {
                if self.can_edit_remote_playlist(&playlist) {
                    let name = playlist.title.clone();
                    self.playlist_prompt = Some(PlaylistPrompt::RenameRemote { playlist, name });
                }
            }
            Message::StartRenameRemotePlaylist(_) => {}
            Message::StartDeleteRemotePlaylist(playlist) if !self.remote_playlist_busy => {
                if self.can_edit_remote_playlist(&playlist) {
                    self.playlist_prompt = Some(PlaylistPrompt::DeleteRemote { playlist });
                }
            }
            Message::StartDeleteRemotePlaylist(_) => {}
            Message::PlaylistPromptInput(value) => match &mut self.playlist_prompt {
                Some(PlaylistPrompt::RenameLocal { name, .. })
                | Some(PlaylistPrompt::RenameRemote { name, .. }) => *name = value,
                _ => {}
            },
            Message::CancelPlaylistPrompt if !self.remote_playlist_busy => {
                self.playlist_prompt = None;
            }
            Message::CancelPlaylistPrompt => {}
            Message::ConfirmPlaylistPrompt => match self.playlist_prompt.clone() {
                Some(PlaylistPrompt::RenameLocal { id, name }) => {
                    let name = name.trim();
                    if !name.is_empty()
                        && let Some(library) = &self.library
                    {
                        match library.rename_playlist(id, name) {
                            Ok(_) => {
                                self.playlist_prompt = None;
                                self.refresh_library();
                                self.note("Плейлист переименован");
                            }
                            Err(error) => {
                                self.fail(format!("Не удалось переименовать плейлист: {error}"))
                            }
                        }
                    }
                }
                Some(PlaylistPrompt::DeleteLocal { id }) => {
                    if let Some(library) = &self.library {
                        match library.delete_playlist(id) {
                            Ok(_) => {
                                self.playlist_prompt = None;
                                if self.page == Page::Library(Some(id)) {
                                    self.page_transition =
                                        Some(PageTransition::pop(OutgoingPage::Page(self.page)));
                                    self.playlists_source = BrowseSource::Fk;
                                    self.page = Page::Playlists;
                                    self.library_query.clear();
                                    self.track_viewport = (0, 0);
                                }
                                self.refresh_library();
                                self.note("Плейлист удалён");
                            }
                            Err(error) => {
                                self.fail(format!("Не удалось удалить плейлист: {error}"))
                            }
                        }
                    }
                }
                Some(PlaylistPrompt::RenameRemote { playlist, name }) => {
                    let title = name.trim();
                    if !title.is_empty()
                        && title.chars().count() <= 150
                        && self.can_edit_remote_playlist(&playlist)
                    {
                        let platform = playlist.platform();
                        return self.change_remote_playlist(
                            platform,
                            PlaylistChange::Rename {
                                playlist,
                                title: title.into(),
                            },
                        );
                    }
                }
                Some(PlaylistPrompt::DeleteRemote { playlist })
                    if self.can_edit_remote_playlist(&playlist) =>
                {
                    let platform = playlist.platform();
                    return self
                        .change_remote_playlist(platform, PlaylistChange::Delete { playlist });
                }
                _ => {}
            },
            Message::RemoveRemoteTrack(playlist, track) => {
                if self.can_edit_remote_playlist(&playlist)
                    && playlist.platform() == track.platform()
                {
                    let platform = playlist.platform();
                    return self.change_remote_playlist(
                        platform,
                        PlaylistChange::Remove {
                            playlist,
                            track: Box::new(track),
                        },
                    );
                }
            }
            Message::RemotePlaylistChanged(platform, generation, change, result) => {
                self.remote_playlist_busy = false;
                let active_generation = match platform {
                    Platform::YouTube => self.accounts.youtube_generation,
                    Platform::SoundCloud => self.accounts.soundcloud_generation,
                    Platform::Vk => self.auth_generation,
                };
                if generation != active_generation {
                    return Task::none();
                }
                match result {
                    Ok(()) => {
                        let mut extra = Task::none();
                        match &change {
                            PlaylistChange::Create(_) => {
                                self.remote_playlist_name.clear();
                                self.note("Плейлист создан");
                            }
                            PlaylistChange::Add { .. } => {
                                self.remote_playlist_track = None;
                                self.note("Трек добавлен в плейлист");
                            }
                            PlaylistChange::Remove { playlist, track } => {
                                self.catalogue.remove_playlist_track(playlist, track);
                                self.note("Трек убран из плейлиста");
                            }
                            PlaylistChange::Rename { playlist, title } => {
                                self.playlist_prompt = None;
                                self.catalogue.rename_playlist(playlist, title);
                                self.note("Плейлист переименован");
                            }
                            PlaylistChange::Delete { playlist } => {
                                self.playlist_prompt = None;
                                self.note("Плейлист удалён");
                                if self.catalogue.is_open_playlist(playlist) {
                                    extra = self.catalogue_action(catalogue::Action::Back);
                                }
                            }
                        }
                        let refresh = match platform {
                            Platform::YouTube => {
                                self.accounts.playlists.cancel();
                                self.accounts_action(accounts::Action::Playlists)
                            }
                            Platform::SoundCloud => {
                                self.accounts.soundcloud_playlists.cancel();
                                self.accounts_action(accounts::Action::SoundCloudPlaylists)
                            }
                            Platform::Vk => {
                                self.catalogue.clear_vk_playlists();
                                self.catalogue_action(catalogue::Action::Playlists(0))
                            }
                        };
                        return Task::batch([extra, refresh]);
                    }
                    Err(error) => {
                        match platform {
                            Platform::YouTube => {
                                self.youtube_session_rejected(&error);
                            }
                            Platform::SoundCloud => {
                                self.soundcloud_session_rejected(&error);
                            }
                            Platform::Vk => {}
                        }
                        self.fail(error);
                        return match platform {
                            Platform::YouTube => self.accounts_action(accounts::Action::Playlists),
                            Platform::SoundCloud => {
                                self.accounts_action(accounts::Action::SoundCloudPlaylists)
                            }
                            Platform::Vk => self.catalogue_action(catalogue::Action::Playlists(0)),
                        };
                    }
                }
            }
            Message::AddCurrent(playlist) => {
                if let (Some(track), Some(library)) = (&self.track, &self.library) {
                    let result = library
                        .save(track)
                        .and_then(|id| library.add_to(playlist, id));
                    self.library_change(result, "Текущий трек добавлен в плейлист");
                }
            }
            Message::AddToLocalPlaylist(playlist) if !self.remote_playlist_busy => {
                self.add_to_local_playlist(playlist);
            }
            Message::AddToLocalPlaylist(_) => {}
            Message::RemoveFrom(playlist, id) => {
                if playlist == FAVORITES
                    && let Some(track) = self
                        .entries
                        .iter()
                        .find(|entry| entry.id == id)
                        .map(|entry| entry.track.clone())
                    && self.is_favorite(&track)
                {
                    return self.toggle_favorite(track);
                }
                if let Some(library) = &self.library {
                    let result = library.remove_from(playlist, id);
                    self.library_change(result, "Трек убран из плейлиста");
                }
            }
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
            .chain(&self.favorite_entries)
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

    pub(super) fn record_like_signal(&self, track: &Track) {
        if self.source.is_demo() {
            return;
        }
        let Some(library) = &self.library else {
            return;
        };
        let artist_key = normalize_artist(&track.artist);
        let canonical = canonical_track_key(track);
        if !artist_key.is_empty() || !canonical.is_empty() {
            let _ = library.record_wave_positive(&artist_key, &canonical, track, 1.5);
        }
    }

    fn toggle_favorite(&mut self, track: Track) -> Task<Message> {
        let liked = !self.is_favorite(&track);
        let was_disliked = self.is_disliked(&track);
        self.apply_local_favorite(&track, liked);
        if liked && was_disliked {
            self.apply_local_dislike(&track, false);
        }
        let remote_task = match track.platform() {
            Platform::SoundCloud => {
                if !liked {
                    self.clear_unliked_platform_state(&track, false);
                }
                self.note(if liked {
                    "Добавлено в локальное избранное"
                } else {
                    "Убрано из локального избранного"
                });
                Task::none()
            }
            Platform::Vk => {
                let connected = self.source.has_vk_library();
                let sync = connected.then(|| self.vk_favorite(track.clone(), liked));
                if liked {
                    let owned_copy = self.vk_library_owned_keys(&track);
                    self.vk_favorites
                        .confirmed
                        .insert(track.vk_key(), (true, owned_copy));
                } else {
                    self.clear_unliked_platform_state(&track, connected);
                }
                if let Some(sync) = sync {
                    self.note(if liked {
                        "Добавлено в избранное и ВК"
                    } else {
                        "Убрано из избранного и ВК"
                    });
                    sync
                } else {
                    self.note(if liked {
                        "Добавлено в локальное избранное"
                    } else {
                        "Убрано из локального избранного"
                    });
                    Task::none()
                }
            }
            Platform::YouTube => {
                let connected = self.accounts.youtube.is_some();
                if liked {
                    self.accounts
                        .youtube_likes
                        .insert(track.id.clone(), Some(true));
                } else {
                    self.clear_unliked_platform_state(&track, connected);
                }
                if connected {
                    self.note(if liked {
                        "Добавлено в избранное и YouTube Music"
                    } else {
                        "Убрано из избранного и YouTube Music"
                    });
                    self.youtube_set_like(track.id.clone(), liked)
                } else {
                    self.note(if liked {
                        "Добавлено в локальное избранное"
                    } else {
                        "Убрано из локального избранного"
                    });
                    Task::none()
                }
            }
        };
        if liked
            && was_disliked
            && track.platform().is_vk()
            && self.source.has_vk_library()
            && !self.source.is_demo()
        {
            return Task::batch([remote_task, self.vk_dislike(track, false)]);
        }
        remote_task
    }

    fn clear_unliked_platform_state(&mut self, track: &Track, remote_connected: bool) {
        match track.platform() {
            Platform::SoundCloud => {
                self.accounts.soundcloud_likes.remove(&track.id);
                self.accounts
                    .soundcloud_library
                    .retain_tracks(|item| item.id != track.id);
                self.set_suppressed_like(&track.vk_key(), true);
            }
            Platform::Vk => {
                let owned_copy = self.vk_library_owned_keys(track);
                let track_key = track.vk_key();
                for key in std::iter::once(track_key.clone())
                    .chain(track.release_id.clone())
                    .chain(owned_copy.clone())
                {
                    self.vk_favorites.confirmed.insert(key, (false, None));
                }
                if let Some(copy) = &owned_copy
                    && copy != &track_key
                {
                    self.remove_local_favorite_key(copy);
                    self.refresh_library();
                }
                if let Some(listing) = &mut self.vk_library.listing {
                    listing.tracks.retain(|saved| {
                        !saved.same(track)
                            && owned_copy.as_deref() != Some(saved.vk_key().as_str())
                            && saved.release_id.as_deref() != Some(track_key.as_str())
                    });
                }
                if !remote_connected {
                    self.set_suppressed_like(&track.vk_key(), true);
                    if let Some(release) = &track.release_id {
                        self.set_suppressed_like(release, true);
                    }
                }
            }
            Platform::YouTube => {
                self.accounts
                    .youtube_likes
                    .insert(track.id.clone(), Some(false));
                self.accounts
                    .library
                    .retain_tracks(|item| item.id != track.id);
                if !remote_connected {
                    self.set_suppressed_like(&track.vk_key(), true);
                }
            }
        }
    }

    fn toggle_dislike(&mut self, track: Track) -> Task<Message> {
        let disliked = !self.is_disliked(&track);
        self.apply_local_dislike(&track, disliked);
        let mut tasks = Vec::new();
        if disliked {
            if self.is_favorite(&track) {
                self.apply_local_favorite(&track, false);
                let remote_connected = match track.platform() {
                    Platform::Vk => self.source.has_vk_library() && !self.source.is_demo(),
                    Platform::YouTube => self.accounts.youtube.is_some(),
                    Platform::SoundCloud => false,
                };
                if track.platform().is_vk() && remote_connected {
                    tasks.push(self.vk_favorite(track.clone(), false));
                }
                self.clear_unliked_platform_state(&track, remote_connected);
            }
            self.queue
                .retain_upcoming(|queued| !queued.same(&track) && !tracks_equivalent(queued, &track));
            if self.track.as_ref().is_some_and(|current| current.same(&track)) {
                self.wave_signal_recorded = true;
                if self.can_next() {
                    tasks.push(self.next(false));
                }
            }
        }
        tasks.push(self.sync_remote_dislike(&track, disliked, true));
        Task::batch(tasks)
    }

    fn remove_disliked_by_key(&mut self, key: &str) -> Task<Message> {
        let Some(track) = self.remove_local_dislike_by_key(key) else {
            return Task::none();
        };
        self.settings_ui.notice = Some(("Трек убран из дизлайков".into(), false));
        self.sync_remote_dislike(&track, false, false)
    }

    fn sync_remote_dislike(&mut self, track: &Track, disliked: bool, notify: bool) -> Task<Message> {
        match track.platform() {
            Platform::YouTube => {
                if self.accounts.youtube.is_some() {
                    if notify {
                        self.note(if disliked {
                            "Дизлайк отправлен в YouTube Music"
                        } else {
                            "Дизлайк снят в YouTube Music"
                        });
                    }
                    self.youtube_set_dislike(track.id.clone(), disliked)
                } else {
                    if notify {
                        self.note(if disliked {
                            "Трек скрыт из волн локально"
                        } else {
                            "Дизлайк снят локально"
                        });
                    }
                    Task::none()
                }
            }
            Platform::Vk => {
                if self.source.has_vk_library() && !self.source.is_demo() {
                    if notify {
                        self.note(if disliked {
                            "Дизлайк отправлен в ВК"
                        } else {
                            "Дизлайк снят в ВК"
                        });
                    }
                    self.vk_dislike(track.clone(), disliked)
                } else {
                    if notify {
                        self.note(if disliked {
                            "Трек скрыт из волн локально"
                        } else {
                            "Дизлайк снят локально"
                        });
                    }
                    Task::none()
                }
            }
            Platform::SoundCloud => {
                if notify {
                    self.note(if disliked {
                        "Скрыто из волн (SoundCloud: локальный фильтр)"
                    } else {
                        "Трек снова доступен в волнах SoundCloud"
                    });
                }
                Task::none()
            }
        }
    }

    pub fn is_favorite(&self, track: &Track) -> bool {
        if self.is_suppressed_track(track) {
            return false;
        }
        if self.local_favorites.contains(&track.vk_key())
            || track
                .release_id
                .as_ref()
                .is_some_and(|release| self.local_favorites.contains(release))
        {
            return true;
        }
        match track.platform() {
            Platform::YouTube => {
                self.accounts
                    .youtube_likes
                    .get(&track.id)
                    .copied()
                    .flatten()
                    == Some(true)
            }
            Platform::SoundCloud => self.accounts.soundcloud_likes.contains(&track.id),
            Platform::Vk => self.is_vk_favorite(track),
        }
    }

    fn change_remote_playlist(
        &mut self,
        platform: Platform,
        change: PlaylistChange,
    ) -> Task<Message> {
        if self.remote_playlist_busy {
            return Task::none();
        }
        let change_copy = change.clone();
        let task = match platform {
            Platform::YouTube => {
                let Some(headers) = self.accounts.headers() else {
                    return Task::none();
                };
                if self.accounts.youtube_busy {
                    return Task::none();
                }
                let generation = self.accounts.youtube_generation;
                Task::perform(youtube::change_playlist(headers, change), move |result| {
                    Message::RemotePlaylistChanged(platform, generation, change_copy, result)
                })
            }
            Platform::SoundCloud => {
                if !self.source.has_soundcloud() || self.accounts.soundcloud_busy {
                    return Task::none();
                }
                let source = self.source.clone();
                let generation = self.accounts.soundcloud_generation;
                Task::perform(
                    async move { source.change_playlist(platform, change).await },
                    move |result| {
                        Message::RemotePlaylistChanged(platform, generation, change_copy, result)
                    },
                )
            }
            Platform::Vk => {
                if self.source.is_demo() || !self.source.has_vk_library() {
                    return Task::none();
                }
                let source = self.source.clone();
                let generation = self.auth_generation;
                Task::perform(
                    async move { source.change_playlist(platform, change).await },
                    move |result| {
                        Message::RemotePlaylistChanged(platform, generation, change_copy, result)
                    },
                )
            }
        };
        self.remote_playlist_busy = true;
        task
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
        let tracks: Vec<_> = if self.page == Page::Music {
            self.music_tracks_for(self.library_source)
        } else {
            self.page_tracks().cloned().collect()
        };
        self.play_tracks(tracks, index, self.page_collection())
    }

    pub(super) fn page_tracks(&self) -> impl Iterator<Item = &Track> + '_ {
        let visible: Box<dyn Iterator<Item = &Track>> = match self.page {
            Page::Search => Box::new(self.results.tracks.visible(usize::MAX).iter()),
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
        self.status = value.into();
        self.error = false;
    }

    pub(super) fn fail(&mut self, value: impl Into<String>) {
        self.status = value.into();
        self.error = true;
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.persist_volume();
    }
}

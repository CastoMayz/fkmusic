mod accounts;
mod artwork;
mod audio;
mod brand;
mod catalogue;
mod desktop;
mod icons;
mod keyring;
mod library;
mod lyrics;
mod queue;
mod search;
mod source;
mod tray;
mod view;
mod youtube;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

use iced::{Element, Subscription, Task, futures::SinkExt, task::Handle};
use tokio::sync::{mpsc, oneshot};

#[cfg(target_os = "linux")]
use tokio::sync::watch;

use artwork::{Artwork, ArtworkKind};
use audio::Audio;
use library::{Entry, LastPlayback, Library};
use queue::{PlaybackCollection, Queue, Repeat};
use search::SearchSections;
use source::{
    AuthEvent, FavoriteChange, LibraryPage, SearchKind, SearchResults, Session, Source, Track,
    VkPlaylist,
};

fn main() -> iced::Result {
    let mut args = std::env::args_os().skip(1);
    let demo = match (args.next(), args.next()) {
        (None, None) => false,
        (Some(arg), None) if arg == "--demo" => true,
        #[cfg(target_os = "linux")]
        (Some(arg), None) if arg == "--install-desktop" => {
            if let Err(error) = desktop::install() {
                eprintln!("Не удалось установить пункт меню fkmusic. {error}");
                std::process::exit(1);
            }
            return Ok(());
        }
        _ => {
            #[cfg(target_os = "linux")]
            eprintln!("Usage: fkmusic [--demo | --install-desktop]");
            #[cfg(not(target_os = "linux"))]
            eprintln!("Usage: fkmusic [--demo]");
            std::process::exit(2);
        }
    };
    iced::daemon(move || App::boot(demo), App::update, App::view)
        .title(|app: &App, id| {
            if app.accounts.window == Some(id) {
                "Настройки · fkmusic"
            } else {
                "fkmusic"
            }
            .to_owned()
        })
        .theme(|app: &App, _| view::theme(app))
        .subscription(App::subscription)
        .default_font(view::SANS)
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Search,
    Music,
    Playlists,
    Detail,
    Library(Option<i64>),
    Queue,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum PlayerScreen {
    #[default]
    Library,
    Track,
    Queue,
    Lyrics {
        from_track: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Platform {
    #[default]
    Vk,
    YouTube,
}

impl Platform {
    fn is_youtube(self) -> bool {
        self == Self::YouTube
    }
}

#[derive(Clone)]
enum PlaylistChange {
    Create(String),
    Add {
        playlist_id: String,
        track_id: String,
    },
}

#[derive(Clone)]
enum Message {
    Page(Page),
    OpenVkLibrary,
    Catalogue(catalogue::Action),
    Accounts(accounts::Action),
    SourceChanged(Page, Platform),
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
    SearchResult(u64, SearchKind, Result<SearchResults, String>),
    LoadVkLibrary(u32),
    VkLibraryResult(u64, u32, Result<LibraryPage, String>),
    LibraryQuery(String),
    PlayList(Page, Option<usize>),
    Enqueue(Track),
    PlayQueued(usize),
    RemoveQueued(usize),
    PlayerScreen(PlayerScreen),
    BackFromPlayer,
    Escape(iced::window::Id),
    LyricsLoaded(u64, std::sync::Arc<lyrics::Lookup>),
    RetryLyrics,
    FollowLyrics(bool),
    SeekLyric(u64),
    OpenGenius,
    GeniusOpened(bool),
    Shuffle,
    Repeat,
    StartMix,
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
    ToggleMute,
    Tick,
    Close(iced::window::Id),
    Resized(iced::window::Id, iced::Size),
    Tray(tray::Event),
    #[cfg(target_os = "macos")]
    StartTray,
    TrackDetails(u64, Track),
    StreamEnded(u64, Result<(), String>),
    StreamPrepared,
    Favorite(Track),
    FavoriteResult(u64, Track, Result<FavoriteChange, String>),
    PlaylistName(String),
    CreatePlaylist,
    RemotePlaylistName(String),
    CreateRemotePlaylist,
    ChooseRemotePlaylist(Track),
    CancelRemotePlaylist,
    AddRemotePlaylist(VkPlaylist),
    RemotePlaylistChanged(Platform, u64, bool, Result<(), String>),
    AddCurrent(i64),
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
    confirmed: HashMap<String, (bool, Option<String>)>,
}

#[derive(Default)]
struct Mix {
    request: Option<Handle>,
    generation: u64,
    active: bool,
    waiting: bool,
    seed: Option<Track>,
    seen: VecDeque<(String, String)>,
    error: Option<String>,
}

struct StreamPreparation {
    track: Track,
    requested: Instant,
    ready: oneshot::Receiver<Result<Vec<url::Url>, String>>,
    _task: Handle,
}

struct App {
    window: Option<iced::window::Id>,
    window_size: iced::Size,
    tray_available: bool,
    #[cfg(target_os = "linux")]
    tray_playback: Option<watch::Sender<tray::Playback>>,
    #[cfg(target_os = "macos")]
    macos_tray: Option<tray::macos::Tray>,
    source: Source,
    accounts: accounts::Accounts,
    search_source: Platform,
    library_source: Platform,
    playlists_source: Platform,
    remote_playlist_name: String,
    remote_playlist_track: Option<Track>,
    remote_playlist_busy: bool,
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
    qr_expires: Option<std::time::Instant>,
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
    playlists: Vec<(i64, String)>,
    playlist_name: String,
    queue: Queue,
    player_screen: PlayerScreen,
    lyrics: lyrics::State,
    mix: Mix,
    artwork: Artwork,
    track_viewport: (usize, usize),
    player_queue_viewport: (usize, usize),
    track: Option<Track>,
    playback_collection: Option<PlaybackCollection>,
    last_playback: Option<LastPlayback>,
    checkpoint_at: Instant,
    audio: Option<Audio>,
    stream_task: Option<Handle>,
    preparation: Option<StreamPreparation>,
    playback_generation: u64,
    seek_preview: Option<f32>,
    seek_hover: Option<f32>,
    volume: f32,
    last_audible_volume: f32,
    status: String,
    error: bool,
}

impl App {
    fn boot(demo: bool) -> (Self, Task<Message>) {
        let mut app = Self::new(demo);
        let window = app.show_window();
        let restore = if demo {
            app.load_vk_library(0)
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
        let startup = Task::batch([window, restore, youtube]);
        #[cfg(target_os = "linux")]
        let startup = {
            let (sender, receiver) = watch::channel(app.tray_snapshot());
            app.tray_playback = Some(sender);
            Task::batch([startup, tray::start(receiver)])
        };
        (app, startup)
    }

    fn new(demo: bool) -> Self {
        let library = if demo {
            Library::demo().map_err(|error| error.to_string())
        } else {
            library::default_dir()
                .and_then(|path| Library::open(&path).map_err(|error| error.to_string()))
        };
        let problem = library.as_ref().err().cloned();
        let last_playback = library
            .as_ref()
            .ok()
            .and_then(|library| library.last_playback().ok().flatten());
        let mut app = Self {
            window: None,
            window_size: iced::Size::new(1100., 730.),
            tray_available: false,
            #[cfg(target_os = "linux")]
            tray_playback: None,
            #[cfg(target_os = "macos")]
            macos_tray: None,
            source: if demo { Source::Demo } else { Source::vk() },
            accounts: accounts::Accounts::default(),
            search_source: Platform::Vk,
            library_source: Platform::Vk,
            playlists_source: Platform::Vk,
            remote_playlist_name: String::new(),
            remote_playlist_track: None,
            remote_playlist_busy: false,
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
            playlists: Vec::new(),
            playlist_name: String::new(),
            queue: Queue::default(),
            player_screen: PlayerScreen::Library,
            lyrics: lyrics::State::default(),
            mix: Mix::default(),
            artwork: Artwork::default(),
            track_viewport: (0, 0),
            player_queue_viewport: (0, 0),
            track: None,
            playback_collection: None,
            last_playback,
            checkpoint_at: Instant::now(),
            audio: None,
            stream_task: None,
            preparation: None,
            playback_generation: 0,
            seek_preview: None,
            seek_hover: None,
            volume: 0.65,
            last_audible_volume: 0.65,
            status: String::new(),
            error: false,
        };
        if let Some(problem) = problem {
            app.fail(format!("Библиотека недоступна: {problem}"));
        }
        app.refresh_library();
        app
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, Message> {
        if self.accounts.window == Some(id) {
            view::settings(self)
        } else if self.player_screen == PlayerScreen::Library {
            view::app(self)
        } else {
            view::player::expanded(self)
        }
    }
    fn subscription(&self) -> Subscription<Message> {
        let timer = if self.audio.as_ref().is_some_and(|audio| {
            !audio.paused()
                || audio
                    .stream
                    .as_ref()
                    .is_some_and(|stream| stream.buffering())
        }) {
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
            iced::event::listen_with(|event, _, id| match event {
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    repeat: false,
                    ..
                }) => Some(Message::Escape(id)),
                _ => None,
            }),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let skip_artwork = matches!(
            message,
            Message::Tick
                | Message::Seek(..)
                | Message::SeekHover(..)
                | Message::Close(..)
                | Message::FollowLyrics(_)
        );
        let playback = self.playback_generation;
        let task = self.handle(message);
        let task = Task::batch([task, self.sync_lyrics(), self.sync_youtube_like()]);
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.tray_playback {
            tray.send_if_modified(|current| {
                let snapshot = self.tray_snapshot();
                if *current == snapshot {
                    return false;
                }
                *current = snapshot;
                true
            });
        }
        #[cfg(target_os = "macos")]
        {
            let playback = self.tray_snapshot();
            if let Some(tray) = &mut self.macos_tray {
                tray.update(playback);
            }
        }
        if self.window.is_none() && self.accounts.window.is_none()
            || skip_artwork && playback == self.playback_generation
        {
            return task;
        }
        Task::batch([task, self.load_artwork()])
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenVkLibrary => {
                self.library_source = Platform::Vk;
                return self.handle(Message::Page(Page::Music));
            }
            Message::Page(page) => {
                self.show_player_screen(PlayerScreen::Library);
                if self.page == Page::Detail {
                    self.catalogue.close_details();
                }
                self.page = page;
                self.library_query.clear();
                self.track_viewport = (0, 0);
                self.refresh_library();
                return self.load_visible_accounts_page();
            }
            Message::Catalogue(action) => {
                if self.player_screen != PlayerScreen::Library
                    && matches!(action, catalogue::Action::Open(_))
                {
                    self.show_player_screen(PlayerScreen::Library);
                }
                return self.catalogue_action(action);
            }
            Message::Accounts(action) => return self.accounts_action(action),
            Message::SourceChanged(page, platform) if page == self.page => {
                let current = match page {
                    Page::Search => &mut self.search_source,
                    Page::Music => &mut self.library_source,
                    Page::Playlists => &mut self.playlists_source,
                    _ => return Task::none(),
                };
                if *current == platform {
                    return Task::none();
                }
                *current = platform;
                self.track_viewport = (0, 0);
                if page == Page::Search {
                    let rerun = self.searched;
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
                        view::track_list_id(self.page),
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
                if !self.search_source.is_youtube() {
                    self.clear_search();
                    self.results = SearchSections::default();
                    self.searched = false;
                }
                self.clear_vk_library();
                self.catalogue.clear_vk();
                self.accounts.vk_profile = None;
                self.accounts.vk_error = None;
                self.clear_vk_favorites();
                self.clear_mix();
                if self.track.as_ref().is_some_and(|track| !track.is_youtube()) {
                    self.stop();
                }
                self.queue.retain(Track::is_youtube);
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
                            Some(std::time::Instant::now() + Duration::from_secs(expires_in));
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
            Message::Query(value) => self.query = value,
            Message::ExpandSearch(kind) => self.results.toggle(kind),
            Message::Search => return self.start_search(),
            Message::CancelSearch => {
                self.clear_search();
                self.note("Поиск отменён");
            }
            Message::SearchResult(id, kind, result) if id == self.search_generation => {
                self.results.complete(kind, result);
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
            Message::VkLibraryResult(id, offset, result) if id == self.vk_library.generation => {
                self.vk_library.request = None;
                match result {
                    Ok(page) if self.source.has_vk_library() => {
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
                    view::track_list_id(self.page),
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
                if let Some(track) = self.queue.play(index) {
                    self.mix.waiting = false;
                    return self.play_and_refill(track);
                }
            }
            Message::RemoveQueued(index) => self.queue.remove(index),
            Message::PlayerScreen(screen) => self.show_player_screen(screen),
            Message::Escape(id) if self.window == Some(id) => {
                return self.handle(Message::BackFromPlayer);
            }
            Message::Escape(_) => {}
            Message::BackFromPlayer => {
                let screen = match self.player_screen {
                    PlayerScreen::Queue | PlayerScreen::Lyrics { from_track: true } => {
                        PlayerScreen::Track
                    }
                    _ => PlayerScreen::Library,
                };
                self.show_player_screen(screen);
            }
            Message::LyricsLoaded(generation, result) => self.lyrics.complete(generation, result),
            Message::RetryLyrics => {
                if let Some(track) = self.player_track().cloned() {
                    return self.lyrics.refresh(&self.source, track);
                }
            }
            Message::FollowLyrics(follow) => self.lyrics.follow = follow,
            Message::SeekLyric(ms) => {
                if let Some(track) = self.player_track() {
                    self.seek_preview = Some((ms as f32 / 1000.).min(track.seconds as f32));
                    return self.handle(Message::CommitSeek);
                }
            }
            Message::OpenGenius => {
                if let Some(track) = self.player_track() {
                    let url = lyrics::genius_url(track, self.lyrics.result.as_deref());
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
            Message::Repeat => self.queue.repeat = self.queue.repeat.cycle(),
            Message::StartMix => {
                if self.source.has_vk_library() {
                    self.clear_mix();
                    return self.load_mix(None, true);
                }
            }
            Message::MixResult(generation, seed, start, result)
                if generation == self.mix.generation =>
            {
                return self.finish_mix(seed, start, result);
            }
            Message::MixResult(..) => {}
            Message::TrackScroll(page, offset, height) if page == self.page => {
                self.track_viewport = (
                    (offset / view::TRACK_ROW_HEIGHT) as usize,
                    (height / view::TRACK_ROW_HEIGHT).ceil() as usize,
                );
            }
            Message::TrackScroll(..) => {}
            Message::PlayerQueueScroll(offset, height) => {
                self.player_queue_viewport = (
                    (offset / view::TRACK_ROW_HEIGHT) as usize,
                    (height / view::TRACK_ROW_HEIGHT).ceil() as usize,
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
                    return self.play(saved.track, saved.position, false);
                }
            }
            Message::Volume(volume) => self.set_volume(volume),
            Message::ToggleMute => {
                let volume = if self.volume == 0. {
                    self.last_audible_volume
                } else {
                    0.
                };
                self.set_volume(volume);
            }
            Message::Seek(position) => self.seek_preview = Some(position),
            Message::SeekHover(position) => self.seek_hover = position,
            Message::CommitSeek => {
                if let Some(position) = self.seek_preview.take() {
                    let position = Duration::from_secs_f32(position);
                    if let (Some(track), Some(audio)) = (self.track.clone(), &self.audio) {
                        let paused = audio.paused();
                        let hover = self.seek_hover;
                        let task = self.play(track, position, paused);
                        self.seek_hover = hover;
                        return task;
                    }
                    if let Some(saved) = self.last_playback.as_ref() {
                        let duration = Duration::from_secs(saved.track.seconds.into());
                        self.save_playback(LastPlayback::new(
                            saved.track.clone(),
                            position.min(duration.saturating_sub(Duration::from_millis(100))),
                            saved.collection.clone(),
                        ));
                    }
                }
            }
            Message::Close(id) if self.accounts.window == Some(id) => {
                self.accounts.window = None;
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
                self.window = None;
                self.player_screen = PlayerScreen::Library;
                return if self.tray_available || self.accounts.window.is_some() {
                    iced::window::close(id)
                } else {
                    iced::exit()
                };
            }
            Message::Resized(id, size) if self.window == Some(id) => {
                self.window_size = size;
            }
            Message::Close(_) | Message::Resized(..) => {}
            #[cfg(target_os = "macos")]
            Message::StartTray if self.macos_tray.is_none() => {
                if let Some((tray, events)) = tray::macos::Tray::start() {
                    self.macos_tray = Some(tray);
                    return events;
                }
            }
            #[cfg(target_os = "macos")]
            Message::StartTray => {}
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
                    return iced::exit();
                }
            },
            Message::Tick => {
                self.checkpoint_playback(false);
                if self
                    .qr_expires
                    .is_some_and(|deadline| std::time::Instant::now() >= deadline)
                {
                    self.cancel_auth();
                    self.fail("QR-код истёк. Нажми «Войти по QR», чтобы получить новый.");
                }
                if self.stream_task.is_none() && self.audio.as_ref().is_some_and(Audio::finished) {
                    return self.next(true);
                }
                return self.prepare_next_stream();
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
                for track in self
                    .results
                    .tracks
                    .items
                    .iter_mut()
                    .chain(
                        self.vk_library
                            .listing
                            .iter_mut()
                            .flat_map(|page| &mut page.tracks),
                    )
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
                        let task = self.play(track, Duration::ZERO, false);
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
            Message::Favorite(track) => return self.favorite(track),
            Message::FavoriteResult(generation, track, result)
                if generation == self.vk_favorites.generation =>
            {
                return self.finish_favorite(track, result);
            }
            Message::FavoriteResult(..) => {}
            Message::PlaylistName(name) => self.playlist_name = name,
            Message::CreatePlaylist => {
                let name = self.playlist_name.trim();
                if !name.is_empty()
                    && let Some(library) = &self.library
                {
                    match library.create_playlist(name) {
                        Ok(id) => {
                            self.playlist_name.clear();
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
                if !name.is_empty() && name.chars().count() <= 150 {
                    return self.change_remote_playlist(PlaylistChange::Create(name.into()));
                }
            }
            Message::ChooseRemotePlaylist(track) if !self.remote_playlist_busy => {
                let platform = if track.is_youtube() {
                    Platform::YouTube
                } else {
                    Platform::Vk
                };
                self.remote_playlist_track = Some(track);
                self.show_player_screen(PlayerScreen::Library);
                self.playlists_source = platform;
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
                    let (playlist_id, track_id) = if playlist.is_youtube() {
                        (playlist.id, track.id)
                    } else {
                        (
                            format!("{}_{}", playlist.owner, playlist.id),
                            track.vk_key(),
                        )
                    };
                    return self.change_remote_playlist(PlaylistChange::Add {
                        playlist_id,
                        track_id,
                    });
                }
            }
            Message::RemotePlaylistChanged(platform, generation, created, result) => {
                self.remote_playlist_busy = false;
                let active_generation = if platform.is_youtube() {
                    self.accounts.youtube_generation
                } else {
                    self.auth_generation
                };
                if generation != active_generation {
                    return Task::none();
                }
                match result {
                    Ok(()) => {
                        if created {
                            self.remote_playlist_name.clear();
                            self.note("Плейлист создан");
                        } else {
                            self.remote_playlist_track = None;
                            self.note("Трек добавлен в плейлист");
                        }
                        if platform.is_youtube() {
                            self.accounts.playlists.cancel();
                            return self.accounts_action(accounts::Action::Playlists);
                        }
                        self.catalogue.clear_vk_playlists();
                        return self.catalogue_action(catalogue::Action::Playlists(0));
                    }
                    Err(error) => {
                        if platform.is_youtube() {
                            self.youtube_session_rejected(&error);
                        }
                        self.fail(error);
                        return if platform.is_youtube() {
                            self.accounts_action(accounts::Action::Playlists)
                        } else {
                            self.catalogue_action(catalogue::Action::Playlists(0))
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
            Message::RemoveFrom(playlist, id) => {
                if let Some(library) = &self.library {
                    let result = library.remove_from(playlist, id);
                    self.library_change(result, "Трек убран из плейлиста");
                }
            }
        }
        Task::none()
    }

    fn can_add_to_remote_playlist(&self, playlist: &VkPlaylist, track: &Track) -> bool {
        !playlist.is_album()
            && playlist.is_youtube() == track.is_youtube()
            && if playlist.is_youtube() {
                playlist.access_key.as_deref() == Some("personal")
                    && playlist.editable == Some(true)
                    && !matches!(playlist.id.as_str(), "LM" | "VLLM")
            } else {
                self.source.vk_owner().as_deref() == Some(playlist.owner.as_str())
            }
    }

    fn change_remote_playlist(&mut self, change: PlaylistChange) -> Task<Message> {
        if self.remote_playlist_busy {
            return Task::none();
        }
        let platform = self.playlists_source;
        let created = matches!(change, PlaylistChange::Create(_));
        let task = if platform.is_youtube() {
            let Some(headers) = self.accounts.headers() else {
                return Task::none();
            };
            if self.accounts.youtube_busy {
                return Task::none();
            }
            let generation = self.accounts.youtube_generation;
            Task::perform(youtube::change_playlist(headers, change), move |result| {
                Message::RemotePlaylistChanged(platform, generation, created, result)
            })
        } else {
            if self.source.is_demo() || !self.source.has_vk_library() {
                return Task::none();
            }
            let source = self.source.clone();
            let generation = self.auth_generation;
            Task::perform(
                async move { source.change_vk_playlist(change).await },
                move |result| Message::RemotePlaylistChanged(platform, generation, created, result),
            )
        };
        self.remote_playlist_busy = true;
        task
    }

    fn show_window(&mut self) -> Task<Message> {
        if let Some(id) = self.window {
            return iced::window::gain_focus(id);
        }
        let (id, task) = iced::window::open(iced::window::Settings {
            size: self.window_size,
            min_size: Some(iced::Size::new(870., 460.)),
            position: iced::window::Position::Centered,
            icon: brand::window_icon(),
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

    fn tray_snapshot(&self) -> tray::Playback {
        tray::Playback {
            playing: self.audio.as_ref().is_some_and(|audio| !audio.paused()),
            can_toggle: self
                .player_track()
                .is_some_and(|track| self.can_play(track)),
            can_go_back: self.queue.can_go_back() || self.track.is_some(),
            can_advance: self.can_next(),
        }
    }

    fn connect(&mut self, qr: bool) -> Task<Message> {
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

    fn cancel_auth(&mut self) {
        if let Some(job) = self.auth.take() {
            job.handle.abort();
        }
        self.auth_generation = self.auth_generation.wrapping_add(1);
        self.challenge = None;
        self.qr_code = None;
        self.qr_expires = None;
        self.answer.clear();
    }

    fn clear_search(&mut self) {
        if let Some(handle) = self.search.take() {
            handle.abort();
        }
        self.results.cancel();
        self.search_generation = self.search_generation.wrapping_add(1);
    }

    fn clear_vk_library(&mut self) {
        if let Some(handle) = self.vk_library.request.take() {
            handle.abort();
        }
        self.vk_library.generation = self.vk_library.generation.wrapping_add(1);
        self.vk_library.listing = None;
        self.vk_library.error = None;
    }

    fn load_vk_library(&mut self, offset: u32) -> Task<Message> {
        if !self.source.has_vk_library() || self.vk_library.request.is_some() {
            return Task::none();
        }
        self.vk_library.error = None;
        self.vk_library.generation = self.vk_library.generation.wrapping_add(1);
        let generation = self.vk_library.generation;
        let source = self.source.clone();
        let (task, handle) = Task::perform(
            async move { source.vk_library(offset).await },
            move |result| Message::VkLibraryResult(generation, offset, result),
        )
        .abortable();
        self.vk_library.request = Some(handle);
        task
    }

    fn load_visible_vk_page(&mut self) -> Task<Message> {
        match self.page {
            Page::Home | Page::Music if self.vk_library.listing.is_none() => {
                self.load_vk_library(0)
            }
            Page::Playlists
                if self.source.has_vk_library() && self.catalogue.playlists.is_none() =>
            {
                self.catalogue_action(catalogue::Action::Playlists(0))
            }
            _ => Task::none(),
        }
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

    fn play_page(&mut self, index: Option<usize>) -> Task<Message> {
        let tracks: Vec<_> = self.page_tracks().cloned().collect();
        let index = index.unwrap_or_else(|| {
            if self.queue.shuffle && !tracks.is_empty() {
                fastrand::usize(..tracks.len())
            } else {
                0
            }
        });
        if tracks.get(index).is_some_and(|track| !self.can_play(track)) {
            self.fail("Подключи ВК в настройках, чтобы слушать этот трек");
            return Task::none();
        }
        if let Some(track) = self.queue.start(tracks, index, self.page_collection()) {
            self.clear_mix();
            return self.play(track, Duration::ZERO, false);
        }
        Task::none()
    }

    fn start_search(&mut self) -> Task<Message> {
        let query = self.query.trim().to_owned();
        let youtube = self.search_source.is_youtube();
        if query.is_empty() || !youtube && !self.source.online() {
            return Task::none();
        }
        self.clear_search();
        let kinds: &[SearchKind] = if youtube {
            &[SearchKind::Tracks, SearchKind::Playlists]
        } else if self.source.has_vk_library() {
            &[
                SearchKind::Tracks,
                SearchKind::Artists,
                SearchKind::Playlists,
            ]
        } else {
            &[SearchKind::Tracks]
        };
        self.results = SearchSections::loading(kinds);
        self.track_viewport.0 = 0;
        self.searched = true;
        self.note("");
        let source = self.source.clone();
        let generation = self.search_generation;
        let tasks = kinds.iter().copied().map(|kind| {
            let source = source.clone();
            let query = query.clone();
            Task::perform(
                async move {
                    if youtube {
                        youtube::search(query, kind).await
                    } else {
                        source.search(query, kind).await
                    }
                },
                move |result| Message::SearchResult(generation, kind, result),
            )
        });
        let (task, handle) = Task::batch(tasks).abortable();
        self.search = Some(handle);
        Task::batch([
            task,
            iced::widget::operation::snap_to(
                view::track_list_id(Page::Search),
                iced::widget::scrollable::RelativeOffset::START,
            ),
        ])
    }

    fn stop(&mut self) {
        self.checkpoint_playback(true);
        self.preparation = None;
        if let Some(task) = self.stream_task.take() {
            task.abort();
        }
        self.audio = None;
        self.track = None;
        self.playback_collection = None;
        self.seek_preview = None;
        self.seek_hover = None;
        self.playback_generation = self.playback_generation.wrapping_add(1);
    }

    fn save_playback(&mut self, saved: LastPlayback) {
        self.checkpoint_at = Instant::now();
        if let Some(library) = &self.library {
            let _ = library.save_playback(&saved);
        }
        self.last_playback = Some(saved);
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        if volume > 0. {
            self.last_audible_volume = volume;
        }
        if let Some(audio) = &self.audio {
            audio.volume(volume);
        }
    }

    fn checkpoint_playback(&mut self, force: bool) {
        let (Some(track), Some(audio)) = (&self.track, &self.audio) else {
            return;
        };
        if audio
            .stream
            .as_ref()
            .is_some_and(|stream| stream.buffering() && !stream.started())
        {
            return;
        }
        let position = if audio.finished() {
            Duration::ZERO
        } else {
            audio.position()
        };
        if !force
            && self.last_playback.as_ref().is_some_and(|saved| {
                saved.track.same(track)
                    && (saved.position == position
                        || self.checkpoint_at.elapsed() < Duration::from_secs(2))
            })
        {
            return;
        }
        self.save_playback(LastPlayback::new(
            track.clone(),
            position,
            self.playback_collection.clone(),
        ));
    }

    fn player_track(&self) -> Option<&Track> {
        self.track
            .as_ref()
            .or_else(|| self.last_playback.as_ref().map(|saved| &saved.track))
    }

    fn player_collection_link(&self) -> Option<(Message, &'static str)> {
        use catalogue::{Action, Target};

        let track = self.player_track()?;
        let collection = if self.track.is_some() {
            self.playback_collection.as_ref()
        } else {
            self.last_playback.as_ref()?.collection.as_ref()
        };
        let playlist = match collection {
            Some(PlaybackCollection::Local(id))
                if self.playlists.iter().any(|(playlist, _)| playlist == id) =>
            {
                return Some((Message::Page(Page::Library(Some(*id))), "Открыть плейлист"));
            }
            Some(PlaybackCollection::Online(playlist)) => Some(playlist.as_ref()),
            _ => None,
        };
        let available = |playlist: &&source::VkPlaylist| {
            if playlist.is_youtube() {
                playlist.access_key.as_deref() != Some("personal")
                    || self.accounts.youtube.is_some()
            } else {
                self.source.has_vk_library()
            }
        };
        let playlist = playlist
            .filter(available)
            .or_else(|| track.album.as_deref().filter(available))?;
        Some((
            Message::Catalogue(Action::Open(Target::Playlist(playlist.clone()))),
            if playlist.is_album() {
                "Открыть альбом"
            } else {
                "Открыть плейлист"
            },
        ))
    }

    fn player_position(&self) -> Duration {
        self.audio
            .as_ref()
            .map(Audio::position)
            .or_else(|| self.last_playback.as_ref().map(|saved| saved.position))
            .unwrap_or_default()
    }

    fn show_player_screen(&mut self, screen: PlayerScreen) {
        if self.player_screen == screen
            || (screen != PlayerScreen::Library && self.player_track().is_none())
        {
            return;
        }
        self.player_screen = screen;
        if screen == PlayerScreen::Queue {
            self.player_queue_viewport = (0, 0);
        }
        self.seek_hover = None;
        self.seek_preview = None;
    }

    fn sync_lyrics(&mut self) -> Task<Message> {
        if !matches!(self.player_screen, PlayerScreen::Lyrics { .. }) {
            return Task::none();
        }
        let Some(track) = self.player_track() else {
            return Task::none();
        };
        if !self.lyrics.matches(track) {
            return self.lyrics.refresh(&self.source, track.clone());
        }
        Task::none()
    }

    fn page_tracks(&self) -> impl Iterator<Item = &Track> + '_ {
        let visible: Box<dyn Iterator<Item = &Track>> = match self.page {
            Page::Search => Box::new(self.results.tracks.items.iter()),
            Page::Music if self.library_source.is_youtube() => Box::new(
                self.accounts
                    .library
                    .listing
                    .iter()
                    .flat_map(|page| &page.tracks),
            ),
            Page::Home | Page::Music => {
                Box::new(self.vk_library.listing.iter().flat_map(|page| &page.tracks))
            }
            Page::Playlists => Box::new(std::iter::empty()),
            Page::Detail => Box::new(
                self.catalogue
                    .detail()
                    .into_iter()
                    .flat_map(|detail| detail.tracks()),
            ),
            Page::Library(_) => Box::new(self.filtered_entries().map(|entry| &entry.track)),
            Page::Queue => Box::new(self.queue.tracks()),
        };
        visible
    }

    fn filtered_entries(&self) -> impl Iterator<Item = &Entry> {
        let query = self.library_query.trim().to_lowercase();
        self.entries.iter().filter(move |entry| {
            query.is_empty()
                || format!("{} {}", entry.track.title, entry.track.byline())
                    .to_lowercase()
                    .contains(&query)
        })
    }

    fn load_artwork(&mut self) -> Task<Message> {
        let (first, rows) = self.track_viewport;
        let limit = if self.page == Page::Home {
            view::HOME_TRACKS
        } else {
            rows.max(12) + 3
        };
        let browsing = self.player_screen == PlayerScreen::Library;
        let catalogue_artwork = browsing
            .then(|| view::catalogue_artwork(self, first, limit))
            .into_iter()
            .flatten();
        let artwork_in_view = self.page == Page::Search
            || (self.page == Page::Detail
                && self
                    .catalogue
                    .detail()
                    .is_some_and(|detail| matches!(detail.target, catalogue::Target::Artist(_))));
        let accounts = self.accounts.window.into_iter().flat_map(|_| {
            self.accounts
                .vk_profile
                .iter()
                .chain(self.accounts.youtube.iter().map(|account| &account.profile))
                .filter_map(|profile| profile.artwork.as_deref().map(|url| (url, &[][..])))
        });
        let (queue_first, queue_rows) = self.player_queue_viewport;
        let queue = (self.player_screen == PlayerScreen::Queue)
            .then(|| {
                self.queue
                    .tracks()
                    .skip(queue_first)
                    .take(queue_rows.max(12) + 3)
            })
            .into_iter()
            .flatten();
        let urls: Vec<_> = self
            .player_track()
            .into_iter()
            .chain(queue)
            .chain(
                self.page_tracks()
                    .skip(first)
                    .take(if !browsing || artwork_in_view {
                        0
                    } else {
                        limit
                    }),
            )
            .filter_map(Track::thumbnail)
            .chain(accounts)
            .chain(catalogue_artwork)
            .map(|(url, alternates)| (url.to_owned(), alternates.to_vec()))
            .collect();
        let mut covers = Vec::new();
        if self.player_screen == PlayerScreen::Track
            && let Some((url, alternates)) = self.player_track().and_then(Track::thumbnail)
        {
            covers.push((url.to_owned(), alternates.to_vec()));
        }
        if browsing && let Some(url) = view::artist_cover_url(self) {
            covers.push((url.to_owned(), Vec::new()));
        }
        self.artwork.load(
            covers
                .iter()
                .map(|(url, alternates)| (url.as_str(), alternates.as_slice())),
            urls.iter()
                .map(|(url, alternates)| (url.as_str(), alternates.as_slice())),
        )
    }

    fn next(&mut self, automatic: bool) -> Task<Message> {
        if automatic
            && self.queue.repeat == Repeat::One
            && let Some(track) = self.track.clone()
        {
            return self.play(track, Duration::ZERO, false);
        }
        if let Some(track) = self.advance_playable(!self.mix.active) {
            return self.play_and_refill(track);
        }
        let previous = self.track.clone();
        self.stop();
        if self.mix.request.is_some() {
            self.mix.waiting = true;
            self.note("Загружаем VK Микс…");
            return Task::none();
        }
        if self.mix.active {
            self.mix.waiting = true;
            self.note("Загружаем VK Микс…");
            return self.load_mix(self.mix.seed.clone(), false);
        }
        if self.source.has_vk_library()
            && !self.source.is_demo()
            && let Some(seed) = previous.filter(|track| !track.is_youtube())
        {
            self.mix.active = true;
            self.mix.waiting = true;
            self.mix.seed = Some(seed.clone());
            self.mix
                .seen
                .push_back((seed.owner.clone(), seed.id.clone()));
            self.note("Подбираем похожие треки ВК…");
            return self.load_mix(Some(seed), false);
        }
        self.note("Очередь закончилась");
        Task::none()
    }

    fn advance_playable(&mut self, repeat: bool) -> Option<Track> {
        while let Some(track) = self.queue.advance(repeat) {
            if self.can_play(&track) {
                return Some(track);
            }
            self.queue.discard_current();
        }
        None
    }

    fn can_next(&self) -> bool {
        self.queue.can_advance(!self.mix.active)
            || self.mix.active
            || (self.track.as_ref().is_some_and(|track| !track.is_youtube())
                && self.source.has_vk_library()
                && !self.source.is_demo())
    }

    fn previous(&mut self) -> Task<Message> {
        if let Some(track) = self.queue.previous().or_else(|| self.track.clone()) {
            self.mix.waiting = false;
            return self.play_and_refill(track);
        }
        Task::none()
    }

    fn prepare_next_stream(&mut self) -> Task<Message> {
        let Some(audio) = self.audio.as_ref().filter(|audio| !audio.paused()) else {
            return Task::none();
        };
        if !audio.stream.as_ref().is_some_and(|stream| stream.started()) {
            return Task::none();
        }
        let Some(next) = self.queue.next_track() else {
            self.preparation = None;
            return Task::none();
        };
        let near_end = audio.duration.saturating_sub(audio.position()) <= Duration::from_secs(18);
        if self.preparation.as_ref().is_some_and(|preparation| {
            preparation.track.same(next)
                && (!near_end || preparation.requested.elapsed() < Duration::from_secs(65))
        }) {
            return Task::none();
        }
        self.preparation = None;
        if !self.can_play(next) || !self.source.cached_stream(next).is_empty() {
            return Task::none();
        }
        let track = next.clone();
        let requested_track = track.clone();
        let source = self.source.clone();
        let (ready, prepared) = oneshot::channel();
        let (task, handle) = Task::perform(
            async move {
                let direct = source.direct_stream(&requested_track).await;
                let result = if direct.is_empty() {
                    source.resolve(requested_track).await.map(|(urls, _)| urls)
                } else {
                    Ok(direct)
                };
                let _ = ready.send(result);
            },
            |()| Message::StreamPrepared,
        )
        .abortable();
        self.preparation = Some(StreamPreparation {
            track,
            requested: Instant::now(),
            ready: prepared,
            _task: handle.abort_on_drop(),
        });
        task
    }

    fn play_and_refill(&mut self, track: Track) -> Task<Message> {
        let task = self.play(track, Duration::ZERO, false);
        if self.mix.active && self.queue.len() <= 1 && self.mix.error.is_none() {
            return Task::batch([task, self.load_mix(self.mix.seed.clone(), false)]);
        }
        task
    }

    fn clear_mix(&mut self) {
        if let Some(request) = self.mix.request.take() {
            request.abort();
        }
        self.mix = Mix {
            generation: self.mix.generation.wrapping_add(1),
            ..Mix::default()
        };
    }

    fn load_mix(&mut self, seed: Option<Track>, start: bool) -> Task<Message> {
        if self.mix.request.is_some() || !self.source.has_vk_library() {
            return Task::none();
        }
        self.mix.error = None;
        self.mix.generation = self.mix.generation.wrapping_add(1);
        let generation = self.mix.generation;
        let source = self.source.clone();
        let requested_seed = seed.clone();
        let (task, handle) = Task::perform(
            async move { source.mix(requested_seed).await },
            move |result| Message::MixResult(generation, seed.clone(), start, result),
        )
        .abortable();
        self.mix.request = Some(handle);
        task
    }

    fn finish_mix(
        &mut self,
        seed: Option<Track>,
        start: bool,
        result: Result<Vec<Track>, String>,
    ) -> Task<Message> {
        self.mix.request = None;
        let waiting = std::mem::take(&mut self.mix.waiting);
        let result = result.and_then(|mut tracks| {
            tracks.retain(|track| {
                let key = (track.owner.clone(), track.id.clone());
                if self.mix.seen.contains(&key)
                    || (!start && self.queue.tracks().any(|queued| queued.same(track)))
                {
                    return false;
                }
                self.mix.seen.push_back(key);
                if self.mix.seen.len() > 300 {
                    self.mix.seen.pop_front();
                }
                true
            });
            if tracks.is_empty() {
                Err("VK Микс не предложил новых треков.".into())
            } else {
                Ok(tracks)
            }
        });
        let tracks = match result {
            Ok(tracks) => tracks,
            Err(error) => {
                if waiting || !self.source.has_vk_library() {
                    self.mix.active = false;
                    self.fail(error.clone());
                }
                self.mix.error = Some(error);
                return Task::none();
            }
        };
        if !self.source.has_vk_library() {
            return Task::none();
        }
        self.mix.active = true;
        self.mix.seed = seed;
        if start {
            let selected = if self.queue.shuffle {
                fastrand::usize(..tracks.len())
            } else {
                0
            };
            if let Some(track) = self.queue.start(tracks, selected, None) {
                return self.play_and_refill(track);
            }
        } else {
            self.queue.extend(tracks);
            self.queue.limit_history(300);
            if waiting && let Some(track) = self.queue.advance(false) {
                return self.play_and_refill(track);
            }
        }
        Task::none()
    }

    fn can_play(&self, track: &Track) -> bool {
        track.is_youtube() || self.source.online()
    }

    fn play(&mut self, track: Track, offset: Duration, paused: bool) -> Task<Message> {
        if !self.can_play(&track) {
            self.fail("Войди в ВК, чтобы слушать треки");
            return Task::none();
        }
        self.checkpoint_playback(true);
        let output = self.audio.take().map(Audio::into_output);
        let mut preparation = self
            .preparation
            .take_if(|job| track.is_youtube() && job.track.same(&track));
        if let Some(job) = &mut preparation
            && !matches!(
                job.ready.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            )
        {
            // A completed preparation already populated the cache, if successful.
            preparation = None;
        }
        let collection = self.queue.current_collection(&track).cloned();
        self.stop();
        self.playback_collection = collection;
        self.note("");
        let duration = Duration::from_secs(track.seconds.into());
        let offset = offset.min(duration.saturating_sub(Duration::from_millis(100)));
        if self.source.is_demo() {
            match Audio::demo(
                track.id.parse().unwrap_or_default(),
                offset,
                self.volume,
                output,
            ) {
                Ok(audio) => {
                    if paused {
                        audio.toggle();
                    }
                    self.track = Some(track);
                    self.audio = Some(audio);
                }
                Err(error) => self.fail(error),
            }
            return Task::none();
        }
        let (audio, input) = match Audio::streaming(duration, offset, self.volume, output) {
            Ok(stream) => stream,
            Err(error) => {
                self.fail(error);
                return Task::none();
            }
        };
        if paused {
            audio.toggle();
        }
        let generation = self.playback_generation;
        let source = self.source.clone();
        self.track = Some(track.clone());
        self.audio = Some(audio);
        let (task, handle) = Task::run(
            iced::stream::channel(
                2,
                move |mut messages: iced::futures::channel::mpsc::Sender<Message>| async move {
                    let initial = async {
                        let cached = source.cached_stream(&track);
                        if !cached.is_empty() {
                            return cached;
                        }
                        if let Some(mut pending) = preparation.take() {
                            return (&mut pending.ready)
                                .await
                                .ok()
                                .and_then(Result::ok)
                                .unwrap_or_default();
                        }
                        source.direct_stream(&track).await
                    };
                    let resolve = || {
                        let source = source.clone();
                        let track = track.clone();
                        let mut messages = messages.clone();
                        async move {
                            let (addresses, metadata) = source.resolve(track).await?;
                            if let Some(track) = metadata {
                                let _ = messages
                                    .send(Message::TrackDetails(generation, track))
                                    .await;
                            }
                            Ok(addresses)
                        }
                    };
                    let result = input
                        .run(initial, resolve, offset, duration, |address| {
                            source.prefer_stream(&track, address);
                        })
                        .await;
                    let _ = messages
                        .send(Message::StreamEnded(generation, result))
                        .await;
                },
            ),
            |message| message,
        )
        .abortable();
        self.stream_task = Some(handle);
        task
    }

    fn clear_vk_favorites(&mut self) {
        if let Some(request) = self.vk_favorites.request.take() {
            request.abort();
        }
        self.vk_favorites.generation = self.vk_favorites.generation.wrapping_add(1);
        self.vk_favorites.confirmed.clear();
    }

    fn is_favorite(&self, track: &Track) -> bool {
        if track.is_youtube() {
            return self
                .accounts
                .youtube_likes
                .get(&track.id)
                .copied()
                .flatten()
                == Some(true);
        }
        if let Some((liked, _)) = self.favorite_confirmation(track) {
            return *liked;
        }
        self.vk_library_match(track).is_some() || track.vk_liked == Some(true)
    }

    fn favorite_confirmation(&self, track: &Track) -> Option<&(bool, Option<String>)> {
        self.vk_favorites
            .confirmed
            .get(&track.vk_key())
            .or_else(|| {
                self.vk_favorites
                    .confirmed
                    .get(track.release_id.as_deref()?)
            })
    }

    fn vk_library_match(&self, track: &Track) -> Option<&Track> {
        let tracks = &self.vk_library.listing.as_ref()?.tracks;
        let key = track.vk_key();
        tracks.iter().find(|saved| saved.same(track)).or_else(|| {
            tracks.iter().find(|saved| {
                saved.release_id.as_deref() == Some(&key)
                    || track.release_id.as_ref().is_some_and(|release| {
                        saved.release_id.as_ref() == Some(release) || saved.vk_key() == *release
                    })
            })
        })
    }

    fn favorite(&mut self, mut track: Track) -> Task<Message> {
        if track.is_youtube() {
            return self.youtube_like(track.id, true);
        }
        let Some(owner) = self.source.vk_owner() else {
            self.fail("Для сохранения треков войди в ВК по QR.");
            return Task::none();
        };
        if self.vk_favorites.request.is_some() {
            return Task::none();
        }
        // A queue row can predate the metadata received at playback start.
        if let Some(current) = &self.track
            && current.same(&track)
        {
            track.vk_liked = current.vk_liked.or(track.vk_liked);
            track.release_id = current.release_id.clone().or(track.release_id);
        }
        let liked = !self.is_favorite(&track);
        let owned_copy = self
            .vk_library_match(&track)
            .filter(|saved| saved.owner == owner)
            .map(Track::vk_key)
            .or_else(|| {
                self.favorite_confirmation(&track)
                    .and_then(|(_, copy)| copy.clone())
            });
        self.vk_favorites.generation = self.vk_favorites.generation.wrapping_add(1);
        let generation = self.vk_favorites.generation;
        let requested = track.clone();
        let source = self.source.clone();
        let (task, handle) = Task::perform(
            async move {
                source
                    .set_vk_favorite(requested, liked, owned_copy, owner)
                    .await
            },
            move |result| Message::FavoriteResult(generation, track.clone(), result),
        )
        .abortable();
        self.vk_favorites.request = Some(handle);
        task
    }

    fn finish_favorite(
        &mut self,
        track: Track,
        result: Result<FavoriteChange, String>,
    ) -> Task<Message> {
        self.vk_favorites.request = None;
        if let Some(handle) = self.vk_library.request.take() {
            handle.abort();
        }
        match result {
            Ok(change) => {
                if !change.liked {
                    for confirmation in self.vk_favorites.confirmed.values_mut() {
                        if confirmation
                            .1
                            .as_ref()
                            .is_some_and(|copy| change.removed.contains(copy))
                        {
                            *confirmation = (false, None);
                        }
                    }
                }
                let keys = std::iter::once(track.vk_key())
                    .chain(track.release_id.clone())
                    .chain(change.owned_copy.clone())
                    .chain(change.removed.iter().cloned());
                for key in keys {
                    self.vk_favorites
                        .confirmed
                        .insert(key, (change.liked, change.owned_copy.clone()));
                }
                if let Some(library) = &mut self.vk_library.listing
                    && !change.liked
                {
                    library.tracks.retain(|saved| {
                        !saved.same(&track) && !change.removed.contains(&saved.vk_key())
                    });
                }
                self.note(if change.liked {
                    "Добавлено в «Мою музыку ВК»"
                } else {
                    "Убрано из «Моей музыки ВК»"
                });
            }
            Err(error) => self.fail(error),
        }
        self.load_vk_library(0)
    }

    fn refresh_library(&mut self) {
        let Some(library) = &self.library else {
            return;
        };
        let playlist = match self.page {
            Page::Library(value) => value,
            _ => None,
        };
        match (library.tracks(playlist), library.playlists()) {
            (Ok(entries), Ok(playlists)) => {
                self.entries = entries;
                self.playlists = playlists;
            }
            (Err(error), _) | (_, Err(error)) => self.fail(format!("Ошибка библиотеки: {error}")),
        }
    }

    fn library_change(&mut self, result: rusqlite::Result<()>, note: &str) {
        match result {
            Ok(()) => {
                self.note(note);
                self.refresh_library();
            }
            Err(error) => self.fail(format!("Ошибка библиотеки: {error}")),
        }
    }

    fn note(&mut self, value: impl Into<String>) {
        self.status = value.into();
        self.error = false;
    }
    fn fail(&mut self, value: impl Into<String>) {
        self.status = value.into();
        self.error = true;
    }

    fn stream_status(&self) -> String {
        match self.audio.as_ref() {
            Some(audio) => match &audio.stream {
                Some(stream) if stream.recovering() => "Восстанавливаем аудиопоток…".into(),
                Some(stream) if !stream.buffering() => stream
                    .format()
                    .map_or_else(|| "ВК".into(), |format| format.label()),
                Some(stream) => stream.starting_label().into(),
                None => "Тестовый сигнал".into(),
            },
            None => String::new(),
        }
    }
}

fn merge_library_page(listing: &mut Option<LibraryPage>, page: LibraryPage, offset: u32) {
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

#[cfg(test)]
mod platform_tests {
    use super::*;
    use crate::source::demo_tracks;

    #[test]
    fn mute_restores_the_last_audible_volume() {
        let mut app = App::new(true);
        drop(app.handle(Message::Volume(0.42)));
        drop(app.handle(Message::ToggleMute));
        assert_eq!(app.volume, 0.);
        drop(app.handle(Message::ToggleMute));
        assert_eq!(app.volume, 0.42);

        drop(app.handle(Message::Volume(0.)));
        drop(app.handle(Message::ToggleMute));
        assert_eq!(app.volume, 0.42);
    }

    #[test]
    fn adding_from_the_player_selects_the_tracks_service_and_only_editable_playlists() {
        let mut app = App::new(true);
        let vk_track = demo_tracks().remove(0);
        let mut track = vk_track.clone();
        track.owner = youtube::OWNER.into();
        track.id = "JhulBGMA7G4".into();
        let mut playlist = source::demo_playlist("PLfixture", "Тестовый", false);
        playlist.owner = youtube::OWNER.into();
        playlist.access_key = Some("personal".into());
        playlist.editable = Some(true);
        app.show_player_screen(PlayerScreen::Track);
        drop(app.handle(Message::ChooseRemotePlaylist(track.clone())));

        assert_eq!(app.page, Page::Playlists);
        assert!(app.playlists_source.is_youtube());
        assert!(app.player_screen == PlayerScreen::Library);
        assert!(app.remote_playlist_track.as_ref().unwrap().same(&track));
        assert!(app.can_add_to_remote_playlist(&playlist, &track));
        assert!(!app.can_add_to_remote_playlist(&playlist, &vk_track));
        playlist.editable = Some(false);
        assert!(!app.can_add_to_remote_playlist(&playlist, &track));
        playlist.editable = Some(true);
        playlist.id = "LM".into();
        assert!(!app.can_add_to_remote_playlist(&playlist, &track));
    }

    #[test]
    fn player_title_opens_the_playback_playlist_or_the_album() {
        let mut app = App::new(true);
        let mut track = demo_tracks().remove(0);
        track.album = Some(Box::new(source::demo_playlist("album", "Альбом", true)));
        app.last_playback = Some(LastPlayback::new(
            track,
            Duration::ZERO,
            Some(PlaybackCollection::Local(library::FAVORITES)),
        ));
        app.show_player_screen(PlayerScreen::Queue);

        let (open, _) = app.player_collection_link().unwrap();
        drop(app.handle(open));
        assert_eq!(app.page, Page::Library(Some(library::FAVORITES)));
        assert!(app.player_screen == PlayerScreen::Library);

        app.last_playback.as_mut().unwrap().collection = None;
        let (open, _) = app.player_collection_link().unwrap();
        drop(app.handle(open));
        assert!(matches!(
            &app.catalogue.detail().unwrap().target,
            catalogue::Target::Playlist(album) if album.id == "album"
        ));
        drop(app.handle(Message::Catalogue(catalogue::Action::Back)));
        assert_eq!(app.page, Page::Library(Some(library::FAVORITES)));
    }

    #[test]
    fn switching_search_sources_rejects_late_results_and_keeps_the_queue() {
        let mut app = App::new(true);
        app.page = Page::Search;
        let tracks = demo_tracks();
        app.results.tracks.items = tracks.clone();
        app.queue.enqueue(tracks[0].clone(), None);
        let previous = app.search_generation;

        drop(app.handle(Message::SourceChanged(Page::Search, Platform::YouTube)));
        drop(app.handle(Message::SearchResult(
            previous,
            SearchKind::Tracks,
            Ok(SearchResults::Tracks(tracks)),
        )));

        assert!(app.search_source.is_youtube());
        assert!(app.results.tracks.items.is_empty());
        assert_eq!(app.queue.len(), 1);
    }

    #[test]
    fn queue_can_advance_to_youtube_after_vk_becomes_unavailable() {
        let mut app = App::new(true);
        app.source = Source::vk();
        let vk_track = demo_tracks().remove(0);
        let mut youtube = vk_track.clone();
        youtube.owner = youtube::OWNER.into();
        youtube.id = "JhulBGMA7G4".into();
        app.queue.enqueue(vk_track, None);
        app.queue.enqueue(youtube.clone(), None);
        app.queue.repeat = Repeat::All;

        assert!(
            app.advance_playable(true)
                .is_some_and(|track| track.same(&youtube))
        );
        assert_eq!(app.queue.len(), 0);
    }
}

#[cfg(test)]
mod favorite_tests {
    use super::*;

    #[test]
    fn unlike_clears_the_owned_copy_and_its_original_in_other_views() {
        let mut app = App::new(true);
        let mut original = source::demo_tracks().remove(0);
        original.owner = "-42".into();
        original.id = "3".into();
        let mut saved = original.clone();
        saved.owner = "9".into();
        saved.id = "6".into();
        saved.release_id = Some(original.vk_key());
        app.vk_library.listing = Some(LibraryPage {
            tracks: vec![saved.clone()],
            next_offset: None,
            total: Some(1),
        });
        assert!(app.is_favorite(&original));
        let add = FavoriteChange {
            liked: true,
            owned_copy: Some(saved.vk_key()),
            removed: vec![],
        };
        let _ = app.finish_favorite(original.clone(), Ok(add));
        saved.release_id = None;
        let remove = FavoriteChange {
            liked: false,
            owned_copy: None,
            removed: vec![saved.vk_key()],
        };
        let _ = app.finish_favorite(saved.clone(), Ok(remove));
        assert!(!app.is_favorite(&original));
        assert!(!app.is_favorite(&saved));
        assert!(app.vk_library.listing.unwrap().tracks.is_empty());
    }
}

#[cfg(test)]
mod auth_tests {
    use super::*;

    #[test]
    fn cancelled_qr_cannot_reappear_from_a_late_event() {
        let mut app = App::new(true);
        app.source = Source::vk();
        let generation = app.auth_generation;
        app.qr_code = Some(iced::widget::qr_code::Data::new("fixture").unwrap());
        app.challenge = Some("fixture".into());
        app.answer = "001234".into();
        let _ = app.update(Message::CancelAuth);
        let _ = app.update(Message::Auth(
            generation,
            AuthEvent::Qr {
                url: "https://qr.vk.ru/ca?q=fixture".into(),
                expires_in: 180,
            },
        ));
        assert!(app.qr_code.is_none());
        assert!(app.challenge.is_none());
        assert!(app.answer.is_empty());
        assert!(!app.source.online());
    }

    #[test]
    fn refreshing_qr_replaces_the_pending_login() {
        let mut app = App::new(true);
        app.source = Source::vk();
        let _first_task = app.connect(true);
        let first = app.auth_generation;
        assert!(app.auth.is_some());
        let _second_task = app.connect(true);
        assert!(app.auth.is_some());
        assert_ne!(app.auth_generation, first);
        app.cancel_auth();
    }
}

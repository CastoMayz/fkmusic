use crate::app::playlists::Action as Playlist;
use std::time::Duration;

use crate::{
    artwork::ArtworkKind,
    library::{DEFAULT_VOLUME, FAVORITES, LastPlayback, Library},
    model::{
        AccountProfile, ArtistPage, BrowseSource, FavoriteChange, LibraryPage, Page, Platform,
        PlaybackCollection, PlayerScreen, PlaylistPrompt, Repeat, SOUNDCLOUD_OWNER,
        SearchKind, SearchResults, Track, VkArtist, VkPlaylist, WaveCategory, WaveOption,
        WaveSettings, WaveSource, YOUTUBE_OWNER, checked_artwork, demo_playlist, demo_tracks,
        demo_wave_settings,
    },
    source::{AuthEvent, Source, soundcloud},
};

use super::{
    App, Message, Shortcut, WaveAction,
    catalogue::{self, Detail, POPULAR_PREVIEW},
    shortcuts::shortcut_from_event,
    transition::TrackSlide,
};

impl App {
    pub(crate) fn test_set_page(&mut self, page: Page) {
        self.page = page;
    }

    pub(crate) fn test_set_player_screen(&mut self, screen: PlayerScreen) {
        self.player_screen = screen;
    }

    pub(crate) fn test_clear_player_transition(&mut self) {
        self.player_transition = None;
    }

    pub(crate) fn test_has_player_transition(&self) -> bool {
        self.player_transition.is_some()
    }

    pub(crate) fn test_has_page_transition(&self) -> bool {
        self.page_transition.is_some()
    }

    pub(crate) fn test_set_track_slide(&mut self, slide: TrackSlide) {
        self.track_slide = Some(slide);
    }

    pub(crate) fn test_complete_artwork(
        &mut self,
        kind: ArtworkKind,
        url: String,
        handle: Option<iced::widget::image::Handle>,
    ) {
        self.artwork.complete(kind, url, handle);
    }

    pub(crate) fn test_catalogue_view_key(&self) -> u64 {
        self.catalogue.view_key()
    }

    pub(crate) fn test_catalogue_request_generation(&self) -> u64 {
        self.catalogue.request_generation()
    }

    pub(crate) fn test_set_mix_active(&mut self, active: bool) {
        self.mix.active = active;
    }

    pub(crate) fn test_set_player_track(&mut self, track: Track) {
        self.track = Some(track);
    }

    pub(crate) fn test_start_queue(&mut self, tracks: Vec<Track>) {
        self.queue.start(tracks, 0, None);
    }

    pub(crate) fn test_set_window_size(&mut self, size: iced::Size) {
        self.window_size = size;
    }

    pub(crate) fn test_seed_home_catalogue(
        &mut self,
        tracks: Vec<Track>,
        playlists: Vec<VkPlaylist>,
    ) {
        self.vk_library.listing = Some(LibraryPage {
            total: Some(tracks.len() as u32),
            tracks,
            next_offset: None,
        });
        let total = Some(playlists.len() as u32);
        let _ = self.catalogue_action(catalogue::Action::PlaylistsLoaded(
            0,
            0,
            Ok(crate::model::PlaylistPage {
                items: playlists,
                next_offset: None,
                total,
            }),
        ));
    }

    pub(crate) fn test_seed_search(
        &mut self,
        tracks: Vec<Track>,
        artists: Vec<VkArtist>,
        playlists: Vec<VkPlaylist>,
    ) {
        self.results.tracks.set_items(tracks);
        self.results.artists.set_items(artists);
        self.results.playlists.set_items(playlists);
        self.searched = true;
    }
}

#[test]
fn mute_restores_the_last_audible_volume() {
    let mut app = App::new(true);
    drop(app.handle(Message::Volume(0.42)));
    drop(app.handle(Message::ToggleMute));
    assert_eq!(app.levels.volume, 0.);
    drop(app.handle(Message::ToggleMute));
    assert_eq!(app.levels.volume, 0.42);

    drop(app.handle(Message::Volume(0.)));
    drop(app.handle(Message::ToggleMute));
    assert_eq!(app.levels.volume, 0.42);
}

#[test]
fn volume_and_mute_state_survive_app_restart() {
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let dir = TempDir(std::env::temp_dir().join(format!(
        "fkmusic-volume-test-{}-{}",
        std::process::id(),
        fastrand::u64(..)
    )));
    let reopen = || App::with_library(true, Library::open(&dir.0).map_err(|e| e.to_string()));

    {
        let mut app = reopen();
        assert_eq!(app.levels.volume, DEFAULT_VOLUME);
        drop(app.handle(Message::Volume(0.31)));
        drop(app.handle(Message::CommitVolume));
        assert_eq!(
            app.library
                .as_ref()
                .unwrap()
                .volume()
                .unwrap()
                .unwrap()
                .volume,
            0.31
        );
    }

    {
        let mut app = reopen();
        assert_eq!(app.levels.volume, 0.31);
        assert_eq!(app.levels.last_audible, 0.31);
        drop(app.handle(Message::ToggleMute));
        assert_eq!(app.levels.volume, 0.);
    }

    {
        let mut app = reopen();
        assert_eq!(app.levels.volume, 0.);
        assert_eq!(app.levels.last_audible, 0.31);
        drop(app.handle(Message::ToggleMute));
        assert_eq!(app.levels.volume, 0.31);
        drop(app.handle(Message::Volume(0.84)));
    }

    let app = reopen();
    assert_eq!(app.levels.volume, 0.84);
    assert_eq!(app.levels.last_audible, 0.84);
}

#[test]
fn adding_from_the_player_selects_the_tracks_service_and_only_editable_playlists() {
    let mut app = App::new(true);
    let vk_track = demo_tracks().remove(0);
    let mut track = vk_track.clone();
    track.owner = YOUTUBE_OWNER.into();
    track.id = "JhulBGMA7G4".into();
    let mut playlist = demo_playlist("PLfixture", "Тестовый", false);
    playlist.owner = YOUTUBE_OWNER.into();
    playlist.access_key = Some("personal".into());
    playlist.editable = Some(true);

    // Starting on Fk keeps Fk active so both local and platform playlists are shown.
    app.show_player_screen(PlayerScreen::Track);
    drop(app.handle(Message::Playlist(Playlist::ChooseRemote(track.clone()))));
    assert_eq!(app.page, Page::Playlists);
    assert!(app.playlists_source.is_fk());
    assert!(app.player_screen == PlayerScreen::Library);
    assert!(app.remote_playlist_track.as_ref().unwrap().same(&track));

    // Starting from another single-platform source switches Playlists to the track's service.
    app.playlists_source = BrowseSource::Vk;
    app.remote_playlist_track = None;
    app.show_player_screen(PlayerScreen::Track);
    drop(app.handle(Message::Playlist(Playlist::ChooseRemote(track.clone()))));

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
    track.album = Some(Box::new(demo_playlist("album", "Альбом", true)));
    let library = app.library.as_ref().unwrap();
    let entry = library.save(&track).unwrap();
    library.add_to(FAVORITES, entry).unwrap();
    app.refresh_library();
    app.last_playback = Some(LastPlayback::new(
        track,
        Duration::ZERO,
        Some(PlaybackCollection::Local(FAVORITES)),
    ));
    app.show_player_screen(PlayerScreen::Queue { from_track: false });

    let (open, _) = app.player_collection_link().unwrap();
    drop(app.handle(open));
    assert_eq!(app.page, Page::Library(Some(FAVORITES)));
    assert!(app.player_screen == PlayerScreen::Library);

    app.last_playback.as_mut().unwrap().collection = None;
    let (open, _) = app.player_collection_link().unwrap();
    drop(app.handle(open));
    assert!(matches!(
        &app.catalogue.detail().unwrap().target,
        catalogue::Target::Playlist(album) if album.id == "album"
    ));
    drop(app.handle(Message::Catalogue(catalogue::Action::Back)));
    assert_eq!(app.page, Page::Library(Some(FAVORITES)));
}

#[test]
fn switching_search_sources_rejects_late_results_and_keeps_the_queue() {
    let mut app = App::new(true);
    app.page = Page::Search;
    let tracks = demo_tracks();
    app.results.tracks.set_items(tracks.clone());
    app.queue.enqueue(tracks[0].clone(), None);
    let previous = app.search_generation;

    drop(app.handle(Message::SourceChanged(Page::Search, BrowseSource::YouTube)));
    drop(app.handle(Message::SearchResult(
        previous,
        0,
        SearchKind::Tracks,
        Ok(SearchResults::Tracks(tracks)),
    )));

    assert!(app.search_source.is_youtube());
    assert!(app.results.tracks.is_empty());
    assert_eq!(app.queue.len(), 1);
}

#[test]
fn queue_can_advance_to_youtube_after_vk_becomes_unavailable() {
    let mut app = App::new(true);
    app.source = Source::vk();
    let vk_track = demo_tracks().remove(0);
    let mut youtube = vk_track.clone();
    youtube.owner = YOUTUBE_OWNER.into();
    youtube.id = "JhulBGMA7G4".into();
    app.queue.enqueue(vk_track, None);
    app.queue.enqueue(youtube.clone(), None);
    app.queue.change_repeat(crate::queue::RepeatChange::Set(Repeat::All));

    assert!(
        app.advance_playable(true)
            .is_some_and(|track| track.same(&youtube))
    );
    assert_eq!(app.queue.len(), 0);
}

#[test]
fn unlike_clears_the_owned_copy_and_its_original_in_other_views() {
    let mut app = App::new(true);
    let mut original = demo_tracks().remove(0);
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
    assert!(app.vk_library.listing.as_ref().unwrap().tracks.is_empty());
}

#[test]
fn cancelled_qr_cannot_reappear_from_a_late_event() {
    let mut app = App::new(true);
    app.source = Source::vk();
    let generation = app.login.generation();
    drop(app.handle(Message::Auth(generation, AuthEvent::Qr { url: "fixture".into(), expires_in: 180 })));
    drop(app.handle(Message::Auth(generation, AuthEvent::Challenge("fixture".into()))));
    drop(app.handle(Message::Answer("001234".into())));
    assert!(app.accounts_view().qr_code.is_some());
    let _ = app.update(Message::CancelAuth);
    let _ = app.update(Message::Auth(
        generation,
        AuthEvent::Qr {
            url: "https://qr.vk.ru/ca?q=fixture".into(),
            expires_in: 180,
        },
    ));
    assert!(app.accounts_view().qr_code.is_none());
    assert!(app.accounts_view().challenge.is_none());
    assert!(app.accounts_view().answer.is_empty());
    assert!(!app.source.online());
}

#[test]
fn idle_notices_expire_can_be_replaced_and_dismissed() {
    let mut app = App::new(true);
    app.note("Добавлено в очередь");
    let deadline = app.notice().unwrap().expires;
    drop(app.handle(Message::Tick(deadline - Duration::from_millis(1))));
    assert!(app.notice().is_some());
    app.fail("Ошибка воспроизведения");
    drop(app.handle(Message::Tick(deadline)));
    let error = app.notice().unwrap();
    assert!(error.error);
    let expires = error.expires;
    drop(app.handle(Message::Tick(expires)));
    assert!(app.notice().is_none());

    app.note("Плейлист создан");
    drop(app.handle(Message::DismissNotice));
    assert!(app.notice().is_none());
}

#[test]
fn vk_login_messages_are_independent_of_player_notifications() {
    let mut app = App::new(true);
    app.source = Source::vk();
    app.note("Убрано из локального избранного");
    drop(app.connect(false));
    assert_eq!(
        app.accounts_view().vk_error,
        Some("Введи логин и пароль ВК")
    );
    drop(app.connect(true));
    let generation = app.login.generation();
    assert!(app.accounts_view().vk_error.is_none());
    drop(app.handle(Message::Auth(
        generation,
        AuthEvent::Status("Подтверди вход".into()),
    )));
    app.fail("Ошибка плеера");
    assert_eq!(app.accounts_view().vk_auth_status, Some("Подтверди вход"));
    drop(app.handle(Message::Auth(
        generation,
        AuthEvent::Done(Err("Код истёк".into())),
    )));
    assert!(app.accounts_view().vk_auth_status.is_none());
    assert_eq!(app.accounts_view().vk_error, Some("Код истёк"));
    assert_eq!(app.notice().unwrap().text, "Ошибка плеера");
}

#[test]
fn refreshing_qr_replaces_the_pending_login() {
    let mut app = App::new(true);
    app.source = Source::vk();
    let _first_task = app.connect(true);
    let first = app.login.generation();
    assert!(app.login.active());
    let _second_task = app.connect(true);
    assert!(app.login.active());
    assert_ne!(app.login.generation(), first);
    app.cancel_auth();
}

#[test]
fn starting_a_playlist_waits_for_all_pages_and_preserves_selection() {
    let mut app = App::new(true);
    let mut tracks = demo_tracks();
    let last = tracks.pop().unwrap();
    let selected = tracks[1].clone();
    let mut detail = Detail::new(catalogue::Target::Playlist(demo_playlist(
        "1", "Fixture", false,
    )));
    detail.tracks = Some(LibraryPage {
        tracks,
        next_offset: Some(2),
        total: Some(3),
    });
    app.page = Page::Detail;
    app.catalogue.push_test_detail(detail);

    let _fetch = app.play_catalogue_list(Some(1));
    assert!(app.track.is_none());
    assert_eq!(app.catalogue.detail().unwrap().pending_play, Some(Some(1)));
    let generation = app.catalogue.request_generation();
    let _play = app.catalogue_action(catalogue::Action::TracksLoaded(
        generation,
        2,
        Ok(LibraryPage {
            tracks: vec![last.clone()],
            next_offset: None,
            total: Some(3),
        }),
    ));

    assert!(app.track.as_ref().unwrap().same(&selected));
    assert!(app.queue.next_track().unwrap().same(&last));
    assert_eq!(app.catalogue.detail().unwrap().pending_play, None);
}

#[test]
fn back_restores_artist_and_rejects_late_tracks_from_release() {
    let mut app = App::new(true);
    app.page = Page::Search;
    let artist = demo_tracks()[0].artist_links().remove(0);
    let _first = app.catalogue_action(catalogue::Action::Open(catalogue::Target::Artist(
        artist.clone(),
    )));
    let generation = app.catalogue.request_generation();
    let _loaded = app.catalogue_action(catalogue::Action::ArtistLoaded(
        generation,
        Ok(ArtistPage {
            artist,
            bio: None,
            tracks: demo_tracks().into_iter().cycle().take(6).collect(),
            releases: vec![demo_playlist("2", "Fixture", true)],
        }),
    ));
    assert_eq!(
        app.catalogue.detail().unwrap().popular_tracks().len(),
        POPULAR_PREVIEW
    );
    let _expanded = app.catalogue_action(catalogue::Action::ExpandPopular);
    assert_eq!(app.catalogue.detail().unwrap().popular_tracks().len(), 6);
    let _scroll = app.catalogue_action(catalogue::Action::ArtistScroll(130.));
    let _second = app.catalogue_action(catalogue::Action::Open(catalogue::Target::Playlist(
        demo_playlist("2", "Fixture", true),
    )));
    let stale = app.catalogue.request_generation();
    let _back = app.catalogue_action(catalogue::Action::Back);
    let _ignored = app.catalogue_action(catalogue::Action::TracksLoaded(
        stale,
        0,
        Ok(LibraryPage {
            tracks: demo_tracks(),
            next_offset: None,
            total: Some(3),
        }),
    ));

    let detail = app.catalogue.detail().unwrap();
    assert!(matches!(detail.target, catalogue::Target::Artist(_)));
    assert!(detail.tracks.is_none());
    assert_eq!(detail.popular_tracks().len(), 6);
    assert_eq!(app.catalogue.top_artist_scroll(), 130.);
    let _origin = app.catalogue_action(catalogue::Action::Back);
    assert_eq!(app.page, Page::Search);
    assert!(app.catalogue.detail().is_none());
}

#[test]
fn shortcuts_map_keys_layouts_and_respect_captured_inputs() {
    use iced::event::Status;
    use iced::keyboard::{
        Event as KeyEvent, Key, Location, Modifiers,
        key::{Code, Named, Physical},
    };

    let press = |key: Key, physical_key: Physical, modifiers: Modifiers, repeat: bool| {
        iced::Event::Keyboard(KeyEvent::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key,
            location: Location::Standard,
            modifiers,
            text: None,
            repeat,
        })
    };

    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::Space),
                Physical::Code(Code::Space),
                Modifiers::empty(),
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::TogglePlay)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::Space),
                Physical::Code(Code::Space),
                Modifiers::empty(),
                false
            ),
            Status::Captured
        ),
        None
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::ArrowLeft),
                Physical::Code(Code::ArrowLeft),
                Modifiers::empty(),
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::SeekStep(-1))
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::ArrowRight),
                Physical::Code(Code::ArrowRight),
                Modifiers::empty(),
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::SeekStep(1))
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::ArrowLeft),
                Physical::Code(Code::ArrowLeft),
                Modifiers::SHIFT,
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::Previous)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::ArrowRight),
                Physical::Code(Code::ArrowRight),
                Modifiers::SHIFT,
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::Next)
    );
    // Russian keyboard layout falls back to physical key codes.
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Character("ь".into()),
                Physical::Code(Code::KeyM),
                Modifiers::empty(),
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::ToggleMute)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Character("а".into()),
                Physical::Code(Code::KeyF),
                Modifiers::empty(),
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::TogglePlayer)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Character("д".into()),
                Physical::Code(Code::KeyL),
                Modifiers::empty(),
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::ToggleLyrics)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Character("й".into()),
                Physical::Code(Code::KeyQ),
                Modifiers::empty(),
                false
            ),
            Status::Ignored
        ),
        Some(Shortcut::ToggleQueue)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Character("л".into()),
                Physical::Code(Code::KeyK),
                Modifiers::CTRL,
                false
            ),
            Status::Captured
        ),
        Some(Shortcut::Search)
    );
    // Repeated key presses are ignored.
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::ArrowRight),
                Physical::Code(Code::ArrowRight),
                Modifiers::empty(),
                true
            ),
            Status::Ignored
        ),
        None
    );
}

#[test]
fn shortcuts_control_screens_seek_mute_and_search() {
    let mut app = App::new(true);
    let window = iced::window::Id::unique();
    app.window = Some(window);

    let track = demo_tracks().into_iter().next().unwrap();
    app.save_playback(LastPlayback::new(track, Duration::from_secs(10), None));

    // Seek +5s and -5s (clamped to 0).
    drop(app.handle(Message::Shortcut(window, Shortcut::Seek(5))));
    assert_eq!(app.player_position(), Duration::from_secs(15));
    drop(app.handle(Message::Shortcut(window, Shortcut::Seek(-20))));
    assert_eq!(app.player_position(), Duration::ZERO);

    // Mute toggles volume cleanly.
    let initial_volume = app.levels.volume;
    drop(app.handle(Message::Shortcut(window, Shortcut::ToggleMute)));
    assert_eq!(app.levels.volume, 0.);
    drop(app.handle(Message::Shortcut(window, Shortcut::ToggleMute)));
    assert_eq!(app.levels.volume, initial_volume);

    // F toggles expanded player, L/Q toggle lyrics and queue while keeping back stack.
    drop(app.handle(Message::Shortcut(window, Shortcut::TogglePlayer)));
    assert_eq!(app.player_screen, PlayerScreen::Track);
    drop(app.handle(Message::Shortcut(window, Shortcut::ToggleLyrics)));
    assert_eq!(
        app.player_screen,
        PlayerScreen::Lyrics { from_track: true }
    );
    drop(app.handle(Message::Shortcut(window, Shortcut::ToggleLyrics)));
    assert_eq!(app.player_screen, PlayerScreen::Track);
    drop(app.handle(Message::Shortcut(window, Shortcut::ToggleQueue)));
    assert_eq!(
        app.player_screen,
        PlayerScreen::Queue { from_track: true }
    );
    drop(app.handle(Message::Shortcut(window, Shortcut::ToggleQueue)));
    assert_eq!(app.player_screen, PlayerScreen::Track);

    // Ctrl+K jumps straight to Search from the expanded player.
    drop(app.handle(Message::Shortcut(window, Shortcut::Search)));
    assert_eq!(app.player_screen, PlayerScreen::Library);
    assert_eq!(app.page, Page::Search);

    // F collapses/expands from Library too.
    drop(app.handle(Message::Shortcut(window, Shortcut::TogglePlayer)));
    assert_eq!(app.player_screen, PlayerScreen::Track);
    drop(app.handle(Message::Shortcut(window, Shortcut::TogglePlayer)));
    assert_eq!(app.player_screen, PlayerScreen::Library);

    // Plain shortcuts are ignored while a playlist prompt is open, while Esc closes it.
    app.playlist_prompt = Some(PlaylistPrompt::DeleteLocal { id: 1 });
    drop(app.handle(Message::Shortcut(window, Shortcut::TogglePlayer)));
    assert_eq!(app.player_screen, PlayerScreen::Library);
    drop(app.handle(Message::Shortcut(window, Shortcut::Escape)));
    assert!(app.playlist_prompt.is_none());
}

#[test]
fn home_actions_switch_platform_and_scale_layout_for_wide_windows() {
    use super::transition::{
        home_playlist_limit, home_track_columns, home_track_limit, playlist_grid_columns,
    };

    let mut app = App::new(true);
    let tracks = demo_tracks();
    app.test_seed_home_catalogue(tracks.clone(), vec![demo_playlist("1", "Mix", false)]);

    drop(app.handle(Message::OpenLibrary(Platform::YouTube)));
    assert_eq!(app.page, Page::Music);
    assert!(app.library_source.is_youtube());

    drop(app.handle(Message::OpenPlaylists(Platform::Vk)));
    assert_eq!(app.page, Page::Playlists);
    assert!(!app.playlists_source.is_youtube());

    drop(app.handle(Message::Page(Page::Home)));
    drop(app.handle(Message::PlayPlatformLibrary(Platform::Vk, Some(1))));
    assert!(app.track.as_ref().unwrap().same(&tracks[1]));

    // Content width excludes navigation and page margins.
    let content = |width| super::transition::page_content_width(width, app.sidebar_width());
    assert_eq!(home_track_columns(content(870.)), 1);
    assert_eq!(home_track_columns(content(1100.)), 1);
    assert_eq!(home_track_columns(content(1920.)), 2);
    assert_eq!(home_track_columns(content(2560.)), 2);

    assert_eq!(playlist_grid_columns(content(870.)), 3);
    assert_eq!(playlist_grid_columns(content(1100.)), 4);
    assert_eq!(playlist_grid_columns(content(1920.)), 8);
    assert_eq!(playlist_grid_columns(content(2560.)), 11);

    let full_hd = iced::Size::new(content(1920.), 1080.);
    let qhd = iced::Size::new(content(2560.), 1440.);
    assert_eq!(home_track_limit(full_hd, true), 12);
    assert_eq!(home_track_limit(full_hd, false), 16);
    assert_eq!(home_playlist_limit(full_hd, false), 8);
    assert_eq!(home_playlist_limit(qhd, true), 22);
}

#[test]
fn settings_persist_appearance_icon_resolution_seek_step_and_startup_options() {
    use super::settings::Action as SettingsAction;
    use crate::{
        artwork::ArtworkKind,
        desktop::IconVariant,
        model::{AccentColor, AppIconChoice, CloseBehavior, SettingsTab, ThemeBase},
    };

    let mut app = App::new(true);
    assert_eq!(app.settings_view().tab, SettingsTab::Playback);
    assert_eq!(app.resolved_icon(), IconVariant::Crimson);

    // MatchTheme icon follows accent color automatically.
    drop(app.handle(Message::Settings(SettingsAction::SetAccent(
        AccentColor::Blue,
    ))));
    assert_eq!(app.resolved_icon(), IconVariant::Blue);
    assert_eq!(
        app.tray_snapshot(app.resolved_icon()).icon,
        IconVariant::Blue
    );

    // Explicit icon choice overrides accent matching.
    drop(app.handle(Message::Settings(SettingsAction::SetIcon(
        AppIconChoice::Monochrome,
    ))));
    assert_eq!(app.resolved_icon(), IconVariant::Monochrome);
    drop(app.handle(Message::Settings(SettingsAction::SetAccent(
        AccentColor::Violet,
    ))));
    assert_eq!(app.resolved_icon(), IconVariant::Monochrome);

    // SeekStep uses configured seek_step_secs.
    let track = demo_tracks().remove(0);
    app.last_playback = Some(LastPlayback::new(track, Duration::from_secs(0), None));
    let window = iced::window::Id::unique();
    app.window = Some(window);
    drop(app.handle(Message::Settings(SettingsAction::SetSeekStep(15))));
    drop(app.handle(Message::Shortcut(window, Shortcut::SeekStep(1))));
    assert_eq!(app.player_position(), Duration::from_secs(15));

    // Disabling animations clears active transitions and reports disabled.
    app.show_player_screen(PlayerScreen::Track);
    assert!(app.player_transition.is_some());
    drop(app.handle(Message::Settings(SettingsAction::SetAnimations(false))));
    assert!(!app.animations_enabled());
    assert!(app.player_transition.is_none());

    // Clearing artwork cache resets cached images.
    let url = "https://okcdn.ru/test-cover.jpg".to_owned();
    app.test_complete_artwork(
        ArtworkKind::Thumbnail,
        url,
        Some(iced::widget::image::Handle::from_rgba(2, 2, vec![255; 16])),
    );
    assert_eq!(app.settings_view().artwork_cached, 1);
    drop(app.handle(Message::Settings(SettingsAction::ClearArtworkCache)));
    assert_eq!(app.settings_view().artwork_cached, 0);

    // Restarting with restore_last_track = false skips loading saved playback and keeps settings.
    drop(app.handle(Message::Settings(SettingsAction::SetThemeBase(
        ThemeBase::Light,
    ))));
    drop(app.handle(Message::Settings(SettingsAction::SetRestoreLastTrack(
        false,
    ))));
    drop(app.handle(Message::Settings(SettingsAction::SetDefaultSource(
        BrowseSource::YouTube,
    ))));
    drop(app.handle(Message::Settings(SettingsAction::SetCloseBehavior(
        CloseBehavior::Quit,
    ))));

    let library = app.library.take().unwrap();
    let restarted = App::with_library(false, Ok(library));
    assert!(restarted.last_playback.is_none());
    assert_eq!(restarted.appearance(), (ThemeBase::Light, AccentColor::Violet));
    assert_eq!(restarted.resolved_icon(), IconVariant::Monochrome);
    assert_eq!(restarted.wave_source, WaveSource::YouTube);
    assert_eq!(restarted.search_source, BrowseSource::YouTube);
    assert_eq!(restarted.library_source, BrowseSource::YouTube);
    assert_eq!(restarted.playlists_source, BrowseSource::YouTube);
    assert_eq!(restarted.settings.close_behavior, CloseBehavior::Quit);
}

#[test]
fn soundcloud_source_switch_catalogue_queue_and_account_flow() {
    use super::accounts::Action as AccountAction;
    use super::settings::Action as SettingsAction;

    assert!(checked_artwork("https://i1.sndcdn.com/artworks-abc-t500x500.jpg").is_some());

    let mut app = App::with_library(false, Library::demo().map_err(|e| e.to_string()));
    assert!(!app.source.online());

    // SoundCloud tracks are playable and browsable without VK login.
    let mut sc_track = demo_tracks().remove(0);
    sc_track.owner = SOUNDCLOUD_OWNER.into();
    sc_track.id = "2436625212".into();
    assert_eq!(sc_track.platform(), Platform::SoundCloud);
    assert!(app.can_play(&sc_track));

    // Switch search to SoundCloud and verify default platform persists.
    drop(app.handle(Message::Page(Page::Search)));
    drop(app.handle(Message::SourceChanged(Page::Search, BrowseSource::SoundCloud)));
    assert_eq!(app.search_source, BrowseSource::SoundCloud);

    // SoundCloud artist detail opens without VK session.
    let sc_artist = VkArtist {
        id: Some("92178034".into()),
        name: "Untitled Burial".into(),
        artwork: None,
        platform: Platform::SoundCloud,
    };
    drop(app.handle(Message::Catalogue(catalogue::Action::Open(
        catalogue::Target::Artist(sc_artist),
    ))));
    assert_eq!(app.page, Page::Detail);
    assert!(
        app.catalogue
            .detail()
            .is_some_and(|detail| detail.target.platform().is_soundcloud())
    );

    // Disconnecting VK preserves SoundCloud tracks in the shared queue and open detail.
    let mut vk_track = demo_tracks().remove(1);
    vk_track.owner = "123".into();
    vk_track.id = "456".into();
    app.queue.start(vec![vk_track, sc_track.clone()], 0, None);
    drop(app.handle(Message::Disconnect));
    let queued: Vec<_> = app.queue.tracks().collect();
    assert_eq!(queued.len(), 1);
    assert!(queued[0].is_soundcloud());
    assert!(app.catalogue.detail().is_some());

    // Liking a SoundCloud track works locally without a SoundCloud account.
    assert!(!app.is_favorite(&sc_track));
    drop(app.handle(Message::Favorite(sc_track.clone())));
    assert!(app.is_favorite(&sc_track));
    assert!(
        app.music_view()
            .sc_tracks
            .iter()
            .any(|track| track.same(&sc_track))
    );
    assert!(
        app.music_view()
            .fk_tracks
            .iter()
            .any(|track| track.same(&sc_track))
    );

    // Connecting SoundCloud account enables editable playlists.
    let mut sc_playlist = demo_playlist("99", "Late Night SC", false);
    sc_playlist.owner = SOUNDCLOUD_OWNER.into();
    sc_playlist.editable = Some(true);
    assert!(!app.can_edit_remote_playlist(&sc_playlist));

    let connection = soundcloud::Connection {
        session: serde_json::json!({"oauth_token": "2-test-token-1234567890"}),
        user_id: "777".into(),
        profile: AccountProfile {
            name: "SC User".into(),
            artwork: None,
        },
    };
    drop(app.handle(Message::Accounts(AccountAction::SoundCloudRestored(Ok(
        Some(connection.clone()),
    )))));
    assert!(app.service_status().soundcloud_connected);
    assert!(app.can_edit_remote_playlist(&sc_playlist));
    assert!(app.can_add_to_remote_playlist(&sc_playlist, &sc_track));

    // Setting SoundCloud as default source and local favorite persist across restart.
    drop(app.handle(Message::Settings(SettingsAction::SetDefaultSource(
        BrowseSource::SoundCloud,
    ))));
    let library = app.library.take().unwrap();
    let mut restarted = App::with_library(false, Ok(library));
    assert_eq!(restarted.wave_source, WaveSource::SoundCloud);
    assert_eq!(restarted.search_source, BrowseSource::SoundCloud);
    assert_eq!(restarted.library_source, BrowseSource::SoundCloud);
    assert_eq!(restarted.playlists_source, BrowseSource::SoundCloud);
    assert!(restarted.is_favorite(&sc_track));
    assert!(
        restarted
            .music_view()
            .sc_tracks
            .iter()
            .any(|track| track.same(&sc_track))
    );

    // Unliking locally suppresses SoundCloud liked IDs and library resyncs.
    drop(restarted.handle(Message::Favorite(sc_track.clone())));
    assert!(!restarted.is_favorite(&sc_track));
    assert!(restarted.music_view().sc_tracks.is_empty());

    drop(
        restarted.handle(Message::Accounts(AccountAction::SoundCloudRestored(Ok(
            Some(connection),
        )))),
    );
    let generation = restarted.accounts.soundcloud_generation;
    drop(
        restarted.handle(Message::Accounts(AccountAction::SoundCloudLikedIdsLoaded(
            generation,
            Ok(vec![sc_track.id.clone()]),
        ))),
    );
    drop(
        restarted.handle(Message::Accounts(AccountAction::SoundCloudLibraryLoaded(
            0,
            0,
            Ok(LibraryPage {
                tracks: vec![sc_track.clone()],
                next_offset: None,
                total: Some(1),
            }),
        ))),
    );
    assert!(!restarted.is_favorite(&sc_track));
    assert!(
        !restarted
            .music_view()
            .sc_tracks
            .iter()
            .any(|track| track.same(&sc_track))
    );
}

#[test]
fn wave_sources_and_tuning_options_switch_select_and_reset() {
    let mut app = App::with_library(false, Library::demo().map_err(|e| e.to_string()));
    assert_eq!(app.wave_source, WaveSource::Fk);
    assert!(app.wave_view().settings_loaded);
    assert_eq!(app.wave_view().categories.len(), 3);

    // Universal Fk wave allows selecting options across mood, diversity, and language independently.
    drop(app.handle(Message::Wave(WaveAction::ToggleSettings)));
    assert!(app.wave_view().settings_open);
    drop(app.handle(Message::Wave(WaveAction::ToggleOption {
        source: WaveSource::Fk,
        category: "mood".into(),
        option: "calm".into(),
    })));
    drop(app.handle(Message::Wave(WaveAction::ToggleOption {
        source: WaveSource::Fk,
        category: "diversity".into(),
        option: "discovery".into(),
    })));
    drop(app.handle(Message::Wave(WaveAction::ToggleOption {
        source: WaveSource::Fk,
        category: "language".into(),
        option: "ru".into(),
    })));
    assert_eq!(
        app.wave_view().selected_labels,
        vec!["Спокойно", "Новое", "Русский"]
    );

    // Switch wave source to YouTube Music and load settings.
    drop(app.handle(Message::Wave(WaveAction::SelectSource(WaveSource::YouTube))));
    assert_eq!(app.wave_source, WaveSource::YouTube);
    assert!(app.wave_view().settings_open);

    // Feed YouTube Music mood/genre settings.
    let yt_gen = app.wave_tuning.get(WaveSource::YouTube).unwrap().generation;
    let yt_settings = WaveSettings {
        mix_id: None,
        categories: vec![
            WaveCategory {
                id: "Настроения".into(),
                title: "Настроения".into(),
                multi: false,
                options: vec![
                    WaveOption {
                        id: "sad_params".into(),
                        title: "Грустная".into(),
                        selected: false,
                    },
                    WaveOption {
                        id: "happy_params".into(),
                        title: "Весёлая".into(),
                        selected: false,
                    },
                ],
            },
            WaveCategory {
                id: "Жанры".into(),
                title: "Жанры".into(),
                multi: false,
                options: vec![WaveOption {
                    id: "rock_params".into(),
                    title: "Рок".into(),
                    selected: false,
                }],
            },
        ],
    };
    drop(app.handle(Message::Wave(WaveAction::SettingsLoaded(
        WaveSource::YouTube,
        yt_gen,
        Ok(yt_settings),
    ))));
    assert!(app.wave_view().settings_loaded);
    assert_eq!(app.wave_view().categories.len(), 2);

    // Selecting a YouTube mood and then a genre replaces the single active station.
    drop(app.handle(Message::Wave(WaveAction::ToggleOption {
        source: WaveSource::YouTube,
        category: "Настроения".into(),
        option: "sad_params".into(),
    })));
    assert_eq!(app.wave_view().selected_labels, vec!["Грустная"]);

    drop(app.handle(Message::Wave(WaveAction::ToggleOption {
        source: WaveSource::YouTube,
        category: "Жанры".into(),
        option: "rock_params".into(),
    })));
    assert_eq!(app.wave_view().selected_labels, vec!["Рок"]);

    // Starting wave locks in active_options; changing options marks tuning dirty.
    drop(app.handle(Message::Wave(WaveAction::Start)));
    let mix_gen = app.mix.generation;
    let mut yt_track = demo_tracks().remove(0);
    yt_track.owner = YOUTUBE_OWNER.into();
    yt_track.id = "dQw4w9WgXcQ".into();
    drop(app.handle(Message::MixResult(mix_gen, None, true, Ok(vec![yt_track]))));
    assert!(app.wave_view().active);
    assert_eq!(app.wave_view().active_source, WaveSource::YouTube);
    assert!(!app.wave_view().tuning_dirty);

    drop(app.handle(Message::Wave(WaveAction::ToggleOption {
        source: WaveSource::YouTube,
        category: "Настроения".into(),
        option: "happy_params".into(),
    })));
    assert!(app.wave_view().tuning_dirty);

    drop(app.handle(Message::Wave(WaveAction::ResetOptions(WaveSource::YouTube))));
    assert!(app.wave_view().selected_labels.is_empty());

    // VK allows selecting options in multiple categories independently.
    let mut demo = App::new(true);
    drop(demo.handle(Message::Wave(WaveAction::SelectSource(WaveSource::Vk))));
    drop(demo.handle(Message::Wave(WaveAction::ToggleSettings)));
    let vk_gen = demo.wave_tuning.get(WaveSource::Vk).unwrap().generation;
    drop(demo.handle(Message::Wave(WaveAction::SettingsLoaded(
        WaveSource::Vk,
        vk_gen,
        Ok(demo_wave_settings()),
    ))));
    drop(demo.handle(Message::Wave(WaveAction::ToggleOption {
        source: WaveSource::Vk,
        category: "mood".into(),
        option: "sad".into(),
    })));
    drop(demo.handle(Message::Wave(WaveAction::ToggleOption {
        source: WaveSource::Vk,
        category: "language".into(),
        option: "ru".into(),
    })));
    assert_eq!(demo.wave_view().selected_labels, vec!["Грустно", "Русский"]);
}

#[test]
fn fk_browse_source_unifies_music_playlists_and_search() {
    let mut app = App::new(true);
    let tracks = demo_tracks();
    {
        let library = app.library.as_ref().unwrap();
        let t0 = library.save(&tracks[0]).unwrap();
        let t1 = library.save(&tracks[1]).unwrap();
        let pl = library.create_playlist("Ночной микс").unwrap();
        library.add_to(pl, t0).unwrap();
        library.add_to(FAVORITES, t1).unwrap();
    }
    app.refresh_library();

    // Fk in My Music merges and deduplicates local and connected tracks.
    let mut yt_dup = tracks[0].clone();
    yt_dup.owner = YOUTUBE_OWNER.into();
    yt_dup.id = "yt_dup".into();
    let mut yt_unique = tracks[0].clone();
    yt_unique.owner = YOUTUBE_OWNER.into();
    yt_unique.id = "yt_unique".into();
    yt_unique.title = "Уникальный YT".into();
    yt_unique.artist = "YT Artist".into();
    app.accounts.youtube = Some(crate::youtube::Connection {
        headers: serde_json::json!({}),
        profile: AccountProfile {
            name: "YT".into(),
            artwork: None,
        },
    });
    drop(app.handle(Message::Accounts(super::accounts::Action::LibraryLoaded(
        0,
        0,
        Ok(LibraryPage {
            tracks: vec![yt_dup.clone(), yt_unique.clone()],
            next_offset: None,
            total: Some(2),
        }),
    ))));
    app.vk_library.listing = Some(LibraryPage {
        tracks: vec![tracks[2].clone()],
        next_offset: None,
        total: Some(1),
    });

    drop(app.handle(Message::Page(Page::Music)));
    assert_eq!(app.library_source, BrowseSource::Fk);
    let unified = app.music_view().fk_tracks;
    assert_eq!(unified.len(), 4);
    assert!(unified.iter().any(|t| t.same(&yt_unique)));
    assert!(!unified.iter().any(|t| t.same(&yt_dup)));

    // Fk in Playlists creates a local playlist and transitions into it.
    drop(app.handle(Message::Page(Page::Playlists)));
    assert_eq!(app.playlists_source, BrowseSource::Fk);
    drop(app.handle(Message::Playlist(Playlist::LocalName("Дорога".into()))));
    drop(app.handle(Message::Playlist(Playlist::CreateLocal)));
    assert!(matches!(app.page, Page::Library(Some(_))));

    // Fk in Search does not fire network search on keystrokes, and matches local tracks & playlists on submit.
    drop(app.handle(Message::Page(Page::Search)));
    assert_eq!(app.search_source, BrowseSource::Fk);
    drop(app.handle(Message::Query(tracks[0].title.to_lowercase())));
    assert!(!app.search_view().searched);
    drop(app.handle(Message::Search));
    assert!(app.search_view().searched);
    assert_eq!(app.search_view().tracks.len(), 1);
    assert_eq!(app.search_view().tracks.visible(4)[0].title, tracks[0].title);

    drop(app.handle(Message::Query("ночной".into())));
    drop(app.handle(Message::Search));
    assert_eq!(app.search_view().local_playlists.len(), 1);
    assert_eq!(app.search_view().local_playlists[0].1, "Ночной микс");
}

#[test]
fn last_selected_sources_and_preload_setting_persist_across_restart() {
    use super::settings::Action as SettingsAction;

    let mut app = App::with_library(false, Library::demo().map_err(|e| e.to_string()));
    drop(app.handle(Message::Wave(WaveAction::SelectSource(WaveSource::SoundCloud))));
    drop(app.handle(Message::Page(Page::Music)));
    drop(app.handle(Message::SourceChanged(Page::Music, BrowseSource::YouTube)));
    drop(app.handle(Message::Page(Page::Playlists)));
    drop(app.handle(Message::SourceChanged(Page::Playlists, BrowseSource::Vk)));
    drop(app.handle(Message::Page(Page::Search)));
    drop(app.handle(Message::SourceChanged(Page::Search, BrowseSource::SoundCloud)));
    drop(app.handle(Message::Settings(SettingsAction::SetPreloadAdjacentTracks(
        false,
    ))));
    assert!(!app.settings.preload_adjacent_tracks);
    let _ = app.prepare_adjacent_streams();
    assert!(app.preparations.is_empty());

    let library = app.library.take().unwrap();
    let restarted = App::with_library(false, Ok(library));
    assert_eq!(restarted.wave_source, WaveSource::SoundCloud);
    assert_eq!(restarted.library_source, BrowseSource::YouTube);
    assert_eq!(restarted.playlists_source, BrowseSource::Vk);
    assert_eq!(restarted.search_source, BrowseSource::SoundCloud);
    assert!(!restarted.settings.preload_adjacent_tracks);
}

#[test]
fn add_to_local_playlist_saves_remote_track_from_fk_picker() {
    let mut app = App::new(true);
    let playlist_id = app
        .library
        .as_ref()
        .unwrap()
        .create_playlist("Микс")
        .unwrap();
    app.refresh_library();

    let mut yt_track = demo_tracks().remove(0);
    yt_track.owner = YOUTUBE_OWNER.into();
    yt_track.id = "remote-1".into();
    yt_track.title = "Кросс-трек".into();

    drop(app.handle(Message::Playlist(Playlist::ChooseRemote(yt_track.clone()))));
    assert_eq!(app.page, Page::Playlists);
    assert_eq!(app.playlists_source, BrowseSource::Fk);
    assert!(app.remote_playlist_track.is_some());

    drop(app.handle(Message::Playlist(Playlist::AddToLocal(playlist_id))));
    assert!(app.remote_playlist_track.is_none());

    let saved = app
        .library
        .as_ref()
        .unwrap()
        .tracks(Some(playlist_id))
        .unwrap();
    assert_eq!(saved.len(), 1);
    assert!(saved[0].track.same(&yt_track));
}

#[test]
fn tray_restores_queue_and_its_back_destination() {
    let mut app = App::new(true);
    app.tray_available = true;
    app.settings.close_behavior = super::CloseBehavior::MinimizeToTray;
    app.track = Some(demo_tracks().remove(0));
    drop(app.handle(Message::Activate));
    for from_track in [false, true] {
        let queue = PlayerScreen::Queue { from_track };
        app.show_player_screen(queue);
        drop(app.handle(Message::Close(app.window.unwrap())));
        assert!(app.window.is_none());
        drop(app.handle(Message::Tray(crate::tray::Event::Show)));
        assert!(app.window.is_some());
        assert_eq!(app.player_screen, queue);
        drop(app.handle(Message::BackFromPlayer));
        let expected = if from_track {
            PlayerScreen::Track
        } else {
            PlayerScreen::Library
        };
        assert_eq!(app.player_screen, expected);
    }
}

#[test]
fn activate_reopens_closed_window_and_keeps_existing_window() {
    let mut app = App::new(true);
    app.tray_available = true;
    assert!(app.window.is_none());

    drop(app.handle(Message::Activate));
    let id = app.window.expect("activate opens main window");

    drop(app.handle(Message::Activate));
    assert_eq!(app.window, Some(id));

    drop(app.handle(Message::Close(id)));
    assert_eq!(app.window, None);

    drop(app.handle(Message::Activate));
    assert!(app.window.is_some());
}

#[test]
fn media_keys_map_hardware_events_even_when_input_is_captured() {
    use iced::event::Status;
    use iced::keyboard::{
        Event as KeyEvent, Key, Location, Modifiers,
        key::{Code, Named, Physical},
    };

    let press = |key: Key, physical_key: Physical, repeat: bool| {
        iced::Event::Keyboard(KeyEvent::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key,
            location: Location::Standard,
            modifiers: Modifiers::empty(),
            text: None,
            repeat,
        })
    };

    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::MediaTrackPrevious),
                Physical::Code(Code::MediaTrackPrevious),
                false,
            ),
            Status::Captured,
        ),
        Some(Shortcut::MediaPrevious)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::MediaTrackNext),
                Physical::Code(Code::MediaTrackNext),
                false,
            ),
            Status::Captured,
        ),
        Some(Shortcut::MediaNext)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::MediaStop),
                Physical::Code(Code::MediaStop),
                false,
            ),
            Status::Captured,
        ),
        Some(Shortcut::MediaStop)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::MediaPlayPause),
                Physical::Code(Code::MediaPlayPause),
                false,
            ),
            Status::Captured,
        ),
        Some(Shortcut::MediaPlayPause)
    );
    // On Linux XKB, hardware KEY_PLAYPAUSE reports Named::MediaPlay with Code::MediaPlayPause.
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::MediaPlay),
                Physical::Code(Code::MediaPlayPause),
                false,
            ),
            Status::Captured,
        ),
        Some(Shortcut::MediaPlayPause)
    );
    assert_eq!(
        shortcut_from_event(
            &press(Key::Named(Named::MediaPlay), Physical::Code(Code::F7), false),
            Status::Captured,
        ),
        Some(Shortcut::MediaPlay)
    );
    assert_eq!(
        shortcut_from_event(
            &press(Key::Named(Named::MediaPause), Physical::Code(Code::F7), false),
            Status::Captured,
        ),
        Some(Shortcut::MediaPause)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::MediaRewind),
                Physical::Code(Code::F6),
                false,
            ),
            Status::Captured,
        ),
        Some(Shortcut::MediaSeekStep(-1))
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::MediaFastForward),
                Physical::Code(Code::F8),
                false,
            ),
            Status::Captured,
        ),
        Some(Shortcut::MediaSeekStep(1))
    );
    assert_eq!(
        shortcut_from_event(
            &press(Key::Unidentified, Physical::Code(Code::MediaTrackNext), false),
            Status::Ignored,
        ),
        Some(Shortcut::MediaNext)
    );
    assert_eq!(
        shortcut_from_event(
            &press(
                Key::Named(Named::MediaPlayPause),
                Physical::Code(Code::MediaPlayPause),
                true,
            ),
            Status::Ignored,
        ),
        None
    );
}

#[test]
fn media_controls_handle_play_pause_skip_seek_volume_and_settings_focus() {
    use crate::desktop::media::{LoopStatus, MediaEvent, PlaybackStatus};

    let mut app = App::new(true);
    app.tray_available = true;
    drop(app.handle(Message::Activate));
    let main_window = app.window.expect("main window opened");

    let tracks = demo_tracks();
    assert!(tracks.len() >= 3);
    drop(app.play_tracks(tracks.clone(), Some(0), None));
    assert!(app.track.as_ref().unwrap().same(&tracks[0]));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Playing);
    assert!(app.media_snapshot().can_pause);
    assert!(app.media_snapshot().can_go_next);
    assert!(app.media_snapshot().can_seek);

    // Explicit Play and Pause are idempotent.
    drop(app.handle(Message::Media(MediaEvent::Play)));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Playing);
    drop(app.handle(Message::Media(MediaEvent::Pause)));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Paused);
    drop(app.handle(Message::Media(MediaEvent::Pause)));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Paused);
    drop(app.handle(Message::Media(MediaEvent::Play)));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Playing);

    // Next advances across tracks and ignores Next past the end when Repeat::Off.
    drop(app.handle(Message::Media(MediaEvent::Next)));
    assert!(app.track.as_ref().unwrap().same(&tracks[1]));
    drop(app.handle(Message::Media(MediaEvent::Next)));
    assert!(app.track.as_ref().unwrap().same(&tracks[2]));
    assert!(!app.media_snapshot().can_go_next);
    drop(app.handle(Message::Media(MediaEvent::Next)));
    assert!(app.track.as_ref().unwrap().same(&tracks[2]));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Playing);

    // Previous returns to the previous track.
    drop(app.handle(Message::Media(MediaEvent::Previous)));
    assert!(app.track.as_ref().unwrap().same(&tracks[1]));

    // SetPosition and SeekOffset update position and bump seek_generation.
    let gen0 = app.media_snapshot().seek_generation;
    drop(app.handle(Message::Media(MediaEvent::SetPosition(
        Duration::from_secs(10),
    ))));
    assert!(app.player_position() >= Duration::from_secs(10));
    let gen1 = app.media_snapshot().seek_generation;
    assert!(gen1 > gen0);

    drop(app.handle(Message::Media(MediaEvent::SeekOffset(5_000_000))));
    assert!(app.player_position() >= Duration::from_secs(15));
    let gen2 = app.media_snapshot().seek_generation;
    assert!(gen2 > gen1);

    // SeekOffset past duration advances when Next is available.
    drop(app.handle(Message::Media(MediaEvent::SeekOffset(30_000_000))));
    assert!(app.track.as_ref().unwrap().same(&tracks[2]));

    // Volume, shuffle, and repeat updates reflect in media_snapshot.
    drop(app.handle(Message::Media(MediaEvent::SetVolume(0.35))));
    assert!((app.levels.volume - 0.35).abs() < 1e-6);
    assert!((app.media_snapshot().volume - 0.35).abs() < 1e-6);

    drop(app.handle(Message::Media(MediaEvent::SetShuffle(true))));
    assert!(app.media_snapshot().shuffle);
    drop(app.handle(Message::Media(MediaEvent::SetLoopStatus(LoopStatus::Track))));
    assert_eq!(app.media_snapshot().loop_status, LoopStatus::Track);
    drop(app.handle(Message::Media(MediaEvent::SetLoopStatus(
        LoopStatus::Playlist,
    ))));
    assert_eq!(app.media_snapshot().loop_status, LoopStatus::Playlist);

    // Hardware media keys work when Settings window is focused or a playlist prompt is open.
    drop(app.handle(Message::Settings(super::settings::Action::Open(None))));
    let settings_window = app.settings_ui.window.expect("settings window opened");
    app.playlist_prompt = Some(PlaylistPrompt::DeleteLocal { id: 1 });
    drop(app.handle(Message::Shortcut(settings_window, Shortcut::TogglePlayer)));
    assert_eq!(app.player_screen, PlayerScreen::Library);

    drop(app.handle(Message::Shortcut(settings_window, Shortcut::MediaPlayPause)));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Paused);
    drop(app.handle(Message::Shortcut(settings_window, Shortcut::MediaPlayPause)));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Playing);

    // Stop moves state to Stopped and Pause does not start stopped playback.
    drop(app.handle(Message::Media(MediaEvent::Stop)));
    assert!(app.track.is_none());
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Stopped);
    drop(app.handle(Message::Media(MediaEvent::Pause)));
    assert_eq!(app.media_snapshot().status, PlaybackStatus::Stopped);

    // Raise restores the main window after closing to tray.
    drop(app.handle(Message::Close(main_window)));
    assert!(app.window.is_none());
    drop(app.handle(Message::Media(MediaEvent::Raise)));
    assert!(app.window.is_some());
}

#[test]
fn loaded_vk_music_uses_the_account_library_in_order() {
    let mut app = App::new(true);
    let template = demo_tracks().remove(0);
    let tracks: Vec<_> = (1..=38)
        .map(|id| Track {
            id: id.to_string(),
            title: format!("Трек {id}"),
            ..template.clone()
        })
        .collect();
    for (id, track) in (101..=104).zip(&tracks) {
        app.apply_local_favorite(
            &Track {
                id: id.to_string(),
                ..track.clone()
            },
            true,
        );
    }

    let mut first_page = tracks[..20].to_vec();
    first_page.push(tracks[0].clone());
    drop(app.handle(Message::VkLibraryResult(
        0,
        0,
        Ok(LibraryPage {
            tracks: first_page,
            next_offset: Some(21),
            total: Some(38),
        }),
    )));
    let music = app.music_view();
    assert_eq!(music.vk_total, Some(38));
    assert_eq!(music.vk_next_offset, Some(21));
    assert_eq!(music.vk_tracks.len(), 20);

    drop(app.handle(Message::VkLibraryResult(
        0,
        21,
        Ok(LibraryPage {
            tracks: tracks[19..].to_vec(),
            next_offset: None,
            total: Some(38),
        }),
    )));
    let music = app.music_view();
    assert_eq!(music.vk_tracks.len(), 38);
    assert!(
        music
            .vk_tracks
            .iter()
            .zip(&tracks)
            .all(|(shown, saved)| shown.same(saved))
    );
    assert_eq!(app.ratings.rows().favorites.len(), 42);
}

#[test]
fn remote_libraries_cache_favorites_locally_for_instant_restart() {
    use super::accounts::Action as AccountAction;

    let mut app = App::new(true);
    let mut tracks = demo_tracks();
    let vk_track = tracks.remove(0);
    let mut yt_track = tracks.remove(0);
    yt_track.owner = YOUTUBE_OWNER.into();
    yt_track.id = "yt-cached-1".into();
    let mut sc_track = tracks.remove(0);
    sc_track.owner = SOUNDCLOUD_OWNER.into();
    sc_track.id = "sc-cached-1".into();

    drop(app.handle(Message::VkLibraryResult(
        0,
        0,
        Ok(LibraryPage {
            tracks: vec![vk_track.clone()],
            next_offset: None,
            total: Some(1),
        }),
    )));
    drop(app.handle(Message::Accounts(AccountAction::LibraryLoaded(
        0,
        0,
        Ok(LibraryPage {
            tracks: vec![yt_track.clone()],
            next_offset: None,
            total: Some(1),
        }),
    ))));
    drop(
        app.handle(Message::Accounts(AccountAction::SoundCloudLibraryLoaded(
            0,
            0,
            Ok(LibraryPage {
                tracks: vec![sc_track.clone()],
                next_offset: None,
                total: Some(1),
            }),
        ))),
    );

    let library = app.library.take().unwrap();
    let restarted = App::with_library(false, Ok(library));
    assert_eq!(restarted.library_source, BrowseSource::Fk);
    assert!(restarted.is_favorite(&vk_track));
    assert!(restarted.is_favorite(&yt_track));
    assert!(restarted.is_favorite(&sc_track));

    let music = restarted.music_view();
    assert_eq!(music.vk_tracks.len(), 1);
    assert!(music.vk_tracks[0].same(&vk_track));
    assert_eq!(music.yt_tracks.len(), 1);
    assert!(music.yt_tracks[0].same(&yt_track));
    assert_eq!(music.sc_tracks.len(), 1);
    assert!(music.sc_tracks[0].same(&sc_track));
    assert_eq!(music.fk_tracks.len(), 3);
}

#[test]
fn experimental_fk_wave_platforms_enforce_minimum_two_and_persist() {
    use super::settings::Action as SettingsAction;

    let mut app = App::new(true);
    assert_eq!(
        app.settings_view().settings.fk_wave_platforms,
        Platform::ALL
    );

    drop(app.handle(Message::Settings(SettingsAction::ToggleFkWavePlatform(
        Platform::SoundCloud,
    ))));
    assert_eq!(
        app.settings_view().settings.fk_wave_platforms,
        vec![Platform::Vk, Platform::YouTube]
    );

    // Turning off a second platform fails because at least 2 must remain enabled.
    drop(app.handle(Message::Settings(SettingsAction::ToggleFkWavePlatform(
        Platform::YouTube,
    ))));
    assert_eq!(
        app.settings_view().settings.fk_wave_platforms,
        vec![Platform::Vk, Platform::YouTube]
    );
    assert!(matches!(app.settings_view().notice, Some((_, true))));

    drop(app.handle(Message::Settings(SettingsAction::ToggleFkWavePlatform(
        Platform::SoundCloud,
    ))));
    assert_eq!(
        app.settings_view().settings.fk_wave_platforms,
        Platform::ALL
    );

    drop(app.handle(Message::Settings(SettingsAction::ToggleFkWavePlatform(
        Platform::Vk,
    ))));
    assert_eq!(
        app.settings_view().settings.fk_wave_platforms,
        vec![Platform::YouTube, Platform::SoundCloud]
    );

    let library = app.library.take().unwrap();
    let restarted = App::with_library(false, Ok(library));
    assert_eq!(
        restarted.settings_view().settings.fk_wave_platforms,
        vec![Platform::YouTube, Platform::SoundCloud]
    );
    assert_eq!(
        restarted.wave_view().fk_wave_platforms,
        &[Platform::YouTube, Platform::SoundCloud]
    );
}

#[test]
fn dislike_skips_current_clears_favorite_removes_from_queue_and_persists() {
    let mut app = App::new(true);
    let mut tracks = demo_tracks();
    let t0 = tracks.remove(0);
    let mut t0_dup = t0.clone();
    t0_dup.owner = YOUTUBE_OWNER.into();
    t0_dup.id = "yt-dup-t0".into();
    let t2 = tracks.remove(0);

    app.queue.enqueue(t0.clone(), None);
    app.queue.enqueue(t0_dup.clone(), None);
    app.queue.enqueue(t2.clone(), None);
    drop(app.handle(Message::Next));
    assert!(app.track.as_ref().is_some_and(|cur| cur.same(&t0)));

    drop(app.handle(Message::Favorite(t0.clone())));
    assert!(app.is_favorite(&t0));

    drop(app.handle(Message::Dislike(t0.clone())));
    assert!(app.is_disliked(&t0));
    assert!(!app.is_favorite(&t0));
    assert!(
        app.track.as_ref().is_some_and(|cur| cur.same(&t2)),
        "disliking current track should advance past equivalent queued tracks to t2"
    );
    assert!(
        !app.queue_tracks().iter().any(|item| item.same(&t0_dup)),
        "equivalent track should be stripped from upcoming queue"
    );

    // Auto-skip on dislike must not record a duplicate wave_skip cooldown entry.
    let taste = app.library.as_ref().unwrap().wave_taste().unwrap();
    assert!(taste.cooldown_keys.is_empty());
    assert!(taste.disliked_keys.contains(&t0.vk_key()));

    let library = app.library.take().unwrap();
    let mut restarted = App::with_library(false, Ok(library));
    assert!(restarted.is_disliked(&t0));
    assert_eq!(restarted.music_view().disliked_tracks.len(), 1);

    drop(restarted.handle(Message::Dislike(t0.clone())));
    assert!(!restarted.is_disliked(&t0));
    assert!(restarted.music_view().disliked_tracks.is_empty());

    drop(restarted.handle(Message::Dislike(t2.clone())));
    assert!(restarted.is_disliked(&t2));
    drop(restarted.handle(Message::ClearDislikes));
    assert!(!restarted.is_disliked(&t2));
    assert!(restarted.music_view().disliked_tracks.is_empty());
}

#[test]
fn wave_filters_snippets_dislikes_and_reranks_soundcloud_artists() {
    let mut app = App::with_library(false, Library::demo().map_err(|e| e.to_string()));
    let mut template = demo_tracks().remove(0);
    template.owner = SOUNDCLOUD_OWNER.into();

    let mut spam_1 = template.clone();
    spam_1.id = "sc-spam-1".into();
    spam_1.artist = "Spam Artist".into();
    spam_1.title = "Track One".into();

    let mut spam_2 = template.clone();
    spam_2.id = "sc-spam-2".into();
    spam_2.artist = "Spam Artist".into();
    spam_2.title = "Track Two".into();

    let mut spam_other = template.clone();
    spam_other.id = "sc-spam-3".into();
    spam_other.artist = "Spam Artist".into();
    spam_other.title = "Track Three".into();

    let mut snippet_track = template.clone();
    snippet_track.id = "sc-snip-1".into();
    snippet_track.artist = "Other Artist".into();
    snippet_track.title = "Unreleased (Snippet)".into();

    let mut snippet_sub = template.clone();
    snippet_sub.id = "sc-snip-2".into();
    snippet_sub.artist = "Another Artist".into();
    snippet_sub.title = "Preview".into();
    snippet_sub.subtitle = Some("Сниппет".into());

    let mut mild_disliked = template.clone();
    mild_disliked.id = "sc-mild-disliked".into();
    mild_disliked.artist = "Mild Artist".into();
    mild_disliked.title = "Disliked Song".into();

    let mut mild_other = template.clone();
    mild_other.id = "sc-mild-other".into();
    mild_other.artist = "Mild Artist".into();
    mild_other.title = "Better Song".into();

    let mut clean = template;
    clean.id = "sc-clean".into();
    clean.artist = "Fresh Artist".into();
    clean.title = "Midnight Horizon".into();

    drop(app.handle(Message::Dislike(spam_1.clone())));
    drop(app.handle(Message::Dislike(spam_2)));
    drop(app.handle(Message::Dislike(mild_disliked)));

    drop(app.handle(Message::Wave(WaveAction::SelectSource(WaveSource::SoundCloud))));
    drop(app.handle(Message::Wave(WaveAction::Start)));
    let mix_gen = app.mix.generation;

    // 1. Snippets, explicitly disliked tracks, and 2-disliked SC artists are filtered out;
    //    1-disliked SC artist ranks after neutral artist despite appearing earlier.
    drop(app.handle(Message::MixResult(
        mix_gen,
        None,
        true,
        Ok(vec![
            snippet_track,
            snippet_sub,
            spam_1,
            spam_other,
            mild_other.clone(),
            clean.clone(),
        ]),
    )));

    assert!(app.wave_view().active);
    assert_eq!(app.wave_view().active_source, WaveSource::SoundCloud);
    if let Some(cur) = &app.track {
        assert!(cur.same(&clean));
    }
    let seen_ids: Vec<&str> = app.mix.seen.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(seen_ids, vec!["sc-clean", "sc-mild-other"]);
    let queued = app.queue_tracks();
    assert_eq!(queued.len(), 1);
    assert!(queued[0].same(&mild_other));
}

#[test]
fn sidebar_reverses_in_place_and_restores_the_selected_layout() {
    use super::{settings::Action, transition::playlist_grid_columns};
    use std::time::Instant;

    let mut app = App::new(true);
    let toggle = || Message::Settings(Action::ToggleSidebar);
    assert_eq!(app.sidebar_width(), 228.);
    assert_eq!(playlist_grid_columns(app.page_size().width), 4);
    let now = Instant::now();
    app.toggle_sidebar(now);
    app.advance_sidebar(now + Duration::from_millis(100));
    let intermediate = app.sidebar_width();
    assert!((73.0..227.0).contains(&intermediate));
    app.toggle_sidebar(now + Duration::from_millis(100));
    assert_eq!(app.sidebar_width(), intermediate);
    app.advance_sidebar(now + Duration::from_secs(1));
    assert_eq!(app.sidebar_width(), 228.);
    assert!(app.sidebar_slide.is_none());

    drop(app.handle(toggle()));
    drop(app.handle(Message::Settings(Action::SetAnimations(false))));
    assert_eq!(app.sidebar_width(), 72.);
    assert!(app.sidebar_slide.is_none());
    assert_eq!(playlist_grid_columns(app.page_size().width), 5);
    let mut restored = App::with_library(true, Ok(app.library.take().unwrap()));
    assert_eq!(restored.sidebar_width(), 72.);
    drop(restored.handle(toggle()));
    assert_eq!(restored.sidebar_width(), 228.);
    assert!(restored.sidebar_slide.is_none());
}

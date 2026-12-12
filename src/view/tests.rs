use iced::advanced::layout::Limits;
use iced::advanced::widget::Tree;
use iced::widget::{image::Handle, text};
use iced::{Element, Renderer, Size};

use crate::{
    app::{
        App, Message,
        catalogue::{Action as Catalogue, Target},
        transition::TrackSlide,
    },
    artwork::ArtworkKind,
    library::FAVORITES,
    model::{ArtistPage, Page, PlayerScreen, SkipDirection, demo_playlist, demo_tracks},
};

use super::{app_view, motion::track_slide, pages, style, test_renderer};

fn layout_element(
    renderer: &Renderer,
    mut element: Element<'_, Message>,
    width: f32,
    height: f32,
) -> Size {
    let mut tree = Tree::new(element.as_widget());
    let limits = Limits::new(Size::ZERO, Size::new(width, height));
    element
        .as_widget_mut()
        .layout(&mut tree, renderer, &limits)
        .size()
}

#[tokio::test]
async fn artist_hero_handles_wide_square_and_missing_artwork_without_panics() {
    let renderer = test_renderer().await;
    let mut app = App::new(true);
    let url = "https://okcdn.ru/artist-cover.jpg";
    let mut artist = demo_tracks()[0].artist_links().remove(0);
    artist.artwork = Some(url.into());
    let _open = app.catalogue_action(Catalogue::Open(Target::Artist(artist.clone())));
    assert!(app.test_catalogue_view_key() > 0);
    let profile = ArtistPage {
        artist: artist.clone(),
        bio: Some("Bio".into()),
        releases: vec![demo_playlist("1", "Release", true)],
        tracks: demo_tracks(),
    };
    let _loaded = app.catalogue_action(Catalogue::ArtistLoaded(
        app.test_catalogue_request_generation(),
        Ok(profile.clone()),
    ));
    assert!(app.detail_view().unwrap().profile.is_some());

    // No artwork loaded yet -> circular fallback card
    let size_placeholder = layout_element(&renderer, app_view(&app), 1100., 730.);
    assert_eq!(size_placeholder, Size::new(1100., 730.));

    // Square artist avatar -> circular avatar hero card
    let square = Handle::from_rgba(120, 120, vec![200; 120 * 120 * 4]);
    app.test_complete_artwork(ArtworkKind::Cover, url.into(), Some(square));
    let size_square = layout_element(&renderer, app_view(&app), 870., 460.);
    assert_eq!(size_square, Size::new(870., 460.));

    // Wide artist banner (1500x400 aspect 3.75) -> full unobstructed banner layout
    let wide = Handle::from_rgba(375, 100, vec![220; 375 * 100 * 4]);
    app.test_complete_artwork(ArtworkKind::Cover, url.into(), Some(wide));
    let detail = app.detail_view().unwrap();
    let mut wide_app = App::new(true);
    wide_app.test_complete_artwork(
        ArtworkKind::Cover,
        url.into(),
        Some(Handle::from_rgba(375, 100, vec![220; 375 * 100 * 4])),
    );
    let hero_size = layout_element(
        &renderer,
        pages::catalogue::artist_hero(
            &wide_app,
            detail,
            &profile.artist,
            wide_app.artwork_cover(url),
            None,
        ),
        800.,
        600.,
    );
    assert!(hero_size.height > 200.);
    let _page_size = layout_element(&renderer, app_view(&app), 2540., 1380.);
}

#[tokio::test]
async fn changing_tracks_replaces_the_title_and_uses_the_skip_direction() {
    let renderer = test_renderer().await;
    let mut app = App::new(true);
    let mut tree = {
        let title = track_slide::title(&app, "First", 15., style::STRONG, text::Wrapping::None);
        Tree::new(title.as_widget())
    };
    for (direction, sign) in [
        (SkipDirection::Forward, 1.),
        (SkipDirection::Backward, -1.),
    ] {
        let now = std::time::Instant::now();
        app.test_set_track_slide(TrackSlide::new(("First".into(), None, direction)));
        let mut title =
            track_slide::title(&app, "Second", 15., style::STRONG, text::Wrapping::None);
        tree.diff(title.as_widget());
        let limits = Limits::new(Size::ZERO, Size::new(240., 45.));
        let node = title.as_widget_mut().layout(&mut tree, &renderer, &limits);
        assert_eq!(node.children().len(), 2);
        let mid = now + std::time::Duration::from_millis(100);
        let (_, _, clock) = app.active_track_slide(now).unwrap();
        let (outgoing, incoming) = clock.frame(mid).unwrap().offsets(52.);
        assert!(outgoing * sign < 0.);
        assert!(incoming * sign > 0.);
    }
}

#[tokio::test]
async fn player_transitions_preserve_the_widget_tree_across_scenes() {
    let renderer = test_renderer().await;
    let mut app = App::new(true);
    app.test_set_player_track(demo_tracks().into_iter().next().unwrap());
    let mut tree = Tree::new(app_view(&app).as_widget());
    let size = Size::new(870., 460.);
    let limits = Limits::new(Size::ZERO, size);
    let check_layout = |app: &App, tree: &mut Tree| {
        let mut view = app_view(app);
        tree.diff(view.as_widget());
        assert_eq!(
            view.as_widget_mut().layout(tree, &renderer, &limits).size(),
            size
        );
    };
    check_layout(&app, &mut tree);
    for screen in [
        PlayerScreen::Lyrics { from_track: false },
        PlayerScreen::Track,
        PlayerScreen::Lyrics { from_track: true },
        PlayerScreen::Track,
        PlayerScreen::Library,
        PlayerScreen::Lyrics { from_track: false },
        PlayerScreen::Library,
    ] {
        app.show_player_screen(screen);
        assert!(app.test_has_player_transition());
        check_layout(&app, &mut tree);
        app.test_clear_player_transition();
        check_layout(&app, &mut tree);
    }
}

#[tokio::test]
async fn all_pages_and_player_screens_layout_at_min_and_default_sizes() {
    let renderer = test_renderer().await;
    let mut app = App::new(true);
    let tracks = demo_tracks();
    let mut current = tracks[0].clone();
    current.album = Some(Box::new(demo_playlist("1", "Album", true)));
    app.test_set_player_track(current);
    app.test_start_queue(tracks.clone());
    app.test_seed_search(
        tracks.clone(),
        tracks[0].artist_links(),
        vec![demo_playlist("1", "Album", true)],
    );

    for page in [
        Page::Home,
        Page::Search,
        Page::Music,
        Page::Playlists,
        Page::Library(None),
        Page::Library(Some(FAVORITES)),
    ] {
        app.test_set_page(page);
        for (w, h) in [(870., 460.), (1100., 730.)] {
            assert_eq!(
                layout_element(&renderer, app_view(&app), w, h),
                Size::new(w, h)
            );
        }
    }

    // Exercise Fk browse source across Home, Search, Music, and Playlists, plus open wave tuning.
    for page in [Page::Search, Page::Music, Page::Playlists] {
        app.test_set_page(page);
        let _ = app.handle(Message::SourceChanged(
            page,
            crate::model::BrowseSource::Fk,
        ));
        for (w, h) in [(870., 460.), (1100., 730.)] {
            assert_eq!(
                layout_element(&renderer, app_view(&app), w, h),
                Size::new(w, h)
            );
        }
    }
    app.test_set_page(Page::Home);
    let _ = app.handle(Message::Wave(crate::app::WaveAction::SelectSource(
        crate::model::WaveSource::Fk,
    )));
    let _ = app.handle(Message::Wave(crate::app::WaveAction::ToggleSettings));
    for (w, h) in [(870., 460.), (1100., 730.)] {
        assert_eq!(
            layout_element(&renderer, app_view(&app), w, h),
            Size::new(w, h)
        );
    }

    for screen in [
        PlayerScreen::Track,
        PlayerScreen::Queue { from_track: true },
        PlayerScreen::Lyrics { from_track: true },
    ] {
        app.test_set_player_screen(screen);
        for (w, h) in [(870., 460.), (1100., 730.)] {
            assert_eq!(
                layout_element(&renderer, app_view(&app), w, h),
                Size::new(w, h)
            );
        }
    }

    for tab in crate::model::SettingsTab::ALL {
        let _ = app.handle(Message::Settings(
            crate::app::settings::Action::SelectTab(tab),
        ));
        for base in crate::model::ThemeBase::ALL {
            let _ = app.handle(Message::Settings(
                crate::app::settings::Action::SetThemeBase(base),
            ));
            for (w, h) in [(580., 440.), (760., 580.)] {
                assert_eq!(
                    layout_element(&renderer, pages::settings::view(&app), w, h),
                    Size::new(w, h)
                );
            }
        }
    }
}

#[tokio::test]
async fn mixed_navigation_keeps_top_tabs_instant_and_animates_depth_transitions() {
    let renderer = test_renderer().await;
    let mut app = App::new(true);
    let tracks = demo_tracks();
    app.test_set_player_track(tracks[0].clone());
    app.test_set_mix_active(true);
    let size = Size::new(870., 460.);
    let limits = Limits::new(Size::ZERO, size);
    let mut tree = Tree::new(app_view(&app).as_widget());

    let check_layout = |app: &App, tree: &mut Tree| {
        let mut view = app_view(app);
        tree.diff(view.as_widget());
        assert_eq!(
            view.as_widget_mut().layout(tree, &renderer, &limits).size(),
            size
        );
    };
    check_layout(&app, &mut tree);

    // Top-level tab switches are instant (no page_transition).
    for page in [
        Page::Search,
        Page::Music,
        Page::Playlists,
        Page::Home,
        Page::Playlists,
    ] {
        let _ = app.handle(Message::Page(page));
        assert!(!app.test_has_page_transition());
        check_layout(&app, &mut tree);
    }

    // Drilling into local library and back triggers depth transitions.
    let _ = app.handle(Message::Page(Page::Library(None)));
    assert!(app.test_has_page_transition());
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Page(Page::Library(Some(FAVORITES))));
    assert!(app.test_has_page_transition());
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Page(Page::Library(None)));
    assert!(app.test_has_page_transition());
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Page(Page::Playlists));
    assert!(app.test_has_page_transition());
    check_layout(&app, &mut tree);

    // Drilling into remote playlist detail and back triggers depth transitions.
    let playlist = demo_playlist("1", "Test Playlist", true);
    let _ = app.catalogue_action(Catalogue::Open(Target::Playlist(playlist)));
    assert!(app.test_has_page_transition());
    check_layout(&app, &mut tree);

    let _ = app.catalogue_action(Catalogue::Back);
    assert!(app.test_has_page_transition());
    check_layout(&app, &mut tree);

    // Jumping directly to a top-level tab cancels any depth transition.
    let _ = app.handle(Message::Page(Page::Home));
    assert!(!app.test_has_page_transition());
    check_layout(&app, &mut tree);
}

#[tokio::test]
async fn home_and_playlists_layout_cleanly_at_compact_default_and_maximized_sizes() {
    let renderer = test_renderer().await;
    let mut app = App::new(true);
    let tracks: Vec<_> = demo_tracks()
        .into_iter()
        .cycle()
        .take(16)
        .enumerate()
        .map(|(index, mut track)| {
            track.id = index.to_string();
            track.title = format!("{} #{index}", track.title);
            track
        })
        .collect();
    let playlists: Vec<_> = (0..12)
        .map(|index| demo_playlist(&index.to_string(), &format!("Плейлист {index}"), index % 3 == 0))
        .collect();
    app.test_seed_home_catalogue(tracks.clone(), playlists);
    app.test_set_player_track(tracks[0].clone());
    app.test_set_mix_active(true);

    for (w, h) in [
        (870., 460.),
        (1100., 730.),
        (1920., 1080.),
        (2560., 1440.),
    ] {
        app.test_set_window_size(Size::new(w, h));
        for page in [Page::Home, Page::Playlists] {
            app.test_set_page(page);
            assert_eq!(
                layout_element(&renderer, app_view(&app), w, h),
                Size::new(w, h)
            );
        }
    }

    // Playlist card picker mode also lays out cleanly at wide and compact sizes.
    let _ = app.handle(Message::ChooseRemotePlaylist(tracks[0].clone()));
    assert_eq!(app.page(), Page::Playlists);
    for (w, h) in [(870., 460.), (1920., 1080.)] {
        app.test_set_window_size(Size::new(w, h));
        assert_eq!(
            layout_element(&renderer, app_view(&app), w, h),
            Size::new(w, h)
        );
    }

    assert_eq!(super::widgets::tracks_count_label(1), "1 трек");
    assert_eq!(super::widgets::tracks_count_label(2), "2 трека");
    assert_eq!(super::widgets::tracks_count_label(5), "5 треков");
    assert_eq!(super::widgets::tracks_count_label(11), "11 треков");
    assert_eq!(super::widgets::tracks_count_label(21), "21 трек");
    assert_eq!(super::widgets::tracks_count_label(24), "24 трека");
}

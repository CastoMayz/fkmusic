use crate::app::playlists::Action as Playlist;
use std::time::Instant;

use iced::advanced::layout::Limits;
use iced::advanced::widget::Tree;
use iced::widget::{image::Handle, text};
use iced::{Element, Renderer, Size};

use crate::{
    app::{
        App, Message,
        catalogue::{Action as Catalogue, Target},
        transition::{OutgoingPage, PageMotion, TrackSlide},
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
async fn expanded_player_draws_with_dynamic_backdrop_disabled_and_reenabled() {
    use crate::app::settings::Action::SetAmbientBackdrop;
    use iced::advanced::{Layout, mouse, renderer};

    let mut renderer = test_renderer().await;
    let mut app = App::new(true);
    app.test_set_player_track(demo_tracks().into_iter().next().unwrap());
    let mut tree = Tree::new(app_view(&app).as_widget());
    let limits = Limits::new(Size::ZERO, Size::new(870., 460.));

    for enabled in [false, true, false] {
        let _ = app.update(Message::Settings(SetAmbientBackdrop(enabled)));
        assert_eq!(app.ambient_enabled(), enabled);
        app.test_set_player_screen(PlayerScreen::Track);
        let mut view = app_view(&app);
        tree.diff(view.as_widget());
        let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
        view.as_widget().draw(
            &tree,
            &mut renderer,
            &super::theme(&app),
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &node.bounds(),
        );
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

    let motion = |app: &App| {
        app.map_page_transition(Instant::now(), |_| Some(()))
            .map(|(frame, _)| frame.motion())
    };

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

    let _ = app.handle(Message::Page(Page::Library(None)));
    assert_eq!(motion(&app), Some(PageMotion::Push));
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Page(Page::Library(Some(FAVORITES))));
    assert_eq!(motion(&app), Some(PageMotion::Fade));
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Page(Page::Library(None)));
    assert_eq!(motion(&app), Some(PageMotion::Fade));
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Page(Page::Playlists));
    assert_eq!(motion(&app), Some(PageMotion::Pop));
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Page(Page::Library(Some(FAVORITES))));
    assert_eq!(motion(&app), Some(PageMotion::Fade));
    check_layout(&app, &mut tree);

    for track in &tracks[..2] {
        app.test_set_player_track(track.clone());
        let _ = app.handle(Message::Playlist(Playlist::AddCurrent(FAVORITES)));
    }
    let query = tracks[0].title.clone();
    let _ = app.handle(Message::LibraryQuery(query.clone()));
    assert_eq!(app.library_view().entries.len(), 1);

    let _ = app.handle(Message::Page(Page::Playlists));
    let (frame, _) = app
        .map_page_transition(Instant::now(), |outgoing| {
            let OutgoingPage::LocalPlaylist(playlist) = outgoing else {
                panic!("expected the outgoing local playlist");
            };
            let (id, library) = playlist.view();
            assert_eq!(id, FAVORITES);
            assert_eq!(library.query, query);
            assert_eq!(library.entries.len(), 1);
            assert_eq!(library.entries[0].track.title, query);
            Some(())
        })
        .expect("playlist transition after returning to the list");
    assert_eq!(frame.motion(), PageMotion::Fade);
    check_layout(&app, &mut tree);

    let playlist = demo_playlist("1", "Test Playlist", true);
    let _ = app.handle(Message::Catalogue(Catalogue::Open(Target::Playlist(
        playlist,
    ))));
    assert_eq!(motion(&app), Some(PageMotion::Fade));
    check_layout(&app, &mut tree);

    let artist = tracks[0].artist_links().remove(0);
    let _ = app.handle(Message::Catalogue(Catalogue::Open(Target::Artist(artist))));
    assert_eq!(motion(&app), Some(PageMotion::Fade));
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Catalogue(Catalogue::Back));
    assert_eq!(motion(&app), Some(PageMotion::Fade));
    check_layout(&app, &mut tree);

    let _ = app.handle(Message::Catalogue(Catalogue::Back));
    assert_eq!(motion(&app), Some(PageMotion::Fade));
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
    let _ = app.handle(Message::Playlist(Playlist::ChooseRemote(tracks[0].clone())));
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

#[tokio::test]
async fn control_heights_match_and_compact_sidebar_fits_the_smallest_window() {
    use super::{icons::Icon, widgets::Control};
    use crate::app::settings::Action;

    let renderer = test_renderer().await;
    for (size, height) in [(Control::Sm, 32.), (Control::Md, 36.), (Control::Lg, 40.)] {
        for element in [
            size.action("Обновить").into(),
            size.with_icon("Слушать", Icon::Play, iced::Color::WHITE)
                .into(),
            size.input("Поиск", "").into(),
        ] {
            assert_eq!(
                layout_element(&renderer, element, 400., 100.).height,
                height
            );
        }
    }
    let mut app = App::new(true);
    app.test_set_window_size(Size::new(870., 460.));
    drop(app.handle(Message::Settings(Action::SetAnimations(false))));
    for width in [228., 72., 228.] {
        let mut sidebar = super::sidebar(&app);
        let mut tree = Tree::new(sidebar.as_widget());
        let limits = Limits::new(Size::ZERO, Size::new(870., 362.));
        let node = sidebar.as_widget_mut().layout(&mut tree, &renderer, &limits);
        drop(sidebar);
        assert_eq!(node.size(), Size::new(width, 362.));
        let column = iced::advanced::Layout::new(&node).children().next().unwrap();
        let header = column.children().next().unwrap();
        let slot = header.children().next().unwrap();
        let toggle = slot.children().next().unwrap();
        assert_eq!(
            toggle.bounds(),
            iced::Rectangle::new(iced::Point::new(18., 18.), Size::new(36., 36.))
        );
        assert_eq!(
            layout_element(&renderer, app_view(&app), 870., 460.),
            Size::new(870., 460.)
        );
        drop(app.handle(Message::Settings(Action::ToggleSidebar)));
    }
}

#[test]
fn sidebar_services_move_continuously_without_overlap() {
    use super::ServiceLayout;

    for low in [false, true] {
        for count in 1..=3 {
            let mut previous = ServiceLayout::new(228., count, low);
            assert_eq!(previous.height, 26.);
            for width in (72..228).rev() {
                let layout = ServiceLayout::new(width as f32, count, low);
                assert!(layout.dx >= layout.badge_width || layout.dy >= 26.);
                for i in 0..count {
                    let pos = layout.offset(i);
                    let old = previous.offset(i);
                    assert!(pos.left >= -0.001);
                    assert!(pos.left + layout.badge_width <= width as f32 - 24. + 0.001);
                    assert!((pos.left - old.left).abs() < 2.);
                    assert!(((layout.height - pos.top) - (previous.height - old.top)).abs() < 2.);
                }
                previous = layout;
            }
            let gaps = if low { 0 } else { count - 1 };
            assert_eq!(previous.height, 26. + 30. * gaps as f32);
            assert_eq!(previous.dx, if low { 16. } else { 0. });
        }
    }
}

#[tokio::test]
async fn wave_platform_click_toggles_soundcloud_and_animates_the_card() {
    use crate::app::settings::Action;
    use crate::model::{Platform, SettingsTab};
    use iced::advanced::{Layout, Shell, clipboard, mouse};

    let renderer = test_renderer().await;
    let mut app = App::new(true);
    let _ = app.handle(Message::Settings(Action::SelectTab(SettingsTab::Experimental)));
    let limits = Limits::new(Size::ZERO, Size::new(760., 580.));
    let mut view = pages::settings::view(&app);
    let mut tree = Tree::new(view.as_widget());
    let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let mut messages = vec![];
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        view.as_widget_mut().update(
            &mut tree,
            &iced::Event::Mouse(event),
            Layout::new(&node),
            mouse::Cursor::Available(iced::Point::new(640., 151.)),
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &node.bounds(),
        );
    }
    drop(view);
    assert!(matches!(
        messages.as_slice(),
        [Message::Settings(Action::ToggleFkWavePlatform(Platform::SoundCloud))]
    ));
    let _ = app.handle(messages.remove(0));
    assert!(!app.settings_view().settings.fk_wave_has(Platform::SoundCloud));

    let mut view = pages::settings::view(&app);
    tree.diff(view.as_widget());
    let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let mut shell = Shell::new(&mut messages);
    view.as_widget_mut().update(
        &mut tree,
        &iced::Event::Window(iced::window::Event::RedrawRequested(Instant::now())),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &renderer,
        &mut clipboard::Null,
        &mut shell,
        &node.bounds(),
    );
    assert!(matches!(shell.redraw_request(), iced::window::RedrawRequest::NextFrame));
}

#[tokio::test]
async fn local_favorites_title_fits_two_lines_inside_the_badge_height() {
    let renderer = test_renderer().await;
    let app = App::new(true);
    let mut card = super::widgets::local_playlist_card(&app, FAVORITES, "");
    let mut tree = Tree::new(card.as_widget());
    let limits = Limits::new(Size::ZERO, Size::new(180., 120.));
    let node = card.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let row = &node.children()[0].children()[0];
    let labels = &row.children()[1];
    let title = labels.children()[0].size();
    assert!(title.height > 25. && title.height <= row.children()[0].size().height);
    for word in ["Локальное", "избранное"] {
        let word = text(word).size(14).font(style::STRONG).into();
        assert!(layout_element(&renderer, word, 300., 60.).width <= labels.size().width);
    }
}

#[tokio::test]
async fn dropdown_blocks_hidden_choices_after_device_refresh() {
    use iced::advanced::{Layout, Shell, clipboard, mouse};
    use iced::{Event, Point, Rectangle, Vector};
    let renderer = test_renderer().await;
    let viewport = Rectangle::with_size(Size::new(400., 400.));
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    for (animated, opened) in [(true, false), (true, true), (false, true)] {
        let picker = |choices: Vec<&'static str>| {
            super::motion::dropdown(
                animated,
                "refresh",
                text("Default"),
                iced::widget::column(choices.into_iter().map(|name| {
                    iced::widget::button(text(name))
                        .width(iced::Fill)
                        .on_press(name)
                        .into()
                })),
            )
        };
        let mut element = picker(vec!["Default"]);
        let mut tree = Tree::new(element.as_widget());
        let limits = Limits::new(Size::ZERO, viewport.size());
        let node = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let mut messages = Vec::new();
        element.as_widget_mut().update(
            &mut tree,
            &press,
            Layout::new(&node),
            mouse::Cursor::Available(node.bounds().center()),
            &renderer,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &viewport,
        );
        assert_eq!(messages.pop(), Some("refresh"));
        assert!(
            element
                .as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer,
                    &viewport,
                    Vector::ZERO
                )
                .is_some()
        );
        let mut refreshed = picker(vec!["Default", "Bluetooth"]);
        tree.diff(refreshed.as_widget());
        let field_node = refreshed
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let mut menu = refreshed
            .as_widget_mut()
            .overlay(
                &mut tree,
                Layout::new(&field_node),
                &renderer,
                &viewport,
                Vector::ZERO,
            )
            .unwrap();
        let node = menu.as_overlay_mut().layout(&renderer, viewport.size());
        let bounds = node.bounds();
        let position = Point::new(bounds.center_x(), bounds.y + bounds.height * 0.75);
        if opened && animated {
            let now = Instant::now() + std::time::Duration::from_secs(1);
            menu.as_overlay_mut().update(
                &Event::Window(iced::window::Event::RedrawRequested(now)),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
            );
        }
        for event in [
            Event::Mouse(mouse::Event::CursorMoved { position }),
            press.clone(),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ] {
            menu.as_overlay_mut().update(
                &event,
                Layout::new(&node),
                mouse::Cursor::Available(position),
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
            );
        }
        if !opened {
            assert!(messages.is_empty());
        } else {
            assert_eq!(messages, ["Bluetooth"]);
            let cursor = mouse::Cursor::Available(position);
            let interaction =
                |menu: &iced::advanced::overlay::Element<'_, &str, iced::Theme, Renderer>| {
                    menu.as_overlay()
                        .mouse_interaction(Layout::new(&node), cursor, &renderer)
                };
            assert_eq!(interaction(&menu), mouse::Interaction::None);
            let now = Instant::now() + std::time::Duration::from_secs(1);
            menu.as_overlay_mut().update(
                &Event::Window(iced::window::Event::RedrawRequested(now)),
                Layout::new(&node),
                cursor,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
            );
            drop(menu);
            assert!(
                refreshed
                    .as_widget_mut()
                    .overlay(
                        &mut tree,
                        Layout::new(&field_node),
                        &renderer,
                        &viewport,
                        Vector::ZERO
                    )
                    .is_none()
            );
        }
    }
}

#[tokio::test]
async fn dislikes_layout_handles_empty_and_long_lists() {
    let renderer = test_renderer().await;
    let mut app = App::new(true);
    app.test_set_page(Page::Music);
    drop(app.handle(Message::ShowDislikes(true)));
    for count in [0, 41] {
        for index in 0..count {
            let mut track = demo_tracks().remove(0);
            track.id = index.to_string();
            drop(app.handle(Message::Dislike(track)));
        }
        assert_eq!(app.music_view().disliked_tracks.len(), count);
        for (w, h) in [(870., 460.), (1100., 730.)] {
            assert_eq!(layout_element(&renderer, app_view(&app), w, h), Size::new(w, h));
        }
    }
}

#[tokio::test]
async fn floating_dock_and_track_cover_play_action_work_across_themes() {
    use iced::advanced::{Layout, Shell, clipboard, mouse, renderer as core_renderer};

    let mut renderer = test_renderer().await;
    let mut app = App::new(true);
    let cover = super::motion::cover::Slot::default();
    assert_eq!(
        layout_element(&renderer, super::player::compact(&app, &cover), 900., 200.).height,
        68.
    );

    let mut track = demo_tracks().remove(0);
    track.seconds = 180;
    app.test_set_player_track(track.clone());
    assert_eq!(
        layout_element(&renderer, super::player::compact(&app, &cover), 900., 200.).height,
        68.
    );

    app.test_set_page(Page::Search);
    app.test_seed_search(vec![track.clone()], vec![], vec![]);
    for (index, base) in crate::model::ThemeBase::ALL.into_iter().enumerate() {
        let _ = app.handle(Message::Settings(
            crate::app::settings::Action::SetThemeBase(base),
        ));
        let mut row = super::widgets::track_row(&app, &track, 0, None);
        let mut tree = Tree::new(row.as_widget());
        let limits = Limits::new(Size::ZERO, Size::new(600., 100.));
        let node = row.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let cursor = mouse::Cursor::Available(iced::Point::new(32., 27.));
        row.as_widget().draw(
            &tree,
            &mut renderer,
            &super::theme(&app),
            &core_renderer::Style::default(),
            Layout::new(&node),
            cursor,
            &node.bounds(),
        );
        let mut messages = Vec::new();
        for event in [
            mouse::Event::CursorMoved {
                position: iced::Point::new(32., 27.),
            },
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            row.as_widget_mut().update(
                &mut tree,
                &iced::Event::Mouse(event),
                Layout::new(&node),
                cursor,
                &renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &node.bounds(),
            );
        }
        let action = messages.pop().expect("cover click");
        assert!(messages.is_empty());
        if index == 0 {
            assert!(matches!(action, Message::PlayList(Page::Search, Some(0))));
        } else {
            assert!(matches!(action, Message::Toggle));
        }
        drop(app.handle(action));
        assert_eq!(app.playback_view().playing, index % 2 == 0);
    }
}

#[tokio::test]
async fn compact_clock_stays_visible_with_long_artist_at_minimum_width() {
    use iced::Rectangle;
    use iced::advanced::{
        Layout,
        widget::{Id, Operation},
    };

    #[derive(Default)]
    struct Clock(Option<Rectangle>);
    impl Operation for Clock {
        fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn Operation)) {
            visit(self);
        }

        fn text(&mut self, _: Option<&Id>, bounds: Rectangle, value: &str) {
            if value == "0:00 / 123:45" {
                self.0 = Some(bounds);
            }
        }
    }

    let renderer = test_renderer().await;
    let mut app = App::new(true);
    let mut track = demo_tracks().remove(0);
    track.artist = "Длинное имя исполнителя ".repeat(10);
    track.artists.clear();
    track.seconds = 123 * 60 + 45;
    app.test_set_player_track(track);
    let cover = super::motion::cover::Slot::default();
    let mut dock = super::player::compact(&app, &cover);
    let mut tree = Tree::new(dock.as_widget());
    let width = 870. - 2. * style::SHELL_SIDE;
    let limits = Limits::new(Size::ZERO, Size::new(width, 200.));
    let node = dock.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let mut clock = Clock::default();
    dock.as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut clock);
    let bounds = clock.0.expect("elapsed and total time");
    assert!(bounds.x + bounds.width < width / 3.);
    assert_eq!(node.size().height, 68.);
}

#[tokio::test]
async fn compact_marquees_scroll_only_overflowing_lines_and_leave_clock_fixed() {
    use iced::advanced::{
        Layout, Shell, clipboard, mouse,
        renderer::{self, Headless, Renderer as _},
    };
    use std::time::Duration;

    let mut r = test_renderer().await;
    let mut app = App::new(true);
    let cover = super::motion::cover::Slot::default();
    let limits = Limits::new(Size::ZERO, Size::new(846., 100.));
    for (title, artist) in [(true, false), (false, true), (true, true)] {
        let mut track = demo_tracks().remove(0);
        track.title = if title {
            "Очень длинное название ".repeat(4)
        } else {
            "Трек".into()
        };
        track.artist = if artist {
            "Длинное имя исполнителя ".repeat(4)
        } else {
            "Я".into()
        };
        track.artists.clear();
        app.test_set_player_track(track);
        let mut dock = super::player::compact(&app, &cover);
        let mut tree = Tree::new(dock.as_widget());
        let node = dock.as_widget_mut().layout(&mut tree, &r, &limits);
        let start = Instant::now();
        let mut frame = |seconds| {
            let now = start + Duration::from_secs(seconds);
            dock.as_widget_mut().update(
                &mut tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(now)),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &r,
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &node.bounds(),
            );
            r.reset(node.bounds());
            dock.as_widget().draw(
                &tree,
                &mut r,
                &super::theme(&app),
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &node.bounds(),
            );
            r.screenshot(Size::new(846, 68), 1., iced::Color::BLACK)
        };
        let before = frame(0);
        let after = frame(3);
        // Sample the two caption lines and the adjacent clock independently.
        let changed = |x: usize, end: usize, rows: std::ops::Range<usize>| {
            rows.into_iter().any(|y| {
                let span = 4 * (846 * y + x)..4 * (846 * y + end);
                before[span.clone()] != after[span]
            })
        };
        assert_eq!(changed(76, 136, 18..34), title, "title={title}, artist={artist}");
        assert_eq!(changed(76, 136, 39..54), artist, "title={title}, artist={artist}");
        assert!(!changed(146, 218, 39..54));
    }
}

#[tokio::test]
async fn player_buttons_stay_aligned_across_screens() {
    use iced::advanced::Layout;
    use iced::Rectangle;

    fn collect(layout: Layout<'_>, height: f32, buttons: &mut Vec<Rectangle>) {
        let rect = layout.bounds();
        if rect.y > height - 70.
            && rect.width == rect.height
            && matches!(rect.width, 30. | 34. | 40.)
        {
            buttons.push(rect);
            return;
        }
        for child in layout.children() {
            collect(child, height, buttons);
        }
    }

    let renderer = test_renderer().await;
    let mut app = App::new(true);
    let mut track = demo_tracks().remove(0);
    track.title = "Очень длинное название ".repeat(15);
    app.test_set_player_track(track);
    for (width, height) in [(870., 460.), (1150., 730.), (1920., 1080.)] {
        let mut reference = Vec::new();
        for screen in [
            PlayerScreen::Library,
            PlayerScreen::Track,
            PlayerScreen::Lyrics { from_track: true },
            PlayerScreen::Queue { from_track: true },
        ] {
            app.test_set_player_screen(screen);
            let mut view = app_view(&app);
            let mut tree = Tree::new(view.as_widget());
            let limits = Limits::new(Size::ZERO, Size::new(width, height));
            let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
            let mut buttons = Vec::new();
            collect(Layout::new(&node), height, &mut buttons);
            buttons.sort_by(|a, b| a.x.total_cmp(&b.x));
            assert!(buttons.len() >= 11, "{screen:?} {width}: {buttons:?}");
            if screen == PlayerScreen::Library {
                reference = buttons;
            } else {
                assert_eq!(buttons, reference, "{screen:?} {width}");
            }
        }
    }
}

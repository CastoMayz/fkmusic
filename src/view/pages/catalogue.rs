use crate::app::playlists::Action as Playlist;
use crate::view::widgets::Control;
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Border, ContentFit, Element, Fill};

use crate::{
    app::{
        App, Message,
        accounts::Action as Account,
        catalogue::{Action as Catalogue, Detail, Target},
        transition::{
            PLAYLIST_CARD_SPACING, PLAYLIST_CARD_WIDTH, PLAYLIST_COVER_SIZE, track_list_id,
        },
    },
    model::{Platform, PlaylistPrompt, VkArtist, VkPlaylist},
    view::{
        icons::{self, Icon},
        motion::animate,
        pages::settings::{soundcloud_login_prompt, vk_catalogue_login, youtube_login_prompt},
        style,
        widgets::{
            artwork, avatar, empty, gutter, heading, loading_box, local_playlist_card,
            local_playlist_picker_card, playlist_edit_controls, source_switch, track_list,
            track_row, tracks_count_label,
        },
    },
};

pub(in crate::view) fn vk_library(app: &App) -> Element<'_, Message> {
    let music = app.music_view();
    if music.show_dislikes {
        return dislikes(app, music.disliked_tracks, music.removing, music.dislike_notice);
    }
    let services = app.service_status();
    let source = music.source;
    let header = gutter(
        row![
            heading("Моя музыка").width(Fill),
            Control::Sm
                .action("Дизлайки")
                .style(style::secondary_button)
                .on_press(Message::ShowDislikes(true)),
            source_switch(app, source),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    );
    let mut body = column![header].spacing(16).height(Fill);

    if source.is_fk() {
        return fk_music_body(app, body);
    }

    let platform = source.platform().expect("online music platform");
    let (connected, loaded, tracks, total, next_offset, busy, error) = match platform {
        Platform::YouTube => (
            services.youtube_connected,
            music.yt_loaded,
            music.yt_tracks,
            music.yt_total,
            music.yt_next_offset,
            music.yt_loading,
            music.yt_error,
        ),
        Platform::SoundCloud => (
            services.soundcloud_connected,
            music.sc_loaded,
            music.sc_tracks,
            music.sc_total,
            music.sc_next_offset,
            music.sc_loading,
            music.sc_error,
        ),
        Platform::Vk => (
            services.vk_has_library,
            music.vk_loaded,
            music.vk_tracks,
            music.vk_total,
            music.vk_next_offset,
            music.vk_loading,
            music.vk_error,
        ),
    };
    if !connected && tracks.is_empty() {
        let prompt = match platform {
            Platform::YouTube => youtube_login_prompt(app),
            Platform::SoundCloud => soundcloud_login_prompt(app),
            Platform::Vk => vk_catalogue_login(app),
        };
        return body.push(gutter(prompt)).into();
    }
    let load = |offset| match platform {
        Platform::YouTube => Message::Accounts(Account::Library(offset)),
        Platform::SoundCloud => Message::Accounts(Account::SoundCloudLibrary(offset)),
        Platform::Vk => Message::LoadVkLibrary(offset),
    };

    let c = style::colors(app);
    let page = app.page();
    let play_all = (!tracks.is_empty()).then(|| {
        Control::Md
            .with_icon("Слушать", Icon::Play, c.on_accent)
            .style(style::primary_button)
            .on_press(Message::PlayList(page, None))
    });

    body = body.push(gutter(
        row![
            play_all,
            connected.then(|| {
                Control::Md
                    .action("Обновить")
                    .style(style::secondary_button)
                    .on_press_maybe((!busy).then(|| load(0)))
            }),
            (loaded || !tracks.is_empty()).then(|| text(match total {
                Some(total) => format!("Загружено {} из {total}", tracks.len()),
                None => tracks_count_label(tracks.len() as u32),
            })
            .size(13)
            .color(c.muted)),
            (busy && !tracks.is_empty()).then(|| text("Обновляем…").size(12).color(c.dim)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ));

    if let Some(error) = error {
        body = body.push(gutter(text(error).size(14).color(c.error)));
    }
    if !tracks.is_empty() {
        let rows = tracks
            .iter()
            .enumerate()
            .map(|(index, track)| track_row(app, track, index, None));
        body = body.push(track_list(page, column(rows).spacing(6)));
    } else if loaded {
        body = body.push(gutter(empty(if next_offset.is_none() {
            "Сохранённых треков пока нет"
        } else {
            "На этой странице нет доступных записей"
        })));
    } else if busy {
        body = body.push(gutter(loading_box("Загружаем сохранённые треки…")));
    }
    if connected && let Some(offset) = next_offset {
        body = body.push(
            container(
                Control::Md
                    .action(if busy {
                        "Загрузка…"
                    } else {
                        "Загрузить ещё"
                    })
                    .style(style::secondary_button)
                    .on_press_maybe((!busy).then(|| load(offset))),
            )
            .padding(iced::Padding {
                right: style::SCROLL_GUTTER,
                bottom: 14.,
                ..Default::default()
            }),
        );
    }
    body.into()
}

pub(in crate::view) fn vk_playlists(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let playlists = app.playlists_view();
    let services = app.service_status();
    let accounts = app.accounts_view();
    let source = playlists.source;

    let header = gutter(
        row![
            heading("Плейлисты").width(Fill),
            source_switch(app, source),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    let mut body = column![header].spacing(16).height(Fill);

    if source.is_fk() {
        return fk_playlists_body(app, body);
    }

    let platform = source.platform().expect("online playlists platform");

    let (loaded, items, total, next_offset, busy, error, refresh) = match platform {
        Platform::YouTube => {
            if !services.youtube_connected {
                return body.push(gutter(youtube_login_prompt(app))).into();
            }
            (
                playlists.yt_loaded,
                playlists.yt_items,
                playlists.yt_total,
                None,
                playlists.yt_loading,
                playlists.yt_error,
                Message::Accounts(Account::Playlists),
            )
        }
        Platform::SoundCloud => {
            if !services.soundcloud_connected {
                return body.push(gutter(soundcloud_login_prompt(app))).into();
            }
            (
                playlists.sc_loaded,
                playlists.sc_items,
                playlists.sc_total,
                None,
                playlists.sc_loading,
                playlists.sc_error,
                Message::Accounts(Account::SoundCloudPlaylists),
            )
        }
        Platform::Vk => {
            if !services.vk_has_library {
                return body.push(gutter(vk_catalogue_login(app))).into();
            }
            (
                playlists.vk_loaded,
                playlists.vk_items,
                playlists.vk_total,
                playlists.vk_next_offset,
                playlists.vk_loading,
                playlists.vk_error,
                Message::Catalogue(Catalogue::Playlists(0)),
            )
        }
    };
    let account_busy = match platform {
        Platform::YouTube => accounts.youtube_busy,
        Platform::SoundCloud => accounts.soundcloud_busy,
        Platform::Vk => false,
    };
    let editable = !services.vk_demo && !playlists.remote_busy && !account_busy;
    let create = editable
        && !playlists.remote_name.trim().is_empty()
        && playlists.remote_name.trim().chars().count() <= 150;
    let name = Control::Md
        .input("Новый плейлист", playlists.remote_name)
        .width(220)
        .on_input_maybe(editable.then_some(|value| Message::Playlist(Playlist::RemoteName(value))))
        .on_submit_maybe(create.then_some(Message::Playlist(Playlist::CreateRemote)));
    body = body.push(gutter(
        row![
            name,
            Control::Md
                .action("Создать")
                .style(style::primary_button)
                .on_press_maybe(create.then_some(Message::Playlist(Playlist::CreateRemote))),
            Control::Md
                .action("Обновить")
                .style(style::secondary_button)
                .on_press_maybe((!busy).then_some(refresh)),
            total.map(|total| text(format!("Плейлистов: {total}")).size(13).color(c.muted)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ));
    if let Some(track) = playlists.remote_track
        && track.platform() == platform
    {
        body = body.push(gutter(
            row![
                text(format!("Добавить в плейлист · {}", track.title())).size(14),
                Control::Sm
                    .action("Отмена")
                    .style(style::secondary_button)
                    .on_press_maybe(
                        (!playlists.remote_busy).then_some(Message::Playlist(Playlist::CancelRemote))
                    ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
    }
    if let Some(error) = error {
        body = body.push(gutter(text(error).size(14).color(c.error)));
    }
    if loaded {
        if items.is_empty() {
            body = body.push(gutter(empty("Плейлистов пока нет")));
        } else {
            body = body.push(playlist_grid(app, items));
        }
        if platform.is_vk() && let Some(offset) = next_offset {
            body = body.push(more_button(busy, Catalogue::Playlists(offset)));
        }
    } else if busy {
        body = body.push(gutter(loading_box("Загружаем плейлисты…")));
    }
    body.into()
}

fn fk_music_body<'a>(
    app: &'a App,
    mut body: iced::widget::Column<'a, Message>,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let music = app.music_view();
    let services = app.service_status();
    let page = app.page();
    let any_loading = (services.vk_has_library && music.vk_loading)
        || (services.youtube_connected && music.yt_loading)
        || (services.soundcloud_connected && music.sc_loading);

    let play_all = (!music.fk_tracks.is_empty()).then(|| {
        Control::Md
            .with_icon("Слушать", Icon::Play, c.on_accent)
            .style(style::primary_button)
            .on_press(Message::PlayList(page, None))
    });

    body = body.push(gutter(
        row![
            play_all,
            Control::Md
                .action("Обновить")
                .style(style::secondary_button)
                .on_press_maybe((!any_loading).then_some(Message::RefreshFkMusic)),
            text(tracks_count_label(music.fk_tracks.len() as u32))
                .size(13)
                .color(c.muted),
            any_loading.then(|| text("Обновляем площадки…").size(12).color(c.dim)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ));

    for error in [
        services.vk_has_library.then_some(music.vk_error).flatten(),
        services.youtube_connected.then_some(music.yt_error).flatten(),
        services
            .soundcloud_connected
            .then_some(music.sc_error)
            .flatten(),
    ]
    .into_iter()
    .flatten()
    {
        body = body.push(gutter(text(error).size(13).color(c.error)));
    }

    if music.fk_tracks.is_empty() {
        if any_loading {
            body = body.push(gutter(loading_box("Собираем треки со всех площадок…")));
        } else {
            body = body.push(gutter(empty(
                "Здесь собраны треки со всех подключённых площадок и сохранённые в плейлистах fk.",
            )));
        }
    } else {
        let rows = music
            .fk_tracks
            .iter()
            .enumerate()
            .map(|(index, track)| track_row(app, track, index, None));
        body = body.push(track_list(page, column(rows).spacing(6)));
    }
    body.into()
}

fn fk_playlists_body<'a>(
    app: &'a App,
    mut body: iced::widget::Column<'a, Message>,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let library = app.library_view();
    let playlists = app.playlists_view();
    let services = app.service_status();

    let any_loading = (services.vk_has_library && playlists.vk_loading)
        || (services.youtube_connected && playlists.yt_loading)
        || (services.soundcloud_connected && playlists.sc_loading);
    let can_create = library.available && !library.new_playlist_name.trim().is_empty();
    let total_count = library.playlists.len()
        + usize::from(services.vk_has_library) * playlists.vk_items.len()
        + usize::from(services.youtube_connected) * playlists.yt_items.len()
        + usize::from(services.soundcloud_connected) * playlists.sc_items.len();

    body = body.push(gutter(
        row![
            Control::Md
                .input("Новый плейлист fk", library.new_playlist_name)
                .on_input(|value| Message::Playlist(Playlist::LocalName(value)))
                .on_submit_maybe(can_create.then_some(Message::Playlist(Playlist::CreateLocal)))
                .width(220),
            Control::Md
                .action("Создать")
                .style(style::primary_button)
                .on_press_maybe(can_create.then_some(Message::Playlist(Playlist::CreateLocal))),
            Control::Md
                .action("Обновить")
                .style(style::secondary_button)
                .on_press_maybe((!any_loading).then_some(Message::RefreshFkPlaylists)),
            text(format!("Плейлистов: {total_count}"))
                .size(13)
                .color(c.muted),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ));

    if let Some(track) = playlists.remote_track {
        body = body.push(gutter(
            row![
                text(format!("Добавить в плейлист · {}", track.title())).size(14),
                Control::Sm
                    .action("Отмена")
                    .style(style::secondary_button)
                    .on_press_maybe(
                        (!playlists.remote_busy).then_some(Message::Playlist(Playlist::CancelRemote))
                    ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
        let mut sections = column![].spacing(22).width(Fill);
        if library.available && !library.playlists.is_empty() {
            let local_cards = library.playlists.iter().map(|(id, name)| {
                local_playlist_picker_card(app, *id, name.as_str(), playlists.remote_busy)
            });
            sections = sections.push(
                column![heading("Плейлисты fk").size(20), playlist_cards_row(local_cards)]
                    .spacing(12),
            );
        }
        let platform_items: &[VkPlaylist] = match track.platform() {
            Platform::Vk if services.vk_has_library => playlists.vk_items,
            Platform::YouTube if services.youtube_connected => playlists.yt_items,
            Platform::SoundCloud if services.soundcloud_connected => playlists.sc_items,
            _ => &[],
        };
        let remote_cards: Vec<_> = platform_items
            .iter()
            .filter(|playlist| app.can_add_to_remote_playlist(playlist, track))
            .map(|playlist| playlist_picker_card(app, playlist, playlists.remote_busy))
            .collect();
        if !remote_cards.is_empty() {
            sections = sections.push(
                column![
                    heading(track.platform().label()).size(20),
                    playlist_cards_row(remote_cards),
                ]
                .spacing(12),
            );
        } else if library.playlists.is_empty() {
            sections = sections.push(empty("Создай плейлист выше, чтобы добавить в него трек."));
        }
        return body
            .push(
                scrollable(sections.padding(style::scroll_padding()))
                    .direction(style::vertical_scrollbar())
                    .style(style::scroll_style)
                    .id(track_list_id(app.page()))
                    .height(Fill),
            )
            .into();
    }

    let mut sections = column![].spacing(22).width(Fill);
    if !library.available {
        sections = sections.push(empty("Локальная библиотека недоступна."));
    } else if library.playlists.is_empty() {
        sections = sections.push(
            column![
                heading("Плейлисты fk").size(20),
                empty("Плейлистов fk пока нет. Создай первый выше."),
            ]
            .spacing(12),
        );
    } else {
        let local_cards = library
            .playlists
            .iter()
            .map(|(id, name)| local_playlist_card(app, *id, name.as_str()));
        sections = sections.push(
            column![heading("Плейлисты fk").size(20), playlist_cards_row(local_cards)]
                .spacing(12),
        );
    }

    if services.vk_has_library
        && (!playlists.vk_items.is_empty() || playlists.vk_loading || playlists.vk_error.is_some())
    {
        sections = sections.push(remote_playlist_section(
            app,
            "Плейлисты ВК",
            playlists.vk_items,
            playlists.vk_loading,
            playlists.vk_error,
            playlists
                .vk_next_offset
                .map(|offset| more_button(playlists.vk_loading, Catalogue::Playlists(offset))),
        ));
    }
    if services.youtube_connected
        && (!playlists.yt_items.is_empty() || playlists.yt_loading || playlists.yt_error.is_some())
    {
        sections = sections.push(remote_playlist_section(
            app,
            "Плейлисты YouTube Music",
            playlists.yt_items,
            playlists.yt_loading,
            playlists.yt_error,
            None,
        ));
    }
    if services.soundcloud_connected
        && (!playlists.sc_items.is_empty() || playlists.sc_loading || playlists.sc_error.is_some())
    {
        sections = sections.push(remote_playlist_section(
            app,
            "Плейлисты SoundCloud",
            playlists.sc_items,
            playlists.sc_loading,
            playlists.sc_error,
            None,
        ));
    }

    let page = app.page();
    body.push(
        scrollable(sections.padding(style::scroll_padding()))
            .direction(style::vertical_scrollbar())
            .style(style::scroll_style)
            .id(track_list_id(page))
            .on_scroll(move |viewport| {
                Message::TrackScroll(page, viewport.absolute_offset().y, viewport.bounds().height)
            })
            .height(Fill),
    )
    .into()
}

fn playlist_cards_row<'a>(
    cards: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    column![
        row(cards)
            .spacing(PLAYLIST_CARD_SPACING)
            .wrap()
            .vertical_spacing(PLAYLIST_CARD_SPACING)
    ]
    .width(Fill)
    .into()
}

fn remote_playlist_section<'a>(
    app: &'a App,
    title: &'static str,
    items: &'a [VkPlaylist],
    loading: bool,
    error: Option<&'a str>,
    footer: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let mut section = column![heading(title).size(20)].spacing(12).width(Fill);
    if let Some(error) = error {
        section = section.push(text(error).size(13).color(c.error));
    }
    if items.is_empty() && loading {
        section = section.push(loading_box("Загружаем плейлисты…"));
    } else if !items.is_empty() {
        section = section.push(playlist_cards_row(
            items.iter().map(|playlist| playlist_grid_card(app, playlist)),
        ));
    }
    if let Some(footer) = footer {
        section = section.push(footer);
    }
    section.into()
}

fn more_button<'a>(busy: bool, action: Catalogue) -> Element<'a, Message> {
    container(
        Control::Md
            .action(if busy {
                "Загрузка…"
            } else {
                "Загрузить ещё"
            })
            .style(style::secondary_button)
            .on_press_maybe((!busy).then_some(Message::Catalogue(action))),
    )
    .padding(iced::Padding {
        right: style::SCROLL_GUTTER,
        bottom: 14.,
        ..Default::default()
    })
    .into()
}

fn playlist_grid<'a>(app: &App, items: &'a [VkPlaylist]) -> Element<'a, Message> {
    let playlists = app.playlists_view();
    let selecting = playlists
        .remote_track
        .filter(|track| playlists.source.platform() == Some(track.platform()));
    let cards = items
        .iter()
        .filter(|playlist| {
            selecting.is_none_or(|track| app.can_add_to_remote_playlist(playlist, track))
        })
        .map(|playlist| {
            if selecting.is_some() {
                playlist_picker_card(app, playlist, playlists.remote_busy)
            } else {
                playlist_grid_card(app, playlist)
            }
        })
        .collect::<Vec<_>>();
    if selecting.is_some() && cards.is_empty() {
        return gutter(empty(
            "Здесь появятся твои плейлисты. Можно создать новый.",
        ));
    }
    let page = app.page();
    let grid = column![
        row(cards)
            .spacing(PLAYLIST_CARD_SPACING)
            .wrap()
            .vertical_spacing(PLAYLIST_CARD_SPACING)
    ]
    .width(Fill)
    .padding(style::scroll_padding());
    scrollable(grid)
        .direction(style::vertical_scrollbar())
        .style(style::scroll_style)
        .id(track_list_id(page))
        .on_scroll(move |viewport| {
            Message::TrackScroll(page, viewport.absolute_offset().y, viewport.bounds().height)
        })
        .height(Fill)
        .into()
}

fn playlist_cover<'a>(app: &App, playlist: &VkPlaylist, size: f32) -> Element<'a, Message> {
    let radius = (size * 0.08).clamp(8., 12.);
    if let Some(handle) = playlist
        .artwork
        .as_deref()
        .and_then(|url| app.artwork_thumb(url))
    {
        return container(animate::fade_image(
            handle,
            size,
            size,
            radius,
            ContentFit::Cover,
            true,
        ))
        .width(size)
        .height(size)
        .clip(true)
        .into();
    }
    let icon = if playlist.is_album() {
        Icon::Music
    } else {
        Icon::Playlists
    };
    let emblem_size = (size * 0.38).clamp(40., 60.);
    let emblem = container(icons::draw_themed(
        icon,
        |c| c.muted,
        (emblem_size * 0.46).clamp(18., 28.),
    ))
    .center_x(emblem_size)
    .center_y(emblem_size)
    .style(move |theme| {
        let c = style::of(theme);
        container::Style {
            background: Some(c.panel.into()),
            border: Border {
                color: c.border_subtle,
                width: 1.,
                radius: (emblem_size * 0.5).into(),
            },
            ..Default::default()
        }
    });
    container(emblem)
        .center_x(size)
        .center_y(size)
        .style(move |theme| {
            let c = style::of(theme);
            container::Style {
                background: Some(c.panel_elevated.into()),
                border: Border {
                    color: c.border_subtle,
                    width: 1.,
                    radius: radius.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

fn playlist_card_summary(playlist: &VkPlaylist) -> String {
    let mut parts = Vec::new();
    let subtitle = playlist
        .subtitle
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if playlist.is_album() {
        parts.push(subtitle.unwrap_or("Релиз").to_owned());
        if let Some(year) = playlist.year {
            parts.push(year.to_string());
        } else if let Some(count) = playlist.count {
            parts.push(tracks_count_label(count));
        }
        return parts.join(" · ");
    }
    if let Some(subtitle) = subtitle.filter(|value| *value != playlist.title.trim()) {
        parts.push(subtitle.to_owned());
    }
    if let Some(count) = playlist.count {
        parts.push(tracks_count_label(count));
    }
    if parts.is_empty() {
        if let Some(year) = playlist.year {
            format!("Плейлист · {year}")
        } else {
            "Плейлист".into()
        }
    } else {
        parts.join(" · ")
    }
}

pub(super) fn playlist_grid_card<'a>(app: &App, playlist: &'a VkPlaylist) -> Element<'a, Message> {
    let c = style::colors(app);
    let summary = playlist_card_summary(playlist);
    button(
        column![
            playlist_cover(app, playlist, PLAYLIST_COVER_SIZE),
            column![
                text(&playlist.title)
                    .size(14)
                    .font(style::STRONG)
                    .color(c.paper)
                    .wrapping(text::Wrapping::None),
                text(summary)
                    .size(12)
                    .color(c.muted)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(4)
            .width(PLAYLIST_COVER_SIZE)
            .clip(true),
        ]
        .spacing(10),
    )
    .width(PLAYLIST_CARD_WIDTH)
    .padding(style::CARD_PADDING)
    .style(style::card_button)
    .on_press(Message::Catalogue(Catalogue::Open(Target::Playlist(
        playlist.clone(),
    ))))
    .into()
}

fn playlist_picker_card<'a>(
    app: &App,
    playlist: &'a VkPlaylist,
    busy: bool,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let summary = playlist_card_summary(playlist);
    let action_badge = container(
        row![
            icons::draw_sized(
                Icon::Plus,
                if busy { c.dim } else { c.accent_bright },
                13.,
            ),
            text("Добавить")
                .size(12)
                .font(style::STRONG)
                .color(if busy { c.dim } else { c.accent_bright }),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding([5, 10])
    .width(PLAYLIST_COVER_SIZE)
    .align_x(Alignment::Center)
    .style(move |theme| {
        let c = style::of(theme);
        let (background, border_color) = if busy {
            (c.panel_elevated, c.border_subtle)
        } else {
            (c.accent_tint, c.accent_ring)
        };
        container::Style::default().background(background).border(Border {
            color: border_color,
            width: 1.,
            radius: style::BUTTON_RADIUS.into(),
        })
    });

    button(
        column![
            playlist_cover(app, playlist, PLAYLIST_COVER_SIZE),
            column![
                text(&playlist.title)
                    .size(14)
                    .font(style::STRONG)
                    .color(c.paper)
                    .wrapping(text::Wrapping::None),
                text(summary)
                    .size(12)
                    .color(c.muted)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(4)
            .width(PLAYLIST_COVER_SIZE)
            .clip(true),
            action_badge,
        ]
        .spacing(10),
    )
    .width(PLAYLIST_CARD_WIDTH)
    .padding(style::CARD_PADDING)
    .style(style::card_button)
    .on_press_maybe((!busy).then(|| Message::Playlist(Playlist::AddRemote(playlist.clone()))))
    .into()
}

pub(super) fn artist_card<'a>(app: &App, artist: &'a VkArtist) -> Element<'a, Message> {
    const AVATAR_SIZE: f32 = 96.;
    let c = style::colors(app);
    button(
        column![
            avatar(app, artist.artwork.as_deref(), AVATAR_SIZE),
            column![
                container(
                    text(&artist.name)
                        .size(15)
                        .font(style::STRONG)
                        .color(c.paper)
                        .wrapping(text::Wrapping::None),
                )
                .center_x(Fill)
                .clip(true),
                text("Исполнитель").size(12).color(c.muted),
            ]
            .spacing(4)
            .align_x(Alignment::Center)
            .width(Fill),
        ]
        .spacing(12)
        .align_x(Alignment::Center),
    )
    .style(style::card_button)
    .padding([18, 12])
    .width(PLAYLIST_CARD_WIDTH)
    .on_press(Message::Catalogue(Catalogue::Open(Target::Artist(
        artist.clone(),
    ))))
    .into()
}

fn playlist_label(playlist: &VkPlaylist) -> String {
    let kind = if playlist.is_album() {
        "Релиз"
    } else {
        "Плейлист"
    };
    let mut labels = vec![playlist.subtitle.clone().unwrap_or_else(|| kind.into())];
    if let Some(year) = playlist.year {
        labels.push(year.to_string());
    }
    if let Some(count) = playlist.count {
        labels.push(tracks_count_label(count));
    }
    labels.join(" · ")
}

pub(in crate::view) fn vk_detail(app: &App) -> Element<'_, Message> {
    vk_detail_view(app, app.detail_view())
}

pub(in crate::view) fn vk_detail_view<'a>(
    app: &'a App,
    detail: Option<&'a Detail>,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let services = app.service_status();
    if !services.vk_has_library && !detail.is_some_and(|detail| !detail.target.platform().is_vk()) {
        return gutter(vk_catalogue_login(app));
    }
    let mut body = column![gutter(
        Control::Sm
            .with_icon("Назад", Icon::Back, c.paper)
            .style(style::secondary_button)
            .on_press(Message::Catalogue(Catalogue::Back)),
    )]
    .spacing(14)
    .height(Fill);

    let Some(detail) = detail else {
        return body.into();
    };
    let (label, cover_url, subtitle) = match &detail.target {
        Target::Playlist(playlist) => (
            &playlist.title,
            playlist.artwork.as_deref(),
            playlist_label(playlist),
        ),
        Target::Artist(artist) => return body.push(artist_overview(app, detail, artist)).into(),
        Target::ArtistTracks(artist) => (
            &artist.name,
            artist.artwork.as_deref(),
            "Все треки исполнителя".into(),
        ),
    };

    let header_art = if matches!(&detail.target, Target::ArtistTracks(_)) {
        avatar(app, cover_url, 88.)
    } else {
        artwork(app, cover_url, 96.)
    };

    let mut meta = column![heading(label), text(subtitle).size(14).color(c.muted)]
        .spacing(6)
        .width(Fill)
        .clip(true);
    if let Target::Playlist(playlist) = &detail.target {
        if let Some(description) = &playlist.description {
            meta = meta.push(
                container(text(description).size(13).color(c.dim))
                    .max_height(36)
                    .clip(true),
            );
        }
        if app.can_edit_remote_playlist(playlist) {
            let playlists = app.playlists_view();
            let rename_value = match playlists.prompt {
                Some(PlaylistPrompt::RenameRemote {
                    playlist: current,
                    name,
                }) if current.same(playlist) => Some(name.as_str()),
                _ => None,
            };
            let deleting = matches!(
                playlists.prompt,
                Some(PlaylistPrompt::DeleteRemote { playlist: current }) if current.same(playlist)
            );
            meta = meta.push(playlist_edit_controls(
                rename_value,
                deleting,
                playlists.remote_busy,
                Message::Playlist(Playlist::StartRenameRemote(playlist.clone())),
                Message::Playlist(Playlist::StartDeleteRemote(playlist.clone())),
            ));
        }
    }

    body = body.push(gutter(
        container(
            row![header_art, meta]
                .spacing(18)
                .align_y(Alignment::Center),
        )
        .padding(style::PANEL_PADDING)
        .width(Fill)
        .style(style::panel),
    ));
    body.push(detail_tracks(app, detail)).into()
}

fn artist_overview<'a>(
    app: &'a App,
    detail: &'a Detail,
    reference: &'a VkArtist,
) -> Element<'a, Message> {
    let artist = detail
        .profile
        .as_ref()
        .map_or(reference, |profile| &profile.artist);
    let url = artist.artwork.as_deref().or(reference.artwork.as_deref());
    let cover = url.and_then(|url| app.artwork_cover(url));
    let thumb = url.and_then(|url| app.artwork_thumb(url));

    let c = style::colors(app);
    let mut body = column![artist_hero(app, detail, artist, cover, thumb)].spacing(20);

    if let Some(error) = &detail.error {
        body = body.push(
            column![
                text(error).size(14).color(c.error),
                Control::Md
                    .action("Повторить")
                    .style(style::secondary_button)
                    .on_press(Message::Catalogue(Catalogue::LoadDetail)),
            ]
            .spacing(8),
        );
    } else if let Some(profile) = &detail.profile {
        let title = if artist.id.is_some() {
            "Популярные треки"
        } else {
            "Треки по имени исполнителя"
        };
        let mut tracks_head = row![heading(title).size(20).width(Fill)]
            .spacing(8)
            .align_y(Alignment::Center);
        if detail.has_more_popular() {
            tracks_head = tracks_head.push(
                Control::Sm
                    .action(if detail.popular_expanded {
                        "Свернуть"
                    } else {
                        "Ещё"
                    })
                    .style(style::secondary_button)
                    .on_press(Message::Catalogue(Catalogue::ExpandPopular)),
            );
        }
        let tracks = detail.popular_tracks();
        let popular = if tracks.is_empty() {
            empty("Нет доступных треков")
        } else {
            column(
                tracks
                    .iter()
                    .enumerate()
                    .map(|(index, track)| track_row(app, track, index, None)),
            )
            .spacing(6)
            .into()
        };
        body = body.push(column![tracks_head, popular].spacing(10));

        if !profile.releases.is_empty() {
            let cards = row(profile
                .releases
                .iter()
                .map(|playlist| artist_playlist_card(app, playlist)))
            .spacing(12)
            .wrap()
            .vertical_spacing(12);
            body = body.push(column![heading("Плейлисты и релизы").size(20), cards].spacing(10));
        }
        if let Some(bio) = &profile.bio {
            body = body.push(
                container(
                    column![
                        heading("Об исполнителе").size(19),
                        text(bio).size(14).line_height(1.5).color(c.muted),
                    ]
                    .spacing(8),
                )
                .padding(style::PANEL_PADDING)
                .width(Fill)
                .style(style::panel),
            );
        }
    } else {
        body = body.push(loading_box("Загружаем страницу исполнителя…"));
    }

    scrollable(body.padding(style::scroll_padding()))
        .direction(style::vertical_scrollbar())
        .style(style::scroll_style)
        .on_scroll(|viewport| Message::Catalogue(Catalogue::ArtistScroll(viewport.absolute_offset().y)))
        .id(track_list_id(app.page()))
        .height(Fill)
        .into()
}

pub(in crate::view) fn artist_hero<'a>(
    app: &App,
    detail: &'a Detail,
    artist: &'a VkArtist,
    cover: Option<iced::widget::image::Handle>,
    thumb: Option<iced::widget::image::Handle>,
) -> Element<'a, Message> {
    use iced::widget::image::Handle;

    let c = style::colors(app);
    let mut stats_parts = Vec::new();
    if let Some(profile) = &detail.profile {
        if !profile.tracks.is_empty() {
            stats_parts.push(format!("Треков: {}", profile.tracks.len()));
        }
        if !profile.releases.is_empty() {
            stats_parts.push(format!("Релизов: {}", profile.releases.len()));
        }
    }
    let stats = (!stats_parts.is_empty()).then(|| stats_parts.join(" · "));
    let can_listen = detail
        .profile
        .as_ref()
        .is_some_and(|profile| !profile.tracks.is_empty());

    let mut actions = row![].spacing(10).align_y(Alignment::Center);
    if can_listen {
        actions = actions.push(
            Control::Md
                .with_icon("Слушать", Icon::Play, c.on_accent)
                .style(style::primary_button)
                .on_press(Message::PlayList(app.page(), None)),
        );
    }
    if artist.id.is_some() {
        actions = actions.push(
            Control::Md
                .action("Все треки")
                .style(style::secondary_button)
                .on_press(Message::Catalogue(Catalogue::Open(Target::ArtistTracks(
                    artist.clone(),
                )))),
        );
    }

    let badge = container(text("ИСПОЛНИТЕЛЬ").size(10).color(c.accent_bright))
        .padding([4, 10])
        .style(|theme| {
            let c = style::of(theme);
            style::pill_badge(c.accent_tint, c.accent_ring)
        });

    let wide_cover = cover.as_ref().and_then(|handle| match handle {
        Handle::Rgba { width, height, .. } if *width as f32 / (*height).max(1) as f32 > 1.85 => {
            Some((handle.clone(), *width, *height))
        }
        _ => None,
    });

    if let Some((handle, width, height)) = wide_cover {
        // Wide VK artist headers render completely unobstructed without any overlay or text scrim.
        let aspect = (width as f32 / height.max(1) as f32).max(1.);
        let avail_width = (app.page_size().width - 8.).clamp(320., 1160.);
        let banner_height = (avail_width / aspect).clamp(140., 310.);
        let banner = container(animate::fade_image(
            handle,
            Fill,
            banner_height,
            16.,
            ContentFit::Cover,
            true,
        ))
        .width(Fill)
        .max_width(1160.)
        .height(banner_height)
        .clip(true)
        .style(|theme| container::Style {
            border: Border {
                color: style::of(theme).border_subtle,
                width: 1.,
                radius: 16.0.into(),
            },
            ..Default::default()
        });

        let info_row = container(
            row![
                column![
                    badge,
                    heading(&artist.name),
                    stats.map(|s| text(s).size(13).color(c.muted)),
                ]
                .spacing(6)
                .width(Fill),
                actions,
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        )
        .max_width(1160.);

        return column![banner, info_row].spacing(16).into();
    }

    // Square, portrait, or loading artwork uses a large circular avatar with zero text overlay.
    let avatar_handle = cover.or(thumb);
    let avatar_widget: Element<'_, Message> = if let Some(handle) = avatar_handle {
        container(animate::fade_image(
            handle,
            140.,
            140.,
            70.,
            ContentFit::Cover,
            true,
        ))
        .width(144.)
        .height(144.)
        .padding(2)
        .style(|theme| {
            let c = style::of(theme);
            container::Style {
                background: Some(c.panel_elevated.into()),
                border: Border {
                    color: c.border_strong,
                    width: 1.5,
                    radius: 72.0.into(),
                },
                ..Default::default()
            }
        })
        .clip(true)
        .into()
    } else {
        container(icons::draw_sized(Icon::Artist, c.muted, 54.))
            .center_x(144.)
            .center_y(144.)
            .style(|theme| {
                let c = style::of(theme);
                container::Style {
                    background: Some(c.panel_elevated.into()),
                    border: Border {
                        color: c.border_strong,
                        width: 1.5,
                        radius: 72.0.into(),
                    },
                    ..Default::default()
                }
            })
            .into()
    };

    let identity = column![
        badge,
        heading(&artist.name),
        stats.map(|s| text(s).size(13).color(c.muted)),
        actions,
    ]
    .spacing(8)
    .width(Fill);

    container(
        row![avatar_widget, identity]
            .spacing(22)
            .align_y(Alignment::Center),
    )
    .padding(style::PANEL_PADDING)
    .width(Fill)
    .style(style::panel)
    .into()
}

fn artist_playlist_card<'a>(app: &App, playlist: &'a VkPlaylist) -> Element<'a, Message> {
    let c = style::colors(app);
    let caption = if playlist.is_album() {
        playlist
            .year
            .map_or_else(|| "Релиз".into(), |year| format!("Релиз · {year}"))
    } else {
        playlist.count.map_or_else(
            || "Плейлист".into(),
            |count| format!("Плейлист · {}", tracks_count_label(count)),
        )
    };
    button(
        column![
            playlist_cover(app, playlist, PLAYLIST_COVER_SIZE),
            column![
                text(&playlist.title)
                    .size(14)
                    .font(style::STRONG)
                    .color(c.paper)
                    .wrapping(text::Wrapping::None),
                text(caption)
                    .size(12)
                    .color(c.muted)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(4)
            .width(PLAYLIST_COVER_SIZE)
            .clip(true),
        ]
        .spacing(10),
    )
    .width(PLAYLIST_CARD_WIDTH)
    .padding(style::CARD_PADDING)
    .style(style::card_button)
    .on_press(Message::Catalogue(Catalogue::Open(Target::Playlist(
        playlist.clone(),
    ))))
    .into()
}

fn detail_tracks<'a>(app: &App, detail: &'a Detail) -> Element<'a, Message> {
    let c = style::colors(app);
    let tracks = detail.tracks();
    let busy = detail.loading;
    let remote_busy = app.playlists_view().remote_busy;
    let page = app.page();
    let mut body = column![].spacing(10).height(Fill);
    if let Some(error) = &detail.error {
        body = body.push(gutter(text(error).size(14).color(c.error)));
    }
    if tracks.is_empty() {
        if busy {
            body = body.push(gutter(loading_box("Загружаем треки…")));
        } else {
            body = body.push(gutter(empty(if detail.error.is_some() {
                "Не удалось открыть список"
            } else {
                "Нет доступных треков"
            })));
        }
        if detail.error.is_some() && detail.tracks.is_none() {
            body = body.push(gutter(
                Control::Md
                    .action("Повторить")
                    .style(style::secondary_button)
                    .on_press(Message::Catalogue(Catalogue::LoadDetail)),
            ));
        }
    } else {
        body = body.push(gutter(if detail.pending_play.is_some() {
            row![
                animate::pulse_dots(c.accent),
                text("Загружаем очередь плейлиста…").size(13).color(c.muted),
                Control::Sm
                    .action("Отменить")
                    .style(style::secondary_button)
                    .on_press(Message::Catalogue(Catalogue::CancelPlay)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
        } else {
            row![
                Control::Md
                    .with_icon("Слушать", Icon::Play, c.on_accent)
                    .style(style::primary_button)
                    .on_press(Message::PlayList(page, None)),
            ]
        }));
        let editable_playlist = match &detail.target {
            Target::Playlist(playlist) if app.can_edit_remote_playlist(playlist) => Some(playlist),
            _ => None,
        };
        body = body.push(track_list(
            page,
            column(tracks.iter().enumerate().map(|(index, track)| {
                let remove = editable_playlist.map(|playlist| {
                    (
                        "Убрать из плейлиста",
                        (!remote_busy)
                            .then(|| Message::Playlist(Playlist::RemoveRemoteTrack(playlist.clone(), track.clone()))),
                    )
                });
                track_row(app, track, index, remove)
            }))
            .spacing(6),
        ));
    }
    if let Some(offset) = detail.tracks.as_ref().and_then(|page| page.next_offset) {
        body = body.push(more_button(busy, Catalogue::Tracks(offset)));
    }
    body.into()
}

fn dislikes<'a>(
    app: &'a App,
    entries: &'a [crate::model::DislikedTrack],
    removing: bool,
    notice: Option<&'static str>,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let header = row![
        Control::Sm
            .action("Моя музыка")
            .style(style::secondary_button)
            .on_press(Message::ShowDislikes(false)),
        heading("Дизлайки"),
        text(entries.len().to_string())
            .size(14)
            .color(c.muted)
            .width(Fill),
        (!entries.is_empty()).then(|| Control::Sm
            .action(if removing {
                "Снимаем…"
            } else {
                "Снять все"
            })
            .style(style::secondary_button)
            .on_press_maybe((!removing).then_some(Message::ClearDislikes))),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let rows = entries.iter().enumerate().map(|(index, entry)| {
        track_row(app, &entry.track, index, None)
    });
    column![
        gutter(header),
        gutter(
            text(if entries.is_empty() {
                "Пока нет дизлайков"
            } else {
                "Эти треки пропускаются в волнах"
            })
            .size(13)
            .color(c.muted),
        ),
        notice.map(|msg| gutter(text(msg).size(13).color(c.error))),
        track_list(app.page(), column(rows).spacing(6))
    ]
    .spacing(16)
    .height(Fill)
    .into()
}

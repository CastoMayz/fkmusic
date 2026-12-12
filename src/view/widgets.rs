use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Border, Color, ContentFit, Element, Fill};

use crate::{
    app::{
        App, Message,
        catalogue::{Action as Catalogue, Target},
        transition::{PLAYLIST_CARD_WIDTH, TRACK_ROW_HEIGHT, track_list_id},
    },
    library::FAVORITES,
    model::{BrowseSource, Page, Platform, PlayerScreen, Track, WaveSource},
};

use super::{
    icons::{self, Icon},
    motion::{animate, switcher},
    style,
};

pub(in crate::view) fn platform_icon(platform: Platform) -> Icon {
    match platform {
        Platform::Vk => Icon::PlatformVk,
        Platform::YouTube => Icon::PlatformYouTube,
        Platform::SoundCloud => Icon::PlatformSoundCloud,
    }
}

pub(in crate::view) fn source_icon(source: BrowseSource) -> Icon {
    match source {
        BrowseSource::Fk => Icon::PlatformFk,
        BrowseSource::Vk => Icon::PlatformVk,
        BrowseSource::YouTube => Icon::PlatformYouTube,
        BrowseSource::SoundCloud => Icon::PlatformSoundCloud,
    }
}

pub(in crate::view) fn wave_icon(source: WaveSource) -> Icon {
    match source {
        WaveSource::Fk => Icon::PlatformFk,
        WaveSource::Vk => Icon::PlatformVk,
        WaveSource::YouTube => Icon::PlatformYouTube,
        WaveSource::SoundCloud => Icon::PlatformSoundCloud,
    }
}

fn switch_icon_button<'a>(
    icon: Icon,
    hint: &'static str,
    active: bool,
    active_color: Color,
    message: Option<Message>,
    c: style::Palette,
) -> Element<'a, Message> {
    let icon_color = if message.is_none() {
        c.dim
    } else if active {
        active_color
    } else {
        c.muted
    };
    iced::widget::tooltip(
        button(
            container(icons::draw_sized(icon, icon_color, 18.))
                .center_x(38)
                .center_y(30),
        )
        .padding([2, 4])
        .style(style::switch_button(active))
        .on_press_maybe(message),
        container(text(hint).size(12).style(style::text_paper))
            .padding([5, 9])
            .style(style::tooltip_box),
        iced::widget::tooltip::Position::Bottom,
    )
    .delay(std::time::Duration::from_millis(280))
    .into()
}

fn sliding_switch_box<'a>(
    active_index: Option<usize>,
    active_accent: Color,
    animated: bool,
    translucent: bool,
    items: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(switcher::sliding_switch(
        active_index,
        active_accent,
        animated,
        4.,
        items,
    ))
    .padding(4)
    .style(move |theme| {
        let c = style::of(theme);
        let bg = if translucent {
            Color {
                a: if c.is_light { 0.78 } else { 0.64 },
                ..c.panel
            }
        } else {
            c.panel
        };
        container::Style::default()
            .background(bg)
            .border(Border {
                color: c.border_subtle,
                width: 1.,
                radius: 13.0.into(),
            })
    })
    .into()
}

pub(in crate::view) fn source_switch(app: &App, selected: BrowseSource) -> Element<'_, Message> {
    let page = app.page();
    browse_source_switch(
        selected,
        app.animations_enabled(),
        app.service_status().vk_demo,
        style::colors(app),
        false,
        move |source| Message::SourceChanged(page, source),
    )
}

pub(in crate::view) fn default_source_switch<'a>(
    selected: BrowseSource,
    animated: bool,
    demo: bool,
    c: style::Palette,
    on_select: impl Fn(BrowseSource) -> Message + 'a,
) -> Element<'a, Message> {
    browse_source_switch(selected, animated, demo, c, true, on_select)
}

fn browse_source_switch<'a>(
    selected: BrowseSource,
    animated: bool,
    demo: bool,
    c: style::Palette,
    translucent: bool,
    on_select: impl Fn(BrowseSource) -> Message + 'a,
) -> Element<'a, Message> {
    let active_index = BrowseSource::ALL
        .iter()
        .position(|source| *source == selected);
    let active_tone = style::source_tone(selected, c);
    let items = BrowseSource::ALL
        .into_iter()
        .map(|source| {
            let active = selected == source;
            let enabled = match source {
                BrowseSource::Fk | BrowseSource::Vk => true,
                BrowseSource::YouTube | BrowseSource::SoundCloud => !demo,
            };
            let tone = style::source_tone(source, c);
            switch_icon_button(
                source_icon(source),
                source.label(),
                active,
                tone.bright,
                enabled.then(|| on_select(source)),
                c,
            )
        })
        .collect();
    sliding_switch_box(active_index, active_tone.accent, animated, translucent, items)
}

pub(in crate::view) fn wave_switch<'a>(
    selected: WaveSource,
    animated: bool,
    demo: bool,
    c: style::Palette,
    on_select: impl Fn(WaveSource) -> Message + 'a,
) -> Element<'a, Message> {
    let active_index = WaveSource::ALL
        .iter()
        .position(|source| *source == selected);
    let active_tone = style::wave_tone(selected, c);
    let items = WaveSource::ALL
        .into_iter()
        .map(|source| {
            let active = selected == source;
            let enabled = source.is_fk() || source.is_vk() || !demo;
            let tone = style::wave_tone(source, c);
            switch_icon_button(
                wave_icon(source),
                source.label(),
                active,
                tone.bright,
                enabled.then(|| on_select(source)),
                c,
            )
        })
        .collect();
    sliding_switch_box(active_index, active_tone.accent, animated, true, items)
}

pub(in crate::view) fn local_playlist_card<'a>(
    app: &App,
    id: i64,
    name: &'a str,
) -> Element<'a, Message> {
    local_playlist_card_inner(app, id, name, None)
}

pub(in crate::view) fn local_playlist_picker_card<'a>(
    app: &App,
    id: i64,
    name: &'a str,
    busy: bool,
) -> Element<'a, Message> {
    local_playlist_card_inner(app, id, name, Some(busy))
}

fn local_playlist_card_inner<'a>(
    app: &App,
    id: i64,
    name: &'a str,
    picking_busy: Option<bool>,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let tone = style::source_tone(BrowseSource::Fk, c);
    let favorites = id == FAVORITES;
    let title = if favorites {
        "Локальное избранное"
    } else {
        name
    };
    let badge = container(icons::draw_sized(
        if favorites {
            Icon::HeartFilled
        } else {
            Icon::Playlists
        },
        if favorites { tone.bright } else { c.muted },
        20.,
    ))
    .center_x(44)
    .center_y(44)
    .style(move |theme| {
        let c = style::of(theme);
        container::Style {
            background: Some(
                if favorites {
                    tone.tint
                } else {
                    c.panel_elevated
                }
                .into(),
            ),
            border: Border {
                color: if favorites {
                    tone.ring
                } else {
                    c.border_subtle
                },
                width: 1.,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    });
    let mut inner = column![
        row![
            badge,
            column![
                text(title)
                    .size(14)
                    .font(style::STRONG)
                    .color(c.paper)
                    .wrapping(text::Wrapping::None),
                text("Плейлист fk")
                    .size(12)
                    .color(c.muted)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(3)
            .width(Fill)
            .clip(true),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(10);
    if let Some(busy) = picking_busy {
        inner = inner.push(
            container(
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
            .width(Fill)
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
            }),
        );
    }
    let message = match picking_busy {
        Some(true) => None,
        Some(false) => Some(Message::AddToLocalPlaylist(id)),
        None => Some(Message::Page(Page::Library(Some(id)))),
    };
    button(inner)
        .width(PLAYLIST_CARD_WIDTH)
        .padding(12)
        .style(style::card_button)
        .on_press_maybe(message)
        .into()
}

pub(in crate::view) fn gutter<'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content)
        .padding(iced::Padding {
            right: style::SCROLL_GUTTER,
            ..Default::default()
        })
        .width(Fill)
        .into()
}

pub(in crate::view) fn track_list<'a>(
    page: Page,
    rows: iced::widget::Column<'a, Message>,
) -> Element<'a, Message> {
    scrollable(rows.padding(iced::Padding {
        right: style::SCROLL_GUTTER,
        bottom: 20.,
        ..Default::default()
    }))
    .direction(style::vertical_scrollbar())
    .style(style::scroll_style)
    .id(track_list_id(page))
    .on_scroll(move |viewport| {
        Message::TrackScroll(page, viewport.absolute_offset().y, viewport.bounds().height)
    })
    .height(Fill)
    .into()
}

pub(in crate::view) fn playlist_edit_controls<'a>(
    rename_value: Option<&'a str>,
    deleting: bool,
    busy: bool,
    on_rename: Message,
    on_delete: Message,
) -> Element<'a, Message> {
    if let Some(value) = rename_value {
        let trimmed = value.trim();
        let valid = !trimmed.is_empty() && trimmed.chars().count() <= 150 && !busy;
        return row![
            text_input("Новое название плейлиста", value)
                .on_input(Message::PlaylistPromptInput)
                .on_submit(Message::ConfirmPlaylistPrompt)
                .style(style::input_style)
                .padding(7)
                .width(210),
            button("Сохранить")
                .padding([7, 14])
                .style(style::primary_button)
                .on_press_maybe(valid.then_some(Message::ConfirmPlaylistPrompt)),
            button("Отмена")
                .padding([7, 14])
                .style(style::secondary_button)
                .on_press_maybe((!busy).then_some(Message::CancelPlaylistPrompt)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap()
        .vertical_spacing(8)
        .into();
    }
    if deleting {
        return row![
            text("Удалить плейлист?")
                .size(13)
                .style(style::text_error),
            button(text("Да, удалить").size(13).style(style::text_error))
                .padding([7, 14])
                .style(style::secondary_button)
                .on_press_maybe((!busy).then_some(Message::ConfirmPlaylistPrompt)),
            button("Отмена")
                .padding([7, 14])
                .style(style::secondary_button)
                .on_press_maybe((!busy).then_some(Message::CancelPlaylistPrompt)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into();
    }
    row![
        button("Переименовать")
            .padding([7, 14])
            .style(style::secondary_button)
            .on_press_maybe((!busy).then_some(on_rename)),
        button("Удалить")
            .padding([7, 14])
            .style(style::secondary_button)
            .on_press_maybe((!busy).then_some(on_delete)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

pub(in crate::view) fn track_row(
    app: &App,
    track: &Track,
    index: usize,
    remove: Option<(&'static str, Option<Message>)>,
) -> Element<'static, Message> {
    track_row_with_play(app, track, index, None, remove)
}

pub(in crate::view) fn track_row_with_play(
    app: &App,
    track: &Track,
    index: usize,
    custom_play: Option<Message>,
    remove: Option<(&'static str, Option<Message>)>,
) -> Element<'static, Message> {
    let queued = matches!(app.player_screen(), PlayerScreen::Queue { .. });
    let on_play = custom_play.unwrap_or_else(|| {
        if queued {
            Message::PlayQueued(index)
        } else {
            Message::PlayList(app.page(), Some(index))
        }
    });
    let c = style::colors(app);
    let playback = app.playback_view();
    let services = app.service_status();
    let is_current = playback.track.is_some_and(|current| current.same(track));
    let is_playing = is_current && playback.playing;

    let length = timestamp(track.seconds.into());
    let title_color = if is_current {
        c.accent_bright
    } else {
        c.paper
    };
    let title = text(track.title().to_owned())
        .size(15)
        .font(style::STRONG)
        .color(title_color)
        .wrapping(text::Wrapping::None);
    let title: Element<'static, Message> = if let Some(album) = track.album.as_deref()
        && (!album.platform().is_vk() || services.vk_has_library)
        && !app.detail_view().is_some_and(
            |detail| matches!(&detail.target, Target::Playlist(current) if current.same(album)),
        ) {
        iced::widget::tooltip(
            button(title)
                .padding(0)
                .style(move |theme, status| {
                    let palette = style::of(theme);
                    let mut style = button::text(theme, status);
                    style.text_color = if status == button::Status::Hovered {
                        palette.accent
                    } else {
                        title_color
                    };
                    style
                })
                .on_press(Message::Catalogue(Catalogue::Open(Target::Playlist(
                    album.clone(),
                )))),
            container(text("Открыть релиз").size(12).style(style::text_paper))
                .padding([5, 9])
                .style(style::tooltip_box),
            iced::widget::tooltip::Position::Top,
        )
        .delay(std::time::Duration::from_millis(400))
        .into()
    } else {
        title.into()
    };

    let mut actions = row![].spacing(4).align_y(Alignment::Center);
    actions = actions.push(track_actions(app, track));
    if queued {
        actions = actions.push(small_icon(
            Icon::Close,
            c.muted,
            "Убрать из очереди",
            Some(Message::RemoveQueued(index)),
        ));
    } else {
        actions = actions.push(small_icon(
            Icon::Plus,
            c.muted,
            "Добавить в очередь",
            Some(Message::Enqueue(track.clone())),
        ));
    }
    if let Some((hint, action)) = remove {
        actions = actions.push(small_icon(Icon::Close, c.muted, hint, action));
    }

    let play_slot: Element<'static, Message> = if is_playing {
        iced::widget::tooltip(
            button(
                container(animate::equalizer(
                    playback.meter,
                    true,
                    c.accent_bright,
                    16.,
                    13.,
                ))
                .center_x(32)
                .center_y(32),
            )
            .padding(0)
            .style(style::ghost_button(true))
            .on_press(on_play),
            container(
                text("Воспроизвести заново")
                    .size(12)
                    .style(style::text_paper),
            )
            .padding([5, 9])
            .style(style::tooltip_box),
            iced::widget::tooltip::Position::Top,
        )
        .into()
    } else {
        small_icon(
            Icon::Play,
            if is_current { c.accent_bright } else { c.paper },
            "Воспроизвести",
            Some(on_play),
        )
    };

    container(
        row![
            play_slot,
            cover(app, Some(track), 40.),
            column![title, track_byline(app, track)]
                .spacing(3)
                .width(Fill)
                .clip(true),
            text(length)
                .size(12)
                .font(style::MONO)
                .color(if is_current { c.paper } else { c.dim })
                .width(46),
            actions,
        ]
        .align_y(Alignment::Center)
        .spacing(11),
    )
    .width(Fill)
    .height(TRACK_ROW_HEIGHT - 6.)
    .padding([7, 10])
    .style(style::track_row_style(is_current))
    .into()
}

pub(in crate::view) fn cover<'a>(
    app: &App,
    track: Option<&Track>,
    size: f32,
) -> Element<'a, Message> {
    artwork(app, track.and_then(|track| track.artwork.as_deref()), size)
}

pub(in crate::view) fn artwork<'a>(
    app: &App,
    url: Option<&str>,
    size: f32,
) -> Element<'a, Message> {
    let radius = (size * 0.14).clamp(6., 14.);
    if let Some(handle) = url.and_then(|url| app.artwork_thumb(url)) {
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
    container(icons::draw_themed(
        Icon::Music,
        |c| c.dim,
        (size * 0.42).clamp(14., 42.),
    ))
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

pub(in crate::view) fn avatar<'a>(app: &App, url: Option<&str>, size: f32) -> Element<'a, Message> {
    let radius = size * 0.5;
    if let Some(handle) = url.and_then(|url| app.artwork_thumb(url)) {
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
        .style(move |theme| {
            let c = style::of(theme);
            container::Style {
                background: Some(c.panel_elevated.into()),
                border: Border {
                    color: c.border_strong,
                    width: 1.,
                    radius: radius.into(),
                },
                ..Default::default()
            }
        })
        .clip(true)
        .into();
    }
    container(icons::draw_themed(
        Icon::Artist,
        |c| c.muted,
        (size * 0.44).clamp(16., 44.),
    ))
    .center_x(size)
    .center_y(size)
    .style(move |theme| {
        let c = style::of(theme);
        container::Style {
            background: Some(c.panel_elevated.into()),
            border: Border {
                color: c.border_strong,
                width: 1.,
                radius: radius.into(),
            },
            ..Default::default()
        }
    })
    .into()
}

pub(in crate::view) fn track_byline(app: &App, track: &Track) -> Element<'static, Message> {
    track_byline_sized(app, track, 12., false)
}

pub(in crate::view) fn track_byline_sized(
    app: &App,
    track: &Track,
    font_size: f32,
    wrap: bool,
) -> Element<'static, Message> {
    let services = app.service_status();
    let credits = track.artist_links();
    let mixed = !wrap && app.is_mixed_track_list();
    let badge = mixed.then(|| {
        let c = style::colors(app);
        let platform = track.platform();
        let tone = style::platform_tone(platform, c.is_light);
        icons::draw_sized(platform_icon(platform), tone.bright, 12.)
    });
    let byline = move |value: String| {
        let label = text(value).size(font_size).style(style::text_muted);
        if wrap {
            label
        } else {
            label.wrapping(text::Wrapping::None)
        }
    };
    let can_open_artist = match track.platform() {
        Platform::YouTube => false,
        Platform::SoundCloud => credits.iter().any(|artist| artist.id.is_some()),
        Platform::Vk => services.vk_has_library && !credits.is_empty(),
    };
    if !can_open_artist {
        let mut label = track.byline();
        if !track.platform().is_vk() && !mixed {
            if !label.is_empty() {
                label.push_str(" · ");
            }
            label.push_str(track.platform().label());
        }
        let text_el = byline(label);
        return if let Some(badge) = badge {
            row![badge, text_el]
                .spacing(5)
                .align_y(Alignment::Center)
                .into()
        } else {
            text_el.into()
        };
    }
    let mut content = row![badge].align_y(Alignment::Center).spacing(5);
    for (index, artist) in credits.into_iter().enumerate() {
        if index != 0 {
            content = content.push(byline("·".into()));
        }
        let artist_label = text(artist.name.clone()).size(font_size);
        let artist_label = if wrap {
            artist_label
        } else {
            artist_label.wrapping(text::Wrapping::None)
        };
        content = content.push(
            button(artist_label)
                .style(|theme, status| {
                    let c = style::of(theme);
                    let mut button_style = button::text(theme, status);
                    button_style.text_color = if status == button::Status::Hovered {
                        c.paper
                    } else {
                        c.muted
                    };
                    button_style
                })
                .padding(0)
                .on_press(Message::Catalogue(Catalogue::Open(Target::Artist(artist)))),
        );
    }
    if let Some(subtitle) = &track.subtitle {
        content = content.push(byline(format!("· {subtitle}")));
    }
    if track.is_soundcloud() && !mixed {
        content = content.push(byline("· SoundCloud".into()));
    }
    if wrap {
        content.wrap().vertical_spacing(4).into()
    } else {
        content.into()
    }
}

pub(in crate::view) fn heading(label: &str) -> iced::widget::Text<'_> {
    text(label)
        .size(32)
        .font(style::DISPLAY)
        .style(style::text_paper)
}

pub(in crate::view) fn empty(label: &str) -> Element<'_, Message> {
    container(text(label).size(15).style(style::text_muted))
        .padding([22, 18])
        .width(Fill)
        .style(style::panel)
        .into()
}

pub(in crate::view) fn loading_box(label: &str) -> Element<'_, Message> {
    container(
        row![
            animate::pulse_dots_accent(),
            text(label).size(14).style(style::text_muted),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([20, 18])
    .width(Fill)
    .style(style::panel)
    .into()
}

pub(in crate::view) fn track_actions(app: &App, track: &Track) -> Element<'static, Message> {
    let c = style::colors(app);
    let services = app.service_status();
    let remote_busy = app.playlists_view().remote_busy;
    let playlist = (!services.vk_demo).then(|| {
        small_icon(
            Icon::Playlists,
            c.muted,
            "Добавить в плейлист",
            (!remote_busy).then(|| Message::ChooseRemotePlaylist(track.clone())),
        )
    });
    row![
        favorite_button(app, track),
        dislike_button(app, track),
        playlist
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

fn dislike_button(app: &App, track: &Track) -> Element<'static, Message> {
    let c = style::colors(app);
    let services = app.service_status();
    let disliked = app.is_disliked(track);
    let hint = match track.platform() {
        Platform::SoundCloud => {
            if disliked {
                "Вернуть в волны SoundCloud"
            } else {
                "Скрыть из волн (SoundCloud: локальный фильтр)"
            }
        }
        Platform::YouTube if services.youtube_connected => {
            if disliked {
                "Снять дизлайк (YouTube Music)"
            } else {
                "Не нравится (YouTube Music)"
            }
        }
        Platform::Vk if services.vk_has_library && !services.vk_demo => {
            if disliked {
                "Снять дизлайк (ВК)"
            } else {
                "Не нравится (ВК)"
            }
        }
        Platform::YouTube | Platform::Vk => {
            if disliked {
                "Вернуть в волны"
            } else {
                "Не нравится (скрыть из волн локально)"
            }
        }
    };
    small_icon(
        if disliked {
            Icon::ThumbDownFilled
        } else {
            Icon::ThumbDown
        },
        if disliked { c.error } else { c.muted },
        hint,
        Some(Message::Dislike(track.clone())),
    )
}

fn favorite_button(app: &App, track: &Track) -> Element<'static, Message> {
    let c = style::colors(app);
    let services = app.service_status();
    let liked = app.is_favorite(track);
    let hint = match track.platform() {
        Platform::SoundCloud => {
            if liked {
                "Убрать из локального избранного"
            } else {
                "Добавить в локальное избранное"
            }
        }
        Platform::YouTube if services.youtube_connected => {
            if liked {
                "Убрать из избранного и YouTube Music"
            } else {
                "Добавить в избранное и YouTube Music"
            }
        }
        Platform::Vk if services.vk_has_library && !services.vk_demo => {
            if liked {
                "Убрать из избранного и ВК"
            } else {
                "Добавить в избранное и ВК"
            }
        }
        Platform::YouTube | Platform::Vk => {
            if liked {
                "Убрать из локального избранного"
            } else {
                "Добавить в локальное избранное"
            }
        }
    };
    small_icon(
        if liked {
            Icon::HeartFilled
        } else {
            Icon::Heart
        },
        if liked { c.accent_bright } else { c.muted },
        hint,
        Some(Message::Favorite(track.clone())),
    )
}

pub(in crate::view) fn small_icon(
    icon: Icon,
    color: Color,
    hint: &'static str,
    message: Option<Message>,
) -> Element<'static, Message> {
    let disabled = message.is_none();
    let glyph = if disabled {
        icons::draw_themed(icon, |c| c.dim, 15.)
    } else {
        icons::draw_sized(icon, color, 15.)
    };
    iced::widget::tooltip(
        button(container(glyph).center_x(30).center_y(30))
            .padding(0)
            .style(style::ghost_button(false))
            .on_press_maybe(message),
        container(text(hint).size(12).style(style::text_paper))
            .padding([5, 9])
            .style(style::tooltip_box),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

pub(in crate::view) fn timestamp(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub(in crate::view) fn tracks_count_label(count: u32) -> String {
    let last_two = count % 100;
    let noun = if (11..=14).contains(&last_two) {
        "треков"
    } else {
        match count % 10 {
            1 => "трек",
            2..=4 => "трека",
            _ => "треков",
        }
    };
    format!("{count} {noun}")
}

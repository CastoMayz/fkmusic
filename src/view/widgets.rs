use crate::app::playlists::Action as Playlist;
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
    motion::{animate, controls, switcher},
    style,
};

#[derive(Clone, Copy)]
pub(in crate::view) enum Control {
    Sm,
    Md,
    Lg,
}

impl Control {
    fn metrics(self) -> (f32, f32, f32) {
        // Height, horizontal inset, font size. All controls share an 18px baseline box.
        match self {
            Self::Sm => (32., 14., 13.),
            Self::Md => (36., 16., 14.),
            Self::Lg => (40., 18., 15.),
        }
    }

    pub(in crate::view) fn label<'a>(self, label: &'a str) -> iced::widget::Text<'a> {
        text(label)
            .size(self.metrics().2)
            .font(style::STRONG)
            .line_height(iced::widget::text::LineHeight::Absolute(18.into()))
    }

    pub(in crate::view) fn padding(self, left_trim: f32, right_trim: f32) -> iced::Padding {
        let (height, inset, _) = self.metrics();
        let vertical = (height - 18.) / 2.;
        iced::Padding {
            top: vertical,
            bottom: vertical,
            left: inset - left_trim,
            right: inset - right_trim,
        }
    }

    pub(in crate::view) fn action<'a>(self, label: &'a str) -> iced::widget::Button<'a, Message> {
        button(self.label(label)).padding(self.padding(0., 0.))
    }

    pub(in crate::view) fn input<'a>(
        self,
        placeholder: &str,
        value: &str,
    ) -> iced::widget::TextInput<'a, Message> {
        text_input(placeholder, value)
            .size(14)
            .line_height(iced::widget::text::LineHeight::Absolute(18.into()))
            .padding([(self.metrics().0 - 18.) / 2., 12.])
            .style(style::input_style)
    }

    pub(in crate::view) fn with_icon<'a>(
        self,
        label: &'a str,
        icon: Icon,
        color: Color,
    ) -> iced::widget::Button<'a, Message> {
        let glyph = icons::draw_sized(icon, color, 16.);
        let label = self.label(label);
        // Compensate for whitespace inside the 24-unit glyph viewbox.
        let (content, padding) = match icon {
            Icon::ChevronRight => (row![label, glyph], self.padding(0., 6.)),
            Icon::Play => (row![glyph, label], self.padding(5., 0.)),
            _ => (row![glyph, label], self.padding(2., 0.)),
        };
        button(content.spacing(6).align_y(Alignment::Center)).padding(padding)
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
    let mut labels = column![text(title)
        .size(14)
        .font(style::STRONG)
        .color(c.paper)
        .wrapping(if favorites {
            text::Wrapping::Word
        } else {
            text::Wrapping::None
        })];
    if !favorites {
        labels = labels.push(
            text("Плейлист fk")
                .size(12)
                .color(c.muted)
                .wrapping(text::Wrapping::None),
        );
    }
    let mut inner = column![
        row![badge, labels.spacing(3).width(Fill).clip(true)]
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
        Some(false) => Some(Message::Playlist(Playlist::AddToLocal(id))),
        None => Some(Message::Page(Page::Library(Some(id)))),
    };
    button(inner)
        .width(PLAYLIST_CARD_WIDTH)
        .padding(style::CARD_PADDING)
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
    scrollable(rows.padding(style::scroll_padding()))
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
            Control::Sm
                .input("Новое название плейлиста", value)
                .on_input(|value| Message::Playlist(Playlist::PromptInput(value)))
                .on_submit(Message::Playlist(Playlist::ConfirmPrompt))
                .width(210),
            Control::Sm
                .action("Сохранить")
                .style(style::primary_button)
                .on_press_maybe(valid.then_some(Message::Playlist(Playlist::ConfirmPrompt))),
            Control::Sm
                .action("Отмена")
                .style(style::secondary_button)
                .on_press_maybe((!busy).then_some(Message::Playlist(Playlist::CancelPrompt))),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap()
        .vertical_spacing(8)
        .into();
    }
    if deleting {
        return row![
            text("Удалить плейлист?").size(13).style(style::text_error),
            button(Control::Sm.label("Да, удалить").style(style::text_error))
                .padding(Control::Sm.padding(0., 0.))
                .style(style::secondary_button)
                .on_press_maybe((!busy).then_some(Message::Playlist(Playlist::ConfirmPrompt))),
            Control::Sm
                .action("Отмена")
                .style(style::secondary_button)
                .on_press_maybe((!busy).then_some(Message::Playlist(Playlist::CancelPrompt))),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into();
    }
    row![
        Control::Sm
            .action("Переименовать")
            .style(style::secondary_button)
            .on_press_maybe((!busy).then_some(on_rename)),
        Control::Sm
            .action("Удалить")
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
    let toggle = is_current && playback.has_audio;
    let on_play = if toggle { Message::Toggle } else { on_play };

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

    let indicator: Element<'static, Message> = if is_playing {
        container(animate::equalizer(
            playback.meter,
            true,
            Color::WHITE,
            16.,
            13.,
        ))
        .center_x(40)
        .center_y(40)
        .into()
    } else {
        container(icons::draw_sized(Icon::Play, Color::WHITE, 18.))
            .center_x(40)
            .center_y(40)
            .into()
    };
    let track_cover = cover(app, Some(track), 40.);
    super::motion::hover::row(is_current, |hover| {
        let play_cover = iced::widget::tooltip(
            button(hover.overlay(track_cover, indicator, 8., is_playing))
                .padding(0)
                .style(button::text)
                .on_press(on_play),
            container(
                text(if is_playing {
                    "Пауза"
                } else if toggle {
                    "Продолжить"
                } else {
                    "Воспроизвести"
                })
                .size(12)
                .style(style::text_paper),
            )
            .padding([5, 9])
            .style(style::tooltip_box),
            iced::widget::tooltip::Position::Top,
        );

        container(
            row![
                play_cover,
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
            .spacing(12),
        )
        .width(Fill)
        .height(TRACK_ROW_HEIGHT - 6.)
        .padding([7, 12])
        .into()
    })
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
    let radius = (size * 0.20).clamp(8., 14.);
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
        icons::draw_sized(icons::platform_icon(platform), tone.bright, 12.)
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
            (!remote_busy).then(|| Message::Playlist(Playlist::ChooseRemote(track.clone()))),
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
    rating_button(
        app,
        track,
        if disliked {
            Icon::ThumbDownFilled
        } else {
            Icon::ThumbDown
        },
        hint,
        (!app.dislike_pending(track)).then(|| Message::Dislike(track.clone())),
    )
}

fn favorite_button(app: &App, track: &Track) -> Element<'static, Message> {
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
    rating_button(
        app,
        track,
        if liked {
            Icon::HeartFilled
        } else {
            Icon::Heart
        },
        hint,
        Some(Message::Favorite(track.clone())),
    )
}

fn rating_button(
    app: &App,
    track: &Track,
    icon: Icon,
    hint: &'static str,
    action: Option<Message>,
) -> Element<'static, Message> {
    icon_tooltip(
        controls::control(icon, false, Some(track), app.animations_enabled(), action),
        hint,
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
    icon_tooltip(
        button(container(glyph).center_x(30).center_y(30))
            .padding(0)
            .style(style::ghost_button(false))
            .on_press_maybe(message)
            .into(),
        hint,
    )
}

fn icon_tooltip(
    content: Element<'static, Message>,
    hint: &'static str,
) -> Element<'static, Message> {
    iced::widget::tooltip(
        content,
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

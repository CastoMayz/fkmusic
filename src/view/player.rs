use iced::widget::{
    button, column, container, responsive, row, scrollable, slider, space, stack, text,
};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Fill, Theme};

use super::{
    animate, cover, empty, queue_tracks, style, timestamp, track_actions, track_byline,
    track_byline_sized,
};
use crate::{
    App, Message, PlayerScreen, Track,
    catalogue::{Action as Catalogue, Target},
    icons::{self, Icon},
    queue::Repeat,
};

pub(super) fn status<'a>(
    app: &'a App,
    mut bottom: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let mut notes = row![].spacing(12).align_y(Alignment::Center);
    let mut has_note = false;

    if let Some(startup) = app
        .audio
        .as_ref()
        .and_then(|audio| audio.stream.as_ref())
        .and_then(|stream| stream.slow_start_label())
    {
        has_note = true;
        notes = notes.push(
            row![
                animate::pulse_dots(style::ACCENT),
                text(startup).size(12).color(style::MUTED),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    if !app.status.is_empty() {
        has_note = true;
        notes = notes.push(text(&app.status).size(12).color(if app.error {
            style::ERROR
        } else {
            style::MUTED
        }));
    }
    if has_note {
        bottom = bottom.push(notes);
    }
    bottom
}

fn transport(app: &App) -> Element<'_, Message> {
    let track = app.player_track();
    let playing = app.audio.as_ref().is_some_and(|audio| !audio.paused());
    row![
        icon_button(
            Icon::Shuffle,
            if app.queue.shuffle {
                "Перемешивание включено"
            } else {
                "Перемешивание выключено"
            },
            Some(Message::Shuffle),
            app.queue.shuffle,
            false
        ),
        icon_button(
            Icon::Previous,
            "Предыдущий трек",
            (app.queue.can_go_back() || app.track.is_some()).then_some(Message::Previous),
            false,
            false
        ),
        icon_button(
            if playing { Icon::Pause } else { Icon::Play },
            if playing {
                "Пауза"
            } else if app.audio.is_none() && track.is_some() {
                "Продолжить последний трек"
            } else {
                "Воспроизвести"
            },
            (track.is_some() && !app.restoring_session && !app.forgetting_session)
                .then_some(Message::Toggle),
            false,
            true
        ),
        icon_button(
            Icon::Next,
            "Следующий трек",
            app.can_next().then_some(Message::Next),
            false,
            false
        ),
        icon_button(
            Icon::Stop,
            "Остановить",
            (app.track.is_some() || app.mix.request.is_some()).then_some(Message::Stop),
            false,
            false
        ),
        icon_button(
            if app.queue.repeat == Repeat::One {
                Icon::RepeatOne
            } else {
                Icon::Repeat
            },
            match app.queue.repeat {
                Repeat::Off => "Повтор выключен",
                Repeat::All => "Повтор списка",
                Repeat::One => "Повтор трека",
            },
            Some(Message::Repeat),
            app.queue.repeat != Repeat::Off,
            false
        ),
    ]
    .spacing(5)
    .align_y(Alignment::Center)
    .into()
}

fn volume_slider(app: &App) -> Element<'_, Message> {
    let (icon, hint) = if app.volume == 0. {
        (Icon::VolumeMuted, "Включить звук")
    } else {
        (Icon::Volume, "Выключить звук")
    };
    row![
        icon_button(icon, hint, Some(Message::ToggleMute), false, false),
        slider(0.0..=1., app.volume, Message::Volume)
            .step(0.01_f32)
            .width(96)
            .style(style::volume_slider_style),
    ]
    .spacing(3)
    .align_y(Alignment::Center)
    .into()
}

pub(super) fn compact(app: &App) -> Element<'_, Message> {
    let track = app.player_track();
    let playing = app.audio.as_ref().is_some_and(|audio| !audio.paused());
    let stream = app.stream_status();
    let label = track.map_or("Ничего не играет", Track::title);

    let title_line = if playing && track.is_some() {
        row![
            animate::equalizer(app.player_position(), style::ACCENT_BRIGHT, 14., 12.),
            text(label)
                .size(15)
                .color(style::PAPER)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .into()
    } else {
        Element::from(
            text(label)
                .size(15)
                .color(if track.is_some() {
                    style::PAPER
                } else {
                    style::MUTED
                })
                .wrapping(text::Wrapping::None),
        )
    };

    let byline_row = track.map(|track| {
        let mut line = row![track_byline(app, track)]
            .spacing(8)
            .align_y(Alignment::Center);
        if !stream.is_empty() {
            line = line.push(
                container(
                    text(stream.clone())
                        .size(10)
                        .font(style::MONO)
                        .color(style::MUTED),
                )
                .padding([2, 7])
                .style(|_| style::pill_badge(style::PANEL_ELEVATED, style::BORDER_SUBTLE)),
            );
        }
        line
    });

    let caption = column![collection_link(app, title_line), byline_row]
        .spacing(4)
        .width(Fill)
        .clip(true);

    let artwork = cover(app, track, 52.);
    let artwork = if track.is_some() {
        iced::widget::tooltip(
            button(artwork)
                .padding(0)
                .style(button::text)
                .on_press(Message::PlayerScreen(PlayerScreen::Track)),
            container(text("Развернуть плеер").size(12).color(style::PAPER))
                .padding([6, 10])
                .style(style::tooltip_box),
            iced::widget::tooltip::Position::Top,
        )
        .into()
    } else {
        artwork
    };

    let controls = row![
        row![
            artwork,
            caption,
            track.map(|track| track_actions(app, track))
        ]
        .spacing(12)
        .width(Fill)
        .align_y(Alignment::Center),
        transport(app),
        container(
            row![
                icon_button(
                    Icon::Lyrics,
                    "Текст трека",
                    track
                        .map(|_| Message::PlayerScreen(PlayerScreen::Lyrics { from_track: false })),
                    false,
                    false,
                ),
                icon_button(
                    Icon::Queue,
                    "Очередь воспроизведения",
                    track.map(|_| Message::PlayerScreen(PlayerScreen::Queue)),
                    false,
                    false,
                ),
                volume_slider(app),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
        )
        .width(Fill)
        .align_x(Alignment::End),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    column![controls, player_timeline(app)].spacing(8).into()
}

fn collection_link<'a>(app: &App, title: Element<'a, Message>) -> Element<'a, Message> {
    let Some((action, hint)) = app.player_collection_link() else {
        return title;
    };
    iced::widget::tooltip(
        button(title)
            .padding(0)
            .style(style::ghost_button(false))
            .on_press(action),
        container(text(hint).size(12).color(style::PAPER))
            .padding([6, 10])
            .style(style::tooltip_box),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

fn player_timeline(app: &App) -> Option<Element<'static, Message>> {
    let track = app.player_track()?;
    let total = track.seconds as f32;
    if total <= 0. {
        return None;
    }
    let position = app
        .seek_preview
        .unwrap_or_else(|| app.player_position().as_secs_f32())
        .min(total);
    let buffering = app
        .audio
        .as_ref()
        .and_then(|audio| audio.stream.as_ref())
        .is_some_and(|stream| stream.buffering());
    let hover = app.seek_preview.or(app.seek_hover).unwrap_or(position);
    Some(
        row![
            text(timestamp(position as u64))
                .font(style::MONO)
                .size(11)
                .color(style::MUTED)
                .width(38),
            timeline(total, position, hover, buffering),
            text(timestamp(total as u64))
                .font(style::MONO)
                .size(11)
                .color(style::DIM)
                .width(38),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    )
}

pub(crate) fn expanded(app: &App) -> Element<'_, Message> {
    let (label, body, screen_key): (&str, Element<'_, Message>, u64) = match app.player_screen {
        PlayerScreen::Track => ("Сейчас играет", now_playing(app), 1),
        PlayerScreen::Queue => ("Очередь", queue_tracks(app), 2),
        PlayerScreen::Lyrics { .. } => ("Текст трека", lyrics_view(app), 3),
        PlayerScreen::Library => return super::app(app),
    };
    let playing = app.audio.as_ref().is_some_and(|audio| !audio.paused());
    let lyrics_open = matches!(app.player_screen, PlayerScreen::Lyrics { .. });
    let credit = app
        .lyrics
        .result
        .as_deref()
        .and_then(|result| result.lyrics.as_ref())
        .filter(|lyrics| lyrics_open && !lyrics.source.is_empty())
        .map(|lyrics| {
            container(
                text(format!("Источник · {}", lyrics.source))
                    .size(12)
                    .color(style::MUTED),
            )
            .padding([5, 11])
            .style(|_| style::pill_badge(style::PANEL_ELEVATED, style::BORDER_SUBTLE))
        });

    let header = row![
        icon_button(
            Icon::Back,
            "Назад (Esc)",
            Some(Message::BackFromPlayer),
            false,
            false
        ),
        text(label).size(19).color(style::PAPER),
        playing.then(|| animate::equalizer(app.player_position(), style::ACCENT_BRIGHT, 16., 13.)),
        credit,
        space().width(Fill),
        screen_button(
            Icon::Lyrics,
            "Текст",
            lyrics_open,
            if lyrics_open {
                Message::BackFromPlayer
            } else {
                Message::PlayerScreen(PlayerScreen::Lyrics { from_track: true })
            },
        ),
        screen_button(
            Icon::Queue,
            "Очередь",
            app.player_screen == PlayerScreen::Queue,
            if app.player_screen == PlayerScreen::Queue {
                Message::BackFromPlayer
            } else {
                Message::PlayerScreen(PlayerScreen::Queue)
            },
        ),
    ]
    .align_y(Alignment::Center)
    .spacing(12);

    let title = app
        .player_track()
        .filter(|_| app.player_screen != PlayerScreen::Track)
        .map(|track| {
            row![
                collection_link(
                    app,
                    text(track.title())
                        .size(14)
                        .color(style::PAPER)
                        .wrapping(text::Wrapping::None)
                        .into(),
                ),
                text(format!("· {}", track.artist))
                    .size(13)
                    .color(style::MUTED)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
        });

    let footer = row![
        row![
            container(column!(title)).width(Fill).clip(true),
            app.player_track()
                .filter(|_| app.player_screen == PlayerScreen::Queue)
                .map(|track| track_actions(app, track)),
        ]
        .width(Fill)
        .align_y(Alignment::Center),
        transport(app),
        container(volume_slider(app))
            .width(Fill)
            .align_x(Alignment::End),
    ]
    .align_y(Alignment::Center)
    .spacing(12);

    let footer = status(app, column![player_timeline(app), footer].spacing(10));
    let animated_body = animate::reveal(screen_key, style::BG, true, body);
    let content = column![
        header,
        container(animated_body).height(Fill).width(Fill),
        footer
    ]
    .height(Fill)
    .spacing(18);

    let accent = app
        .player_track()
        .and_then(|track| track.artwork.as_deref())
        .and_then(|url| app.artwork.accent(url));

    let foreground = container(
        container(content)
            .padding([24, 36])
            .width(Fill)
            .height(Fill)
            .max_width(1350),
    )
    .center_x(Fill)
    .height(Fill);

    stack![animate::ambient_backdrop(accent), foreground]
        .width(Fill)
        .height(Fill)
        .into()
}

fn screen_button(
    icon: Icon,
    title: &'static str,
    active: bool,
    message: Message,
) -> Element<'static, Message> {
    button(
        row![
            icons::draw_sized(
                icon,
                if active {
                    style::ACCENT_BRIGHT
                } else {
                    style::PAPER
                },
                18.
            ),
            text(title).size(14)
        ]
        .align_y(Alignment::Center)
        .spacing(7),
    )
    .padding([7, 14])
    .style(style::ghost_button(active))
    .on_press(message)
    .into()
}

fn now_playing(app: &App) -> Element<'_, Message> {
    let Some(track) = app.player_track() else {
        return empty("Ничего не играет");
    };
    let playing = app.audio.as_ref().is_some_and(|audio| !audio.paused());
    responsive(move |size| {
        let edge = (size.width * 0.44).min(size.height - 20.).clamp(140., 500.);
        let artwork = track
            .artwork
            .as_deref()
            .and_then(|url| app.artwork.cover(url).or_else(|| app.artwork.get(url)));
        let photo: Element<'_, Message> = if let Some(handle) = artwork {
            container(animate::fade_image(
                handle,
                edge,
                edge,
                20.,
                ContentFit::Cover,
                true,
            ))
            .width(edge)
            .height(edge)
            .style(|_| container::Style {
                border: Border {
                    color: style::BORDER_STRONG,
                    width: 1.,
                    radius: 20.0.into(),
                },
                ..Default::default()
            })
            .clip(true)
            .into()
        } else {
            cover(app, Some(track), edge)
        };

        let stream = app.stream_status();
        let service = if track.is_youtube() {
            "YouTube Music"
        } else {
            "ВК"
        };
        let source = if stream.is_empty() {
            service.into()
        } else {
            format!("{service} · {stream}")
        };

        let state_badge = container(
            row![
                playing.then(|| animate::equalizer(
                    app.player_position(),
                    style::ACCENT_BRIGHT,
                    14.,
                    11.
                )),
                text(if playing {
                    "СЕЙЧАС ИГРАЕТ"
                } else {
                    "НА ПАУЗЕ"
                })
                .size(11)
                .color(if playing {
                    style::ACCENT_BRIGHT
                } else {
                    style::MUTED
                }),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding([5, 11])
        .style(move |_| {
            if playing {
                style::pill_badge(style::ACCENT_TINT, style::ACCENT_RING)
            } else {
                style::pill_badge(style::PANEL_ELEVATED, style::BORDER_SUBTLE)
            }
        });

        let release_button = track
            .album
            .as_deref()
            .filter(|_| app.source.has_vk_library())
            .map(|album| {
                button(
                    row![
                        text(format!("Релиз · {}", album.title))
                            .size(13)
                            .color(style::PAPER)
                            .wrapping(text::Wrapping::None),
                        icons::draw_sized(Icon::ChevronRight, style::MUTED, 15.),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([6, 12])
                .style(style::secondary_pill)
                .on_press(Message::Catalogue(Catalogue::Open(Target::Playlist(
                    album.clone(),
                ))))
            });

        let info = column![
            state_badge,
            text(track.title())
                .size((size.width * 0.042).clamp(28., 52.))
                .color(style::PAPER),
            track_byline_sized(app, track, 20., true),
            row![
                container(text(source).size(12).font(style::MONO).color(style::MUTED))
                    .padding([6, 11])
                    .style(|_| style::pill_badge(style::PANEL_ELEVATED, style::BORDER_SUBTLE)),
                track_actions(app, track),
                release_button,
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .wrap()
            .vertical_spacing(8),
        ]
        .spacing(16)
        .width(Fill);

        container(row![photo, info].spacing(42).align_y(Alignment::Center))
            .height(Fill)
            .align_y(Alignment::Center)
            .into()
    })
    .into()
}

fn lyrics_view(app: &App) -> Element<'_, Message> {
    let Some(track) = app.player_track() else {
        return empty("Ничего не играет");
    };
    let result = app.lyrics.result.as_deref();
    let lyrics = result.and_then(|result| result.lyrics.as_ref());
    let timed = lyrics.is_some_and(|lyrics| lyrics.timed());
    let mut details = column![
        cover(app, Some(track), 172.),
        text(track.title()).size(22).color(style::PAPER),
        text(track.byline()).size(15).color(style::MUTED),
        track_actions(app, track),
    ]
    .spacing(11);

    if timed {
        details = details.push(
            button(
                text(if app.lyrics.follow {
                    "Автопрокрутка включена"
                } else {
                    "Включить автопрокрутку"
                })
                .size(13),
            )
            .padding([8, 14])
            .style(style::ghost_button(app.lyrics.follow))
            .on_press(Message::FollowLyrics(!app.lyrics.follow)),
        );
    }
    if !app.source.is_demo()
        && result.is_some()
        && lyrics.is_none_or(|lyrics| matches!(lyrics.source.as_str(), "Genius" | "LRCLIB"))
    {
        details = details.push(
            button(
                text(if lyrics.is_some_and(|lyrics| lyrics.source == "Genius") {
                    "Открыть в Genius"
                } else {
                    "Искать в Genius"
                })
                .size(13)
                .color(style::MUTED),
            )
            .padding([6, 12])
            .style(style::secondary_pill)
            .on_press(Message::OpenGenius),
        );
    }

    let content: Element<'_, Message> = if let Some(lyrics) = lyrics {
        if timed {
            super::timed_lyrics::view(
                lyrics,
                app.lyrics.generation,
                app.player_position(),
                app.lyrics.follow,
                track.seconds > 0,
            )
        } else {
            let plain = lyrics
                .lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            scrollable(
                container(text(plain).size(24).line_height(1.55).color(style::PAPER)).padding(
                    iced::Padding {
                        right: 24.,
                        ..Default::default()
                    },
                ),
            )
            .style(style::scroll_style)
            .width(Fill)
            .height(Fill)
            .into()
        }
    } else {
        let mut inner = column![].spacing(14).align_x(Alignment::Center);
        if result.is_none() {
            inner = inner.push(animate::pulse_dots(style::ACCENT));
        }
        let label = match result {
            None => "Ищем текст…",
            Some(result) if result.error => "Не удалось загрузить текст",
            Some(_) => "Текст трека не найден",
        };
        inner = inner.push(text(label).size(22).color(style::MUTED));
        if result.is_some() && !app.source.is_demo() {
            inner = inner.push(
                button("Повторить")
                    .padding([8, 16])
                    .style(style::secondary_pill)
                    .on_press(Message::RetryLyrics),
            );
        }
        container(inner).center(Fill).into()
    };

    row![
        container(scrollable(details).style(style::scroll_style).height(Fill),)
            .width(230)
            .height(Fill),
        content,
    ]
    .height(Fill)
    .spacing(34)
    .into()
}

fn timeline(total: f32, position: f32, hover: f32, buffering: bool) -> Element<'static, Message> {
    use iced::widget::{mouse_area, responsive, tooltip};

    const HIT_HEIGHT: f32 = 22.;
    let fraction = if total > 0. {
        (position / total).clamp(0., 1.)
    } else {
        0.
    };
    responsive(move |size| {
        let bar = slider(0.0..=total, position, Message::Seek)
            .step(0.1_f32)
            .height(HIT_HEIGHT)
            .on_release(Message::CommitSeek)
            .style(move |theme, status| timeline_style(theme, status, buffering));
        let track_visual: Element<'_, Message> = if buffering {
            stack![animate::buffering_rail(true, fraction), bar].into()
        } else {
            bar.into()
        };
        let sensitive = mouse_area(track_visual)
            .on_move(move |point| {
                let fraction = (point.x / size.width.max(1.)).clamp(0., 1.);
                Message::SeekHover(Some(fraction * total))
            })
            .on_exit(Message::SeekHover(None));
        tooltip(
            sensitive,
            container(
                text(timestamp(hover as u64))
                    .font(style::MONO)
                    .size(12)
                    .color(style::PAPER),
            )
            .padding([5, 9])
            .style(style::tooltip_box),
            tooltip::Position::FollowCursor,
        )
        .padding(8)
        .into()
    })
    .height(HIT_HEIGHT)
    .into()
}

fn timeline_style(theme: &Theme, status: slider::Status, buffering: bool) -> slider::Style {
    let hovered = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
    let radius = match status {
        slider::Status::Dragged => 8.0,
        slider::Status::Hovered => 6.5,
        _ => 4.0,
    };
    let style = slider::default(theme, status).with_circular_handle(radius);
    let fill = if buffering {
        Color::TRANSPARENT
    } else if hovered {
        style::ACCENT_BRIGHT
    } else {
        style::ACCENT
    };
    let rail = if buffering {
        Color::TRANSPARENT
    } else {
        style::BORDER_STRONG
    };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(fill), Background::Color(rail)),
            width: if hovered { 6. } else { 4. },
            border: Border::default().rounded(3),
        },
        handle: slider::Handle {
            background: if hovered { style::PAPER } else { style::ACCENT }.into(),
            border_width: if hovered { 2. } else { 0. },
            border_color: style::ACCENT,
            ..style.handle
        },
    }
}

fn icon_button(
    icon: Icon,
    hint: &'static str,
    action: Option<Message>,
    active: bool,
    filled: bool,
) -> Element<'static, Message> {
    let color = if action.is_none() {
        style::DIM
    } else if filled {
        style::PAPER
    } else if active {
        style::ACCENT_BRIGHT
    } else {
        style::PAPER
    };
    let size = if filled { 44 } else { 36 };
    let glyph_size = if filled { 22. } else { 20. };
    iced::widget::tooltip(
        button(
            container(icons::draw_sized(icon, color, glyph_size))
                .center_x(size)
                .center_y(size),
        )
        .padding(0)
        .on_press_maybe(action)
        .style(move |theme, status| {
            if filled {
                return style::primary_pill(theme, status);
            }
            style::ghost_button(active)(theme, status)
        }),
        container(text(hint).size(12).color(style::PAPER))
            .padding([6, 10])
            .style(style::tooltip_box),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

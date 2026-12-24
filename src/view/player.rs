use crate::view::widgets::Control;
use iced::advanced::renderer::Renderer as _;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::widget::{
    button, column, container, responsive, row, scrollable, slider, space, stack, text,
};
use iced::{
    Alignment, Background, Border, Color, Element, Event, Fill, Length, Rectangle, Renderer, Size,
    Theme,
};

use super::{
    icons::{self, Icon},
    motion::{
        ambient, animate, controls, cover as cover_motion, marquee, title as title_motion,
        track_slide,
    },
    pages::library::queue_tracks,
    style,
    widgets::{empty, timestamp, track_actions, track_byline, track_byline_sized},
};
use crate::{
    app::{App, Message, transition::PlayerScene as Scene},
    model::{PlayerScreen, Repeat},
};

fn transport(app: &App) -> Element<'_, Message> {
    let playback = app.playback_view();
    let track = playback.track;
    let playing = playback.playing;
    row![
        round_icon_button(
            app,
            Icon::Shuffle,
            if playback.shuffle {
                "Перемешивание включено"
            } else {
                "Перемешивание выключено"
            },
            Some(Message::Shuffle),
            playback.shuffle
        ),
        round_icon_button(
            app,
            Icon::Previous,
            "Предыдущий трек (Shift+←)",
            playback.can_previous.then_some(Message::Previous),
            false
        ),
        round_icon_button(
            app,
            if playing { Icon::Pause } else { Icon::Play },
            if playing {
                "Пауза (Пробел)"
            } else if !playback.has_audio && track.is_some() {
                "Продолжить последний трек (Пробел)"
            } else {
                "Воспроизвести (Пробел)"
            },
            playback.can_toggle.then_some(Message::Toggle),
            false
        ),
        round_icon_button(
            app,
            Icon::Next,
            "Следующий трек (Shift+→)",
            playback.can_next.then_some(Message::Next),
            false
        ),
        round_icon_button(
            app,
            Icon::Stop,
            "Остановить",
            playback.can_stop.then_some(Message::Stop),
            false
        ),
        round_icon_button(
            app,
            if playback.repeat == Repeat::One {
                Icon::RepeatOne
            } else {
                Icon::Repeat
            },
            match playback.repeat {
                Repeat::Off => "Повтор выключен",
                Repeat::All => "Повтор списка",
                Repeat::One => "Повтор трека",
            },
            Some(Message::Repeat),
            playback.repeat != Repeat::Off
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

fn volume_slider(app: &App) -> Element<'_, Message> {
    let volume = app.playback_view().volume;
    let (icon, hint) = if volume == 0. {
        (Icon::VolumeMuted, "Включить звук (M)")
    } else {
        (Icon::Volume, "Выключить звук (M)")
    };
    row![
        round_icon_button(app, icon, hint, Some(Message::ToggleMute), false),
        slider(0.0..=1., volume, Message::Volume)
            .step(0.01_f32)
            .on_release(Message::CommitVolume)
            .width(88)
            .style(style::volume_slider_style),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

pub(super) fn compact<'a>(app: &'a App, cover: &cover_motion::Slot) -> Element<'a, Message> {
    let c = style::colors(app);
    let playback = app.playback_view();
    let track = playback.track;
    let playing = playback.playing;
    let stream = playback.stream_status;

    let stream_badge: Option<Element<'_, Message>> = (!stream.is_empty()).then(|| {
        let badge = container(
            text(stream)
                .size(10)
                .font(style::MONO)
                .color(c.muted)
                .wrapping(text::Wrapping::None),
        )
        .padding([2, 7])
        .style(|theme| {
            let c = style::of(theme);
            style::pill_badge(c.panel_elevated, c.border_subtle)
        });
        if let Some(timing) = playback.slow_start_label {
            iced::widget::tooltip(
                badge,
                container(text(timing).size(12).style(style::text_paper))
                    .padding([5, 9])
                    .style(style::tooltip_box),
                iced::widget::tooltip::Position::Top,
            )
            .into()
        } else {
            badge.into()
        }
    });

    let first_line: Element<'_, Message> = if let Some(track) = track {
        let title_line = row![
            playing.then(|| animate::equalizer(
                playback.meter.clone(),
                true,
                c.accent_bright,
                14.,
                12.,
            )),
            track_slide::title(app, track.title(), 15., style::STRONG, text::Wrapping::None),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .into();
        scrolling_line(
            app,
            track,
            row![collection_link(app, title_line), stream_badge]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
        )
    } else {
        clip_line(
            row![
                text("Ничего не играет")
                    .size(14)
                    .color(c.muted)
                    .wrapping(text::Wrapping::None),
                stream_badge,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        )
    };

    let second_line: Option<Element<'_, Message>> = track.map(|track| {
        let clock = (track.seconds > 0).then(|| {
            let pos = playback
                .seek_preview
                .unwrap_or(playback.position.as_secs_f32())
                .min(track.seconds as f32) as u64;
            text(format!(
                "{} / {}",
                timestamp(pos),
                timestamp(track.seconds.into())
            ))
            .size(11)
            .font(style::MONO)
            .color(c.muted)
            .wrapping(text::Wrapping::None)
        });
        row![scrolling_line(app, track, track_byline(app, track)), clock]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
    });

    let caption = column![first_line, second_line]
        .spacing(3)
        .width(Fill)
        .clip(true);

    let artwork = cover.at(46., 10.);
    let artwork = if track.is_some() {
        iced::widget::tooltip(
            button(artwork)
                .padding(0)
                .style(button::text)
                .on_press(Message::PlayerScreen(PlayerScreen::Track)),
            container(
                text("Развернуть плеер (F)")
                    .size(12)
                    .style(style::text_paper),
            )
            .padding([6, 10])
            .style(style::tooltip_box),
            iced::widget::tooltip::Position::Top,
        )
        .into()
    } else {
        artwork
    };

    let info = row![artwork, caption]
        .spacing(12)
        .align_y(Alignment::Center);
    let dock_body = container(control_row(app, PlayerScreen::Library, info.into()))
        .padding(iced::Padding::default().top(12.))
        .width(Fill);

    let inner: Element<'_, Message> = if let Some(seek) = dock_timeline(app) {
        stack![dock_body, seek].width(Fill).into()
    } else {
        dock_body.into()
    };

    container(inner)
        .width(Fill)
        .style(style::player_dock)
        .into()
}

fn control_row<'a>(
    app: &'a App,
    screen: PlayerScreen,
    info: Element<'a, Message>,
) -> Element<'a, Message> {
    let track = app.playback_view().track;
    let lyrics = matches!(screen, PlayerScreen::Lyrics { .. });
    let queue = matches!(screen, PlayerScreen::Queue { .. });
    let from_track = screen != PlayerScreen::Library;
    let tools = row![
        round_icon_button(
            app,
            Icon::Lyrics,
            "Текст трека (L)",
            track.map(|_| if lyrics {
                Message::PlayerScreen(PlayerScreen::Track)
            } else {
                Message::PlayerScreen(PlayerScreen::Lyrics { from_track })
            }),
            lyrics,
        ),
        round_icon_button(
            app,
            Icon::Queue,
            "Очередь воспроизведения (Q)",
            Some(if queue {
                Message::BackFromPlayer
            } else {
                Message::PlayerScreen(PlayerScreen::Queue { from_track })
            }),
            queue,
        ),
        volume_slider(app),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    // Keep the two side columns equal even when the track information is hidden.
    let left = row![
        container(info).width(Fill).clip(true),
        track.map(|track| track_actions(app, track)),
    ]
    .spacing(12)
    .width(Fill)
    .align_y(Alignment::Center);
    let controls = row![
        left,
        transport(app),
        container(tools).width(Fill).align_x(Alignment::End),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    container(container(controls).center_y(46))
        .padding(iced::Padding::default().left(16.).right(16.).bottom(10.))
        .width(Fill)
        .into()
}

fn collection_link<'a>(app: &App, title: Element<'a, Message>) -> Element<'a, Message> {
    let Some((action, _)) = app.playback_view().collection_link else {
        return title;
    };
    button(title)
        .padding(0)
        .style(button::text)
        .on_press(action)
        .into()
}

fn player_timeline(app: &App) -> Option<Element<'static, Message>> {
    let playback = app.playback_view();
    let track = playback.track?;
    let total = track.seconds as f32;
    if total <= 0. {
        return None;
    }
    let position = playback
        .seek_preview
        .unwrap_or(playback.position.as_secs_f32())
        .min(total);
    let buffering = playback.buffering;
    let hover = playback
        .seek_preview
        .or(playback.seek_hover)
        .unwrap_or(position);
    Some(
        row![
            text(timestamp(position as u64))
                .font(style::MONO)
                .size(11)
                .style(style::text_muted)
                .width(38),
            timeline(total, position, hover, buffering),
            text(timestamp(total as u64))
                .font(style::MONO)
                .size(11)
                .style(style::text_dim)
                .width(38),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    )
}

pub(super) fn expanded<'a>(
    app: &'a App,
    screen: PlayerScreen,
    cover: &cover_motion::Slot,
    title_motion: &title_motion::Motion,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let playback = app.playback_view();
    let lyrics_state = app.lyrics_view();
    let (label, body) = match screen {
        PlayerScreen::Track => (
            "Сейчас играет",
            now_playing(app, cover.clone(), title_motion.clone()),
        ),
        PlayerScreen::Queue { .. } => (
            "Очередь",
            animate::reveal(2, c.bg, true, queue_tracks(app)),
        ),
        PlayerScreen::Lyrics { .. } => ("Текст трека", lyrics_view(app, cover, title_motion)),
        PlayerScreen::Library => unreachable!("Отдельный экран плеера закрыт"),
    };
    let playing = playback.playing;
    let lyrics_open = matches!(screen, PlayerScreen::Lyrics { .. });
    let queue_open = matches!(screen, PlayerScreen::Queue { .. });
    let credit = lyrics_state
        .source_label
        .filter(|_| lyrics_open)
        .map(|source| {
            container(
                text(format!("Источник · {source}"))
                    .size(12)
                    .color(c.muted)
                    .wrapping(text::Wrapping::None),
            )
            .padding([5, 11])
            .style(|theme| {
                let c = style::of(theme);
                style::pill_badge(c.panel_elevated, c.border_subtle)
            })
        });

    let header = row![
        back_button(),
        text(label)
            .size(19)
            .font(style::DISPLAY)
            .color(c.paper),
        playing.then(|| animate::equalizer(playback.meter.clone(), true, c.accent_bright, 16., 13.)),
        credit,
    ]
    .align_y(Alignment::Center)
    .spacing(12);

    let title = playback.track.filter(|_| queue_open).map(|track| {
        row![
            collection_link(
                app,
                track_slide::title(app, track.title(), 14., style::STRONG, text::Wrapping::None),
            ),
            text(format!("· {}", track.artist))
                .size(13)
                .color(c.muted)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
    });

    let info = title.map_or_else(|| space().width(Fill).into(), |title| title.into());
    let controls = control_row(app, screen, info);
    let timeline = player_timeline(app).map(|bar| container(bar).padding([0, 22]));
    let footer = container(column![timeline, controls].spacing(5))
        .padding(iced::Padding::default().top(14.))
        .width(Fill)
        .style(style::glass_dock);

    let content = container(column![header, container(body).height(Fill).width(Fill)].spacing(18))
        .padding(iced::Padding::default().top(24.).left(36.).right(36.))
        .width(Fill)
        .height(Fill)
        .max_width(1350);
    column![
        container(content).center_x(Fill).height(Fill),
        container(footer)
            .padding(iced::Padding {
                top: 18.,
                right: style::SHELL_SIDE,
                bottom: style::SHELL_GAP,
                left: style::SHELL_SIDE,
            })
            .width(Fill),
    ]
    .height(Fill)
    .into()
}

pub(super) fn ambient_backdrop(app: &App) -> Element<'_, Message> {
    let playback = app.playback_view();
    let palette = playback
        .track
        .and_then(|track| track.artwork.as_deref())
        .and_then(|url| app.artwork_palette(url));
    ambient::backdrop(
        palette,
        style::colors(app),
        app.animations_enabled()
            && playback.playing
            && !matches!(app.player_screen(), PlayerScreen::Queue { .. }),
        playback.meter,
    )
}

fn now_playing(
    app: &App,
    cover: cover_motion::Slot,
    title_motion: title_motion::Motion,
) -> Element<'_, Message> {
    let c = style::colors(app);
    let playback = app.playback_view();
    let Some(track) = playback.track else {
        return empty("Ничего не играет");
    };
    let playing = playback.playing;
    let stream = playback.stream_status;
    let meter = playback.meter;
    responsive(move |size| {
        let edge = (size.width * 0.44).min(size.height - 20.).clamp(140., 500.);
        let photo = cover.at(edge, 22.);

        let service = track.platform().label();
        let source = if stream.is_empty() {
            service.into()
        } else {
            format!("{service} · {stream}")
        };

        let state_badge = container(
            row![
                playing.then(|| animate::equalizer(
                    meter.clone(),
                    true,
                    c.accent_bright,
                    14.,
                    11.
                )),
                text(if playing {
                    "СЕЙЧАС ИГРАЕТ"
                } else {
                    "НА ПАУЗЕ"
                })
                .size(11)
                .color(if playing { c.accent_bright } else { c.muted }),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding([5, 11])
        .style(move |theme| {
            let c = style::of(theme);
            if playing {
                style::pill_badge(c.accent_tint, c.accent_ring)
            } else {
                style::pill_badge(c.panel_elevated, c.border_subtle)
            }
        });

        let info = column![
            state_badge,
            collection_link(
                app,
                title_motion.title(
                    app,
                    track.title(),
                    Scene::Track,
                    (size.width * 0.042).clamp(28., 52.),
                ),
            ),
            track_byline_sized(app, track, 20., true),
            container(text(source).size(12).font(style::MONO).color(c.muted))
                .padding([6, 11])
                .style(|theme| {
                    let c = style::of(theme);
                    style::pill_badge(c.panel_elevated, c.border_subtle)
                }),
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

fn lyrics_view<'a>(
    app: &'a App,
    cover: &cover_motion::Slot,
    title_motion: &title_motion::Motion,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let playback = app.playback_view();
    let Some(track) = playback.track else {
        return empty("Ничего не играет");
    };
    let state = app.lyrics_view();
    let lyrics = state.lyrics;
    let timed = lyrics.is_some_and(|lyrics| lyrics.timed());
    let mut details = column![
        cover.at(172., 14.),
        collection_link(
            app,
            title_motion.title(app, track.title(), Scene::Lyrics, 22.)
        ),
        text(track.byline()).size(15).color(c.muted),
    ]
    .spacing(11);

    if timed {
        details = details.push(
            button(
                text(if state.follow {
                    "Автопрокрутка включена"
                } else {
                    "Включить автопрокрутку"
                })
                .size(13),
            )
            .padding([8, 14])
            .style(style::ghost_button(state.follow))
            .on_press(Message::ToggleLyricsFollow),
        );
    }
    if !state.is_demo
        && state.loaded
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
                .color(c.muted),
            )
            .padding([6, 12])
            .style(style::secondary_button)
            .on_press(Message::OpenGenius),
        );
    }

    let content: Element<'_, Message> = if let Some(lyrics) = lyrics {
        if timed {
            super::timed_lyrics::view(
                lyrics,
                state.generation,
                playback.position,
                state.follow,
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
                container(text(plain).size(24).line_height(1.55).color(c.paper)).padding(
                    iced::Padding {
                        right: style::SCROLL_GUTTER,
                        ..Default::default()
                    },
                ),
            )
            .direction(style::vertical_scrollbar())
            .style(style::scroll_style)
            .width(Fill)
            .height(Fill)
            .into()
        }
    } else {
        let mut inner = column![].spacing(14).align_x(Alignment::Center);
        if !state.loaded {
            inner = inner.push(animate::pulse_dots(c.accent));
        }
        let label = if !state.loaded {
            "Ищем текст…"
        } else if state.error {
            "Не удалось загрузить текст"
        } else {
            "Текст трека не найден"
        };
        inner = inner.push(text(label).size(22).color(c.muted));
        if state.loaded && !state.is_demo {
            inner = inner.push(
                Control::Md
                    .action("Повторить")
                    .style(style::secondary_button)
                    .on_press(Message::RetryLyrics),
            );
        }
        container(inner).center(Fill).into()
    };

    row![
        container(
            scrollable(details.padding(iced::Padding {
                right: 16.,
                ..Default::default()
            }))
            .direction(style::vertical_scrollbar())
            .style(style::scroll_style)
            .height(Fill),
        )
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
                    .style(style::text_paper),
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
    let c = style::of(theme);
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
        c.accent_bright
    } else {
        c.accent
    };
    let rail = if buffering {
        Color::TRANSPARENT
    } else {
        c.border_strong
    };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(fill), Background::Color(rail)),
            width: if hovered { 6. } else { 4. },
            border: Border::default().rounded(3),
        },
        handle: slider::Handle {
            background: if hovered { c.paper } else { c.accent }.into(),
            border_width: if hovered { 2. } else { 0. },
            border_color: c.accent,
            ..style.handle
        },
    }
}

fn dock_timeline(app: &App) -> Option<Element<'static, Message>> {
    use iced::widget::{mouse_area, responsive, tooltip};

    const HIT_HEIGHT: f32 = 12.;
    let playback = app.playback_view();
    let track = playback.track?;
    let total = track.seconds as f32;
    if total <= 0. {
        return None;
    }
    let position = playback
        .seek_preview
        .unwrap_or(playback.position.as_secs_f32())
        .min(total);
    let buffering = playback.buffering;
    let hover = playback
        .seek_preview
        .or(playback.seek_hover)
        .unwrap_or(position);
    let fraction = (position / total).clamp(0., 1.);
    Some(
        container(
            responsive(move |size| {
                let bar = slider(0.0..=total, position, Message::Seek)
                    .step(0.1_f32)
                    .height(HIT_HEIGHT)
                    .on_release(Message::CommitSeek)
                    .style(move |theme, status| dock_timeline_style(theme, status, buffering));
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
                            .style(style::text_paper),
                    )
                    .padding([5, 9])
                    .style(style::tooltip_box),
                    tooltip::Position::FollowCursor,
                )
                .padding(8)
                .into()
            })
            .height(HIT_HEIGHT),
        )
        .padding([0, 14])
        .width(Fill)
        .height(HIT_HEIGHT)
        .into(),
    )
}

fn dock_timeline_style(theme: &Theme, status: slider::Status, buffering: bool) -> slider::Style {
    let c = style::of(theme);
    let hovered = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
    let radius = match status {
        slider::Status::Dragged => 5.5,
        slider::Status::Hovered => 5.0,
        _ => 0.0,
    };
    let style = slider::default(theme, status).with_circular_handle(radius);
    let fill = if buffering {
        Color::TRANSPARENT
    } else if hovered {
        c.accent_bright
    } else {
        c.accent
    };
    let rail = if buffering {
        Color::TRANSPARENT
    } else if hovered {
        c.border_strong
    } else {
        c.border_subtle
    };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (Background::Color(fill), Background::Color(rail)),
            width: match status {
                slider::Status::Dragged => 5.0,
                slider::Status::Hovered => 4.5,
                _ => 3.0,
            },
            border: Border::default().rounded(3),
        },
        handle: slider::Handle {
            background: c.paper.into(),
            border_width: if hovered { 1.5 } else { 0. },
            border_color: c.accent,
            ..style.handle
        },
    }
}

fn back_button() -> Element<'static, Message> {
    iced::widget::tooltip(
        button(
            container(icons::draw_themed(Icon::Back, |c| c.paper, 18.))
                .center_x(36)
                .center_y(36),
        )
        .padding(0)
        .on_press(Message::BackFromPlayer)
        .style(style::glass_pill_button(false)),
        container(text("Назад (Esc)").size(12).style(style::text_paper))
            .padding([6, 10])
            .style(style::tooltip_box),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

fn round_icon_button(
    app: &App,
    icon: Icon,
    hint: &'static str,
    action: Option<Message>,
    active: bool,
) -> Element<'static, Message> {
    iced::widget::tooltip(
        controls::control(icon, active, None, app.animations_enabled(), action),
        container(text(hint).size(12).style(style::text_paper))
            .padding([6, 10])
            .style(style::tooltip_box),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

fn clip_line<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    Element::new(ClipLine {
        content,
        track: None,
    })
}

fn scrolling_line<'a>(
    app: &App,
    track: &'a crate::model::Track,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    Element::new(ClipLine {
        content,
        track: app.animations_enabled().then_some(track),
    })
}

#[derive(Default)]
struct LineState {
    owner: String,
    id: String,
    motion: marquee::Motion,
}

impl LineState {
    fn shift(&self) -> iced::Vector {
        iced::Vector::new(self.motion.frame().0, 0.)
    }
}

/// Lays out a single-line row at its natural width and clips overflow horizontally
/// (including mouse interaction), preventing child elements from wrapping vertically
/// or being crushed when the window is narrow.
struct ClipLine<'a> {
    track: Option<&'a crate::model::Track>,
    content: Element<'a, Message>,
}

impl Widget<Message, Theme, Renderer> for ClipLine<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ClipLine<'static>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(LineState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let unbounded =
            layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, limits.max().height));
        let child =
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &unbounded);
        let size = limits.resolve(Fill, Length::Shrink, child.size());
        let state = tree.state.downcast_mut::<LineState>();
        if let Some(track) = self.track
            && (state.owner != track.owner || state.id != track.id)
        {
            state.owner.clone_from(&track.owner);
            state.id.clone_from(&track.id);
            state.motion = marquee::Motion::default();
        }
        if self.track.is_none() || child.size().width <= size.width {
            state.motion = marquee::Motion::default();
        }
        layout::Node::with_children(size, vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<LineState>();
        if let Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let overflow = layout.child(0).bounds().width - bounds.width;
            let visible = bounds.intersection(viewport).is_some();
            shell.request_redraw_at(state.motion.advance(
                overflow,
                self.track.is_some() && visible,
                *now,
            ));
        }
        let shift = state.shift();
        let clipped_cursor = if cursor.is_over(bounds) {
            cursor + shift
        } else {
            mouse::Cursor::Unavailable
        };
        let child_viewport = viewport.intersection(&bounds).unwrap_or(bounds) + shift;
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap(),
            clipped_cursor,
            renderer,
            clipboard,
            shell,
            &child_viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        let shift = tree.state.downcast_ref::<LineState>().shift();
        if !cursor.is_over(bounds) {
            return mouse::Interaction::None;
        }
        let child_viewport = viewport.intersection(&bounds).unwrap_or(bounds) + shift;
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().unwrap(),
            cursor + shift,
            &child_viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if bounds.width <= 0. || bounds.height <= 0. {
            return;
        }
        let Some(visible) = viewport.intersection(&bounds) else {
            return;
        };
        let state = tree.state.downcast_ref::<LineState>();
        let shift = state.shift();
        let (_, alpha) = state.motion.frame();
        let clipped_cursor = if cursor.is_over(bounds) {
            cursor + shift
        } else {
            mouse::Cursor::Unavailable
        };
        renderer.with_layer(visible, |renderer| {
            renderer.with_translation(iced::Vector::ZERO - shift, |renderer| {
                self.content.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    layout.children().next().unwrap(),
                    clipped_cursor,
                    &(visible + shift),
                );
            });
            if alpha < 1. {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: visible,
                        ..Default::default()
                    },
                    Color {
                        a: 1. - alpha,
                        ..style::of(theme).dock
                    },
                );
            }
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation - tree.state.downcast_ref::<LineState>().shift(),
        )
    }
}

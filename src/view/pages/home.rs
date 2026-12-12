use iced::widget::{button, column, container, row, scrollable, space, stack, text};
use iced::{Alignment, Border, Color, Element, Fill};

use crate::{
    app::{
        App, Message, WaveAction, WaveView,
        accounts::Action as Account,
        catalogue::Action as Catalogue,
        transition::{
            PLAYLIST_CARD_SPACING, home_playlist_limit, home_track_columns, home_track_limit,
        },
    },
    model::{Platform, PlayerScreen, Track, VkPlaylist, WaveSource},
    view::{
        icons::{self, Icon},
        motion::{ambient, animate, marquee},
        pages::catalogue::playlist_grid_card,
        style,
        widgets::{
            cover, empty, heading, loading_box, platform_icon, small_icon, timestamp,
            track_row_with_play, wave_icon, wave_switch,
        },
    },
};

pub(in crate::view) fn view(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let playback = app.playback_view();
    let services = app.service_status();
    let accounts = app.accounts_view();
    let music = app.music_view();
    let wave = app.wave_view();
    let playlists = app.playlists_view();
    let window = app.window_size();
    let wide = home_track_columns(window.width) == 2;
    let playing = playback.playing;
    let same_wave_active = wave.active && wave.active_source == wave.source;
    let wave_playing = same_wave_active && playing;
    let any_wave_playing = wave.active && playing;
    let wave_tone = style::wave_tone(wave.source, c);
    let can_tune = !wave.source.is_vk() || services.vk_has_library;

    let (label, icon, action) = if wave.source.is_vk() && accounts.restoring_session {
        ("Восстанавливаем вход…", Icon::Play, None)
    } else if wave.source.is_vk() && !services.vk_has_library {
        if services.vk_online {
            (
                "Выйти для входа по QR",
                Icon::Play,
                Some(Message::Disconnect),
            )
        } else {
            (
                "Войти в ВК",
                Icon::Play,
                Some(Message::Accounts(Account::Open)),
            )
        }
    } else if wave.loading && !same_wave_active {
        ("Загружаем волну…", Icon::Play, None)
    } else if wave.tuning_dirty {
        ("Обновить волну", Icon::Play, Some(Message::Wave(WaveAction::Start)))
    } else if same_wave_active && wave.seed.is_none() {
        if playing {
            ("Пауза", Icon::Pause, Some(Message::Toggle))
        } else {
            ("Продолжить", Icon::Play, Some(Message::Toggle))
        }
    } else {
        ("Слушать волну", Icon::Play, Some(Message::Wave(WaveAction::Start)))
    };

    let mix_subtitle = if same_wave_active {
        if let Some(seed) = wave.seed {
            format!("Волна по треку «{}»", seed.title())
        } else if !wave.selected_labels.is_empty() {
            format!("Настроено: {}", wave.selected_labels.join(" · "))
        } else {
            format!("Волна {} запущена", wave.source.wave_label())
        }
    } else if !wave.selected_labels.is_empty() {
        format!("Выбрано: {}", wave.selected_labels.join(" · "))
    } else {
        match wave.source {
            WaveSource::Fk => {
                if wave.fk_wave_platforms.len() >= Platform::ALL.len() {
                    "Общая волна по всем площадкам с учётом твоих вкусов".to_owned()
                } else {
                    let list = wave
                        .fk_wave_platforms
                        .iter()
                        .map(|platform| platform.label())
                        .collect::<Vec<_>>()
                        .join(" + ");
                    format!("Общая волна: {list}")
                }
            }
            WaveSource::Vk => "Персональная волна рекомендаций и открытий".to_owned(),
            WaveSource::YouTube => "Радио и подборки настроений YouTube Music".to_owned(),
            WaveSource::SoundCloud => "Подборки и похожие треки SoundCloud".to_owned(),
        }
    };

    let provider_label = wave.source.wave_label();
    let status_pill = container(
        row![
            wave_playing.then(|| animate::equalizer(
                playback.meter.clone(),
                true,
                c.accent_bright,
                14.,
                11.,
            )),
            (!wave_playing).then(|| icons::draw_sized(
                wave_icon(wave.source),
                wave_tone.bright,
                13.,
            )),
            text(if wave_playing {
                format!("ИГРАЕТ · {provider_label}")
            } else if same_wave_active {
                format!("НА ПАУЗЕ · {provider_label}")
            } else {
                format!("Источник · {provider_label}")
            })
            .size(11)
            .color(if wave_playing {
                c.accent_bright
            } else {
                c.muted
            }),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding([5, 11])
    .style(move |theme| {
        let c = style::of(theme);
        if wave_playing {
            style::pill_badge(c.accent_tint, c.accent_ring)
        } else {
            style::pill_badge(
                Color {
                    a: if c.is_light { 0.72 } else { 0.56 },
                    ..c.bg
                },
                c.border_subtle,
            )
        }
    });

    let hero_top = row![
        status_pill,
        space().width(Fill),
        wave_switch(
            wave.source,
            app.animations_enabled(),
            services.vk_demo,
            c,
            |source| Message::Wave(WaveAction::SelectSource(source)),
        ),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let hero_button = button(
        row![
            icons::draw_sized(icon, c.on_accent, 18.),
            text(label)
                .size(15)
                .font(style::STRONG)
                .line_height(iced::widget::text::LineHeight::Absolute(18.into()))
                .height(18)
                .align_y(Alignment::Center)
                .color(c.on_accent)
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .on_press_maybe(action)
    .padding([10, 22])
    .style(style::primary_button);

    let tune_active = wave.settings_open || !wave.selected_labels.is_empty();
    let tune_label = if wave.selected_labels.is_empty() {
        "Настроить".to_owned()
    } else {
        format!("Настроить · {}", wave.selected_labels.len())
    };
    let tune_button = can_tune.then(|| {
        button(
            row![
                icons::draw_sized(
                    Icon::Sliders,
                    if tune_active {
                        c.accent_bright
                    } else {
                        c.paper
                    },
                    16.,
                ),
                text(tune_label)
                    .size(14)
                    .font(style::STRONG)
                    .line_height(iced::widget::text::LineHeight::Absolute(18.into()))
                    .height(18)
                    .align_y(Alignment::Center)
                    .color(if tune_active {
                        c.accent_bright
                    } else {
                        c.paper
                    }),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .on_press(Message::Wave(WaveAction::ToggleSettings))
        .padding([9, 15])
        .style(style::ghost_button(tune_active))
    });

    let queue_shortcut = wave.active.then(|| {
        button(
            row![
                icons::draw_sized(Icon::Queue, c.paper, 16.),
                text("Очередь")
                    .size(14)
                    .font(style::STRONG)
                    .line_height(iced::widget::text::LineHeight::Absolute(18.into()))
                    .height(18)
                    .align_y(Alignment::Center)
                    .color(c.paper)
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .on_press(Message::PlayerScreen(PlayerScreen::Queue {
            from_track: false,
        }))
        .padding([9, 16])
        .style(style::ghost_button(false))
    });

    let hero_left = column![
        row![
            heading("fk").size(34).color(c.accent_bright),
            heading("волна").size(34),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text(mix_subtitle).size(14).color(c.muted),
        row![hero_button, tune_button, queue_shortcut]
            .spacing(10)
            .align_y(Alignment::Center)
            .wrap()
            .vertical_spacing(8),
    ]
    .spacing(10)
    .width(Fill);

    let glass_card_style = |theme: &iced::Theme, hovered: bool| {
        let c = style::of(theme);
        let alpha = if c.is_light {
            if hovered { 0.88 } else { 0.78 }
        } else if hovered {
            0.72
        } else {
            0.62
        };
        container::Style {
            background: Some(Color { a: alpha, ..c.bg }.into()),
            border: Border {
                color: if hovered {
                    c.border_strong
                } else {
                    c.border_subtle
                },
                width: 1.,
                radius: 14.0.into(),
            },
            ..Default::default()
        }
    };

    let side_card_width = if wide { 312. } else { 264. };
    let side_card: Option<Element<'_, Message>> = if (wave.active || playback.has_audio)
        && let Some(track) = playback.track
    {
        let eyebrow = if playing {
            if wave.active {
                "СЕЙЧАС В ВОЛНЕ"
            } else {
                "СЕЙЧАС ИГРАЕТ"
            }
        } else {
            "НА ПАУЗЕ"
        };
        Some(
            button(
                row![
                    cover(app, Some(track), 54.),
                    column![
                        text(eyebrow).size(10).color(if playing {
                            c.accent_bright
                        } else {
                            c.muted
                        }),
                        marquee::text(
                            track.title(),
                            14.,
                            style::STRONG,
                            c.paper,
                            app.animations_enabled(),
                        ),
                        row![
                            wave.active_source.is_fk().then(|| {
                                let platform = track.platform();
                                let tone = style::platform_tone(platform, c.is_light);
                                icons::draw_sized(platform_icon(platform), tone.bright, 11.)
                            }),
                            text(&track.artist)
                                .size(12)
                                .color(c.muted)
                                .wrapping(text::Wrapping::None),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    ]
                    .spacing(3)
                    .width(Fill)
                    .clip(true),
                    icons::draw_sized(Icon::ChevronRight, c.muted, 16.),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(side_card_width)
            .style(move |theme, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let glass = glass_card_style(theme, hovered);
                let mut button_style = button::text(theme, status);
                button_style.background = glass.background;
                button_style.border = glass.border;
                button_style.text_color = style::of(theme).paper;
                button_style
            })
            .on_press(Message::PlayerScreen(PlayerScreen::Track))
            .into(),
        )
    } else if !playback.has_audio
        && let Some(saved) = playback.last_playback
    {
        let resume_action = playback.can_toggle.then_some(Message::Toggle);
        Some(
            container(
                row![
                    cover(app, Some(&saved.track), 54.),
                    column![
                        text("ПРОДОЛЖИТЬ").size(10).color(c.accent_bright),
                        marquee::text(
                            saved.track.title(),
                            14.,
                            style::STRONG,
                            c.paper,
                            app.animations_enabled(),
                        ),
                        text(format!(
                            "{} · {}",
                            saved.track.artist,
                            timestamp(saved.position.as_secs())
                        ))
                        .size(12)
                        .color(c.muted)
                        .wrapping(text::Wrapping::None),
                    ]
                    .spacing(3)
                    .width(Fill)
                    .clip(true),
                    button(
                        container(icons::draw_sized(Icon::Play, c.on_accent, 16.))
                            .center_x(36)
                            .center_y(36),
                    )
                    .padding(0)
                    .style(style::primary_button)
                    .on_press_maybe(resume_action),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(side_card_width)
            .style(move |theme| glass_card_style(theme, false))
            .into(),
        )
    } else {
        None
    };

    let hero_foreground = container(
        column![
            hero_top,
            row![hero_left, side_card]
                .spacing(18)
                .align_y(Alignment::End),
        ]
        .spacing(12),
    )
    .padding(if wide { [18, 28] } else { [16, 22] })
    .width(Fill)
    .height(Fill)
    .align_y(Alignment::Center);

    let wave_palette = wave
        .active
        .then(|| {
            playback
                .track
                .and_then(|track| track.artwork.as_deref())
                .and_then(|url| app.artwork_palette(url))
        })
        .flatten();

    let hero_content: Element<'_, Message> = if app.ambient_enabled() {
        stack![
            ambient::card_backdrop(
                wave_palette,
                c,
                app.animations_enabled() && any_wave_playing,
                18.,
                any_wave_playing.then_some(playback.meter).flatten(),
            ),
            hero_foreground,
        ]
        .into()
    } else {
        container(hero_foreground)
            .width(Fill)
            .height(Fill)
            .style(|theme| container::Style::default().background(style::of(theme).panel))
            .into()
    };

    let hero = container(hero_content)
        .width(Fill)
        .height(if wide { 236. } else { 252. })
        .clip(true)
        .style(|theme| container::Style {
            border: Border {
                color: style::of(theme).border_subtle,
                width: 1.,
                radius: 18.0.into(),
            },
            ..Default::default()
        });

    let tuning_drawer = animate::accordion(
        wave.settings_open && can_tune,
        app.animations_enabled(),
        c.bg,
        container(wave_tuning_panel(&wave, wave_tone, c)).padding(iced::Padding {
            top: 14.,
            ..Default::default()
        }),
    );

    let mut body = column![column![hero, tuning_drawer]].spacing(22);
    if let Some(error) = wave.error {
        body = body.push(text(error).size(14).color(c.error));
    }

    let has_vk_playlists = services.vk_has_library
        && (!playlists.vk_items.is_empty() || playlists.vk_loading || playlists.vk_error.is_some());
    let has_other_than_vk =
        services.youtube_connected || services.soundcloud_connected || has_vk_playlists;
    let vk_track_limit = home_track_limit(window, has_other_than_vk);
    let yt_track_limit = home_track_limit(
        window,
        services.vk_has_library || services.soundcloud_connected || !playlists.yt_items.is_empty(),
    );
    let sc_track_limit = home_track_limit(
        window,
        services.vk_has_library || services.youtube_connected || !playlists.sc_items.is_empty(),
    );

    if services.vk_has_library || !music.vk_tracks.is_empty() {
        body = body.push(track_shelf(
            app,
            "Из ВК",
            Platform::Vk,
            music.vk_loaded || !music.vk_tracks.is_empty(),
            &music.vk_tracks,
            vk_track_limit,
            wide,
            music.vk_error,
            Message::LoadVkLibrary(0),
            "В ВК пока нет сохранённых треков",
            "Загружаем сохранённые треки…",
        ));
    }
    if services.vk_has_library {
        let vk_playlist_title = if services.youtube_connected || services.soundcloud_connected {
            "Плейлисты ВК"
        } else {
            "Плейлисты"
        };
        let vk_playlist_limit = home_playlist_limit(
            window,
            !services.youtube_connected && !services.soundcloud_connected,
        );
        if let Some(section) = playlist_shelf(
            app,
            vk_playlist_title,
            Platform::Vk,
            playlists.vk_loaded,
            playlists.vk_items,
            vk_playlist_limit,
            playlists.vk_loading,
            playlists.vk_error,
            Message::Catalogue(Catalogue::Playlists(0)),
        ) {
            body = body.push(section);
        }
    }

    if services.youtube_connected || !music.yt_tracks.is_empty() {
        body = body.push(track_shelf(
            app,
            "Из YouTube Music",
            Platform::YouTube,
            music.yt_loaded || !music.yt_tracks.is_empty(),
            &music.yt_tracks,
            yt_track_limit,
            wide,
            music.yt_error,
            Message::Accounts(Account::Library(0)),
            "В YouTube Music пока нет сохранённых треков",
            "Загружаем треки YouTube Music…",
        ));
    }
    if services.youtube_connected {
        let yt_playlist_limit = home_playlist_limit(
            window,
            !services.vk_has_library && !services.soundcloud_connected,
        );
        if let Some(section) = playlist_shelf(
            app,
            "Плейлисты YouTube Music",
            Platform::YouTube,
            playlists.yt_loaded,
            playlists.yt_items,
            yt_playlist_limit,
            playlists.yt_loading,
            playlists.yt_error,
            Message::Accounts(Account::Playlists),
        ) {
            body = body.push(section);
        }
    }

    if services.soundcloud_connected || !music.sc_tracks.is_empty() {
        body = body.push(track_shelf(
            app,
            "Из SoundCloud",
            Platform::SoundCloud,
            music.sc_loaded || !music.sc_tracks.is_empty(),
            &music.sc_tracks,
            sc_track_limit,
            wide,
            music.sc_error,
            Message::Accounts(Account::SoundCloudLibrary(0)),
            "В SoundCloud пока нет лайкнутых треков",
            "Загружаем треки SoundCloud…",
        ));
    }
    if services.soundcloud_connected {
        let sc_playlist_limit = home_playlist_limit(
            window,
            !services.vk_has_library && !services.youtube_connected,
        );
        if let Some(section) = playlist_shelf(
            app,
            "Плейлисты SoundCloud",
            Platform::SoundCloud,
            playlists.sc_loaded,
            playlists.sc_items,
            sc_playlist_limit,
            playlists.sc_loading,
            playlists.sc_error,
            Message::Accounts(Account::SoundCloudPlaylists),
        ) {
            body = body.push(section);
        }
    }

    if !services.vk_has_library
        && !services.youtube_connected
        && !services.soundcloud_connected
        && music.vk_tracks.is_empty()
        && music.yt_tracks.is_empty()
        && music.sc_tracks.is_empty()
    {
        let content = if accounts.restoring_session {
            loading_box("Загружаем сохранённые треки…")
        } else {
            empty("Сохранённые треки и плейлисты появятся после входа в ВК, YouTube Music или SoundCloud.")
        };
        body = body.push(
            column![
                row![heading("Из ВК").size(22).width(Fill)].align_y(Alignment::Center),
                content,
            ]
            .spacing(12),
        );
    }

    scrollable(body.padding(iced::Padding {
        right: style::SCROLL_GUTTER,
        bottom: 24.,
        ..Default::default()
    }))
    .direction(style::vertical_scrollbar())
    .style(style::scroll_style)
    .height(Fill)
    .into()
}

#[allow(clippy::too_many_arguments)]
fn track_shelf<'a>(
    app: &'a App,
    title: &'static str,
    platform: Platform,
    loaded: bool,
    tracks: &[Track],
    limit: usize,
    wide: bool,
    error: Option<&'a str>,
    retry: Message,
    empty_label: &'static str,
    loading_label: &'static str,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let play_all = (loaded && !tracks.is_empty()).then(|| {
        button(
            row![
                icons::draw_sized(Icon::Play, c.paper, 13.),
                text("Слушать").size(13).color(c.paper),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([7, 14])
        .style(style::secondary_button)
        .on_press(Message::PlayPlatformLibrary(platform, None))
    });

    let header = row![
        heading(title).size(22).width(Fill),
        play_all,
        button(
            row![
                text("Все треки").size(13),
                icons::draw_sized(Icon::ChevronRight, c.muted, 15.),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([7, 14])
        .style(style::secondary_button)
        .on_press(Message::OpenLibrary(platform)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let content: Element<'a, Message> = if loaded {
        if tracks.is_empty() {
            empty(empty_label)
        } else {
            track_grid(app, platform, &tracks[..tracks.len().min(limit)], wide)
        }
    } else if let Some(error) = error {
        column![
            text(error).size(14).color(c.error),
            button("Повторить")
                .padding([8, 16])
                .style(style::secondary_button)
                .on_press(retry),
        ]
        .spacing(8)
        .into()
    } else {
        loading_box(loading_label)
    };

    column![header, content].spacing(12).into()
}

fn track_grid<'a>(
    app: &'a App,
    platform: Platform,
    tracks: &[Track],
    wide: bool,
) -> Element<'a, Message> {
    let row_item = |(index, track): (usize, &Track)| {
        track_row_with_play(
            app,
            track,
            index,
            Some(Message::PlayPlatformLibrary(platform, Some(index))),
            None,
        )
    };
    if !wide || tracks.len() <= 3 {
        return column(tracks.iter().enumerate().map(row_item))
            .spacing(6)
            .into();
    }
    let split = tracks.len().div_ceil(2);
    let left = column(tracks[..split].iter().enumerate().map(row_item))
        .spacing(6)
        .width(Fill);
    let right = column(
        tracks[split..]
            .iter()
            .enumerate()
            .map(|(offset, track)| row_item((split + offset, track))),
    )
    .spacing(6)
    .width(Fill);
    row![left, right].spacing(12).into()
}

#[allow(clippy::too_many_arguments)]
fn playlist_shelf<'a>(
    app: &'a App,
    title: &'static str,
    platform: Platform,
    loaded: bool,
    items: &'a [VkPlaylist],
    limit: usize,
    loading: bool,
    error: Option<&'a str>,
    retry: Message,
) -> Option<Element<'a, Message>> {
    if loaded && items.is_empty() {
        return None;
    }

    let c = style::colors(app);
    let header = row![
        heading(title).size(22).width(Fill),
        button(
            row![
                text("Все плейлисты").size(13),
                icons::draw_sized(Icon::ChevronRight, c.muted, 15.),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([7, 14])
        .style(style::secondary_button)
        .on_press(Message::OpenPlaylists(platform)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let content: Element<'a, Message> = if loaded {
        column![
            row(items
                .iter()
                .take(limit)
                .map(|playlist| playlist_grid_card(app, playlist)))
            .spacing(PLAYLIST_CARD_SPACING)
            .wrap()
            .vertical_spacing(PLAYLIST_CARD_SPACING)
        ]
        .width(Fill)
        .into()
    } else if let Some(error) = error {
        column![
            text(error).size(14).color(c.error),
            button("Повторить")
                .padding([8, 16])
                .style(style::secondary_button)
                .on_press(retry),
        ]
        .spacing(8)
        .into()
    } else if loading {
        loading_box("Загружаем плейлисты…")
    } else {
        return None;
    };

    Some(column![header, content].spacing(12).into())
}

fn wave_tuning_panel<'a>(
    wave: &WaveView<'a>,
    tone: style::SourceTone,
    c: style::Palette,
) -> Element<'a, Message> {
    let source = wave.source;
    let has_selected = !wave.selected_labels.is_empty();
    let apply_button = (wave.tuning_dirty
        || (!wave.active && has_selected)
        || (wave.active && wave.active_source != source && has_selected))
        .then(|| {
            button(
                text(if wave.tuning_dirty {
                    "Применить"
                } else {
                    "Запустить"
                })
                .size(13)
                .font(style::STRONG)
                .color(c.on_accent),
            )
            .padding([7, 15])
            .style(style::primary_button)
            .on_press(Message::Wave(WaveAction::Start))
        });
    let reset_button = has_selected.then(|| {
        button(text("Сбросить").size(13).color(c.paper))
            .padding([7, 14])
            .style(style::secondary_button)
            .on_press(Message::Wave(WaveAction::ResetOptions(source)))
    });
    let header = row![
        icons::draw_sized(wave_icon(source), tone.bright, 18.),
        heading("Настройка волны").size(18),
        container(
            text(source.wave_label())
                .size(11)
                .font(style::STRONG)
                .color(tone.bright),
        )
        .padding([3, 9])
        .style(move |_| style::pill_badge(tone.tint, tone.ring)),
        space().width(Fill),
        apply_button,
        reset_button,
        small_icon(
            Icon::Refresh,
            c.muted,
            "Обновить настройки волны",
            (!wave.settings_loading).then_some(Message::Wave(WaveAction::LoadSettings(source))),
        ),
        small_icon(
            Icon::Close,
            c.muted,
            "Свернуть настройки",
            Some(Message::Wave(WaveAction::ToggleSettings)),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let content: Element<'a, Message> = if wave.settings_loading && !wave.settings_loaded {
        loading_box("Загружаем настройки волны…")
    } else if let Some(error) = wave.settings_error {
        column![
            text(error).size(13).color(c.error),
            button("Повторить")
                .padding([7, 14])
                .style(style::secondary_button)
                .on_press(Message::Wave(WaveAction::LoadSettings(source))),
        ]
        .spacing(8)
        .into()
    } else if wave.categories.is_empty() {
        text("Для этой площадки нет дополнительных настроек волны.")
            .size(13)
            .color(c.muted)
            .into()
    } else {
        let groups = wave.categories.iter().map(|category| {
            let selected_ids = wave
                .selected
                .and_then(|map| map.get(&category.id))
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let chips = category.options.iter().map(|option| {
                let active = selected_ids.iter().any(|id| id == &option.id);
                button(
                    text(&option.title)
                        .size(13)
                        .font(if active { style::STRONG } else { style::SANS }),
                )
                .padding([6, 13])
                .style(style::wave_chip(active, tone))
                .on_press(Message::Wave(WaveAction::ToggleOption {
                    source,
                    category: category.id.clone(),
                    option: option.id.clone(),
                }))
                .into()
            });
            column![
                text(&category.title)
                    .size(12)
                    .font(style::STRONG)
                    .color(c.muted),
                row(chips).spacing(7).wrap().vertical_spacing(7),
            ]
            .spacing(8)
            .into()
        });
        column(groups).spacing(14).into()
    };

    container(column![header, content].spacing(14))
        .padding(18)
        .width(Fill)
        .style(style::panel)
        .into()
}

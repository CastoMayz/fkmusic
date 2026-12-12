use iced::widget::{button, column, container, image, row, scrollable, space, text, text_input};
use iced::{Alignment, Border, Color, Element, Fill};

use crate::{
    app::{
        App, Message,
        accounts::Action as Account,
        settings::{Action as SettingsAction, resolve_icon},
    },
    desktop::{self, ToolStatus},
    model::{
        AccentColor, AccountProfile, AppIconChoice, CloseBehavior, Platform, SEEK_STEP_OPTIONS,
        SettingsTab, ThemeBase,
    },
    source::soundcloud,
    view::{
        icons::{self, Icon},
        motion::{animate, switcher},
        style,
        widgets::{
            avatar, default_source_switch, empty, heading, loading_box, platform_icon, small_icon,
        },
    },
    youtube,
};

pub(in crate::view) fn view(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let settings = app.settings_view();

    let mut rail_items = column![
        row![
            image(desktop::logo_handle(settings.resolved_icon))
                .width(26)
                .height(26),
            text("Настройки")
                .size(18)
                .font(style::DISPLAY)
                .color(c.paper),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        space().height(6),
    ]
    .spacing(4);

    for tab in SettingsTab::ALL {
        let active = settings.tab == tab;
        let (label, icon) = tab_meta(tab);
        let icon_color = if active { c.accent_bright } else { c.muted };
        rail_items = rail_items.push(
            button(
                row![
                    icons::draw_sized(icon, icon_color, 16.),
                    text(label)
                        .size(14)
                        .font(if active { style::STRONG } else { style::SANS })
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding([10, 12])
            .style(style::settings_tab_button(active))
            .on_press(Message::Settings(SettingsAction::SelectTab(tab))),
        );
    }

    let sidebar = container(rail_items)
        .width(224)
        .height(Fill)
        .padding(16)
        .style(style::sidebar_surface);

    let (title, subtitle) = tab_header(settings.tab);
    let body = match settings.tab {
        SettingsTab::Playback => playback_tab(app),
        SettingsTab::Accounts => accounts_tab(app),
        SettingsTab::Appearance => appearance_tab(app),
        SettingsTab::System => system_tab(app),
        SettingsTab::Experimental => experimental_tab(app),
        SettingsTab::About => about_tab(app),
    };

    let content = container(
        scrollable(
            column![
                column![
                    heading(title).size(26),
                    text(subtitle).size(13).color(c.muted),
                ]
                .spacing(4),
                body,
            ]
            .spacing(18)
            .padding(iced::Padding {
                top: 22.,
                right: style::SCROLL_GUTTER,
                bottom: 24.,
                left: 24.,
            }),
        )
        .direction(style::vertical_scrollbar())
        .style(style::scroll_style)
        .height(Fill),
    )
    .padding(iced::Padding {
        right: 6.,
        ..Default::default()
    })
    .width(Fill)
    .height(Fill)
    .style(style::bg_surface);

    row![sidebar, content].width(Fill).height(Fill).into()
}

fn tab_meta(tab: SettingsTab) -> (&'static str, Icon) {
    match tab {
        SettingsTab::Playback => ("Воспроизведение", Icon::Volume),
        SettingsTab::Accounts => ("Аккаунты", Icon::Artist),
        SettingsTab::Appearance => ("Оформление", Icon::Palette),
        SettingsTab::System => ("Система", Icon::Monitor),
        SettingsTab::Experimental => ("Экспериментальные", Icon::Flask),
        SettingsTab::About => ("О приложении", Icon::Info),
    }
}

fn tab_header(tab: SettingsTab) -> (&'static str, &'static str) {
    match tab {
        SettingsTab::Playback => (
            "Воспроизведение",
            "Вывод звука, перемотка и поведение плеера при запуске",
        ),
        SettingsTab::Accounts => (
            "Аккаунты",
            "Подключение ВК, YouTube Music и SoundCloud для доступа к медиатеке",
        ),
        SettingsTab::Appearance => (
            "Оформление",
            "Базовая тема, акцентный цвет, иконка приложения и эффекты",
        ),
        SettingsTab::System => (
            "Система",
            "Поведение окна, данные приложения и состояние зависимостей",
        ),
        SettingsTab::Experimental => (
            "Экспериментальные",
            "Агрегаторы общей волны fk и локальные правила фильтрации",
        ),
        SettingsTab::About => (
            "О приложении",
            "Версия fkmusic и шпаргалка по горячим клавишам",
        ),
    }
}

fn playback_tab(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let view = app.settings_view();
    let cfg = view.settings;
    let demo = app.service_status().vk_demo;

    let mut device_list = column![].spacing(8);
    device_list = device_list.push(device_option(
        "По умолчанию (системное)",
        None,
        cfg.audio_device.is_none(),
        c,
    ));

    if let Some(selected) = cfg.audio_device.as_deref()
        && !view.audio_devices.iter().any(|name| name == selected)
    {
        device_list = device_list.push(device_option(
            format!("{selected} (не подключено)"),
            Some(selected.to_owned()),
            true,
            c,
        ));
    }

    for device in view.audio_devices {
        let active = cfg.audio_device.as_deref() == Some(device.as_str());
        device_list = device_list.push(device_option(
            device.clone(),
            Some(device.clone()),
            active,
            c,
        ));
    }

    let devices_card = panel_card(
        column![
            row![
                column![
                    section_title("Устройство вывода звука"),
                    text("Переключает звук сразу, без перезапуска плеера")
                        .size(12)
                        .color(c.muted),
                ]
                .spacing(3)
                .width(Fill),
                button(
                    row![
                        icons::draw_sized(Icon::Refresh, c.muted, 14.),
                        text(if view.audio_devices_loading {
                            "Обновляем…"
                        } else {
                            "Обновить"
                        })
                        .size(12)
                        .color(c.paper),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 12])
                .style(style::secondary_button)
                .on_press_maybe(
                    (!view.audio_devices_loading)
                        .then_some(Message::Settings(SettingsAction::RefreshAudioDevices))
                ),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            device_list,
        ]
        .spacing(14),
    );

    let behavior_card = panel_card(
        column![
            section_title("Поведение плеера"),
            setting_row(
                "Восстанавливать последний трек",
                "При следующем запуске подставлять последний трек и позицию",
                toggle_switch(cfg.restore_last_track, cfg.animations, c, |enabled| {
                    Message::Settings(SettingsAction::SetRestoreLastTrack(enabled))
                }),
                c,
            ),
            divider(c),
            setting_row(
                "Оптимизация треков",
                "Заранее подгружать адрес и обложку предыдущего и следующего трека для быстрого переключения (больше трафика)",
                toggle_switch(cfg.preload_adjacent_tracks, cfg.animations, c, |enabled| {
                    Message::Settings(SettingsAction::SetPreloadAdjacentTracks(enabled))
                }),
                c,
            ),
            divider(c),
            setting_row(
                "Шаг перемотки клавишами ← / →",
                "Длительность короткой перемотки с клавиатуры",
                segmented_group(
                    SEEK_STEP_OPTIONS
                        .into_iter()
                        .map(|step| {
                            (
                                format!("{step} с"),
                                cfg.seek_step_secs == step,
                                Some(Message::Settings(SettingsAction::SetSeekStep(step))),
                            )
                        })
                        .collect(),
                    cfg.animations,
                    c,
                ),
                c,
            ),
            divider(c),
            setting_row(
                "Источник по умолчанию",
                "Какой источник открывать в новых разделах, пока выбор ещё не запомнен",
                default_source_switch(cfg.default_source, cfg.animations, demo, c, |source| {
                    Message::Settings(SettingsAction::SetDefaultSource(source))
                }),
                c,
            ),
        ]
        .spacing(14),
    );

    column![devices_card, behavior_card].spacing(16).into()
}

fn device_option<'a>(
    label: impl Into<String>,
    value: Option<String>,
    active: bool,
    c: style::Palette,
) -> Element<'a, Message> {
    let label = label.into();
    button(
        row![
            text(label)
                .size(13)
                .font(if active { style::STRONG } else { style::SANS })
                .color(c.paper)
                .width(Fill),
            active.then(|| icons::draw_sized(Icon::Check, c.accent_bright, 15.)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding([10, 12])
    .style(style::choice_card(active))
    .on_press(Message::Settings(SettingsAction::SetAudioDevice(value)))
    .into()
}

fn accounts_tab(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let services = app.service_status();
    let accounts = app.accounts_view();
    let playback = app.playback_view();

    let vk = if services.vk_demo {
        empty("Демо")
    } else if accounts.restoring_session {
        loading_box("Восстанавливаем вход в ВК…")
    } else if accounts.forgetting_session {
        loading_box("Удаляем сохранённый вход…")
    } else if services.vk_online {
        let fallback = services
            .vk_owner
            .map_or_else(|| "Аккаунт ВК".into(), |id| format!("id{id}"));
        let mut section = column![
            account_identity(app, accounts.vk_profile, fallback),
            button("Отключить ВК")
                .padding([8, 16])
                .style(style::secondary_button)
                .on_press(Message::Disconnect)
        ]
        .spacing(12);
        if let Some(error) = accounts.vk_error {
            section = section.push(text(error).size(13).color(c.error)).push(
                button("Обновить профиль")
                    .padding([8, 16])
                    .style(style::primary_button)
                    .on_press(Message::Accounts(Account::ReloadVk)),
            );
        }
        section.into()
    } else {
        vk_login(app)
    };

    let mut yt = column![].spacing(12);
    if services.vk_demo {
        yt = yt.push(empty("Демо"));
    } else if let Some(profile) = accounts.youtube_profile {
        yt = yt
            .push(account_identity(app, Some(profile), String::new()))
            .push(
                row![
                    youtube::BROWSER_LOGIN_AVAILABLE.then(|| {
                        button("Сменить аккаунт")
                            .padding([8, 16])
                            .style(style::secondary_button)
                            .on_press_maybe(
                                (!accounts.youtube_busy)
                                    .then_some(Message::Accounts(Account::YouTubeBrowser)),
                            )
                    }),
                    button("Отключить YouTube Music")
                        .padding([8, 16])
                        .style(style::secondary_button)
                        .on_press_maybe(
                            (!accounts.youtube_busy)
                                .then_some(Message::Accounts(Account::YouTubeDisconnect))
                        ),
                ]
                .spacing(10),
            );
    } else if accounts.youtube_busy {
        yt = yt.push(loading_box("Подключаем YouTube Music…"));
    } else if youtube::BROWSER_LOGIN_AVAILABLE {
        yt = yt.push(
            button("Войти через Google")
                .padding([10, 18])
                .style(style::primary_button)
                .on_press(Message::Accounts(Account::YouTubeBrowser)),
        );
    }
    #[cfg(target_os = "macos")]
    if !services.vk_demo && accounts.youtube_profile.is_none() && !accounts.youtube_busy {
        yt = yt
            .push(
                text("Если вход в окне не сработает, можно импортировать сессию из браузера.")
                    .size(12)
                    .color(c.muted),
            )
            .push(
                row![
                    button("Инструкция")
                        .padding([8, 14])
                        .style(style::secondary_button)
                        .on_press(Message::Accounts(Account::YouTubeGuide)),
                    button("Импортировать из буфера")
                        .padding([8, 14])
                        .style(style::secondary_button)
                        .on_press(Message::Accounts(Account::YouTubeClipboard))
                ]
                .spacing(8),
            );
    }
    if let Some(error) = accounts.youtube_error {
        yt = yt.push(text(error).size(13).color(c.error));
    }
    if accounts.youtube_restore_failed && !accounts.youtube_busy {
        yt = yt.push(youtube_retry_button());
    }
    if accounts.youtube_forget_failed && !accounts.youtube_busy {
        yt = yt.push(
            button("Повторить удаление входа")
                .padding([8, 16])
                .style(style::secondary_button)
                .on_press(Message::Accounts(Account::YouTubeDisconnect)),
        );
    }

    let mut vk_section = column![section_title("ВК"), vk].spacing(12);
    if accounts.forget_failed && !accounts.forgetting_session {
        vk_section = vk_section.push(
            button("Повторить удаление входа")
                .padding([8, 16])
                .style(style::secondary_button)
                .on_press(Message::Disconnect),
        );
    }
    if (accounts.auth_in_progress || !services.vk_online) && !playback.status.is_empty() {
        vk_section = vk_section.push(text(playback.status).size(13).color(if playback.error {
            c.error
        } else {
            c.muted
        }));
    }

    let mut sc = column![].spacing(12);
    if services.vk_demo {
        sc = sc.push(empty("Демо"));
    } else if let Some(profile) = accounts.soundcloud_profile {
        sc = sc
            .push(account_identity(app, Some(profile), String::new()))
            .push(
                row![
                    soundcloud::BROWSER_LOGIN_AVAILABLE.then(|| {
                        button("Сменить аккаунт")
                            .padding([8, 16])
                            .style(style::secondary_button)
                            .on_press_maybe(
                                (!accounts.soundcloud_busy)
                                    .then_some(Message::Accounts(Account::SoundCloudBrowser)),
                            )
                    }),
                    button("Отключить SoundCloud")
                        .padding([8, 16])
                        .style(style::secondary_button)
                        .on_press_maybe(
                            (!accounts.soundcloud_busy)
                                .then_some(Message::Accounts(Account::SoundCloudDisconnect))
                        ),
                ]
                .spacing(10),
            );
    } else if accounts.soundcloud_busy {
        sc = sc.push(loading_box("Подключаем SoundCloud…"));
    } else {
        if soundcloud::BROWSER_LOGIN_AVAILABLE {
            sc = sc.push(
                button("Войти в SoundCloud")
                    .padding([10, 18])
                    .style(style::primary_button)
                    .on_press(Message::Accounts(Account::SoundCloudBrowser)),
            );
        }
        sc = sc
            .push(
                text(if soundcloud::BROWSER_LOGIN_AVAILABLE {
                    "Или вставь скопированный cookie oauth_token / заголовок Authorization из браузера."
                } else {
                    "Скопируй cookie oauth_token или заголовок Authorization из браузера SoundCloud."
                })
                .size(12)
                .color(c.muted),
            )
            .push(
                button("Импортировать токен из буфера")
                    .padding([8, 14])
                    .style(if soundcloud::BROWSER_LOGIN_AVAILABLE {
                        style::secondary_button
                    } else {
                        style::primary_button
                    })
                    .on_press(Message::Accounts(Account::SoundCloudClipboard)),
            );
    }
    if let Some(error) = accounts.soundcloud_error {
        sc = sc.push(text(error).size(13).color(c.error));
    }
    if accounts.soundcloud_restore_failed && !accounts.soundcloud_busy {
        sc = sc.push(soundcloud_retry_button());
    }
    if accounts.soundcloud_forget_failed && !accounts.soundcloud_busy {
        sc = sc.push(
            button("Повторить удаление входа")
                .padding([8, 16])
                .style(style::secondary_button)
                .on_press(Message::Accounts(Account::SoundCloudDisconnect)),
        );
    }

    column![
        panel_card(vk_section),
        panel_card(column![section_title("YouTube Music"), yt].spacing(12)),
        panel_card(column![section_title("SoundCloud"), sc].spacing(12)),
    ]
    .spacing(16)
    .into()
}

fn appearance_tab(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let view = app.settings_view();
    let cfg = view.settings;

    let base_cards = row(ThemeBase::ALL.into_iter().map(|base| {
        let active = cfg.theme_base == base;
        let preview = style::palette(base, cfg.accent);
        let swatch = container(
            row![
                container(space().width(18).height(Fill))
                    .style(move |_| container::Style::default().background(preview.sidebar)),
                container(
                    column![
                        container(space().width(28).height(5)).style(move |_| {
                            container::Style::default()
                                .background(preview.accent)
                                .border(Border::default().rounded(3))
                        }),
                        container(space().width(40).height(5)).style(move |_| {
                            container::Style::default()
                                .background(preview.panel_elevated)
                                .border(Border::default().rounded(3))
                        }),
                    ]
                    .spacing(5),
                )
                .padding(7)
                .width(Fill)
                .height(Fill)
                .style(move |_| container::Style::default().background(preview.bg)),
            ]
            .height(Fill),
        )
        .width(Fill)
        .height(42)
        .clip(true)
        .style(move |_| container::Style {
            border: Border {
                color: preview.border_strong,
                width: 1.,
                radius: 8.0.into(),
            },
            ..Default::default()
        });

        button(
            column![
                swatch,
                row![
                    text(theme_base_label(base))
                        .size(13)
                        .font(if active { style::STRONG } else { style::SANS })
                        .color(c.paper)
                        .width(Fill),
                    active.then(|| icons::draw_sized(Icon::Check, c.accent_bright, 14.)),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(8),
        )
        .width(Fill)
        .padding(10)
        .style(style::choice_card(active))
        .on_press(Message::Settings(SettingsAction::SetThemeBase(base)))
        .into()
    }))
    .spacing(10);

    let accent_pills = row(AccentColor::ALL.into_iter().map(|accent| {
        let active = cfg.accent == accent;
        let swatch_color = style::accent_swatch(accent);
        let dot = container(
            active
                .then(|| icons::draw_sized(Icon::Check, Color::WHITE, 12.))
                .map(Element::from)
                .unwrap_or_else(|| space().width(0).height(0).into()),
        )
        .center_x(20)
        .center_y(20)
        .style(move |_| container::Style {
            background: Some(swatch_color.into()),
            border: Border::default().rounded(10),
            ..Default::default()
        });

        button(
            row![
                dot,
                text(accent_label(accent))
                    .size(13)
                    .font(if active { style::STRONG } else { style::SANS })
                    .color(c.paper),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .style(style::choice_card(active))
        .on_press(Message::Settings(SettingsAction::SetAccent(accent)))
        .into()
    }))
    .spacing(8)
    .wrap()
    .vertical_spacing(8);

    let theme_card = panel_card(
        column![
            section_title("Тема"),
            text("Базовая поверхность").size(12).color(c.muted),
            base_cards,
            space().height(2),
            text("Акцентный цвет").size(12).color(c.muted),
            accent_pills,
        ]
        .spacing(10),
    );

    let icon_cards = row(AppIconChoice::ALL.into_iter().map(|choice| {
        let active = cfg.icon == choice;
        let preview_variant = resolve_icon(choice, cfg.accent);
        button(
            column![
                image(desktop::logo_handle(preview_variant))
                    .width(42)
                    .height(42),
                text(icon_choice_label(choice))
                    .size(12)
                    .font(if active { style::STRONG } else { style::SANS })
                    .color(if active { c.accent_bright } else { c.paper })
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(7)
            .align_x(Alignment::Center),
        )
        .width(104)
        .padding([10, 8])
        .style(style::choice_card(active))
        .on_press(Message::Settings(SettingsAction::SetIcon(choice)))
        .into()
    }))
    .spacing(10)
    .wrap()
    .vertical_spacing(10);

    let icon_card = panel_card(
        column![
            section_title("Иконка приложения"),
            text("Меняется сразу в окне, боковой панели, трее и значке приложения")
                .size(12)
                .color(c.muted),
            icon_cards,
        ]
        .spacing(10),
    );

    let effects_card = panel_card(
        column![
            section_title("Эффекты"),
            setting_row(
                "Динамический фон от обложки",
                "Подсвечивать полноэкранный плеер и «fk волну» цветами текущего трека",
                toggle_switch(cfg.ambient_backdrop, cfg.animations, c, |enabled| {
                    Message::Settings(SettingsAction::SetAmbientBackdrop(enabled))
                }),
                c,
            ),
            divider(c),
            setting_row(
                "Плавные анимации",
                "Переходы между экранами, смена трека и движение фона",
                toggle_switch(cfg.animations, cfg.animations, c, |enabled| {
                    Message::Settings(SettingsAction::SetAnimations(enabled))
                }),
                c,
            ),
        ]
        .spacing(14),
    );

    column![theme_card, icon_card, effects_card]
        .spacing(16)
        .into()
}

fn system_tab(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let view = app.settings_view();
    let cfg = view.settings;

    let close_hint = if view.tray_available {
        "Что делать при нажатии на крестик главного окна"
    } else {
        "Системный трей сейчас недоступен — при закрытии приложение завершит работу"
    };
    let window_card = panel_card(
        column![
            section_title("Окно и трей"),
            setting_row(
                "При закрытии окна",
                close_hint,
                segmented_group(
                    vec![
                        (
                            "В трей".into(),
                            cfg.close_behavior == CloseBehavior::MinimizeToTray,
                            Some(Message::Settings(SettingsAction::SetCloseBehavior(
                                CloseBehavior::MinimizeToTray,
                            ))),
                        ),
                        (
                            "Выходить".into(),
                            cfg.close_behavior == CloseBehavior::Quit,
                            Some(Message::Settings(SettingsAction::SetCloseBehavior(
                                CloseBehavior::Quit,
                            ))),
                        ),
                    ],
                    cfg.animations,
                    c,
                ),
                c,
            ),
        ]
        .spacing(14),
    );

    let data_path = view
        .data_dir
        .unwrap_or_else(|| "Каталог данных недоступен".into());
    let mut data_col = column![
        section_title("Данные и кэш"),
        row![
            column![
                text("Папка данных").size(14).font(style::STRONG).color(c.paper),
                text(data_path).size(12).font(style::MONO).color(c.muted),
            ]
            .spacing(3)
            .width(Fill),
            button("Открыть папку")
                .padding([8, 14])
                .style(style::secondary_button)
                .on_press(Message::Settings(SettingsAction::OpenDataDir)),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
        divider(c),
        row![
            column![
                text("Кэш обложек в памяти")
                    .size(14)
                    .font(style::STRONG)
                    .color(c.paper),
                text(format!("Загружено изображений: {}", view.artwork_cached))
                    .size(12)
                    .color(c.muted),
            ]
            .spacing(3)
            .width(Fill),
            button("Очистить кэш")
                .padding([8, 14])
                .style(style::secondary_button)
                .on_press_maybe(
                    (view.artwork_cached > 0)
                        .then_some(Message::Settings(SettingsAction::ClearArtworkCache))
                ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(14);
    if let Some((notice, is_error)) = view.notice {
        data_col = data_col.push(
            text(notice)
                .size(12)
                .color(if is_error { c.error } else { c.connected }),
        );
    }

    let env_body: Element<'_, Message> = if let Some(info) = view.environment {
        column![
            tool_status_row("ffmpeg", &info.ffmpeg, c),
            divider(c),
            tool_status_row("ВК (Python)", &info.vk_python, c),
            divider(c),
            tool_status_row("YouTube Music (Python)", &info.yt_python, c),
        ]
        .spacing(10)
        .into()
    } else if view.checking_environment {
        row![
            animate::pulse_dots(c.accent),
            text("Проверяем окружение…").size(13).color(c.muted),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    } else {
        text("Нажми «Проверить», чтобы увидеть статус компонентов.")
            .size(13)
            .color(c.muted)
            .into()
    };

    let env_card = panel_card(
        column![
            row![
                column![
                    section_title("Окружение"),
                    text("Внешние инструменты для декодирования аудио и сервисов")
                        .size(12)
                        .color(c.muted),
                ]
                .spacing(3)
                .width(Fill),
                button(if view.checking_environment {
                    "Проверяем…"
                } else {
                    "Проверить"
                })
                .padding([7, 14])
                .style(style::secondary_button)
                .on_press_maybe(
                    (!view.checking_environment)
                        .then_some(Message::Settings(SettingsAction::CheckEnvironment))
                ),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            env_body,
        ]
        .spacing(14),
    );

    column![window_card, panel_card(data_col), env_card]
        .spacing(16)
        .into()
}

fn tool_status_row<'a>(
    name: &'static str,
    status: &'a ToolStatus,
    c: style::Palette,
) -> Element<'a, Message> {
    let dot_color = if status.available {
        c.connected
    } else {
        c.error
    };
    row![
        container(space().width(8).height(8)).style(move |_| {
            container::Style::default()
                .background(dot_color)
                .border(Border::default().rounded(4))
        }),
        column![
            text(name).size(13).font(style::STRONG).color(c.paper),
            text(&status.detail).size(12).color(c.muted),
        ]
        .spacing(2)
        .width(Fill),
        text(if status.available { "Готов" } else { "Нет" })
            .size(12)
            .font(style::STRONG)
            .color(dot_color),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

fn experimental_tab(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let view = app.settings_view();
    let cfg = view.settings;

    let count_badge = container(
        text(format!(
            "{} из {}",
            cfg.fk_wave_platforms.len(),
            Platform::ALL.len()
        ))
        .size(11)
        .font(style::MONO)
        .color(c.accent_bright),
    )
    .padding([3, 8])
    .style(|theme| {
        let c = style::of(theme);
        style::pill_badge(c.accent_tint, c.accent_ring)
    });

    let mut wave_rows = column![
        row![
            column![
                section_title("Агрегаторы волны fk"),
                text("Выбери площадки для общей волны. Минимум 2 должны оставаться активными.")
                    .size(12)
                    .color(c.muted),
            ]
            .spacing(3)
            .width(Fill),
            count_badge,
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(12);

    for platform in Platform::ALL {
        let enabled = cfg.fk_wave_has(platform);
        let can_disable = cfg.can_toggle_fk_wave_platform(platform);
        let subtitle = if enabled && !can_disable {
            "Активна · минимум 2 площадки"
        } else if enabled {
            "Участвует в подборке fk"
        } else {
            "Исключена из волны fk"
        };
        let control = segmented_group(
            vec![
                (
                    "Вкл".into(),
                    enabled,
                    (!enabled).then_some(Message::Settings(
                        SettingsAction::ToggleFkWavePlatform(platform),
                    )),
                ),
                (
                    "Выкл".into(),
                    !enabled,
                    (enabled && can_disable).then_some(Message::Settings(
                        SettingsAction::ToggleFkWavePlatform(platform),
                    )),
                ),
            ],
            cfg.animations,
            c,
        );
        wave_rows = wave_rows.push(divider(c));
        wave_rows = wave_rows.push(
            row![
                icons::draw_sized(
                    platform_icon(platform),
                    if enabled { c.accent_bright } else { c.muted },
                    16.,
                ),
                column![
                    text(platform.label())
                        .size(14)
                        .font(style::STRONG)
                        .color(c.paper),
                    text(subtitle).size(12).color(c.muted),
                ]
                .spacing(2)
                .width(Fill),
                control,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }

    if let Some((notice, is_error)) = view.notice {
        wave_rows = wave_rows.push(
            text(notice)
                .size(12)
                .color(if is_error { c.error } else { c.connected }),
        );
    }

    let mut dislike_col = column![
        row![
            column![
                section_title("Дизлайки и SoundCloud"),
                text("ВК и YouTube Music отправляют дизлайк на площадку. Для SoundCloud (где нет API дизлайков) работает локальный фильтр: скрытие треков, штраф весу и скрытие исполнителя в волне после 2 дизлайков.")
                    .size(12)
                    .color(c.muted),
            ]
            .spacing(3)
            .width(Fill),
            button("Очистить")
                .padding([7, 12])
                .style(style::secondary_button)
                .on_press_maybe(
                    (!view.disliked_tracks.is_empty())
                        .then_some(Message::Settings(SettingsAction::ClearDislikedTracks))
                ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(12);

    if view.disliked_tracks.is_empty() {
        dislike_col = dislike_col.push(
            text("Пока нет скрытых треков.")
                .size(13)
                .color(c.muted),
        );
    } else {
        dislike_col = dislike_col.push(
            text(format!("Скрыто треков: {}", view.disliked_tracks.len()))
                .size(12)
                .font(style::STRONG)
                .color(c.muted),
        );
        for entry in view.disliked_tracks.iter().take(40) {
            dislike_col = dislike_col.push(divider(c));
            dislike_col = dislike_col.push(
                row![
                    icons::draw_sized(platform_icon(entry.track.platform()), c.muted, 14.),
                    column![
                        text(&entry.track.title)
                            .size(13)
                            .font(style::STRONG)
                            .color(c.paper),
                        text(&entry.track.artist).size(12).color(c.muted),
                    ]
                    .spacing(2)
                    .width(Fill),
                    small_icon(
                        Icon::Close,
                        c.muted,
                        "Убрать из дизлайков",
                        Some(Message::Settings(SettingsAction::RemoveDislikedTrack(
                            entry.track_key.clone(),
                        ))),
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
    }

    column![panel_card(wave_rows), panel_card(dislike_col)]
        .spacing(16)
        .into()
}

fn about_tab(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let view = app.settings_view();
    let step = view.settings.seek_step_secs;

    let hero = panel_card(
        row![
            image(desktop::logo_handle(view.resolved_icon))
                .width(64)
                .height(64),
            column![
                row![
                    text("fkmusic")
                        .size(22)
                        .font(style::DISPLAY)
                        .color(c.paper),
                    container(
                        text(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .size(11)
                            .font(style::MONO)
                            .color(c.accent_bright),
                    )
                    .padding([3, 8])
                    .style(|theme| {
                        let c = style::of(theme);
                        style::pill_badge(c.accent_tint, c.accent_ring)
                    }),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                text("Музыкальный плеер для ВК, YouTube Music и SoundCloud")
                    .size(13)
                    .color(c.muted),
                text(format!(
                    "Платформа: {} · {}",
                    std::env::consts::OS,
                    std::env::consts::ARCH
                ))
                .size(12)
                .font(style::MONO)
                .color(c.dim),
            ]
            .spacing(5),
        ]
        .spacing(16)
        .align_y(Alignment::Center),
    );

    let search_key = if cfg!(target_os = "macos") {
        "⌘ + K"
    } else {
        "Ctrl + K"
    };
    let seek_desc = format!("Перемотка назад / вперёд на {step} с");
    let shortcuts: [(&str, String); 10] = [
        ("Пробел", "Воспроизвести или поставить на паузу".into()),
        ("← / →", seek_desc),
        ("Shift + ← / →", "Предыдущий или следующий трек".into()),
        (
            "Медиаклавиши",
            "Пауза и переключение треков (в том числе в фоне)".into(),
        ),
        ("M", "Выключить или вернуть звук".into()),
        ("F", "Развернуть или свернуть экран плеера".into()),
        ("L", "Открыть или закрыть текст песни".into()),
        ("Q", "Открыть или закрыть очередь воспроизведения".into()),
        (search_key, "Перейти к поиску".into()),
        ("Esc", "Вернуться назад или закрыть диалог".into()),
    ];

    let mut shortcut_rows = column![section_title("Горячие клавиши")].spacing(10);
    for (index, (keys, description)) in shortcuts.into_iter().enumerate() {
        if index > 0 {
            shortcut_rows = shortcut_rows.push(divider(c));
        }
        let keycap = container(
            text(keys)
                .size(12)
                .font(style::MONO)
                .color(c.paper)
                .wrapping(text::Wrapping::None),
        )
        .padding([4, 9])
        .style(|theme| {
            let c = style::of(theme);
            container::Style {
                background: Some(c.panel_elevated.into()),
                border: Border {
                    color: c.border_strong,
                    width: 1.,
                    radius: 7.0.into(),
                },
                ..Default::default()
            }
        });
        shortcut_rows = shortcut_rows.push(
            row![
                text(description).size(13).color(c.muted).width(Fill),
                keycap,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }

    column![hero, panel_card(shortcut_rows)].spacing(16).into()
}

fn panel_card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .style(style::panel)
        .width(Fill)
        .padding(18)
        .into()
}

fn section_title(label: &str) -> iced::widget::Text<'_> {
    heading(label).size(17)
}

fn divider(c: style::Palette) -> Element<'static, Message> {
    container(space().width(Fill).height(1))
        .style(move |_| container::Style::default().background(c.border_subtle))
        .into()
}

fn setting_row<'a>(
    title: &'static str,
    description: &'static str,
    control: Element<'a, Message>,
    c: style::Palette,
) -> Element<'a, Message> {
    row![
        column![
            text(title).size(14).font(style::STRONG).color(c.paper),
            text(description).size(12).color(c.muted),
        ]
        .spacing(3)
        .width(Fill),
        control,
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into()
}

fn toggle_switch<'a>(
    enabled: bool,
    animated: bool,
    c: style::Palette,
    on_change: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    segmented_group(
        vec![
            ("Вкл".into(), enabled, Some(on_change(true))),
            ("Выкл".into(), !enabled, Some(on_change(false))),
        ],
        animated,
        c,
    )
}

fn segmented_group<'a>(
    items: Vec<(String, bool, Option<Message>)>,
    animated: bool,
    c: style::Palette,
) -> Element<'a, Message> {
    let active_index = items.iter().position(|(_, active, _)| *active);
    let buttons = items
        .into_iter()
        .map(|(label, active, message)| {
            button(
                text(label)
                    .size(12)
                    .font(if active { style::STRONG } else { style::SANS })
                    .wrapping(text::Wrapping::None),
            )
            .padding([6, 12])
            .style(style::switch_button(active))
            .on_press_maybe(message)
            .into()
        })
        .collect();
    container(switcher::sliding_switch(
        active_index,
        c.accent,
        animated,
        3.,
        buttons,
    ))
    .padding(3)
    .style(|theme| {
        let c = style::of(theme);
        container::Style::default()
            .background(c.panel_elevated)
            .border(Border {
                color: c.border_subtle,
                width: 1.,
                radius: 12.0.into(),
            })
    })
    .into()
}

fn theme_base_label(base: ThemeBase) -> &'static str {
    match base {
        ThemeBase::Dark => "Тёмная",
        ThemeBase::Oled => "OLED",
        ThemeBase::Light => "Светлая",
    }
}

fn accent_label(accent: AccentColor) -> &'static str {
    match accent {
        AccentColor::Crimson => "Малиновый",
        AccentColor::Violet => "Фиолетовый",
        AccentColor::Blue => "Синий",
        AccentColor::Emerald => "Изумрудный",
        AccentColor::Amber => "Янтарный",
        AccentColor::Coral => "Коралловый",
    }
}

fn icon_choice_label(choice: AppIconChoice) -> &'static str {
    match choice {
        AppIconChoice::MatchTheme => "В цвет темы",
        AppIconChoice::Crimson => "Классика",
        AppIconChoice::Violet => "Фиолетовая",
        AppIconChoice::Blue => "Синяя",
        AppIconChoice::Emerald => "Изумрудная",
        AppIconChoice::Amber => "Янтарная",
        AppIconChoice::Coral => "Коралловая",
        AppIconChoice::Monochrome => "Монохром",
    }
}

pub(in crate::view) fn youtube_login_prompt(app: &App) -> Element<'_, Message> {
    let accounts = app.accounts_view();
    if accounts.youtube_busy {
        return loading_box("Проверяем подключение YouTube Music…");
    }
    let (label, action) = if youtube::BROWSER_LOGIN_AVAILABLE {
        ("Войти через Google", Account::YouTubeBrowser)
    } else {
        ("Подключить в настройках", Account::Open)
    };
    column![
        empty(
            accounts
                .youtube_error
                .unwrap_or("Войди в YouTube Music, чтобы открыть этот раздел.")
        ),
        row![
            button(label)
                .padding([8, 16])
                .style(style::primary_button)
                .on_press(Message::Accounts(action)),
            accounts.youtube_restore_failed.then(youtube_retry_button),
        ]
        .spacing(10),
    ]
    .spacing(10)
    .into()
}

pub(in crate::view) fn soundcloud_login_prompt(app: &App) -> Element<'_, Message> {
    let accounts = app.accounts_view();
    if accounts.soundcloud_busy {
        return loading_box("Проверяем подключение SoundCloud…");
    }
    let (label, action) = if soundcloud::BROWSER_LOGIN_AVAILABLE {
        ("Войти в SoundCloud", Account::SoundCloudBrowser)
    } else {
        ("Подключить в настройках", Account::Open)
    };
    column![
        empty(
            accounts
                .soundcloud_error
                .unwrap_or("Войди в SoundCloud, чтобы открыть этот раздел.")
        ),
        row![
            button(label)
                .padding([8, 16])
                .style(style::primary_button)
                .on_press(Message::Accounts(action)),
            accounts
                .soundcloud_restore_failed
                .then(soundcloud_retry_button),
        ]
        .spacing(10),
    ]
    .spacing(10)
    .into()
}

pub(in crate::view) fn vk_catalogue_login(app: &App) -> Element<'_, Message> {
    let accounts = app.accounts_view();
    let services = app.service_status();
    if accounts.restoring_session {
        return loading_box("Восстанавливаем вход в ВК…");
    }
    let action = if services.vk_online {
        button("Выйти из аккаунта")
            .padding([9, 18])
            .style(style::secondary_button)
            .on_press(Message::Disconnect)
    } else {
        button("Перейти ко входу")
            .padding([9, 18])
            .style(style::primary_button)
            .on_press(Message::Accounts(Account::Open))
    };
    column![
        empty("Войди в ВК по QR, чтобы открыть этот раздел."),
        action
    ]
    .spacing(10)
    .into()
}

fn youtube_retry_button<'a>() -> iced::widget::Button<'a, Message> {
    button("Повторить проверку")
        .padding([8, 16])
        .style(style::secondary_button)
        .on_press(Message::Accounts(Account::RetryYouTubeRestore))
}

fn soundcloud_retry_button<'a>() -> iced::widget::Button<'a, Message> {
    button("Повторить проверку")
        .padding([8, 16])
        .style(style::secondary_button)
        .on_press(Message::Accounts(Account::RetrySoundCloudRestore))
}

fn account_identity<'a>(
    app: &App,
    profile: Option<&'a AccountProfile>,
    fallback: String,
) -> Element<'a, Message> {
    let c = style::colors(app);
    row![
        avatar(
            app,
            profile.and_then(|profile| profile.artwork.as_deref()),
            48.
        ),
        column![
            text(profile.map_or(fallback, |profile| profile.name.clone()))
                .size(16)
                .color(c.paper),
            row![
                container(space().width(6).height(6)).style(|theme| {
                    container::Style::default()
                        .background(style::of(theme).connected)
                        .border(Border::default().rounded(3))
                }),
                text("Подключён").size(12).color(c.connected),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(3),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

fn vk_login(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let accounts = app.accounts_view();
    let fields = if let Some(code) = accounts.qr_code {
        let seconds = accounts.qr_expires.map_or(0, |deadline| {
            deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_secs()
        });
        let mut fields = column![
            text("Вход в ВК по QR").size(21).color(c.paper),
            text("Отсканируй код в приложении ВК и подтверди вход")
                .size(14)
                .color(c.muted),
            container(iced::widget::qr_code(code).cell_size(4).style(|_| {
                iced::widget::qr_code::Style {
                    cell: Color::BLACK,
                    background: Color::WHITE,
                }
            }))
            .padding(16)
            .style(|_| container::Style {
                background: Some(Color::WHITE.into()),
                border: Border::default().rounded(16),
                ..Default::default()
            }),
            row![
                animate::pulse_dots(c.accent),
                text(format!("Код действует около {} мин.", seconds.div_ceil(60)))
                    .size(12)
                    .color(c.muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ];
        if let Some(prompt) = accounts.challenge {
            fields = fields.push(text(prompt).size(14)).push(
                row![
                    text_input("Код с телефона", accounts.answer)
                        .on_input(Message::Answer)
                        .on_submit(Message::SubmitAnswer)
                        .style(style::input_style)
                        .padding(10),
                    button("Подтвердить")
                        .padding([10, 16])
                        .style(style::primary_button)
                        .on_press_maybe(
                            (!accounts.answer.trim().is_empty()).then_some(Message::SubmitAnswer)
                        )
                ]
                .spacing(8),
            );
        }
        fields.push(
            row![
                button("Обновить QR")
                    .padding([9, 16])
                    .style(style::primary_button)
                    .on_press(Message::ConnectQr),
                button("Отменить")
                    .padding([9, 16])
                    .style(style::secondary_button)
                    .on_press(Message::CancelAuth)
            ]
            .spacing(8),
        )
    } else if let Some(prompt) = accounts.challenge {
        column![
            text(prompt).size(19).color(c.paper),
            text_input("Код ВК", accounts.answer)
                .on_input(Message::Answer)
                .on_submit(Message::SubmitAnswer)
                .style(style::input_style)
                .padding(10),
            row![
                button("Подтвердить")
                    .padding([9, 16])
                    .style(style::primary_button)
                    .on_press_maybe(
                        (!accounts.answer.trim().is_empty()).then_some(Message::SubmitAnswer)
                    ),
                button("Отменить")
                    .padding([9, 16])
                    .style(style::secondary_button)
                    .on_press(Message::CancelAuth)
            ]
            .spacing(8),
        ]
    } else if accounts.auth_in_progress {
        column![
            row![
                animate::pulse_dots(c.accent),
                text("Вход в ВК…").size(18).color(c.paper),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            button("Отменить")
                .padding([8, 16])
                .style(style::secondary_button)
                .on_press(Message::CancelAuth)
        ]
    } else {
        let mut logged_out = column![
            text("Войди в ВК, чтобы слушать музыку")
                .size(18)
                .color(c.paper),
        ];
        if let Some(error) = accounts.vk_error {
            logged_out = logged_out.push(text(error).size(13).color(c.error));
        }
        logged_out
            .push(
                button("Войти по QR")
                    .style(style::primary_button)
                    .on_press(Message::ConnectQr)
                    .padding([10, 22]),
            )
            .push(
                text("Или войди по логину и паролю")
                    .size(13)
                    .color(c.muted),
            )
            .push(
                text_input("Телефон или логин", accounts.username)
                    .on_input(Message::User)
                    .style(style::input_style)
                    .padding(10),
            )
            .push(
                text_input("Пароль ВК", accounts.password)
                    .secure(true)
                    .on_input(Message::Password)
                    .on_submit(Message::Connect)
                    .style(style::input_style)
                    .padding(10),
            )
            .push(
                button("Войти в ВК")
                    .padding([9, 18])
                    .style(style::secondary_button)
                    .on_press(Message::Connect),
            )
    }
    .spacing(12)
    .max_width(420);
    fields.into()
}

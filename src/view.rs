mod animate;
pub(super) mod player;
mod style;
mod timed_lyrics;

use iced::widget::{
    button, column, container, image, row, scrollable, space, stack, text, text_input,
};
use iced::{Alignment, Border, Color, ContentFit, Element, Fill, Font, Theme};

use crate::{
    App, Message, Page, Platform, PlayerScreen, Track,
    accounts::Action as Account,
    brand,
    catalogue::{Action as Catalogue, Detail, Target},
    icons::{self, Icon},
    library::FAVORITES,
    search::{CARD_PREVIEW, Section, TRACK_PREVIEW},
    source::{AccountProfile, SearchKind, VkArtist, VkPlaylist},
};

pub const SANS: Font = style::SANS;
pub const TRACK_ROW_HEIGHT: f32 = 60.;
pub const HOME_TRACKS: usize = 5;

pub fn theme(_: &App) -> Theme {
    Theme::custom(
        "fkmusic",
        iced::theme::Palette {
            background: style::BG,
            text: style::PAPER,
            primary: style::ACCENT,
            success: style::CONNECTED,
            danger: style::ERROR,
            warning: style::WARNING,
        },
    )
}

fn page_key(app: &App) -> u64 {
    match app.page {
        Page::Home => 1,
        Page::Search => 2,
        Page::Music => 3,
        Page::Playlists => 4,
        Page::Queue => 6,
        Page::Library(None) => 7,
        Page::Library(Some(id)) => 100_u64.wrapping_add(id as u64),
        Page::Detail => 10_000_u64.wrapping_add(app.catalogue.view_key()),
    }
}

pub fn app(app: &App) -> Element<'_, Message> {
    let body = match app.page {
        Page::Home => home(app),
        Page::Search => search(app),
        Page::Music => vk_library(app),
        Page::Playlists => vk_playlists(app),
        Page::Detail => vk_detail(app),
        Page::Library(playlist) => library(app, playlist),
        Page::Queue => queue(app),
    };
    let animated_body = animate::reveal(page_key(app), style::BG, false, body);
    let bottom = player::status(app, column![player::compact(app)].spacing(8));
    let shell = column![
        row![
            sidebar(app),
            container(animated_body)
                .padding([24, 28])
                .width(Fill)
                .height(Fill)
        ]
        .height(Fill),
        container(bottom)
            .padding([12, 24])
            .width(Fill)
            .style(style::bottom_bar),
    ];
    container(shell)
        .width(Fill)
        .height(Fill)
        .style(|_| container::Style::default().background(style::BG))
        .into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let queue_badge = (app.queue.len() > 0).then(|| {
        container(
            text(app.queue.len().to_string())
                .size(11)
                .font(style::MONO)
                .color(if app.page == Page::Queue {
                    style::PAPER
                } else {
                    style::MUTED
                }),
        )
        .padding([2, 7])
        .style(|_| style::pill_badge(style::PANEL_ELEVATED, style::BORDER_SUBTLE))
    });

    let mut nav = column![
        nav_button("Главная", Icon::Home, Page::Home, app.page, None),
        nav_button("Поиск", Icon::Search, Page::Search, app.page, None),
        container(space().height(1)).padding([6, 8]),
        text("КОЛЛЕКЦИЯ").size(11).color(style::DIM),
        nav_button("Моя музыка", Icon::Music, Page::Music, app.page, None),
        nav_button(
            "Плейлисты",
            Icon::Playlists,
            Page::Playlists,
            app.page,
            None
        ),
        nav_button(
            "Библиотека",
            Icon::Library,
            Page::Library(None),
            app.page,
            None
        ),
        nav_button(
            "Избранное",
            Icon::Heart,
            Page::Library(Some(FAVORITES)),
            app.page,
            None,
        ),
        nav_button("Очередь", Icon::Queue, Page::Queue, app.page, queue_badge),
    ]
    .spacing(4);

    let custom = app.playlists.iter().filter(|(id, _)| *id != FAVORITES);
    if custom.clone().next().is_some() {
        nav = nav
            .push(container(space().height(1)).padding([6, 8]))
            .push(text("ПЛЕЙЛИСТЫ").size(11).color(style::DIM));
        for (id, name) in custom {
            nav = nav.push(nav_button(
                name,
                Icon::Playlists,
                Page::Library(Some(*id)),
                app.page,
                None,
            ));
        }
    }

    let vk_dot = app.source.online().then_some("ВК");
    let yt_dot = app.accounts.youtube.is_some().then_some("YT");
    let status_pills = (vk_dot.is_some() || yt_dot.is_some()).then(|| {
        let mut dots = row![].spacing(6).align_y(Alignment::Center);
        for label in [vk_dot, yt_dot].into_iter().flatten() {
            dots = dots.push(
                container(
                    row![
                        container(space().width(6).height(6)).style(|_| {
                            container::Style::default()
                                .background(style::CONNECTED)
                                .border(Border::default().rounded(3))
                        }),
                        text(label).size(11).color(style::MUTED),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .padding([3, 8])
                .style(|_| style::pill_badge(style::PANEL, style::BORDER_SUBTLE)),
            );
        }
        dots
    });

    let settings = button(
        row![
            icons::draw_sized(Icon::Settings, style::MUTED, 17.),
            text("Настройки").size(14).color(style::PAPER),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .style(style::secondary_pill)
    .padding([10, 14])
    .on_press(Message::Accounts(Account::Open))
    .width(Fill);

    container(
        column![
            row![
                image(brand::handle()).width(36).height(36),
                text("fkmusic").size(22).color(style::PAPER),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            scrollable(nav).style(style::scroll_style).height(Fill),
            column![status_pills, settings].spacing(8),
        ]
        .spacing(18),
    )
    .width(228)
    .height(Fill)
    .padding(18)
    .style(style::sidebar_surface)
    .into()
}

fn nav_button<'a>(
    label: impl Into<String>,
    icon: Icon,
    page: Page,
    active_page: Page,
    badge: Option<iced::widget::Container<'a, Message>>,
) -> Element<'a, Message> {
    let active = page == active_page;
    let icon_color = if active {
        style::ACCENT_BRIGHT
    } else {
        style::MUTED
    };
    let indicator = container(space().width(3).height(16)).style(move |_| {
        container::Style::default()
            .background(if active {
                style::ACCENT
            } else {
                Color::TRANSPARENT
            })
            .border(Border::default().rounded(2))
    });
    button(
        row![
            indicator,
            icons::draw_sized(icon, icon_color, 17.),
            container(text(label.into()).size(14).wrapping(text::Wrapping::None))
                .width(Fill)
                .clip(true),
            badge,
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([9, 10])
    .width(Fill)
    .style(style::nav_button(active))
    .on_press(Message::Page(page))
    .into()
}

fn home(app: &App) -> Element<'_, Message> {
    let (label, action) = if app.restoring_session {
        ("Восстанавливаем вход…", None)
    } else if !app.source.has_vk_library() {
        if app.source.online() {
            ("Выйти для входа по QR", Some(Message::Disconnect))
        } else {
            ("Войти в ВК", Some(Message::Accounts(Account::Open)))
        }
    } else if app.mix.request.is_some() && !app.mix.active {
        ("Загружаем VK Микс…", None)
    } else if app.mix.active && app.mix.seed.is_none() {
        ("Открыть очередь", Some(Message::Page(Page::Queue)))
    } else {
        ("Слушать VK Микс", Some(Message::StartMix))
    };

    let playing = app.audio.as_ref().is_some_and(|audio| !audio.paused());
    let mix_subtitle = if app.mix.active {
        app.mix.seed.as_ref().map_or_else(
            || "Персональная волна запущена".to_owned(),
            |seed| format!("Волна по треку «{}»", seed.title()),
        )
    } else {
        "Персональная волна рекомендаций и открытий".to_owned()
    };

    let hero_button = button(
        row![
            icons::draw_sized(Icon::Play, style::PAPER, 18.),
            text(label)
                .size(15)
                .line_height(iced::widget::text::LineHeight::Absolute(18.into()))
                .height(18)
                .align_y(Alignment::Center)
                .color(style::PAPER)
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .on_press_maybe(action)
    .padding([11, 22])
    .style(style::primary_pill);

    let search_shortcut = button(
        row![
            icons::draw_sized(Icon::Search, style::PAPER, 16.),
            text("Поиск").size(14).color(style::PAPER)
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .on_press(Message::Page(Page::Search))
    .padding([10, 18])
    .style(style::secondary_pill);

    let hero_left = column![
        row![
            image(brand::handle()).width(42).height(42),
            container(text("ВОЛНА").size(11).color(style::ACCENT_BRIGHT))
                .padding([4, 10])
                .style(|_| style::pill_badge(style::ACCENT_TINT, style::ACCENT_RING)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        text("VK Микс").size(34).color(style::PAPER),
        text(mix_subtitle).size(14).color(style::MUTED),
        row![hero_button, search_shortcut]
            .spacing(10)
            .align_y(Alignment::Center),
    ]
    .spacing(10)
    .width(Fill);

    let resume_card = (app.audio.is_none())
        .then_some(app.last_playback.as_ref())
        .flatten()
        .map(|saved| {
            let resume_action =
                (!app.restoring_session && !app.forgetting_session).then_some(Message::Toggle);
            container(
                row![
                    cover(app, Some(&saved.track), 56.),
                    column![
                        text("ПРОДОЛЖИТЬ").size(10).color(style::ACCENT_BRIGHT),
                        text(saved.track.title())
                            .size(14)
                            .color(style::PAPER)
                            .wrapping(text::Wrapping::None),
                        text(format!(
                            "{} · {}",
                            saved.track.artist,
                            timestamp(saved.position.as_secs())
                        ))
                        .size(12)
                        .color(style::MUTED)
                        .wrapping(text::Wrapping::None),
                    ]
                    .spacing(3)
                    .width(Fill)
                    .clip(true),
                    button(
                        container(icons::draw_sized(Icon::Play, style::PAPER, 16.))
                            .center_x(36)
                            .center_y(36),
                    )
                    .padding(0)
                    .style(style::primary_pill)
                    .on_press_maybe(resume_action),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(14)
            .width(300)
            .style(|_| container::Style {
                background: Some(Color::from_rgba(0.05, 0.045, 0.06, 0.78).into()),
                border: Border {
                    color: style::BORDER_STRONG,
                    width: 1.,
                    radius: 14.0.into(),
                },
                ..Default::default()
            })
        });

    let hero_foreground = container(
        row![hero_left, resume_card]
            .spacing(20)
            .align_y(Alignment::Center),
    )
    .padding([24, 28])
    .width(Fill)
    .height(Fill)
    .align_y(Alignment::Center);

    let hero = container(stack![
        animate::hero_backdrop(app.mix.active && playing),
        hero_foreground,
    ])
    .width(Fill)
    .height(216)
    .clip(true)
    .style(|_| container::Style {
        border: Border {
            color: style::ACCENT_RING,
            width: 1.,
            radius: 18.0.into(),
        },
        ..Default::default()
    });

    let shelf_header = row![
        text("Из ВК").size(22).color(style::PAPER).width(Fill),
        button(
            row![
                text("Все треки").size(13),
                icons::draw_sized(Icon::ChevronRight, style::MUTED, 15.),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([7, 14])
        .style(style::secondary_pill)
        .on_press_maybe(
            app.source
                .has_vk_library()
                .then_some(Message::OpenVkLibrary),
        ),
    ]
    .align_y(Alignment::Center);

    let shelf = if let Some(page) = &app.vk_library.listing {
        if page.tracks.is_empty() {
            empty("В ВК пока нет сохранённых треков")
        } else {
            column(
                page.tracks
                    .iter()
                    .take(HOME_TRACKS)
                    .enumerate()
                    .map(|(index, track)| track_row(app, track, index, None)),
            )
            .spacing(6)
            .into()
        }
    } else if let Some(error) = &app.vk_library.error {
        column![
            text(error).size(14).color(style::ERROR),
            button("Повторить")
                .padding([8, 16])
                .style(style::secondary_pill)
                .on_press(Message::LoadVkLibrary(0)),
        ]
        .spacing(8)
        .into()
    } else if app.source.has_vk_library() || app.restoring_session {
        loading_box("Загружаем сохранённые треки…")
    } else {
        empty("Сохранённые треки появятся после входа по QR.")
    };

    let mut body = column![hero].spacing(18);
    if let Some(error) = &app.mix.error {
        body = body.push(text(error).size(14).color(style::ERROR));
    }
    scrollable(body.push(shelf_header).push(shelf))
        .style(style::scroll_style)
        .height(Fill)
        .into()
}

fn source_switch(app: &App, selected: Platform) -> Element<'_, Message> {
    let source_button = |label: &'static str, platform| {
        let active = selected == platform;
        button(text(label).size(13))
            .padding([7, 16])
            .style(move |theme, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let mut style = button::text(theme, status).with_background(if active {
                    style::PRIMARY
                } else if hovered {
                    style::SURFACE_HOVER
                } else {
                    Color::TRANSPARENT
                });
                style.text_color = if matches!(status, button::Status::Disabled) {
                    style::DIM
                } else if active || hovered {
                    style::PAPER
                } else {
                    style::MUTED
                };
                style.border = Border::default().rounded(999);
                style
            })
            .on_press_maybe(
                (platform == Platform::Vk || !app.source.is_demo())
                    .then_some(Message::SourceChanged(app.page, platform)),
            )
    };
    container(
        row![
            source_button("ВК", Platform::Vk),
            source_button("YouTube Music", Platform::YouTube),
        ]
        .spacing(4),
    )
    .padding(4)
    .style(|_| style::pill_badge(style::PANEL, style::BORDER_SUBTLE))
    .into()
}

pub fn settings(app: &App) -> Element<'_, Message> {
    let accounts = &app.accounts;
    let vk = if app.source.is_demo() {
        empty("Демо")
    } else if app.restoring_session {
        loading_box("Восстанавливаем вход в ВК…")
    } else if app.forgetting_session {
        loading_box("Удаляем сохранённый вход…")
    } else if app.source.online() {
        let fallback = app
            .source
            .vk_owner()
            .map_or_else(|| "Аккаунт ВК".into(), |id| format!("id{id}"));
        let mut section = column![
            account_identity(app, accounts.vk_profile.as_ref(), fallback),
            button("Отключить ВК")
                .padding([8, 16])
                .style(style::secondary_pill)
                .on_press(Message::Disconnect)
        ]
        .spacing(12);
        if let Some(error) = &accounts.vk_error {
            section = section.push(text(error).size(13).color(style::ERROR)).push(
                button("Обновить профиль")
                    .padding([8, 16])
                    .style(style::primary_pill)
                    .on_press(Message::Accounts(Account::ReloadVk)),
            );
        }
        section.into()
    } else {
        vk_login(app)
    };

    let mut yt = column![].spacing(12);
    if app.source.is_demo() {
        yt = yt.push(empty("Демо"));
    } else if let Some(connection) = &accounts.youtube {
        yt = yt
            .push(account_identity(
                app,
                Some(&connection.profile),
                String::new(),
            ))
            .push(
                row![
                    crate::youtube::BROWSER_LOGIN_AVAILABLE.then(|| {
                        button("Сменить аккаунт")
                            .padding([8, 16])
                            .style(style::secondary_pill)
                            .on_press_maybe(
                                (!accounts.youtube_busy)
                                    .then_some(Message::Accounts(Account::YouTubeBrowser)),
                            )
                    }),
                    button("Отключить YouTube Music")
                        .padding([8, 16])
                        .style(style::secondary_pill)
                        .on_press_maybe(
                            (!accounts.youtube_busy)
                                .then_some(Message::Accounts(Account::YouTubeDisconnect))
                        ),
                ]
                .spacing(10),
            );
    } else if accounts.youtube_busy {
        yt = yt.push(loading_box("Подключаем YouTube Music…"));
    } else if crate::youtube::BROWSER_LOGIN_AVAILABLE {
        yt = yt.push(
            button("Войти через Google")
                .padding([10, 18])
                .style(style::primary_pill)
                .on_press(Message::Accounts(Account::YouTubeBrowser)),
        );
    }
    #[cfg(target_os = "macos")]
    if !app.source.is_demo() && !accounts.youtube_busy {
        yt = yt
            .push(text("Войди в YouTube Music в браузере и импортируй сессию.").size(14))
            .push(
                row![
                    button("Инструкция")
                        .padding([8, 14])
                        .style(style::secondary_pill)
                        .on_press(Message::Accounts(Account::YouTubeGuide)),
                    button("Импортировать из буфера")
                        .padding([8, 14])
                        .style(style::primary_pill)
                        .on_press(Message::Accounts(Account::YouTubeClipboard))
                ]
                .spacing(8),
            );
    }
    if let Some(error) = &accounts.youtube_error {
        yt = yt.push(text(error).size(13).color(style::ERROR));
    }
    if accounts.youtube_restore_failed && !accounts.youtube_busy {
        yt = yt.push(youtube_retry_button());
    }
    if accounts.youtube_forget_failed && !accounts.youtube_busy {
        yt = yt.push(
            button("Повторить удаление входа")
                .padding([8, 16])
                .style(style::secondary_pill)
                .on_press(Message::Accounts(Account::YouTubeDisconnect)),
        );
    }

    let mut vk_section = column![text("ВК").size(19).color(style::PAPER), vk].spacing(12);
    if app.forget_failed && !app.forgetting_session {
        vk_section = vk_section.push(
            button("Повторить удаление входа")
                .padding([8, 16])
                .style(style::secondary_pill)
                .on_press(Message::Disconnect),
        );
    }
    if (app.auth.is_some() || !app.source.online()) && !app.status.is_empty() {
        vk_section = vk_section.push(text(&app.status).size(13).color(if app.error {
            style::ERROR
        } else {
            style::MUTED
        }));
    }

    container(
        scrollable(
            column![
                heading("Настройки"),
                container(vk_section)
                    .style(style::panel)
                    .width(Fill)
                    .padding(20),
                container(
                    column![text("YouTube Music").size(19).color(style::PAPER), yt].spacing(12),
                )
                .style(style::panel)
                .width(Fill)
                .padding(20),
            ]
            .spacing(18)
            .padding(24),
        )
        .style(style::scroll_style)
        .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .style(|_| container::Style::default().background(style::BG))
    .into()
}

fn account_identity<'a>(
    app: &App,
    profile: Option<&'a AccountProfile>,
    fallback: String,
) -> Element<'a, Message> {
    row![
        avatar(
            app,
            profile.and_then(|profile| profile.artwork.as_deref()),
            48.
        ),
        column![
            text(profile.map_or(fallback, |profile| profile.name.clone()))
                .size(16)
                .color(style::PAPER),
            row![
                container(space().width(6).height(6)).style(|_| {
                    container::Style::default()
                        .background(style::CONNECTED)
                        .border(Border::default().rounded(3))
                }),
                text("Подключён").size(12).color(style::CONNECTED),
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
    let fields = if let Some(code) = &app.qr_code {
        let seconds = app.qr_expires.map_or(0, |deadline| {
            deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_secs()
        });
        let mut fields = column![
            text("Вход в ВК по QR").size(21).color(style::PAPER),
            text("Отсканируй код в приложении ВК и подтверди вход")
                .size(14)
                .color(style::MUTED),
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
                animate::pulse_dots(style::ACCENT),
                text(format!("Код действует около {} мин.", seconds.div_ceil(60)))
                    .size(12)
                    .color(style::MUTED),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ];
        if let Some(prompt) = &app.challenge {
            fields = fields.push(text(prompt).size(14)).push(
                row![
                    text_input("Код с телефона", &app.answer)
                        .on_input(Message::Answer)
                        .on_submit(Message::SubmitAnswer)
                        .style(style::input_style)
                        .padding(10),
                    button("Подтвердить")
                        .padding([10, 16])
                        .style(style::primary_pill)
                        .on_press_maybe(
                            (!app.answer.trim().is_empty()).then_some(Message::SubmitAnswer)
                        )
                ]
                .spacing(8),
            );
        }
        fields.push(
            row![
                button("Обновить QR")
                    .padding([9, 16])
                    .style(style::primary_pill)
                    .on_press(Message::ConnectQr),
                button("Отменить")
                    .padding([9, 16])
                    .style(style::secondary_pill)
                    .on_press(Message::CancelAuth)
            ]
            .spacing(8),
        )
    } else if let Some(prompt) = &app.challenge {
        column![
            text(prompt).size(19).color(style::PAPER),
            text_input("Код ВК", &app.answer)
                .on_input(Message::Answer)
                .on_submit(Message::SubmitAnswer)
                .style(style::input_style)
                .padding(10),
            row![
                button("Подтвердить")
                    .padding([9, 16])
                    .style(style::primary_pill)
                    .on_press_maybe(
                        (!app.answer.trim().is_empty()).then_some(Message::SubmitAnswer)
                    ),
                button("Отменить")
                    .padding([9, 16])
                    .style(style::secondary_pill)
                    .on_press(Message::CancelAuth)
            ]
            .spacing(8),
        ]
    } else if app.auth.is_some() {
        column![
            row![
                animate::pulse_dots(style::ACCENT),
                text("Вход в ВК…").size(18).color(style::PAPER),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            button("Отменить")
                .padding([8, 16])
                .style(style::secondary_pill)
                .on_press(Message::CancelAuth)
        ]
    } else {
        column![
            text("Войди в ВК, чтобы слушать музыку")
                .size(18)
                .color(style::PAPER),
            button("Войти по QR")
                .style(style::primary_pill)
                .on_press(Message::ConnectQr)
                .padding([10, 22]),
            text("Или войди по логину и паролю")
                .size(13)
                .color(style::MUTED),
            text_input("Телефон или логин", &app.username)
                .on_input(Message::User)
                .style(style::input_style)
                .padding(10),
            text_input("Пароль ВК", &app.password)
                .secure(true)
                .on_input(Message::Password)
                .on_submit(Message::Connect)
                .style(style::input_style)
                .padding(10),
            button("Войти в ВК")
                .padding([9, 18])
                .style(style::secondary_pill)
                .on_press(Message::Connect),
        ]
    }
    .spacing(12)
    .max_width(440);
    fields.into()
}

fn search(app: &App) -> Element<'_, Message> {
    let youtube = app.search_source.is_youtube();
    let header = row![
        heading("Поиск").width(Fill),
        source_switch(app, app.search_source),
    ]
    .align_y(Alignment::Center);
    let mut content = column![header].spacing(16).height(Fill);
    if !youtube && !app.source.online() {
        return content.push(vk_catalogue_login(app)).into();
    }
    let action = if app.search.is_some() {
        button("Отменить")
            .padding([10, 18])
            .on_press(Message::CancelSearch)
            .style(style::secondary_pill)
    } else {
        button("Найти")
            .padding([10, 20])
            .style(style::primary_pill)
            .on_press_maybe((!app.query.trim().is_empty()).then_some(Message::Search))
    };
    content = content.push(
        row![
            text_input("Исполнитель, трек или альбом", &app.query)
                .on_input(Message::Query)
                .on_submit(Message::Search)
                .style(style::input_style)
                .padding(11),
            action,
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );
    if !app.searched {
        return content
            .push(empty("Введи название трека, альбома или имя исполнителя."))
            .into();
    }

    let results = &app.results;
    let tracks = column(
        results
            .tracks
            .visible(TRACK_PREVIEW)
            .iter()
            .enumerate()
            .map(|(index, track)| track_row(app, track, index, None)),
    )
    .spacing(6);
    let mut sections = column![search_section(
        "Треки",
        SearchKind::Tracks,
        &results.tracks,
        TRACK_PREVIEW,
        tracks,
    )]
    .spacing(22);

    if !youtube && app.source.has_vk_library() {
        let artists = results.artists.visible(CARD_PREVIEW);
        let artist_cards = column![
            row(artists.iter().map(|artist| artist_card(app, artist)))
                .spacing(12)
                .wrap()
                .vertical_spacing(12)
        ];
        sections = sections.push(search_section(
            "Исполнители",
            SearchKind::Artists,
            &results.artists,
            CARD_PREVIEW,
            artist_cards,
        ));
    }
    if youtube || app.source.has_vk_library() {
        let playlists = results.playlists.visible(CARD_PREVIEW);
        let playlist_cards = column![
            row(playlists
                .iter()
                .map(|playlist| playlist_grid_card(app, playlist)))
            .spacing(12)
            .wrap()
            .vertical_spacing(12)
        ];
        sections = sections.push(search_section(
            if youtube {
                "Плейлисты"
            } else {
                "Плейлисты и релизы"
            },
            SearchKind::Playlists,
            &results.playlists,
            CARD_PREVIEW,
            playlist_cards,
        ));
    }
    content
        .push(
            scrollable(sections.padding(iced::Padding {
                right: 8.,
                ..Default::default()
            }))
            .style(style::scroll_style)
            .id(track_list_id(Page::Search))
            .height(Fill),
        )
        .into()
}

fn search_section<'a, T>(
    label: &'static str,
    kind: SearchKind,
    section: &'a Section<T>,
    preview: usize,
    items: iced::widget::Column<'a, Message>,
) -> Element<'a, Message> {
    let extra = (section.items.len() > preview).then(|| {
        button(if section.expanded {
            "Свернуть"
        } else {
            "Ещё"
        })
        .padding([6, 14])
        .style(style::secondary_pill)
        .on_press(Message::ExpandSearch(kind))
    });
    let head = row![text(label).size(20).color(style::PAPER).width(Fill), extra]
        .align_y(Alignment::Center);
    let items = if let Some(error) = &section.error {
        text(error).size(13).color(style::ERROR).into()
    } else if section.items.is_empty() {
        if section.loading {
            row![
                animate::pulse_dots(style::ACCENT),
                text("Ищем…").size(13).color(style::MUTED),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            text("Ничего не найдено")
                .size(13)
                .color(style::MUTED)
                .into()
        }
    } else {
        Element::from(items)
    };
    column![head, items].spacing(10).into()
}

fn vk_library(app: &App) -> Element<'_, Message> {
    let youtube = app.library_source.is_youtube();
    let header = row![
        heading("Моя музыка").width(Fill),
        source_switch(app, app.library_source),
    ]
    .align_y(Alignment::Center);
    let mut body = column![header].spacing(16).height(Fill);

    let (listing, busy, error) = if youtube {
        if app.accounts.youtube.is_none() {
            return body.push(youtube_login_prompt(app)).into();
        }
        let feed = &app.accounts.library;
        (&feed.listing, feed.request.is_some(), &feed.error)
    } else {
        if !app.source.has_vk_library() {
            return body.push(vk_catalogue_login(app)).into();
        }
        let feed = &app.vk_library;
        (&feed.listing, feed.request.is_some(), &feed.error)
    };
    let load = |offset| {
        if youtube {
            Message::Accounts(Account::Library(offset))
        } else {
            Message::LoadVkLibrary(offset)
        }
    };

    let play_all = listing
        .as_ref()
        .filter(|page| !page.tracks.is_empty())
        .map(|_| {
            button(
                row![
                    icons::draw_sized(Icon::Play, style::PAPER, 16.),
                    text("Слушать").size(14),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([8, 18])
            .style(style::primary_pill)
            .on_press(Message::PlayList(app.page, None))
        });

    body = body.push(
        row![
            play_all,
            button("Обновить")
                .padding([8, 16])
                .style(style::secondary_pill)
                .on_press_maybe((!busy).then(|| load(0))),
            listing.as_ref().map(|page| text(match page.total {
                Some(total) => format!("Загружено {} из {total}", page.tracks.len()),
                None => format!("Загружено {}", page.tracks.len()),
            })
            .size(13)
            .color(style::MUTED)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );

    if let Some(error) = error {
        body = body.push(text(error).size(14).color(style::ERROR));
    }
    if let Some(page) = listing {
        if page.tracks.is_empty() {
            body = body.push(empty(if page.next_offset.is_none() {
                "Сохранённых треков пока нет"
            } else {
                "На этой странице нет доступных записей"
            }));
        } else {
            let tracks = page
                .tracks
                .iter()
                .enumerate()
                .map(|(index, track)| track_row(app, track, index, None));
            body = body.push(track_list(app.page, column(tracks).spacing(6)));
        }
        if let Some(offset) = page.next_offset {
            body = body.push(
                button(if busy {
                    "Загрузка…"
                } else {
                    "Загрузить ещё"
                })
                .padding([9, 18])
                .style(style::secondary_pill)
                .on_press_maybe((!busy).then(|| load(offset))),
            );
        }
    } else if busy {
        body = body.push(loading_box("Загружаем сохранённые треки…"));
    }
    body.into()
}

fn youtube_login_prompt(app: &App) -> Element<'_, Message> {
    if app.accounts.youtube_busy {
        return loading_box("Проверяем подключение YouTube Music…");
    }
    let (label, action) = if crate::youtube::BROWSER_LOGIN_AVAILABLE {
        ("Войти через Google", Account::YouTubeBrowser)
    } else {
        ("Подключить в настройках", Account::Open)
    };
    column![
        empty(
            app.accounts
                .youtube_error
                .as_deref()
                .unwrap_or("Войди в YouTube Music, чтобы открыть этот раздел.")
        ),
        row![
            button(label)
                .padding([8, 16])
                .style(style::primary_pill)
                .on_press(Message::Accounts(action)),
            app.accounts
                .youtube_restore_failed
                .then(youtube_retry_button),
        ]
        .spacing(10),
    ]
    .spacing(10)
    .into()
}

fn youtube_retry_button<'a>() -> iced::widget::Button<'a, Message> {
    button("Повторить проверку")
        .padding([8, 16])
        .style(style::secondary_pill)
        .on_press(Message::Accounts(Account::RetryYouTubeRestore))
}

fn vk_catalogue_login(app: &App) -> Element<'_, Message> {
    if app.restoring_session {
        return loading_box("Восстанавливаем вход в ВК…");
    }
    let action = if app.source.online() {
        button("Выйти из аккаунта")
            .padding([9, 18])
            .style(style::secondary_pill)
            .on_press(Message::Disconnect)
    } else {
        button("Перейти ко входу")
            .padding([9, 18])
            .style(style::primary_pill)
            .on_press(Message::Accounts(Account::Open))
    };
    column![
        empty("Войди в ВК по QR, чтобы открыть этот раздел."),
        action
    ]
    .spacing(10)
    .into()
}

fn vk_playlists(app: &App) -> Element<'_, Message> {
    let youtube = app.playlists_source.is_youtube();
    let header = row![
        heading("Плейлисты").width(Fill),
        source_switch(app, app.playlists_source),
    ]
    .align_y(Alignment::Center);
    let mut body = column![header].spacing(16).height(Fill);

    let (listing, busy, error, refresh) = if youtube {
        if app.accounts.youtube.is_none() {
            return body.push(youtube_login_prompt(app)).into();
        }
        let feed = &app.accounts.playlists;
        (
            &feed.listing,
            feed.request.is_some(),
            &feed.error,
            Message::Accounts(Account::Playlists),
        )
    } else {
        if !app.source.has_vk_library() {
            return body.push(vk_catalogue_login(app)).into();
        }
        (
            &app.catalogue.playlists,
            app.catalogue.playlist_request.is_some(),
            &app.catalogue.playlist_error,
            Message::Catalogue(Catalogue::Playlists(0)),
        )
    };
    let editable = !app.source.is_demo()
        && !app.remote_playlist_busy
        && (!youtube || !app.accounts.youtube_busy);
    let create = editable
        && !app.remote_playlist_name.trim().is_empty()
        && app.remote_playlist_name.trim().chars().count() <= 150;
    let name = text_input("Новый плейлист", &app.remote_playlist_name)
        .style(style::input_style)
        .padding(9)
        .width(220)
        .on_input_maybe(editable.then_some(Message::RemotePlaylistName))
        .on_submit_maybe(create.then_some(Message::CreateRemotePlaylist));
    body = body.push(
        row![
            name,
            button("Создать")
                .padding([8, 16])
                .style(style::primary_pill)
                .on_press_maybe(create.then_some(Message::CreateRemotePlaylist)),
            button("Обновить")
                .padding([8, 16])
                .style(style::secondary_pill)
                .on_press_maybe((!busy).then_some(refresh)),
            listing
                .as_ref()
                .and_then(|page| page.total)
                .map(|total| text(format!("Плейлистов: {total}"))
                    .size(13)
                    .color(style::MUTED)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );
    if let Some(track) = app.remote_playlist_track.as_ref()
        && track.is_youtube() == youtube
    {
        body = body.push(
            row![
                text(format!("Добавить в плейлист · {}", track.title())).size(14),
                button("Отмена")
                    .padding([6, 12])
                    .style(style::secondary_pill)
                    .on_press_maybe(
                        (!app.remote_playlist_busy).then_some(Message::CancelRemotePlaylist)
                    ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    if let Some(error) = error {
        body = body.push(text(error).size(14).color(style::ERROR));
    }
    if let Some(page) = listing {
        if page.items.is_empty() {
            body = body.push(empty("Плейлистов пока нет"));
        } else {
            body = body.push(playlist_rows(app, &page.items));
        }
        if !youtube && let Some(offset) = page.next_offset {
            body = body.push(more_button(busy, Catalogue::Playlists(offset)));
        }
    } else if busy {
        body = body.push(loading_box("Загружаем плейлисты…"));
    }
    body.into()
}

fn more_button<'a>(busy: bool, action: Catalogue) -> iced::widget::Button<'a, Message> {
    button(if busy {
        "Загрузка…"
    } else {
        "Загрузить ещё"
    })
    .padding([9, 18])
    .style(style::secondary_pill)
    .on_press_maybe((!busy).then_some(Message::Catalogue(action)))
}

fn playlist_rows<'a>(app: &App, items: &'a [VkPlaylist]) -> Element<'a, Message> {
    let selecting = app
        .remote_playlist_track
        .as_ref()
        .filter(|track| track.is_youtube() == app.playlists_source.is_youtube());
    let rows = items
        .iter()
        .filter(|playlist| {
            selecting.is_none_or(|track| app.can_add_to_remote_playlist(playlist, track))
        })
        .map(|playlist| {
            let add = selecting.map(|_| {
                button("Добавить")
                    .padding([8, 16])
                    .style(style::secondary_pill)
                    .on_press_maybe(
                        (!app.remote_playlist_busy)
                            .then(|| Message::AddRemotePlaylist(playlist.clone())),
                    )
            });
            row![playlist_card(app, playlist), add]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
        })
        .collect::<Vec<_>>();
    if selecting.is_some() && rows.is_empty() {
        return empty("Здесь появятся твои плейлисты. Можно создать новый.");
    }
    track_list(app.page, column(rows).spacing(6))
}

fn playlist_card<'a>(app: &App, playlist: &'a VkPlaylist) -> Element<'a, Message> {
    let summary = playlist_label(playlist);
    button(
        row![
            artwork(app, playlist.artwork.as_deref(), 46.),
            column![
                text(&playlist.title)
                    .size(15)
                    .color(style::PAPER)
                    .wrapping(text::Wrapping::None),
                text(summary)
                    .size(12)
                    .color(style::MUTED)
                    .wrapping(text::Wrapping::None),
            ]
            .width(Fill)
            .clip(true)
            .spacing(4),
            icons::draw_sized(Icon::ChevronRight, style::DIM, 16.),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .style(style::card_button)
    .height(62.)
    .padding([8, 12])
    .width(Fill)
    .on_press(Message::Catalogue(Catalogue::Open(Target::Playlist(
        playlist.clone(),
    ))))
    .into()
}

fn playlist_grid_card<'a>(app: &App, playlist: &'a VkPlaylist) -> Element<'a, Message> {
    const CARD_WIDTH: f32 = 184.;
    const COVER_SIZE: f32 = 160.;
    let summary = playlist_label(playlist);
    button(
        column![
            artwork(app, playlist.artwork.as_deref(), COVER_SIZE),
            column![
                text(&playlist.title)
                    .size(14)
                    .color(style::PAPER)
                    .wrapping(text::Wrapping::None),
                text(summary)
                    .size(12)
                    .color(style::MUTED)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(3)
            .width(COVER_SIZE)
            .clip(true),
        ]
        .spacing(10),
    )
    .width(CARD_WIDTH)
    .padding(12)
    .style(style::card_button)
    .on_press(Message::Catalogue(Catalogue::Open(Target::Playlist(
        playlist.clone(),
    ))))
    .into()
}

fn artist_card<'a>(app: &App, artist: &'a VkArtist) -> Element<'a, Message> {
    const CARD_WIDTH: f32 = 184.;
    const AVATAR_SIZE: f32 = 96.;
    button(
        column![
            avatar(app, artist.artwork.as_deref(), AVATAR_SIZE),
            column![
                container(
                    text(&artist.name)
                        .size(15)
                        .color(style::PAPER)
                        .wrapping(text::Wrapping::None),
                )
                .center_x(Fill)
                .clip(true),
                text("Исполнитель").size(12).color(style::MUTED),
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
    .width(CARD_WIDTH)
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
        labels.push(format!("Треков: {count}"));
    }
    labels.join(" · ")
}

fn vk_detail(app: &App) -> Element<'_, Message> {
    if !app.source.has_vk_library()
        && !app
            .catalogue
            .detail()
            .is_some_and(|detail| detail.target.is_youtube())
    {
        return vk_catalogue_login(app);
    }
    let mut body = column![
        button(
            row![
                icons::draw_sized(Icon::Back, style::PAPER, 16.),
                text("Назад").size(14).color(style::PAPER),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .style(style::secondary_pill)
        .on_press(Message::Catalogue(Catalogue::Back)),
    ]
    .spacing(14)
    .height(Fill);

    let Some(detail) = app.catalogue.detail() else {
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

    let mut meta = column![heading(label), text(subtitle).size(14).color(style::MUTED)]
        .spacing(6)
        .width(Fill)
        .clip(true);
    if let Target::Playlist(playlist) = &detail.target
        && let Some(description) = &playlist.description
    {
        meta = meta.push(
            container(text(description).size(13).color(style::DIM))
                .max_height(36)
                .clip(true),
        );
    }

    body = body.push(
        container(
            row![header_art, meta]
                .spacing(18)
                .align_y(Alignment::Center),
        )
        .padding(16)
        .width(Fill)
        .style(style::panel),
    );
    body.push(detail_tracks(app, detail)).into()
}

fn artist_overview<'a>(
    app: &App,
    detail: &'a Detail,
    reference: &'a VkArtist,
) -> Element<'a, Message> {
    let artist = detail
        .profile
        .as_ref()
        .map_or(reference, |profile| &profile.artist);
    let url = artist_cover_url(app);
    let cover = url.and_then(|url| app.artwork.cover(url));
    let thumb = url.and_then(|url| app.artwork.get(url));

    let mut body = column![artist_hero(app, detail, artist, cover, thumb)].spacing(20);

    if let Some(error) = &detail.error {
        body = body.push(
            column![
                text(error).size(14).color(style::ERROR),
                button("Повторить")
                    .padding([8, 16])
                    .style(style::secondary_pill)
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
        let mut tracks_head = row![text(title).size(20).color(style::PAPER).width(Fill)]
            .spacing(8)
            .align_y(Alignment::Center);
        if detail.has_more_popular() {
            tracks_head = tracks_head.push(
                button(if detail.popular_expanded {
                    "Свернуть"
                } else {
                    "Ещё"
                })
                .padding([6, 14])
                .style(style::secondary_pill)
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
            body = body.push(
                column![
                    text("Плейлисты и релизы").size(20).color(style::PAPER),
                    cards
                ]
                .spacing(10),
            );
        }
        if let Some(bio) = &profile.bio {
            body = body.push(
                container(
                    column![
                        text("Об исполнителе").size(19).color(style::PAPER),
                        text(bio).size(14).line_height(1.5).color(style::MUTED),
                    ]
                    .spacing(8),
                )
                .padding(18)
                .width(Fill)
                .style(style::panel),
            );
        }
    } else {
        body = body.push(loading_box("Загружаем страницу исполнителя…"));
    }

    scrollable(body.padding(iced::Padding {
        left: 2.,
        right: 12.,
        ..Default::default()
    }))
    .style(style::scroll_style)
    .on_scroll(|viewport| Message::Catalogue(Catalogue::ArtistScroll(viewport.absolute_offset().y)))
    .id(track_list_id(app.page))
    .height(Fill)
    .into()
}

fn artist_hero<'a>(
    app: &App,
    detail: &'a Detail,
    artist: &'a VkArtist,
    cover: Option<iced::widget::image::Handle>,
    thumb: Option<iced::widget::image::Handle>,
) -> Element<'a, Message> {
    use iced::widget::image::Handle;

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
            button(
                row![
                    icons::draw_sized(Icon::Play, style::PAPER, 16.),
                    text("Слушать").size(14).color(style::PAPER),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            )
            .padding([9, 20])
            .style(style::primary_pill)
            .on_press(Message::PlayList(app.page, None)),
        );
    }
    if artist.id.is_some() {
        actions = actions.push(
            button("Все треки")
                .padding([9, 18])
                .style(style::secondary_pill)
                .on_press(Message::Catalogue(Catalogue::Open(Target::ArtistTracks(
                    artist.clone(),
                )))),
        );
    }

    let badge = container(text("ИСПОЛНИТЕЛЬ").size(10).color(style::ACCENT_BRIGHT))
        .padding([4, 10])
        .style(|_| style::pill_badge(style::ACCENT_TINT, style::ACCENT_RING));

    let wide_cover = cover.as_ref().and_then(|handle| match handle {
        Handle::Rgba { width, height, .. } if *width as f32 / (*height).max(1) as f32 > 1.85 => {
            Some((handle.clone(), *width, *height))
        }
        _ => None,
    });

    if let Some((handle, width, height)) = wide_cover {
        // Wide VK artist headers render completely unobstructed without any overlay or text scrim.
        let aspect = (width as f32 / height.max(1) as f32).max(1.);
        let avail_width = (app.window_size.width - 298.).clamp(320., 1160.);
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
        .style(|_| container::Style {
            border: Border {
                color: style::BORDER_SUBTLE,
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
                    stats.map(|s| text(s).size(13).color(style::MUTED)),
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
        .style(|_| container::Style {
            background: Some(style::PANEL_ELEVATED.into()),
            border: Border {
                color: style::BORDER_STRONG,
                width: 1.5,
                radius: 72.0.into(),
            },
            ..Default::default()
        })
        .clip(true)
        .into()
    } else {
        container(icons::draw_sized(Icon::Artist, style::MUTED, 54.))
            .center_x(144.)
            .center_y(144.)
            .style(|_| container::Style {
                background: Some(style::PANEL_ELEVATED.into()),
                border: Border {
                    color: style::BORDER_STRONG,
                    width: 1.5,
                    radius: 72.0.into(),
                },
                ..Default::default()
            })
            .into()
    };

    let identity = column![
        badge,
        heading(&artist.name),
        stats.map(|s| text(s).size(13).color(style::MUTED)),
        actions,
    ]
    .spacing(8)
    .width(Fill);

    container(
        row![avatar_widget, identity]
            .spacing(22)
            .align_y(Alignment::Center),
    )
    .padding(20)
    .width(Fill)
    .style(style::panel)
    .into()
}

pub fn artist_cover_url(app: &App) -> Option<&str> {
    let detail = (app.page == Page::Detail)
        .then(|| app.catalogue.detail())
        .flatten()?;
    let Target::Artist(reference) = &detail.target else {
        return None;
    };
    detail
        .profile
        .as_ref()
        .and_then(|profile| profile.artist.artwork.as_deref())
        .or(reference.artwork.as_deref())
}

fn artist_playlist_card<'a>(app: &App, playlist: &'a VkPlaylist) -> Element<'a, Message> {
    const COVER_SIZE: f32 = 156.;
    let caption = if playlist.is_album() {
        playlist
            .year
            .map_or_else(|| "Релиз".into(), |year| format!("Релиз · {year}"))
    } else {
        playlist.count.map_or_else(
            || "Плейлист".into(),
            |count| format!("Плейлист · Треков: {count}"),
        )
    };
    button(
        column![
            artwork(app, playlist.artwork.as_deref(), COVER_SIZE),
            column![
                text(&playlist.title)
                    .size(14)
                    .color(style::PAPER)
                    .wrapping(text::Wrapping::None),
                text(caption)
                    .size(12)
                    .color(style::MUTED)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(3)
            .width(COVER_SIZE)
            .clip(true),
        ]
        .spacing(10),
    )
    .width(COVER_SIZE + 24.)
    .padding(12)
    .style(style::card_button)
    .on_press(Message::Catalogue(Catalogue::Open(Target::Playlist(
        playlist.clone(),
    ))))
    .into()
}

fn detail_tracks<'a>(app: &App, detail: &'a Detail) -> Element<'a, Message> {
    let tracks = detail.tracks();
    let busy = detail.request.is_some();
    let mut body = column![].spacing(10).height(Fill);
    if let Some(error) = &detail.error {
        body = body.push(text(error).size(14).color(style::ERROR));
    }
    if tracks.is_empty() {
        if busy {
            body = body.push(loading_box("Загружаем треки…"));
        } else {
            body = body.push(empty(if detail.error.is_some() {
                "Не удалось открыть список"
            } else {
                "Нет доступных треков"
            }));
        }
        if detail.error.is_some() && detail.tracks.is_none() {
            body = body.push(
                button("Повторить")
                    .padding([8, 16])
                    .style(style::secondary_pill)
                    .on_press(Message::Catalogue(Catalogue::LoadDetail)),
            );
        }
    } else {
        body = body.push(if detail.pending_play.is_some() {
            row![
                animate::pulse_dots(style::ACCENT),
                text("Загружаем очередь плейлиста…")
                    .size(13)
                    .color(style::MUTED),
                button("Отменить")
                    .padding([7, 14])
                    .style(style::secondary_pill)
                    .on_press(Message::Catalogue(Catalogue::CancelPlay)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
        } else {
            row![
                button(
                    row![
                        icons::draw_sized(Icon::Play, style::PAPER, 16.),
                        text("Слушать").size(14).color(style::PAPER),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                )
                .padding([9, 20])
                .style(style::primary_pill)
                .on_press(Message::PlayList(app.page, None)),
            ]
        });
        body = body.push(track_list(
            app.page,
            column(
                tracks
                    .iter()
                    .enumerate()
                    .map(|(index, track)| track_row(app, track, index, None)),
            )
            .spacing(6),
        ));
    }
    if let Some(offset) = detail.tracks.as_ref().and_then(|page| page.next_offset) {
        body = body.push(more_button(busy, Catalogue::Tracks(offset)));
    }
    body.into()
}

pub fn catalogue_artwork(
    app: &App,
    first: usize,
    limit: usize,
) -> impl Iterator<Item = (&str, &[String])> {
    let detail = (app.page == Page::Detail)
        .then(|| app.catalogue.detail())
        .flatten();
    let (cover, releases, popular) = match detail.map(|detail| &detail.target) {
        Some(Target::Playlist(playlist)) => (playlist.artwork.as_deref(), &[][..], &[][..]),
        Some(Target::ArtistTracks(artist)) => (artist.artwork.as_deref(), &[][..], &[][..]),
        Some(Target::Artist(_)) => {
            let profile = detail.and_then(|detail| detail.profile.as_ref());
            let releases = profile.map_or(&[][..], |page| page.releases.as_slice());
            let popular = detail.map_or(&[][..], Detail::popular_tracks);
            (None, releases, popular)
        }
        None => (None, &[][..], &[][..]),
    };
    let listing = if app.playlists_source.is_youtube() {
        app.accounts.playlists.listing.as_ref()
    } else {
        app.catalogue.playlists.as_ref()
    };
    let playlists = (app.page == Page::Playlists)
        .then_some(listing)
        .flatten()
        .into_iter()
        .flat_map(|page| &page.items)
        .skip(first)
        .take(limit);
    let search = (app.page == Page::Search).then_some(&app.results);
    let search_artwork = search.into_iter().flat_map(|results| {
        results
            .artists
            .visible(CARD_PREVIEW)
            .iter()
            .filter_map(|item| item.artwork.as_deref().map(|url| (url, &[][..])))
            .chain(
                results
                    .playlists
                    .visible(CARD_PREVIEW)
                    .iter()
                    .filter_map(|item| item.artwork.as_deref().map(|url| (url, &[][..]))),
            )
            .chain(
                results
                    .tracks
                    .visible(TRACK_PREVIEW)
                    .iter()
                    .filter_map(Track::thumbnail),
            )
    });
    cover
        .into_iter()
        .map(|url| (url, &[][..]))
        .chain(popular.iter().filter_map(Track::thumbnail))
        .chain(
            releases
                .iter()
                .chain(playlists)
                .filter_map(|item| item.artwork.as_deref().map(|url| (url, &[][..]))),
        )
        .chain(search_artwork)
}

fn library(app: &App, playlist: Option<i64>) -> Element<'_, Message> {
    let name = if playlist == Some(FAVORITES) {
        "Локальное избранное"
    } else {
        playlist
            .and_then(|id| app.playlists.iter().find(|(key, _)| *key == id))
            .map_or("Библиотека", |(_, label)| label.as_str())
    };
    let create = row![
        text_input("Новый плейлист", &app.playlist_name)
            .on_input(Message::PlaylistName)
            .on_submit(Message::CreatePlaylist)
            .style(style::input_style)
            .padding(9)
            .width(220),
        button("Создать")
            .padding([9, 16])
            .style(style::secondary_pill)
            .on_press_maybe(
                (!app.playlist_name.trim().is_empty()).then_some(Message::CreatePlaylist)
            ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut column = column![
        heading(name),
        create,
        text_input("Поиск по библиотеке", &app.library_query)
            .on_input(Message::LibraryQuery)
            .style(style::input_style)
            .padding(10),
    ]
    .spacing(14)
    .height(Fill);

    if let Some(id) = playlist.filter(|id| *id != FAVORITES) {
        column = column.push(
            button("Добавить текущий трек")
                .padding([8, 16])
                .style(style::secondary_pill)
                .on_press_maybe(app.track.as_ref().map(|_| Message::AddCurrent(id))),
        );
    }
    let query = app.library_query.trim();
    let rows = app
        .filtered_entries()
        .enumerate()
        .map(|(index, entry)| {
            track_row(app, &entry.track, index, playlist.map(|id| (id, entry.id)))
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        column
            .push(empty(if query.is_empty() {
                "Здесь будут сохранённые треки"
            } else {
                "Треки не найдены"
            }))
            .into()
    } else {
        column
            .push(
                button(
                    row![
                        icons::draw_sized(Icon::Play, style::PAPER, 16.),
                        text("Слушать").size(14).color(style::PAPER),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                )
                .padding([8, 18])
                .style(style::primary_pill)
                .on_press(Message::PlayList(app.page, None)),
            )
            .push(track_list(app.page, iced::widget::column(rows).spacing(6)))
            .into()
    }
}

fn queue(app: &App) -> Element<'_, Message> {
    column![heading("Очередь"), queue_tracks(app)]
        .spacing(16)
        .height(Fill)
        .into()
}

fn queue_tracks(app: &App) -> Element<'_, Message> {
    let rows = app
        .queue
        .tracks()
        .enumerate()
        .map(|(index, track)| track_row(app, track, index, None));
    if app.queue.len() == 0 {
        if app.mix.request.is_some() {
            loading_box("Загружаем VK Микс…")
        } else {
            empty("Добавь трек в очередь кнопкой «+»")
        }
    } else if app.player_screen == PlayerScreen::Queue {
        scrollable(column(rows).spacing(6))
            .style(style::scroll_style)
            .on_scroll(|viewport| {
                Message::PlayerQueueScroll(viewport.absolute_offset().y, viewport.bounds().height)
            })
            .height(Fill)
            .into()
    } else {
        track_list(app.page, column(rows).spacing(6))
    }
}

pub fn track_list_id(page: Page) -> iced::widget::Id {
    format!("tracks-{page:?}").into()
}

fn track_list<'a>(page: Page, rows: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
    scrollable(rows.padding(iced::Padding {
        right: 8.,
        ..Default::default()
    }))
    .style(style::scroll_style)
    .id(track_list_id(page))
    .on_scroll(move |viewport| {
        Message::TrackScroll(page, viewport.absolute_offset().y, viewport.bounds().height)
    })
    .height(Fill)
    .into()
}

fn track_row<'a>(
    app: &App,
    track: &'a Track,
    index: usize,
    saved: Option<(i64, i64)>,
) -> Element<'a, Message> {
    let queued = app.player_screen == PlayerScreen::Queue || app.page == Page::Queue;
    let on_play = if queued {
        Message::PlayQueued(index)
    } else {
        Message::PlayList(app.page, Some(index))
    };
    let is_current = app
        .player_track()
        .is_some_and(|current| current.same(track));
    let is_playing = is_current && app.audio.as_ref().is_some_and(|audio| !audio.paused());

    let length = timestamp(track.seconds.into());
    let title_color = if is_current {
        style::ACCENT_BRIGHT
    } else {
        style::PAPER
    };
    let title = text(track.title())
        .size(15)
        .color(title_color)
        .wrapping(text::Wrapping::None);
    let title: Element<'a, Message> = if let Some(album) = track.album.as_deref()
        && app.source.has_vk_library()
        && !app.catalogue.detail().is_some_and(
            |detail| matches!(&detail.target, Target::Playlist(current) if current.same(album)),
        ) {
        iced::widget::tooltip(
            button(title)
                .padding(0)
                .style(move |theme, status| {
                    let mut style = button::text(theme, status);
                    style.text_color = if status == button::Status::Hovered {
                        style::ACCENT
                    } else {
                        title_color
                    };
                    style
                })
                .on_press(Message::Catalogue(Catalogue::Open(Target::Playlist(
                    album.clone(),
                )))),
            container(text("Открыть релиз").size(12).color(style::PAPER))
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
            style::MUTED,
            "Убрать из очереди",
            Some(Message::RemoveQueued(index)),
        ));
    } else {
        actions = actions.push(small_icon(
            Icon::Plus,
            style::MUTED,
            "Добавить в очередь",
            Some(Message::Enqueue(track.clone())),
        ));
    }
    if let Some((playlist, entry)) = saved {
        actions = actions.push(small_icon(
            Icon::Close,
            style::MUTED,
            if playlist == FAVORITES {
                "Убрать из локального избранного"
            } else {
                "Убрать из плейлиста"
            },
            Some(Message::RemoveFrom(playlist, entry)),
        ));
    }

    let play_slot: Element<'a, Message> = if is_playing {
        iced::widget::tooltip(
            button(
                container(animate::equalizer(
                    app.player_position(),
                    style::ACCENT_BRIGHT,
                    16.,
                    13.,
                ))
                .center_x(32)
                .center_y(32),
            )
            .padding(0)
            .style(style::ghost_button(true))
            .on_press(on_play),
            container(text("Воспроизвести заново").size(12).color(style::PAPER))
                .padding([5, 9])
                .style(style::tooltip_box),
            iced::widget::tooltip::Position::Top,
        )
        .into()
    } else {
        small_icon(
            Icon::Play,
            if is_current {
                style::ACCENT_BRIGHT
            } else {
                style::PAPER
            },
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
                .color(if is_current { style::PAPER } else { style::DIM })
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

fn cover<'a>(app: &App, track: Option<&Track>, size: f32) -> Element<'a, Message> {
    artwork(app, track.and_then(|track| track.artwork.as_deref()), size)
}

fn artwork<'a>(app: &App, url: Option<&str>, size: f32) -> Element<'a, Message> {
    let radius = (size * 0.14).clamp(6., 14.);
    if let Some(handle) = url.and_then(|url| app.artwork.get(url)) {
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
    container(icons::draw_sized(
        Icon::Music,
        style::DIM,
        (size * 0.42).clamp(14., 42.),
    ))
    .center_x(size)
    .center_y(size)
    .style(move |_| container::Style {
        background: Some(style::PANEL_ELEVATED.into()),
        border: Border {
            color: style::BORDER_SUBTLE,
            width: 1.,
            radius: radius.into(),
        },
        ..Default::default()
    })
    .into()
}

fn avatar<'a>(app: &App, url: Option<&str>, size: f32) -> Element<'a, Message> {
    let radius = size * 0.5;
    if let Some(handle) = url.and_then(|url| app.artwork.get(url)) {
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
        .style(move |_| container::Style {
            background: Some(style::PANEL_ELEVATED.into()),
            border: Border {
                color: style::BORDER_STRONG,
                width: 1.,
                radius: radius.into(),
            },
            ..Default::default()
        })
        .clip(true)
        .into();
    }
    container(icons::draw_sized(
        Icon::Artist,
        style::MUTED,
        (size * 0.44).clamp(16., 44.),
    ))
    .center_x(size)
    .center_y(size)
    .style(move |_| container::Style {
        background: Some(style::PANEL_ELEVATED.into()),
        border: Border {
            color: style::BORDER_STRONG,
            width: 1.,
            radius: radius.into(),
        },
        ..Default::default()
    })
    .into()
}

pub(super) fn track_byline<'a>(app: &App, track: &Track) -> Element<'a, Message> {
    track_byline_sized(app, track, 12., false)
}

pub(super) fn track_byline_sized<'a>(
    app: &App,
    track: &Track,
    font_size: f32,
    wrap: bool,
) -> Element<'a, Message> {
    let credits = track.artist_links();
    let byline = move |value: String| {
        let label = text(value).size(font_size).color(style::MUTED);
        if wrap {
            label
        } else {
            label.wrapping(text::Wrapping::None)
        }
    };
    if track.is_youtube() || !app.source.has_vk_library() || credits.is_empty() {
        let mut label = track.byline();
        if track.is_youtube() {
            if !label.is_empty() {
                label.push_str(" · ");
            }
            label.push_str("YouTube Music");
        }
        return byline(label).into();
    }
    let mut content = row![].align_y(Alignment::Center).spacing(5);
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
                    let mut button_style = button::text(theme, status);
                    button_style.text_color = if status == button::Status::Hovered {
                        style::PAPER
                    } else {
                        style::MUTED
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
    if wrap {
        content.wrap().vertical_spacing(4).into()
    } else {
        content.into()
    }
}

fn heading(label: &str) -> iced::widget::Text<'_> {
    text(label).size(31).color(style::PAPER)
}

fn empty(label: &str) -> Element<'_, Message> {
    container(text(label).size(15).color(style::MUTED))
        .padding([22, 18])
        .width(Fill)
        .style(style::panel)
        .into()
}

fn loading_box(label: &str) -> Element<'_, Message> {
    container(
        row![
            animate::pulse_dots(style::ACCENT),
            text(label).size(14).color(style::MUTED),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([20, 18])
    .width(Fill)
    .style(style::panel)
    .into()
}

fn track_actions(app: &App, track: &Track) -> Element<'static, Message> {
    let playlist = (!app.source.is_demo()).then(|| {
        small_icon(
            Icon::Playlists,
            style::MUTED,
            "Добавить в плейлист",
            (!app.remote_playlist_busy).then(|| Message::ChooseRemotePlaylist(track.clone())),
        )
    });
    row![favorite_button(app, track), playlist]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
}

fn favorite_button(app: &App, track: &Track) -> Element<'static, Message> {
    let liked = app.is_favorite(track);
    let (hint, action) = if track.is_youtube() {
        if app.accounts.youtube.is_none() {
            (
                "Подключить YouTube Music для лайков",
                Some(Message::Accounts(Account::Open)),
            )
        } else if app.accounts.youtube_like_requests.contains(&track.id) {
            ("Проверяем лайк YouTube Music…", None)
        } else {
            let hint = match app.accounts.youtube_likes.get(&track.id).copied().flatten() {
                Some(true) => "Снять лайк в YouTube Music",
                Some(false) => "Поставить лайк в YouTube Music",
                None => "Переключить лайк в YouTube Music",
            };
            (hint, Some(Message::Favorite(track.clone())))
        }
    } else if app.source.is_demo() {
        ("Сохранение доступно после входа в ВК", None)
    } else if !app.source.has_vk_library() {
        (
            "Войди по QR для сохранения треков в ВК",
            Some(Message::Accounts(Account::Open)),
        )
    } else if app.vk_favorites.request.is_some() {
        ("Меняем сохранённые треки ВК…", None)
    } else {
        (
            if liked {
                "Убрать из сохранённых в ВК"
            } else {
                "Сохранить в ВК"
            },
            Some(Message::Favorite(track.clone())),
        )
    };
    small_icon(
        if liked {
            Icon::HeartFilled
        } else {
            Icon::Heart
        },
        if liked {
            style::ACCENT_BRIGHT
        } else {
            style::MUTED
        },
        hint,
        action,
    )
}

fn small_icon(
    icon: Icon,
    color: Color,
    hint: &'static str,
    message: Option<Message>,
) -> Element<'static, Message> {
    let icon_color = if message.is_none() { style::DIM } else { color };
    iced::widget::tooltip(
        button(
            container(icons::draw_sized(icon, icon_color, 15.))
                .center_x(30)
                .center_y(30),
        )
        .padding(0)
        .style(style::ghost_button(false))
        .on_press_maybe(message),
        container(text(hint).size(12).color(style::PAPER))
            .padding([5, 9])
            .style(style::tooltip_box),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

fn timestamp(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
async fn test_renderer() -> iced::Renderer {
    use iced::advanced::renderer::Headless;

    iced::Renderer::new(SANS, 16.0.into(), Some("tiny-skia"))
        .await
        .expect("software renderer for widget tests")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artwork::ArtworkKind;
    use crate::source::{ArtistPage, demo_playlist, demo_tracks};
    use iced::advanced::layout::Limits;
    use iced::advanced::widget::Tree;
    use iced::widget::image::Handle;
    use iced::{Renderer, Size};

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
        assert!(app.catalogue.view_key() > 0);
        let profile = ArtistPage {
            artist: artist.clone(),
            bio: Some("Bio".into()),
            releases: vec![demo_playlist("1", "Release", true)],
            tracks: demo_tracks(),
        };
        let _loaded = app.catalogue_action(Catalogue::ArtistLoaded(
            app.catalogue.request_generation(),
            Ok(profile.clone()),
        ));
        assert!(app.catalogue.detail().unwrap().profile.is_some());

        // No artwork loaded yet -> circular fallback card
        let size_placeholder = layout_element(&renderer, super::app(&app), 1100., 730.);
        assert_eq!(size_placeholder, Size::new(1100., 730.));

        // Square artist avatar -> circular avatar hero card
        let square = Handle::from_rgba(120, 120, vec![200; 120 * 120 * 4]);
        app.artwork
            .complete(ArtworkKind::Cover, url.into(), Some(square));
        let size_square = layout_element(&renderer, super::app(&app), 870., 460.);
        assert_eq!(size_square, Size::new(870., 460.));

        // Wide artist banner (1500x400 aspect 3.75) -> full unobstructed banner layout
        let wide = Handle::from_rgba(375, 100, vec![220; 375 * 100 * 4]);
        app.artwork
            .complete(ArtworkKind::Cover, url.into(), Some(wide));
        let detail = app.catalogue.detail().unwrap();
        let mut wide_app = App::new(true);
        wide_app.artwork.complete(
            ArtworkKind::Cover,
            url.into(),
            Some(Handle::from_rgba(375, 100, vec![220; 375 * 100 * 4])),
        );
        let hero_size = layout_element(
            &renderer,
            artist_hero(
                &wide_app,
                detail,
                &profile.artist,
                wide_app.artwork.cover(url),
                None,
            ),
            800.,
            600.,
        );
        assert!(hero_size.height > 200.);
        let _page_size = layout_element(&renderer, super::app(&app), 2540., 1380.);
    }

    #[tokio::test]
    async fn all_pages_and_player_screens_layout_at_min_and_default_sizes() {
        let renderer = test_renderer().await;
        let mut app = App::new(true);
        let tracks = demo_tracks();
        app.track = Some(tracks[0].clone());
        app.queue.start(tracks.clone(), 0, None);
        app.track.as_mut().unwrap().album = Some(Box::new(demo_playlist("1", "Album", true)));
        app.results.tracks.items = tracks.clone();
        app.results.artists.items = tracks[0].artist_links();
        app.results.playlists.items = vec![demo_playlist("1", "Album", true)];
        app.searched = true;

        for page in [
            Page::Home,
            Page::Search,
            Page::Music,
            Page::Playlists,
            Page::Library(None),
            Page::Library(Some(FAVORITES)),
            Page::Queue,
        ] {
            app.page = page;
            for (w, h) in [(870., 460.), (1100., 730.)] {
                assert_eq!(
                    layout_element(&renderer, super::app(&app), w, h),
                    Size::new(w, h)
                );
            }
        }

        for screen in [
            PlayerScreen::Track,
            PlayerScreen::Queue,
            PlayerScreen::Lyrics { from_track: true },
        ] {
            app.player_screen = screen;
            for (w, h) in [(870., 460.), (1100., 730.)] {
                assert_eq!(
                    layout_element(&renderer, player::expanded(&app), w, h),
                    Size::new(w, h)
                );
            }
        }

        assert_eq!(
            layout_element(&renderer, settings(&app), 575., 620.),
            Size::new(575., 620.)
        );
    }
}

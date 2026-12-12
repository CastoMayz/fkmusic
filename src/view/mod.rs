mod icons;
mod motion;
mod pages;
mod player;
mod style;
#[cfg(test)]
mod tests;
mod timed_lyrics;
mod widgets;

use iced::widget::{button, column, container, image, row, scrollable, space, stack, text};
use iced::{Alignment, Border, Element, Fill, Theme};

use crate::{
    app::{
        App, Message,
        catalogue::Detail,
        settings::Action as SettingsAction,
        transition::{OutgoingPage, PlayerScene as Scene},
    },
    desktop,
    model::Page,
};

use icons::Icon;
use motion::{animate, cover as cover_motion, page as page_transition, player as player_transition, title as title_motion};

pub use style::{FONT_FILES, SANS};

pub fn window(app: &App, id: iced::window::Id) -> Element<'_, Message> {
    if app.is_settings_window(id) {
        pages::settings::view(app)
    } else {
        app_view(app)
    }
}

pub fn theme(app: &App) -> Theme {
    let (base, accent) = app.appearance();
    style::theme(base, accent)
}

pub(super) fn app_view(app: &App) -> Element<'_, Message> {
    let now = std::time::Instant::now();
    let screen = app.player_screen();
    let transition = app.active_player_transition(now);
    let covers: [_; 4] = std::array::from_fn(|_| cover_motion::Slot::default());
    let progress = player_transition::FrameProgress::default();
    let title = title_motion::Motion::new(progress.clone());
    let mut scenes = [None, None, None, None];
    for screen in [Some(screen), transition.map(|transition| transition.outgoing())]
        .into_iter()
        .flatten()
    {
        let scene = Scene::from(screen);
        let cover = &covers[scene as usize];
        scenes[scene as usize] = Some(if scene == Scene::Library {
            browser(app, cover)
        } else {
            player::expanded(app, screen, cover, &title)
        });
    }
    let backdrop = scenes[1..]
        .iter()
        .any(Option::is_some)
        .then(|| player::backdrop(app));
    let track_title = app.playback_view().track.map(|track| track.title());
    stack![
        player_transition::surfaces(scenes, backdrop, screen, transition, progress.clone()),
        cover_motion::layer(app, covers, progress),
        track_title.map(|label| title.layer(label)),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn page_body(app: &App, page: Page) -> Element<'_, Message> {
    match page {
        Page::Home => pages::home::view(app),
        Page::Search => pages::search::view(app),
        Page::Music => pages::catalogue::vk_library(app),
        Page::Playlists => pages::catalogue::vk_playlists(app),
        Page::Detail => pages::catalogue::vk_detail(app),
        Page::Library(playlist) => pages::library::view(app, playlist),
    }
}

fn page_surface<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    container(content)
        .padding(iced::Padding {
            top: 24.,
            right: 6.,
            bottom: 0.,
            left: 28.,
        })
        .width(Fill)
        .height(Fill)
        .into()
}

fn outgoing_page<'a>(
    app: &'a App,
    outgoing: &'a OutgoingPage<Detail>,
) -> Option<Element<'a, Message>> {
    match outgoing {
        OutgoingPage::Page(page) => Some(page_surface(page_body(app, *page))),
        OutgoingPage::PreviousDetail => app
            .previous_detail_view()
            .map(|detail| page_surface(pages::catalogue::vk_detail_view(app, Some(detail)))),
        OutgoingPage::Detail(detail) => {
            Some(page_surface(pages::catalogue::vk_detail_view(app, Some(detail))))
        }
    }
}

fn browser<'a>(app: &'a App, cover: &cover_motion::Slot) -> Element<'a, Message> {
    let current = page_surface(page_body(app, app.page()));
    let active_transition =
        app.map_page_transition(std::time::Instant::now(), |outgoing| outgoing_page(app, outgoing));
    let (frame, outgoing) = match active_transition {
        Some((frame, outgoing)) => (Some(frame), outgoing),
        None => (None, None),
    };
    let stage = page_transition::surfaces(current, outgoing, frame);
    let bottom = player::compact(app, cover);
    let shell = column![
        row![sidebar(app), stage].height(Fill),
        container(bottom)
            .padding([10, 24])
            .width(Fill)
            .style(style::bottom_bar),
    ];
    container(shell)
        .width(Fill)
        .height(Fill)
        .style(style::bg_surface)
        .into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let active = app.active_nav_page();
    let active_index = match active {
        Page::Home => Some(0),
        Page::Search => Some(1),
        Page::Music => Some(2),
        Page::Playlists => Some(3),
        _ => None,
    };
    let nav = animate::sidebar_nav(
        active_index,
        vec![
            nav_button("Главная", Icon::Home, Page::Home, active, c),
            nav_button("Поиск", Icon::Search, Page::Search, active, c),
            nav_button("Моя музыка", Icon::Music, Page::Music, active, c),
            nav_button("Плейлисты", Icon::Playlists, Page::Playlists, active, c),
        ],
    );

    let services = app.service_status();
    let vk_dot = services.vk_online.then_some("ВК");
    let yt_dot = services.youtube_connected.then_some("YT");
    let sc_dot = services.soundcloud_connected.then_some("SC");
    let status_pills = (vk_dot.is_some() || yt_dot.is_some() || sc_dot.is_some()).then(|| {
        let mut dots = row![].spacing(6).align_y(Alignment::Center);
        for label in [vk_dot, yt_dot, sc_dot].into_iter().flatten() {
            dots = dots.push(
                container(
                    row![
                        container(space().width(6).height(6)).style(|theme| {
                            let c = style::of(theme);
                            container::Style::default()
                                .background(c.connected)
                                .border(Border::default().rounded(3))
                        }),
                        text(label).size(11).color(c.muted),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .padding([3, 8])
                .style(|theme| {
                    let c = style::of(theme);
                    style::pill_badge(c.panel, c.border_subtle)
                }),
            );
        }
        dots
    });

    let settings = button(
        row![
            icons::draw_sized(Icon::Settings, c.muted, 17.),
            text("Настройки").size(14).color(c.paper),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .style(style::secondary_button)
    .padding([10, 14])
    .on_press(Message::Settings(SettingsAction::Open(None)))
    .width(Fill);

    container(
        column![
            row![
                image(desktop::logo_handle(app.resolved_icon()))
                    .width(36)
                    .height(36),
                text("fkmusic")
                    .size(24)
                    .font(style::DISPLAY)
                    .color(c.paper),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            scrollable(nav)
                .direction(style::vertical_scrollbar())
                .style(style::scroll_style)
                .height(Fill),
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

fn nav_button(
    label: &str,
    icon: Icon,
    page: Page,
    active_page: Page,
    c: style::Palette,
) -> Element<'_, Message> {
    let active = page == active_page;
    let icon_color = if active { c.accent_bright } else { c.muted };
    button(
        row![
            space().width(3).height(16),
            icons::draw_sized(icon, icon_color, 17.),
            container(
                text(label)
                    .size(14)
                    .font(style::STRONG)
                    .wrapping(text::Wrapping::None),
            )
            .width(Fill)
            .clip(true),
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

#[cfg(test)]
pub(in crate::view) async fn test_renderer() -> iced::Renderer {
    use iced::advanced::{graphics::text::font_system, renderer::Headless};
    use std::sync::Once;

    static LOAD_FONTS: Once = Once::new();
    LOAD_FONTS.call_once(|| {
        let mut fonts = font_system().write().expect("font system for widget tests");
        for bytes in FONT_FILES {
            fonts.load_font(bytes.into());
        }
    });

    iced::Renderer::new(SANS, 16.0.into(), Some("tiny-skia"))
        .await
        .expect("software renderer for widget tests")
}

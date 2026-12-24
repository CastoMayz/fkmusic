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
        transition::{OutgoingPage, PlayerScene as Scene, sidebar_width},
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
    let backdrop = (app.ambient_enabled() && scenes[1..].iter().any(Option::is_some))
        .then(|| player::ambient_backdrop(app));
    let track_title = app.playback_view().track.map(|track| track.title());
    stack![
        player_transition::surfaces(scenes, backdrop, screen, transition, progress.clone()),
        cover_motion::layer(app, covers, progress),
        track_title.map(|label| title.layer(label)),
        notice(app, screen == crate::model::PlayerScreen::Library),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn notice(app: &App, compact: bool) -> Option<Element<'_, Message>> {
    let notice = app.notice()?;
    let c = style::colors(app);
    let dot = container(space().width(7).height(7)).style(move |_| {
        container::Style::default()
            .background(if notice.error { c.error } else { c.accent_bright })
            .border(Border::default().rounded(4))
    });
    let card = container(
        row![
            dot,
            container(text(&notice.text).size(13).color(c.paper)).max_width(380),
            widgets::small_icon(Icon::Close, c.muted, "Закрыть", Some(Message::DismissNotice)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(iced::Padding { left: 16., ..iced::Padding::new(6.) })
    .style(style::player_dock);
    Some(
        container(iced::widget::opaque(card))
            .center_x(Fill)
            .align_bottom(Fill)
            .padding(iced::Padding::default().bottom(if compact { 94. } else { 136. }))
            .into(),
    )
}

fn page_body(app: &App, page: Page) -> Element<'_, Message> {
    match page {
        Page::Home => pages::home::view(app),
        Page::Search => pages::search::view(app),
        Page::Music => pages::catalogue::vk_library(app),
        Page::Playlists => pages::catalogue::vk_playlists(app),
        Page::Detail => pages::catalogue::vk_detail(app),
        Page::Library(playlist) => pages::library::view(app, playlist, app.library_view()),
    }
}

fn page_surface<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    container(content)
        .padding(iced::Padding {
            top: style::PAGE_INSET,
            right: style::STAGE_RIGHT_PAD,
            bottom: 0.,
            left: style::PAGE_INSET,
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
        OutgoingPage::LocalPlaylist(playlist) => {
            let (id, library) = playlist.view();
            Some(page_surface(pages::library::view(app, Some(id), library)))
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
    let stage_card = container(page_transition::surfaces(current, outgoing, frame))
        .width(Fill)
        .height(Fill)
        .clip(true)
        .style(style::stage_surface);
    let stage = container(stage_card)
        .padding(iced::Padding {
            top: style::SHELL_GAP,
            right: style::SHELL_SIDE,
            bottom: 0.,
            left: 0.,
        })
        .width(Fill)
        .height(Fill);
    let bottom = player::compact(app, cover);
    let shell = column![
        row![sidebar(app), stage].height(Fill),
        container(bottom)
            .padding(iced::Padding {
                top: style::DOCK_GAP,
                right: style::SHELL_SIDE,
                bottom: style::SHELL_GAP,
                left: style::SHELL_SIDE,
            })
            .width(Fill),
    ];
    container(shell)
        .width(Fill)
        .height(Fill)
        .style(style::shell_surface)
        .into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let c = style::colors(app);
    let width = app.sidebar_width();
    let compact = width < 206.;
    let active = app.active_nav_page();
    let links = [
        ("Главная", Icon::Home, Page::Home),
        ("Поиск", Icon::Search, Page::Search),
        ("Моя музыка", Icon::Music, Page::Music),
        ("Плейлисты", Icon::Playlists, Page::Playlists),
    ];
    let nav = animate::sidebar_nav(
        links.iter().position(|(_, _, page)| *page == active),
        app.animations_enabled(),
        links
            .into_iter()
            .map(|(label, icon, page)| {
                let selected = page == active;
                let color = if selected { c.accent_bright } else { c.muted };
                let glyph = icons::draw_sized(icon, color, 19.);
                let content = sidebar_item(glyph.into(), label, compact);
                let item = button(content)
                    .padding(0)
                    .width(Fill)
                    .style(style::nav_button(selected))
                    .on_press(Message::Page(page));
                sidebar_hint(item.into(), label, compact)
            })
            .collect(),
    );

    let collapsed = app.sidebar_collapsed();
    let toggle = sidebar_hint(
        button(container(icons::draw_sized(Icon::Panel(collapsed), c.muted, 20.)).center(36))
            .style(style::ghost_button(false))
            .padding(0)
            .on_press(Message::Settings(SettingsAction::ToggleSidebar))
            .into(),
        if collapsed {
            "Развернуть панель"
        } else {
            "Свернуть панель"
        },
        true,
    );
    let mut header = row![container(toggle).center_x(48)]
        .spacing(8)
        .align_y(Alignment::Center);
    if !compact {
        header = header
            .push(
                image(desktop::logo_handle(app.resolved_icon()))
                    .width(32)
                    .height(32),
            )
            .push(text("fkmusic").size(22).font(style::DISPLAY).color(c.paper));
    }

    let services = app.service_status();
    let services: Vec<_> = [
        (services.vk_online, "ВК", Icon::PlatformVk),
        (
            services.youtube_connected,
            "YouTube Music",
            Icon::PlatformYouTube,
        ),
        (
            services.soundcloud_connected,
            "SoundCloud",
            Icon::PlatformSoundCloud,
        ),
    ]
    .into_iter()
    .filter(|(connected, _, _)| *connected)
    .collect();
    let status = (!services.is_empty()).then(|| {
        let count = services.len();
        let layout = ServiceLayout::new(width, count, app.page_size().height < 530.);
        let mut badges = stack![space().width(Fill).height(layout.height)];
        for (index, (_, label, icon)) in services.into_iter().enumerate() {
            let fade = layout.fade;
            let color = animate::lerp_color(c.muted, c.connected, fade);
            let badge = container(
                row![
                    icons::draw_sized(icon, color, 16. - 2. * fade),
                    container(space().width(5. * (1. - fade)).height(5.)).style(move |_| {
                        container::Style::default()
                            .background(c.connected.scale_alpha(1. - fade))
                            .border(Border::default().rounded(3))
                    }),
                ]
                .spacing(4. * (1. - fade))
                .align_y(Alignment::Center),
            )
            .center_x(layout.badge_width)
            .center_y(26)
            .style(move |_| {
                style::pill_badge(
                    c.panel.scale_alpha(1. - fade),
                    c.border_subtle.scale_alpha(1. - fade),
                )
            });
            let hint = sidebar_hint(badge.into(), label, true);
            badges = badges.push(container(hint).padding(layout.offset(index)));
        }
        badges
    });
    let gear = icons::gear(c.muted, app.animations_enabled(), width - 24.);
    let settings = button(sidebar_item(gear, "Настройки", compact))
        .style(style::sidebar_footer_button)
        .padding(0)
        .on_press(Message::Settings(SettingsAction::Open(None)))
        .width(Fill);
    container(
        column![
            header,
            scrollable(nav)
                .direction(style::vertical_scrollbar())
                .style(style::scroll_style)
                .height(Fill),
            status,
            sidebar_hint(settings.into(), "Настройки", compact),
        ]
        .spacing(14),
    )
    .width(width)
    .height(Fill)
    .padding([18, 12])
    .style(style::sidebar_surface)
    .into()
}

struct ServiceLayout {
    badge_width: f32,
    height: f32,
    left: f32,
    dx: f32,
    dy: f32,
    fade: f32,
}

impl ServiceLayout {
    fn new(width: f32, count: usize, low: bool) -> Self {
        let full = sidebar_width(false);
        let t = ((full - width) / (full - sidebar_width(true))).clamp(0., 1.);
        let inner = width - 24.;
        let gaps = (count - 1) as f32;
        let fade = if low { t } else { 0. };
        let badge_width = 40. - 26. * fade;
        // Separate vertically before closing the horizontal gaps so badges never overlap.
        let (dx, dy) = if low {
            (badge_width + 6. - 4. * t, 0.)
        } else {
            let available = (inner - badge_width) / gaps.max(1.);
            (
                (46. * (1. - t.powi(3))).min(available),
                30. * (1. - (1. - t).powi(3)),
            )
        };
        Self {
            badge_width,
            height: 26. + gaps * dy,
            left: (inner - badge_width - gaps * dx) / 2.,
            dx,
            dy,
            fade,
        }
    }

    fn offset(&self, index: usize) -> iced::Padding {
        let i = index as f32;
        iced::Padding::default()
            .left(self.left + i * self.dx)
            .top(i * self.dy)
    }
}

fn sidebar_item<'a>(
    icon: Element<'a, Message>,
    label: &'static str,
    compact: bool,
) -> Element<'a, Message> {
    let mut item = row![container(icon).center_x(48)].align_y(Alignment::Center);
    if !compact {
        item = item.push(text(label).size(14).font(style::STRONG));
    }
    container(item).width(Fill).center_y(42).into()
}

fn sidebar_hint<'a>(
    item: Element<'a, Message>,
    label: &'static str,
    show: bool,
) -> Element<'a, Message> {
    if !show {
        return item;
    }
    iced::widget::tooltip(
        item,
        container(text(label).size(13))
            .padding([5, 9])
            .style(style::tooltip_box),
        iced::widget::tooltip::Position::Right,
    )
    .gap(6)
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

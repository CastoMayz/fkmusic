use crate::app::playlists::Action as Playlist;
use crate::view::widgets::Control;
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Border, Element, Fill};

use crate::{
    app::{App, LibraryView, Message},
    library::FAVORITES,
    model::{Page, PlaylistPrompt},
    view::{
        icons::{self, Icon},
        style,
        widgets::{
            empty, gutter, heading, loading_box, playlist_edit_controls, track_list, track_row,
        },
    },
};

pub(in crate::view) fn view<'a>(
    app: &'a App,
    playlist: Option<i64>,
    library: LibraryView<'a>,
) -> Element<'a, Message> {
    let c = style::colors(app);
    let playback = app.playback_view();
    let page = Page::Library(playlist);
    let name = if playlist == Some(FAVORITES) {
        "Локальное избранное"
    } else {
        playlist
            .and_then(|id| library.playlists.iter().find(|(key, _)| *key == id))
            .map_or("На устройстве", |(_, label)| label.as_str())
    };
    let create = row![
        Control::Md
            .input("Новый плейлист", library.new_playlist_name)
            .on_input(|value| Message::Playlist(Playlist::LocalName(value)))
            .on_submit(Message::Playlist(Playlist::CreateLocal))
            .width(220),
        Control::Md
            .action("Создать")
            .style(style::secondary_button)
            .on_press_maybe(
                (!library.new_playlist_name.trim().is_empty()).then_some(Message::Playlist(Playlist::CreateLocal))
            ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let back = Page::Playlists;
    let mut col = column![gutter(
        row![
            Control::Sm
                .with_icon("Назад", Icon::Back, c.paper)
                .style(style::secondary_button)
                .on_press(Message::Page(back)),
            heading(name),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )]
    .spacing(14)
    .height(Fill);
    if playlist.is_none() {
        let playlists = library.playlists.iter().map(|(id, name)| {
            let favorites = *id == FAVORITES;
            let title = if favorites {
                "Локальное избранное"
            } else {
                name.as_str()
            };
            let badge = container(icons::draw_sized(
                if favorites {
                    Icon::HeartFilled
                } else {
                    Icon::Playlists
                },
                if favorites { c.accent_bright } else { c.muted },
                18.,
            ))
            .center_x(38)
            .center_y(38)
            .style(move |theme| {
                let c = style::of(theme);
                container::Style {
                    background: Some(
                        if favorites {
                            c.accent_tint
                        } else {
                            c.panel_elevated
                        }
                        .into(),
                    ),
                    border: Border {
                        color: if favorites {
                            c.accent_ring
                        } else {
                            c.border_subtle
                        },
                        width: 1.,
                        radius: 10.0.into(),
                    },
                    ..Default::default()
                }
            });
            button(
                row![
                    badge,
                    column![
                        text(title)
                            .size(14)
                            .font(style::STRONG)
                            .color(c.paper)
                            .wrapping(text::Wrapping::None),
                        text("На устройстве")
                            .size(11)
                            .color(c.muted)
                            .wrapping(text::Wrapping::None),
                    ]
                    .spacing(2)
                    .width(Fill)
                    .clip(true),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(210)
            .padding(10)
            .style(style::card_button)
            .on_press(Message::Page(Page::Library(Some(*id))))
            .into()
        });
        col = col.push(gutter(create));
        if !library.playlists.is_empty() {
            col = col.push(gutter(
                scrollable(
                    iced::widget::row(playlists)
                        .spacing(10)
                        .padding(iced::Padding {
                            bottom: 14.,
                            ..Default::default()
                        }),
                )
                .direction(style::horizontal_scrollbar())
                .style(style::scroll_style),
            ));
        }
    }
    col = col.push(gutter(
        Control::Md
            .input("Поиск по сохранённым трекам", library.query)
            .on_input(Message::LibraryQuery),
    ));

    if let Some(id) = playlist.filter(|id| *id != FAVORITES) {
        let rename_value = match library.prompt {
            Some(PlaylistPrompt::RenameLocal { id: current, name }) if *current == id => {
                Some(name.as_str())
            }
            _ => None,
        };
        let deleting = matches!(
            library.prompt,
            Some(PlaylistPrompt::DeleteLocal { id: current }) if *current == id
        );
        col = col.push(gutter(
            row![
                Control::Md
                    .action("Добавить текущий трек")
                    .style(style::secondary_button)
                    .on_press_maybe(playback.active_track.map(|_| Message::Playlist(Playlist::AddCurrent(id)))),
                playlist_edit_controls(
                    rename_value,
                    deleting,
                    false,
                    Message::Playlist(Playlist::StartRenameLocal(id)),
                    Message::Playlist(Playlist::StartDeleteLocal(id)),
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .wrap()
            .vertical_spacing(8),
        ));
    }
    let query = library.query.trim();
    let rows = library
        .entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let remove = playlist.map(|id| {
                (
                    if id == FAVORITES {
                        "Убрать из локального избранного"
                    } else {
                        "Убрать из плейлиста"
                    },
                    Some(Message::Playlist(Playlist::RemoveFrom(id, entry.id))),
                )
            });
            track_row(app, &entry.track, index, remove)
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        col.push(gutter(empty(if query.is_empty() {
            "Здесь будут сохранённые треки"
        } else {
            "Треки не найдены"
        })))
        .into()
    } else {
        col.push(gutter(
            Control::Md
                .with_icon("Слушать", Icon::Play, c.on_accent)
                .style(style::primary_button)
                .on_press(Message::PlayList(page, None)),
        ))
        .push(track_list(page, iced::widget::column(rows).spacing(6)))
        .into()
    }
}

pub(in crate::view) fn queue_tracks(app: &App) -> Element<'_, Message> {
    let tracks = app.queue_tracks();
    if tracks.is_empty() {
        if app.wave_view().loading {
            loading_box("Загружаем fk волну…")
        } else {
            empty("Добавь трек в очередь кнопкой «+»")
        }
    } else {
        let rows = tracks
            .into_iter()
            .enumerate()
            .map(|(index, track)| track_row(app, track, index, None));
        scrollable(column(rows).spacing(6).padding(style::scroll_padding()))
            .direction(style::vertical_scrollbar())
            .style(style::scroll_style)
            .on_scroll(|viewport| {
                Message::PlayerQueueScroll(viewport.absolute_offset().y, viewport.bounds().height)
            })
            .height(Fill)
            .into()
    }
}

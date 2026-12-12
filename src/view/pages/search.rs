use iced::widget::{button, column, row, scrollable, text, text_input};
use iced::{Alignment, Element, Fill};

use crate::{
    app::{
        App, Message,
        transition::{search_input_id, track_list_id},
    },
    model::{Page, SearchKind},
    search::{CARD_PREVIEW, Section, TRACK_PREVIEW},
    view::{
        motion::animate,
        pages::{
            catalogue::{artist_card, playlist_grid_card},
            settings::vk_catalogue_login,
        },
        style,
        widgets::{empty, gutter, heading, local_playlist_card, source_switch, track_row},
    },
};

pub(in crate::view) fn view(app: &App) -> Element<'_, Message> {
    let search = app.search_view();
    let services = app.service_status();
    let source = search.source;
    let header = gutter(
        row![
            heading("Поиск").width(Fill),
            source_switch(app, source),
        ]
        .align_y(Alignment::Center),
    );
    let mut content = column![header].spacing(16).height(Fill);
    if source.is_vk() && !services.vk_online {
        return content.push(gutter(vk_catalogue_login(app))).into();
    }
    let placeholder = if source.is_fk() {
        "Поиск по всем площадкам и библиотеке"
    } else {
        "Исполнитель, трек или альбом"
    };
    let action = if search.busy {
        button("Отменить")
            .padding([10, 18])
            .on_press(Message::CancelSearch)
            .style(style::secondary_button)
    } else {
        button("Найти")
            .padding([10, 20])
            .style(style::primary_button)
            .on_press_maybe((!search.query.trim().is_empty()).then_some(Message::Search))
    };
    content = content.push(gutter(
        row![
            text_input(placeholder, search.query)
                .id(search_input_id())
                .on_input(Message::Query)
                .on_submit(Message::Search)
                .style(style::input_style)
                .padding(11),
            action,
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ));
    if !search.searched {
        return content
            .push(gutter(empty(if source.is_fk() {
                "Введи название трека, альбома, исполнителя или локального плейлиста."
            } else {
                "Введи название трека, альбома или имя исполнителя."
            })))
            .into();
    }

    let tracks = column(
        search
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
        search.tracks,
        TRACK_PREVIEW,
        tracks,
    )]
    .spacing(22);

    let show_artists = source.is_soundcloud()
        || (source.is_vk() && services.vk_has_library)
        || (source.is_fk() && (services.vk_has_library || !services.vk_demo));
    if show_artists {
        let artists = search.artists.visible(CARD_PREVIEW);
        let artist_cards = column![
            row(artists.iter().map(|artist| artist_card(app, artist)))
                .spacing(12)
                .wrap()
                .vertical_spacing(12)
        ];
        sections = sections.push(search_section(
            "Исполнители",
            SearchKind::Artists,
            search.artists,
            CARD_PREVIEW,
            artist_cards,
        ));
    }

    let show_playlists = !source.is_vk() || services.vk_has_library;
    if show_playlists {
        let playlists = search.playlists.visible(CARD_PREVIEW);
        let playlist_cards = column![
            row(playlists
                .iter()
                .map(|playlist| playlist_grid_card(app, playlist)))
            .spacing(12)
            .wrap()
            .vertical_spacing(12)
        ];
        sections = sections.push(search_section(
            if source.is_youtube() {
                "Плейлисты"
            } else {
                "Плейлисты и релизы"
            },
            SearchKind::Playlists,
            search.playlists,
            CARD_PREVIEW,
            playlist_cards,
        ));
    }

    if source.is_fk() && !search.local_playlists.is_empty() {
        let local_playlists = column![
            row(search
                .local_playlists
                .iter()
                .map(|(id, name)| local_playlist_card(app, *id, name)))
            .spacing(12)
            .wrap()
            .vertical_spacing(12)
        ];
        sections = sections.push(column![heading("Плейлисты fk").size(20), local_playlists].spacing(10));
    }

    content
        .push(
            scrollable(sections.padding(iced::Padding {
                right: style::SCROLL_GUTTER,
                bottom: 20.,
                ..Default::default()
            }))
            .direction(style::vertical_scrollbar())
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
    let extra = (section.len() > preview).then(|| {
        button(if section.is_expanded() {
            "Свернуть"
        } else {
            "Ещё"
        })
        .padding([6, 14])
        .style(style::secondary_button)
        .on_press(Message::ExpandSearch(kind))
    });
    let head = row![heading(label).size(20).width(Fill), extra].align_y(Alignment::Center);
    let items = if let Some(error) = section.error() {
        text(error).size(13).style(style::text_error).into()
    } else if section.is_empty() {
        if section.is_loading() {
            row![
                animate::pulse_dots_accent(),
                text("Ищем…").size(13).style(style::text_muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            text("Ничего не найдено")
                .size(13)
                .style(style::text_muted)
                .into()
        }
    } else {
        Element::from(items)
    };
    column![head, items].spacing(10).into()
}

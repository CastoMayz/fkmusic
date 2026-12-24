use iced::Task;

use crate::{
    model::{BrowseSource, Page, Platform, PlayerScreen, Track, VkPlaylist},
    search::{CARD_PREVIEW, TRACK_PREVIEW},
};

use super::{
    App, Message,
    catalogue::{self, Detail},
    transition::{
        PLAYLIST_CARD_ROW_HEIGHT, home_playlist_limit, home_track_limit, playlist_grid_columns,
    },
};

impl App {
    fn artist_cover_url(&self) -> Option<&str> {
        let detail = (self.page == Page::Detail)
            .then(|| self.catalogue.detail())
            .flatten()?;
        let catalogue::Target::Artist(reference) = &detail.target else {
            return None;
        };
        detail
            .profile
            .as_ref()
            .and_then(|profile| profile.artist.artwork.as_deref())
            .or(reference.artwork.as_deref())
    }

    fn catalogue_artwork(
        &self,
        first: usize,
        limit: usize,
    ) -> impl Iterator<Item = (&str, &[String])> {
        let detail = (self.page == Page::Detail)
            .then(|| self.catalogue.detail())
            .flatten();
        let (cover, releases, popular) = match detail.map(|detail| &detail.target) {
            Some(catalogue::Target::Playlist(playlist)) => {
                (playlist.artwork.as_deref(), &[][..], &[][..])
            }
            Some(catalogue::Target::ArtistTracks(artist)) => {
                (artist.artwork.as_deref(), &[][..], &[][..])
            }
            Some(catalogue::Target::Artist(_)) => {
                let profile = detail.and_then(|detail| detail.profile.as_ref());
                let releases = profile.map_or(&[][..], |page| page.releases.as_slice());
                let popular = detail.map_or(&[][..], Detail::popular_tracks);
                (None, releases, popular)
            }
            None => (None, &[][..], &[][..]),
        };
        let playlists: Box<dyn Iterator<Item = &VkPlaylist>> = if self.page == Page::Playlists {
            match self.playlists_source {
                BrowseSource::YouTube => Box::new(
                    self.accounts
                        .playlists
                        .items()
                        .iter()
                        .skip(first)
                        .take(limit),
                ),
                BrowseSource::SoundCloud => Box::new(
                    self.accounts
                        .soundcloud_playlists
                        .items()
                        .iter()
                        .skip(first)
                        .take(limit),
                ),
                BrowseSource::Vk => Box::new(
                    self.catalogue
                        .playlist_items()
                        .iter()
                        .skip(first)
                        .take(limit),
                ),
                BrowseSource::Fk => Box::new(
                    self.source
                        .has_vk_library()
                        .then(|| self.catalogue.playlist_items().iter())
                        .into_iter()
                        .flatten()
                        .chain(
                            self.accounts
                                .youtube
                                .is_some()
                                .then(|| self.accounts.playlists.items().iter())
                                .into_iter()
                                .flatten(),
                        )
                        .chain(
                            self.accounts
                                .soundcloud
                                .is_some()
                                .then(|| self.accounts.soundcloud_playlists.items().iter())
                                .into_iter()
                                .flatten(),
                        )
                        .take(limit.max(24)),
                ),
            }
        } else {
            Box::new(std::iter::empty())
        };
        let has_youtube = self.accounts.youtube.is_some();
        let has_soundcloud = self.accounts.soundcloud.is_some();
        let has_vk = self.source.has_vk_library();
        let home_vk_playlists = (self.page == Page::Home && has_vk)
            .then(|| {
                self.catalogue
                    .playlist_items()
                    .iter()
                    .take(home_playlist_limit(
                        self.page_size(),
                        !has_youtube && !has_soundcloud,
                    ))
            })
            .into_iter()
            .flatten();
        let home_yt_playlists = (self.page == Page::Home && has_youtube)
            .then(|| {
                self.accounts
                    .playlists
                    .items()
                    .iter()
                    .take(home_playlist_limit(
                        self.page_size(),
                        !has_vk && !has_soundcloud,
                    ))
            })
            .into_iter()
            .flatten();
        let home_sc_playlists = (self.page == Page::Home && has_soundcloud)
            .then(|| {
                self.accounts
                    .soundcloud_playlists
                    .items()
                    .iter()
                    .take(home_playlist_limit(
                        self.page_size(),
                        !has_vk && !has_youtube,
                    ))
            })
            .into_iter()
            .flatten();
        let search = (self.page == Page::Search).then_some(&self.results);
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
                    .chain(home_vk_playlists)
                    .chain(home_yt_playlists)
                    .chain(home_sc_playlists)
                    .filter_map(|item| item.artwork.as_deref().map(|url| (url, &[][..]))),
            )
            .chain(search_artwork)
    }

    pub(super) fn load_artwork(&mut self) -> Task<Message> {
        let (first, rows) = self.track_viewport;
        let has_youtube = self.accounts.youtube.is_some();
        let has_soundcloud = self.accounts.soundcloud.is_some();
        let has_vk = self.source.has_vk_library();
        let home_yt_limit = home_track_limit(
            self.page_size(),
            has_vk || has_soundcloud || !self.accounts.playlists.items().is_empty(),
        );
        let home_sc_limit = home_track_limit(
            self.page_size(),
            has_vk || has_youtube || !self.accounts.soundcloud_playlists.items().is_empty(),
        );
        let limit = match self.page {
            Page::Home => home_track_limit(
                self.page_size(),
                has_youtube
                    || has_soundcloud
                    || (has_vk
                        && (!self.catalogue.playlist_items().is_empty()
                            || self.catalogue.playlist_loading())),
            ),
            Page::Playlists => {
                let cols = playlist_grid_columns(self.page_size().width);
                let visible_rows =
                    ((self.window_size.height / PLAYLIST_CARD_ROW_HEIGHT).ceil() as usize + 1)
                        .max(3);
                rows.max(visible_rows * cols) + cols
            }
            _ => rows.max(12) + 3,
        };
        let browsing = self.player_screen == PlayerScreen::Library;
        let catalogue_artwork = browsing
            .then(|| self.catalogue_artwork(first, limit))
            .into_iter()
            .flatten();
        let artwork_in_view = self.page == Page::Search
            || (self.page == Page::Detail
                && self
                    .catalogue
                    .detail()
                    .is_some_and(|detail| matches!(detail.target, catalogue::Target::Artist(_))));
        let accounts = self.settings_ui.window.into_iter().flat_map(|_| {
            self.accounts
                .vk_profile
                .iter()
                .chain(self.accounts.youtube.iter().map(|account| &account.profile))
                .chain(
                    self.accounts
                        .soundcloud
                        .iter()
                        .map(|account| &account.profile),
                )
                .filter_map(|profile| profile.artwork.as_deref().map(|url| (url, &[][..])))
        });
        let (queue_first, queue_rows) = self.player_queue_viewport;
        let queue = matches!(self.player_screen, PlayerScreen::Queue { .. })
            .then(|| {
                self.queue
                    .tracks()
                    .skip(queue_first)
                    .take(queue_rows.max(12) + 3)
            })
            .into_iter()
            .flatten();
        let preload_adjacent = self.settings.preload_adjacent_tracks;
        let page_limit = if !browsing || artwork_in_view {
            0
        } else {
            limit
        };
        let mut urls: Vec<_> = self
            .player_track()
            .into_iter()
            .chain(preload_adjacent.then(|| self.queue.next_track()).flatten())
            .chain(preload_adjacent.then(|| self.queue.previous_track()).flatten())
            .chain(queue)
            .chain(self.page_tracks().skip(first).take(page_limit))
            .filter_map(Track::thumbnail)
            .chain(accounts)
            .chain(catalogue_artwork)
            .map(|(url, alternates)| (url.to_owned(), alternates.to_vec()))
            .collect();
        if browsing && self.page == Page::Home {
            let mut extend_shelf = |platform: Platform, count: usize| {
                urls.extend(
                    self.platform_music_tracks(platform)
                        .iter()
                        .take(count)
                        .filter_map(Track::thumbnail)
                        .map(|(url, alternates)| (url.to_owned(), alternates.to_vec())),
                );
            };
            if has_vk {
                extend_shelf(Platform::Vk, limit);
            }
            if has_youtube {
                extend_shelf(Platform::YouTube, home_yt_limit);
            }
            if has_soundcloud
                || self
                    .ratings.rows().favorites
                    .iter()
                    .any(|track| track.is_soundcloud())
            {
                extend_shelf(Platform::SoundCloud, home_sc_limit);
            }
        }
        if browsing && self.page == Page::Music && !self.dislikes.visible && page_limit > 0 {
            urls.extend(
                self.music_tracks_for(self.library_source)
                    .iter()
                    .skip(first)
                    .take(page_limit)
                    .filter_map(Track::thumbnail)
                    .map(|(url, alternates)| (url.to_owned(), alternates.to_vec())),
            );
        }
        let mut covers = Vec::new();
        if (self.player_screen == PlayerScreen::Track || preload_adjacent)
            && let Some(track) = self.player_track()
        {
            push_cover(&mut covers, track);
        }
        if preload_adjacent {
            if let Some(next) = self.queue.next_track() {
                push_cover(&mut covers, next);
            }
            if let Some(previous) = self.queue.previous_track() {
                push_cover(&mut covers, previous);
            }
        }
        if browsing && let Some(url) = self.artist_cover_url() {
            covers.push((url.to_owned(), Vec::new()));
        }
        self.artwork
            .load(
                covers
                    .iter()
                    .map(|(url, alternates)| (url.as_str(), alternates.as_slice())),
                urls.iter()
                    .map(|(url, alternates)| (url.as_str(), alternates.as_slice())),
            )
            .map(|(kind, url, image)| Message::ArtworkLoaded(kind, url, image))
    }
}

fn push_cover(covers: &mut Vec<(String, Vec<String>)>, track: &Track) {
    if let Some((url, alternates)) = track.thumbnail() {
        let mut candidates = alternates.to_vec();
        if let Some(album_artwork) = track
            .album
            .as_ref()
            .and_then(|album| album.artwork.as_ref())
            && album_artwork != url
            && !candidates.contains(album_artwork)
        {
            candidates.insert(0, album_artwork.clone());
        }
        covers.push((url.to_owned(), candidates));
    }
}

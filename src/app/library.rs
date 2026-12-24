use iced::Task;

use crate::{
    library::{Entry, FAVORITES},
    model::{
        BrowseSource, Page, Platform, SearchKind, SearchResults, Track, VkPlaylist,
    },
    search::SearchSections,
};

use super::{App, Message, transition::track_list_id};

impl App {
    pub fn can_edit_remote_playlist(&self, playlist: &VkPlaylist) -> bool {
        !playlist.is_album()
            && match playlist.platform() {
                Platform::YouTube => {
                    playlist.access_key.as_deref() == Some("personal")
                        && playlist.editable == Some(true)
                        && !matches!(playlist.id.as_str(), "LM" | "VLLM")
                }
                Platform::SoundCloud => {
                    playlist.editable == Some(true) && self.source.has_soundcloud()
                }
                Platform::Vk => self.source.vk_owner().as_deref() == Some(playlist.owner.as_str()),
            }
    }

    pub fn can_add_to_remote_playlist(&self, playlist: &VkPlaylist, track: &Track) -> bool {
        playlist.platform() == track.platform() && self.can_edit_remote_playlist(playlist)
    }

    pub(super) fn clear_search(&mut self) {
        if let Some(handle) = self.search.take() {
            handle.abort();
        }
        self.results.cancel();
        self.search_generation = self.search_generation.wrapping_add(1);
    }

    pub(super) fn clear_vk_library(&mut self) {
        if let Some(handle) = self.vk_library.request.take() {
            handle.abort();
        }
        self.vk_library.generation = self.vk_library.generation.wrapping_add(1);
        self.vk_library.listing = None;
        self.vk_library.error = None;
    }

    pub(super) fn load_vk_library(&mut self, offset: u32) -> Task<Message> {
        if !self.source.has_vk_library() || self.vk_library.request.is_some() {
            return Task::none();
        }
        self.vk_library.error = None;
        self.vk_library.generation = self.vk_library.generation.wrapping_add(1);
        let generation = self.vk_library.generation;
        let source = self.source.clone();
        let (task, handle) = Task::perform(
            async move { source.vk_library(offset).await },
            move |result| Message::VkLibraryResult(generation, offset, result),
        )
        .abortable();
        self.vk_library.request = Some(handle);
        task
    }

    pub(super) fn start_search(&mut self) -> Task<Message> {
        let query = self.query.trim().to_owned();
        let source_filter = self.search_source;
        if query.is_empty() || (source_filter.is_vk() && !self.source.online()) {
            return Task::none();
        }
        self.clear_search();
        if source_filter.is_fk() {
            return self.start_unified_search(query);
        }
        let platform = source_filter.platform().expect("online search platform");
        let kinds: &[SearchKind] = match platform {
            Platform::YouTube => &[SearchKind::Tracks, SearchKind::Playlists],
            Platform::SoundCloud => &[
                SearchKind::Tracks,
                SearchKind::Artists,
                SearchKind::Playlists,
            ],
            Platform::Vk if self.source.has_vk_library() => &[
                SearchKind::Tracks,
                SearchKind::Artists,
                SearchKind::Playlists,
            ],
            Platform::Vk => &[SearchKind::Tracks],
        };
        self.results = SearchSections::loading(kinds);
        self.track_viewport.0 = 0;
        self.searched = true;
        self.note("");
        let source = self.source.clone();
        let generation = self.search_generation;
        let tasks = kinds.iter().copied().map(|kind| {
            let source = source.clone();
            let query = query.clone();
            Task::perform(
                async move { source.search(platform, query, kind).await },
                move |result| Message::SearchResult(generation, 0, kind, result),
            )
        });
        let (task, handle) = Task::batch(tasks).abortable();
        self.search = Some(handle);
        Task::batch([
            task,
            iced::widget::operation::snap_to(
                track_list_id(Page::Search),
                iced::widget::scrollable::RelativeOffset::START,
            ),
        ])
    }

    fn start_unified_search(&mut self, query: String) -> Task<Message> {
        self.refresh_library();
        let words: Vec<String> = query
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let local_tracks: Vec<Track> = self
            .entries
            .iter()
            .filter(|entry| {
                let haystack =
                    format!("{} {}", entry.track.title, entry.track.byline()).to_lowercase();
                words.iter().all(|word| haystack.contains(word))
            })
            .map(|entry| entry.track.clone())
            .collect();

        let mut platforms = Vec::new();
        if self.source.online() {
            platforms.push(Platform::Vk);
        }
        if !self.source.is_demo() {
            platforms.push(Platform::YouTube);
            platforms.push(Platform::SoundCloud);
        }

        let mut jobs: Vec<(usize, Platform, SearchKind)> = Vec::new();
        let mut tracks_slots = 1usize; // Slot 0 is the local library.
        let mut artists_slots = 0usize;
        let mut playlists_slots = 0usize;

        for platform in platforms {
            jobs.push((tracks_slots, platform, SearchKind::Tracks));
            tracks_slots += 1;
            let include_artists = match platform {
                Platform::Vk => self.source.has_vk_library(),
                Platform::SoundCloud => true,
                Platform::YouTube => false,
            };
            if include_artists {
                jobs.push((artists_slots, platform, SearchKind::Artists));
                artists_slots += 1;
            }
            let include_playlists = match platform {
                Platform::Vk => self.source.has_vk_library(),
                Platform::YouTube | Platform::SoundCloud => true,
            };
            if include_playlists {
                jobs.push((playlists_slots, platform, SearchKind::Playlists));
                playlists_slots += 1;
            }
        }

        self.results = SearchSections::loading_multi(tracks_slots, artists_slots, playlists_slots);
        self.results.complete_slot(
            0,
            SearchKind::Tracks,
            Ok(SearchResults::Tracks(local_tracks)),
            &Platform::ALL,
        );
        self.track_viewport.0 = 0;
        self.searched = true;
        self.note("");

        let generation = self.search_generation;
        let source = self.source.clone();
        let tasks = jobs.into_iter().map(|(slot, platform, kind)| {
            let source = source.clone();
            let query = query.clone();
            Task::perform(
                async move { source.search(platform, query, kind).await },
                move |result| Message::SearchResult(generation, slot, kind, result),
            )
        });
        let (task, handle) = Task::batch(tasks).abortable();
        if self.results.pending() {
            self.search = Some(handle);
        } else {
            handle.abort();
        }
        Task::batch([
            task,
            iced::widget::operation::snap_to(
                track_list_id(Page::Search),
                iced::widget::scrollable::RelativeOffset::START,
            ),
        ])
    }

    pub(super) fn add_to_local_playlist(&mut self, playlist: i64) {
        let Some(track) = self.remote_playlist_track.clone() else {
            return;
        };
        let Some(library) = &self.library else {
            self.fail("Локальная библиотека недоступна");
            return;
        };
        let result = library
            .save(&track)
            .and_then(|id| library.add_to(playlist, id));
        if result.is_ok() {
            self.remote_playlist_track = None;
        }
        self.library_change(result, "Трек добавлен в плейлист fk");
    }

    pub(super) fn record_source_preference(&mut self, page: Page, source: BrowseSource) {
        if self.source.is_demo() {
            return;
        }
        match page {
            Page::Search => self.settings.last_search_source = Some(source),
            Page::Music => self.settings.last_library_source = Some(source),
            Page::Playlists => self.settings.last_playlists_source = Some(source),
            _ => return,
        }
        self.persist_settings();
    }

    pub(super) fn matching_local_playlists(&self, query: &str) -> Vec<(i64, &str)> {
        let words: Vec<String> = query
            .trim()
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if words.is_empty() {
            return Vec::new();
        }
        self.playlists
            .iter()
            .filter_map(|(id, name)| {
                let display = if *id == FAVORITES {
                    "Локальное избранное"
                } else {
                    name.as_str()
                };
                let lower = display.to_lowercase();
                words
                    .iter()
                    .all(|word| lower.contains(word))
                    .then_some((*id, display))
            })
            .collect()
    }

    pub(super) fn filtered_entries(&self) -> impl Iterator<Item = &Entry> {
        let query = self.library_query.trim().to_lowercase();
        self.entries.iter().filter(move |entry| {
            query.is_empty()
                || format!("{} {}", entry.track.title, entry.track.byline())
                    .to_lowercase()
                    .contains(&query)
        })
    }

    pub(super) fn refresh_library(&mut self) {
        let Some(library) = &self.library else {
            return;
        };
        let playlist = match self.page {
            Page::Library(value) => value,
            _ => None,
        };
        match (
            library.tracks(playlist),
            library.playlists(),
            super::ratings::Ratings::load(library),
        ) {
            (Ok(entries), Ok(playlists), Ok(ratings)) => {
                self.entries = entries;
                self.playlists = playlists;
                self.ratings = ratings;
            }
            (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => self.library_error("Не удалось загрузить библиотеку", error),
        }
    }

    pub(super) fn library_error(&mut self, action: &str, error: rusqlite::Error) {
        eprintln!("{action}: {error}");
        let hint = match error.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
                "Библиотека занята. Попробуй ещё раз через несколько секунд."
            }
            Some(rusqlite::ErrorCode::DiskFull) => "Освободи место на диске и повтори попытку.",
            _ => "Проверь доступ к папке данных приложения.",
        };
        self.fail(format!("{action}. {hint}"));
    }

    pub(super) fn library_change(&mut self, result: rusqlite::Result<()>, note: &str) {
        match result {
            Ok(()) => {
                self.note(note);
                self.refresh_library();
            }
            Err(error) => self.library_error("Не удалось сохранить изменения", error),
        }
    }
}

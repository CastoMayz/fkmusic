use iced::Task;

use crate::{
    library::{Entry, FAVORITES},
    model::{
        BrowseSource, FavoriteChange, Page, Platform, SearchKind, SearchResults, Track, VkPlaylist,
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

    pub(super) fn clear_vk_favorites(&mut self) {
        if let Some(request) = self.vk_favorites.request.take() {
            request.abort();
        }
        self.vk_favorites.generation = self.vk_favorites.generation.wrapping_add(1);
        self.vk_favorites.dislike_generation = self.vk_favorites.dislike_generation.wrapping_add(1);
        self.vk_favorites.confirmed.clear();
    }

    pub(super) fn is_vk_favorite(&self, track: &Track) -> bool {
        if let Some((liked, _)) = self.favorite_confirmation(track) {
            return *liked;
        }
        self.vk_library_match(track).is_some() || track.vk_liked == Some(true)
    }

    fn favorite_confirmation(&self, track: &Track) -> Option<&(bool, Option<String>)> {
        self.vk_favorites
            .confirmed
            .get(&track.vk_key())
            .or_else(|| {
                self.vk_favorites
                    .confirmed
                    .get(track.release_id.as_deref()?)
            })
    }

    fn vk_library_match(&self, track: &Track) -> Option<&Track> {
        let tracks = &self.vk_library.listing.as_ref()?.tracks;
        let key = track.vk_key();
        tracks.iter().find(|saved| saved.same(track)).or_else(|| {
            tracks.iter().find(|saved| {
                saved.release_id.as_deref() == Some(&key)
                    || track.release_id.as_ref().is_some_and(|release| {
                        saved.release_id.as_ref() == Some(release) || saved.vk_key() == *release
                    })
            })
        })
    }

    pub(super) fn vk_favorite(&mut self, mut track: Track, liked: bool) -> Task<Message> {
        let Some(owner) = self.source.vk_owner() else {
            return Task::none();
        };
        if let Some(previous) = self.vk_favorites.request.take() {
            previous.abort();
        }
        // A queue row can predate the metadata received at playback start.
        if let Some(current) = &self.track
            && current.same(&track)
        {
            track.vk_liked = current.vk_liked.or(track.vk_liked);
            track.release_id = current.release_id.clone().or(track.release_id);
        }
        let owned_copy = self
            .vk_library_match(&track)
            .filter(|saved| saved.owner == owner)
            .map(Track::vk_key)
            .or_else(|| {
                self.favorite_confirmation(&track)
                    .and_then(|(_, copy)| copy.clone())
            });
        self.vk_favorites.generation = self.vk_favorites.generation.wrapping_add(1);
        let generation = self.vk_favorites.generation;
        let requested = track.clone();
        let source = self.source.clone();
        let (task, handle) = Task::perform(
            async move {
                source
                    .set_vk_favorite(requested, liked, owned_copy, owner)
                    .await
            },
            move |result| Message::FavoriteResult(generation, track.clone(), result),
        )
        .abortable();
        self.vk_favorites.request = Some(handle);
        task
    }

    pub(super) fn vk_library_owned_keys(&self, track: &Track) -> Option<String> {
        self.vk_library_match(track).map(Track::vk_key)
    }

    pub(super) fn is_suppressed_track(&self, track: &Track) -> bool {
        self.suppressed_likes.contains(&track.vk_key())
            || track
                .release_id
                .as_ref()
                .is_some_and(|release| self.suppressed_likes.contains(release))
    }

    pub(super) fn is_vk_confirmed_unliked(&self, track: &Track) -> bool {
        matches!(self.favorite_confirmation(track), Some((false, _)))
    }

    pub(super) fn apply_local_favorite(&mut self, track: &Track, liked: bool) {
        let Some(library) = &self.library else {
            return;
        };
        if let Err(error) = library.set_favorite(track, liked) {
            self.fail(format!("Ошибка избранного: {error}"));
            return;
        }
        if liked {
            let _ = library.set_suppressed_like(&track.vk_key(), false);
            if let Some(release) = &track.release_id {
                let _ = library.set_suppressed_like(release, false);
            }
            self.record_like_signal(track);
        } else if let Some(release) = &track.release_id
            && let Some((owner, id)) = release.split_once('_')
        {
            let _ = library.remove_favorite_key(owner, id);
        }
        self.refresh_library();
    }

    pub(super) fn set_suppressed_like(&mut self, key: &str, suppressed: bool) {
        let Some(library) = &self.library else {
            return;
        };
        if library.set_suppressed_like(key, suppressed).is_ok() {
            if suppressed {
                self.suppressed_likes.insert(key.to_owned());
            } else {
                self.suppressed_likes.remove(key);
            }
        }
    }

    pub(super) fn remove_local_favorite_key(&mut self, key: &str) {
        let Some(library) = &self.library else {
            return;
        };
        if let Some((owner, id)) = key.split_once('_') {
            let _ = library.remove_favorite_key(owner, id);
        }
    }

    pub(super) fn import_remote_favorites(&mut self, tracks: &[Track]) {
        let Some(library) = &self.library else {
            return;
        };
        match library.import_favorites(tracks, &self.suppressed_likes) {
            Ok(imported) if imported > 0 => self.refresh_library(),
            Ok(_) => {}
            Err(error) => self.fail(format!("Ошибка кэша избранного: {error}")),
        }
    }

    pub(super) fn finish_favorite(
        &mut self,
        track: Track,
        result: Result<FavoriteChange, String>,
    ) -> Task<Message> {
        self.vk_favorites.request = None;
        if let Some(handle) = self.vk_library.request.take() {
            handle.abort();
        }
        match result {
            Ok(change) => {
                let mut unliked_keys = Vec::new();
                if !change.liked {
                    for (confirmed_key, confirmation) in &mut self.vk_favorites.confirmed {
                        if confirmation
                            .1
                            .as_ref()
                            .is_some_and(|copy| change.removed.contains(copy))
                        {
                            *confirmation = (false, None);
                            unliked_keys.push(confirmed_key.clone());
                        }
                    }
                }
                let keys: Vec<String> = std::iter::once(track.vk_key())
                    .chain(track.release_id.clone())
                    .chain(change.owned_copy.clone())
                    .chain(change.removed.iter().cloned())
                    .collect();
                for key in &keys {
                    self.vk_favorites
                        .confirmed
                        .insert(key.clone(), (change.liked, change.owned_copy.clone()));
                }
                if change.liked {
                    self.record_like_signal(&track);
                    for key in std::iter::once(track.vk_key()).chain(change.owned_copy.clone()) {
                        self.set_suppressed_like(&key, false);
                    }
                } else {
                    for key in keys.iter().chain(unliked_keys.iter()) {
                        self.remove_local_favorite_key(key);
                        self.set_suppressed_like(key, false);
                    }
                    if let Some(library) = &mut self.vk_library.listing {
                        library.tracks.retain(|saved| {
                            !saved.same(&track) && !change.removed.contains(&saved.vk_key())
                        });
                    }
                    self.refresh_library();
                }
            }
            Err(error) => {
                if !self.local_favorites.contains(&track.vk_key()) {
                    self.set_suppressed_like(&track.vk_key(), true);
                    if let Some(release) = &track.release_id {
                        self.set_suppressed_like(release, true);
                    }
                }
                self.note(format!("Изменено локально (ВК: {error})"));
            }
        }
        Task::none()
    }

    pub fn is_disliked(&self, track: &Track) -> bool {
        self.disliked_keys.contains(&track.vk_key())
            || track
                .release_id
                .as_ref()
                .is_some_and(|release| self.disliked_keys.contains(release))
    }

    pub(super) fn apply_local_dislike(&mut self, track: &Track, disliked: bool) {
        let Some(library) = &self.library else {
            return;
        };
        if let Err(error) = library.set_disliked(track, disliked) {
            self.fail(format!("Ошибка дизлайка: {error}"));
            return;
        }
        if !disliked && let Some(release) = &track.release_id {
            let _ = library.remove_disliked_key(release);
        }
        self.refresh_library();
    }

    pub(super) fn remove_local_dislike_by_key(&mut self, key: &str) -> Option<Track> {
        let track = self
            .disliked_entries
            .iter()
            .find(|entry| entry.track_key == key)
            .map(|entry| entry.track.clone())?;
        if let Some(library) = &self.library {
            if let Err(error) = library.remove_disliked_key(key) {
                self.fail(format!("Ошибка дизлайка: {error}"));
                return None;
            }
            if let Some(release) = &track.release_id {
                let _ = library.remove_disliked_key(release);
            }
        }
        self.refresh_library();
        Some(track)
    }

    pub(super) fn clear_local_dislikes(&mut self) {
        let Some(library) = &self.library else {
            return;
        };
        if let Err(error) = library.clear_disliked_tracks() {
            self.fail(format!("Ошибка дизлайка: {error}"));
            return;
        }
        self.refresh_library();
    }

    pub(super) fn vk_dislike(&self, mut track: Track, disliked: bool) -> Task<Message> {
        let Some(owner) = self.source.vk_owner() else {
            return Task::none();
        };
        if let Some(current) = &self.track
            && current.same(&track)
        {
            track.release_id = current.release_id.clone().or(track.release_id);
        }
        let generation = self.vk_favorites.dislike_generation;
        let requested = track.clone();
        let source = self.source.clone();
        Task::perform(
            async move { source.set_vk_dislike(requested, disliked, owner).await },
            move |result| Message::DislikeResult(generation, track.clone(), disliked, result),
        )
    }

    pub(super) fn finish_vk_dislike(
        &mut self,
        _track: Track,
        disliked: bool,
        result: Result<bool, String>,
    ) -> Task<Message> {
        if let Err(error) = result {
            let label = if disliked {
                "Скрыто локально"
            } else {
                "Убрано локально"
            };
            self.note(format!("{label} (ВК: {error})"));
        }
        Task::none()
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
            library.favorite_tracks(),
            library.suppressed_likes(),
            library.disliked_tracks(),
        ) {
            (
                Ok(entries),
                Ok(playlists),
                Ok(favorite_entries),
                Ok(suppressed_likes),
                Ok(disliked_entries),
            ) => {
                self.entries = entries;
                self.playlists = playlists;
                self.local_favorites = favorite_entries.iter().map(Track::vk_key).collect();
                self.favorite_entries = favorite_entries;
                self.suppressed_likes = suppressed_likes;
                self.disliked_keys = disliked_entries
                    .iter()
                    .map(|entry| entry.track_key.clone())
                    .collect();
                self.disliked_entries = disliked_entries;
            }
            (Err(error), _, _, _, _)
            | (_, Err(error), _, _, _)
            | (_, _, Err(error), _, _)
            | (_, _, _, Err(error), _)
            | (_, _, _, _, Err(error)) => self.fail(format!("Ошибка библиотеки: {error}")),
        }
    }

    pub(super) fn library_change(&mut self, result: rusqlite::Result<()>, note: &str) {
        match result {
            Ok(()) => {
                self.note(note);
                self.refresh_library();
            }
            Err(error) => self.fail(format!("Ошибка библиотеки: {error}")),
        }
    }
}

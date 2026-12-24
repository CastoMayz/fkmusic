use super::{App, Message, Platform, Track};
use iced::Task;
use std::collections::{HashSet, VecDeque};

#[derive(Default)]
pub(super) struct Dislikes {
    pub(super) visible: bool,
    pub(super) vk_pending: HashSet<String>,
    queue: VecDeque<String>,
    generations: (u64, u64),
    failed: usize,
    disconnected: bool,
    favorite_after: Option<Track>,
    pub(super) notice: Option<&'static str>,
}

impl Dislikes {
    pub(super) fn removing(&self) -> bool {
        !self.queue.is_empty()
    }
}

use crate::model::{FavoriteChange, canonical_track_key, normalize_artist, tracks_equivalent};

impl App {
    pub(super) fn record_like_signal(&self, track: &Track) {
        if self.source.is_demo() {
            return;
        }
        let Some(library) = &self.library else {
            return;
        };
        let artist_key = normalize_artist(&track.artist);
        let canonical = canonical_track_key(track);
        if !artist_key.is_empty() || !canonical.is_empty() {
            let _ = library.record_wave_positive(&artist_key, &canonical, track, 1.5);
        }
    }

    pub(super) fn toggle_favorite(&mut self, track: Track) -> Task<Message> {
        if self.dislike_pending(&track) {
            return Task::none();
        }
        let liked = !self.is_favorite(&track);
        if liked && self.is_disliked(&track) {
            return self.remove_before_favorite(track);
        }
        self.apply_local_favorite(&track, liked);
        match track.platform() {
            Platform::SoundCloud => {
                if !liked {
                    self.clear_unliked_platform_state(&track, false);
                }
                self.note(if liked {
                    "Добавлено в локальное избранное"
                } else {
                    "Убрано из локального избранного"
                });
                Task::none()
            }
            Platform::Vk => {
                let connected = self.source.has_vk_library();
                let sync = connected.then(|| self.vk_favorite(track.clone(), liked));
                if liked {
                    let owned_copy = self.vk_library_owned_keys(&track);
                    self.vk_favorites
                        .confirmed
                        .insert(track.vk_key(), (true, owned_copy));
                } else {
                    self.clear_unliked_platform_state(&track, connected);
                }
                if let Some(sync) = sync {
                    self.note(if liked {
                        "Добавлено в избранное и ВК"
                    } else {
                        "Убрано из избранного и ВК"
                    });
                    sync
                } else {
                    self.note(if liked {
                        "Добавлено в локальное избранное"
                    } else {
                        "Убрано из локального избранного"
                    });
                    Task::none()
                }
            }
            Platform::YouTube => {
                let connected = self.accounts.youtube.is_some();
                if liked {
                    self.accounts.mark_youtube_like(&track.id, true);
                } else {
                    self.clear_unliked_platform_state(&track, connected);
                }
                if connected {
                    self.note(if liked {
                        "Добавлено в избранное и YouTube Music"
                    } else {
                        "Убрано из избранного и YouTube Music"
                    });
                    self.accounts.youtube_set_like(track.id.clone(), liked)
                } else {
                    self.note(if liked {
                        "Добавлено в локальное избранное"
                    } else {
                        "Убрано из локального избранного"
                    });
                    Task::none()
                }
            }
        }
    }

    fn clear_unliked_platform_state(&mut self, track: &Track, remote_connected: bool) {
        match track.platform() {
            Platform::SoundCloud => {
                self.accounts.remove_soundcloud_like(&track.id);
                self.set_suppressed_like(&track.vk_key(), true);
            }
            Platform::Vk => {
                let owned_copy = self.vk_library_owned_keys(track);
                let track_key = track.vk_key();
                for key in std::iter::once(track_key.clone())
                    .chain(track.release_id.clone())
                    .chain(owned_copy.clone())
                {
                    self.vk_favorites.confirmed.insert(key, (false, None));
                }
                if let Some(copy) = &owned_copy
                    && copy != &track_key
                {
                    self.remove_local_favorite_key(copy);
                    self.refresh_library();
                }
                if let Some(listing) = &mut self.vk_library.listing {
                    listing.tracks.retain(|saved| {
                        !saved.same(track)
                            && owned_copy.as_deref() != Some(saved.vk_key().as_str())
                            && saved.release_id.as_deref() != Some(track_key.as_str())
                    });
                }
                if !remote_connected {
                    self.set_suppressed_like(&track.vk_key(), true);
                    if let Some(release) = &track.release_id {
                        self.set_suppressed_like(release, true);
                    }
                }
            }
            Platform::YouTube => {
                self.accounts.mark_youtube_like(&track.id, false);
                if !remote_connected {
                    self.set_suppressed_like(&track.vk_key(), true);
                }
            }
        }
    }

    pub(super) fn toggle_dislike(&mut self, track: Track) -> Task<Message> {
        if self.is_disliked(&track) {
            let key = self.ratings.dislike_key(&track);
            return self.remove_dislikes(Some(key));
        }
        if self.dislike_pending(&track) {
            return Task::none();
        }
        self.add_local_dislike(&track);
        let mut tasks = Vec::new();
        if self.is_favorite(&track) {
            self.apply_local_favorite(&track, false);
            let remote_connected = match track.platform() {
                Platform::Vk => self.source.has_vk_library() && !self.source.is_demo(),
                Platform::YouTube => self.accounts.youtube.is_some(),
                Platform::SoundCloud => false,
            };
            if track.platform().is_vk() && remote_connected {
                tasks.push(self.vk_favorite(track.clone(), false));
            }
            self.clear_unliked_platform_state(&track, remote_connected);
        }
        self.queue
            .retain_upcoming(|queued| !queued.same(&track) && !tracks_equivalent(queued, &track));
        if self
            .track
            .as_ref()
            .is_some_and(|current| current.same(&track))
        {
            self.wave_signal_recorded = true;
            if self.can_next() {
                tasks.push(self.next(false));
            }
        }
        tasks.push(match track.platform() {
            Platform::YouTube if self.can_sync_dislike(&track) => {
                self.accounts.youtube_set_dislike(track.id.clone(), true)
            }
            Platform::Vk if self.can_sync_dislike(&track) => self.vk_dislike(track, true),
            _ => {
                self.note("Трек скрыт из волн локально");
                Task::none()
            }
        });
        Task::batch(tasks)
    }

    pub fn is_favorite(&self, track: &Track) -> bool {
        if self.is_suppressed_track(track) {
            return false;
        }
        if self.ratings.likes(track) {
            return true;
        }
        match track.platform() {
            Platform::YouTube => self.accounts.youtube_ratings.known_like(&track.id) == Some(true),
            Platform::SoundCloud => self.accounts.soundcloud_likes.contains(&track.id),
            Platform::Vk => self.is_vk_favorite(track),
        }
    }

    pub(super) fn clear_vk_favorites(&mut self) {
        if let Some(request) = self.vk_favorites.request.take() {
            request.abort();
        }
        self.vk_favorites.generation = self.vk_favorites.generation.wrapping_add(1);
        self.vk_favorites.dislike_generation = self.vk_favorites.dislike_generation.wrapping_add(1);
        self.dislikes.vk_pending.clear();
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
        self.ratings.suppresses(track)
    }

    pub(super) fn is_vk_confirmed_unliked(&self, track: &Track) -> bool {
        matches!(self.favorite_confirmation(track), Some((false, _)))
    }

    pub(super) fn apply_local_favorite(&mut self, track: &Track, liked: bool) {
        let Some(library) = &self.library else {
            return;
        };
        if let Err(error) = library.set_favorite(track, liked) {
            self.library_error("Не удалось изменить избранное", error);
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
        self.ratings.set_suppressed(library, key, suppressed);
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
        match self.ratings.import(library, tracks) {
            Ok(imported) if imported > 0 => self.refresh_library(),
            Ok(_) => {}
            Err(error) => self.library_error("Не удалось обновить избранное", error),
        }
    }

    pub(super) fn finish_favorite(
        &mut self,
        track: Track,
        result: Result<FavoriteChange, String>,
    ) -> Task<Message> {
        self.vk_favorites.request = None;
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
                let pending = self.vk_library.request.take();
                if self.vk_library.listing.is_some() || pending.is_some() {
                    if let Some(handle) = pending {
                        handle.abort();
                    }
                    return self.load_vk_library(0);
                }
            }
            Err(error) => {
                if !self.ratings.liked_key(&track.vk_key()) {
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
        self.ratings.dislikes_track(track)
    }

    pub(super) fn add_local_dislike(&mut self, track: &Track) {
        let Some(library) = &self.library else {
            return;
        };
        if let Err(error) = library.set_disliked(track, true, self.can_sync_dislike(track)) {
            self.library_error("Не удалось обновить список скрытых треков", error);
            return;
        }
        self.refresh_library();
    }

    pub(super) fn vk_dislike(&mut self, mut track: Track, disliked: bool) -> Task<Message> {
        let Some(owner) = self.source.vk_owner() else {
            return Task::none();
        };
        if let Some(current) = &self.track
            && current.same(&track)
        {
            track.release_id = current.release_id.clone().or(track.release_id);
        }
        self.dislikes.vk_pending.insert(track.vk_key());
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
        track: Track,
        disliked: bool,
        result: Result<bool, String>,
    ) -> Task<Message> {
        self.dislikes.vk_pending.remove(&track.vk_key());
        self.finish_dislike(track.vk_key(), disliked, result)
    }

    pub(super) fn can_sync_dislike(&self, track: &Track) -> bool {
        match track.platform() {
            Platform::YouTube => self.accounts.can_rate_youtube(),
            Platform::Vk => self.source.has_vk_library() && self.source.vk_owner().is_some(),
            Platform::SoundCloud => false,
        }
    }

    fn dislike_generations(&self) -> (u64, u64) {
        (
            self.vk_favorites.dislike_generation,
            self.accounts.youtube_generation,
        )
    }

    pub(super) fn cancel_stale_removals(&mut self) {
        if self.dislikes.removing() && self.dislikes.generations != self.dislike_generations() {
            self.dislikes.queue.clear();
            self.dislikes.favorite_after = None;
            self.refresh_library();
            self.note("Аккаунт изменился. Снятие дизлайков остановлено");
        }
    }

    pub fn dislike_pending(&self, track: &Track) -> bool {
        self.dislikes.vk_pending.contains(&track.vk_key())
            || (track.platform() == Platform::YouTube
                && self
                    .accounts
                    .youtube_ratings
                    .youtube_dislike_pending(&track.id))
            || (self.dislikes.removing() && self.is_disliked(track))
    }

    pub(super) fn remove_before_favorite(&mut self, track: Track) -> Task<Message> {
        if self.dislikes.removing() {
            return Task::none();
        }
        let key = self.ratings.dislike_key(&track);
        self.dislikes.favorite_after = Some(track);
        self.remove_dislikes(Some(key))
    }

    pub(super) fn remove_dislikes(&mut self, key: Option<String>) -> Task<Message> {
        if self.dislikes.removing() {
            return Task::none();
        }
        self.dislikes.queue = self
            .ratings
            .rows()
            .dislikes
            .iter()
            .filter(|entry| key.as_ref().is_none_or(|k| k == &entry.track_key))
            .map(|entry| entry.track_key.clone())
            .collect();
        if !self.dislikes.removing() {
            return Task::none();
        }
        self.dislikes.generations = self.dislike_generations();
        self.dislikes.notice = None;
        self.dislikes.failed = 0;
        self.dislikes.disconnected = false;
        self.next_removal()
    }

    fn next_removal(&mut self) -> Task<Message> {
        if self.dislikes.generations != self.dislike_generations() && self.dislikes.removing() {
            self.cancel_stale_removals();
            return Task::none();
        }
        while let Some(key) = self.dislikes.queue.front() {
            let Some(entry) = self
                .ratings
                .rows()
                .dislikes
                .iter()
                .find(|e| &e.track_key == key)
            else {
                self.dislikes.queue.pop_front();
                continue;
            };
            let track = &entry.track;
            if !entry.remote || track.platform() == Platform::SoundCloud {
                self.delete_dislike(key.clone());
            } else if !self.can_sync_dislike(track) {
                self.dislikes.disconnected = true;
            } else if self.dislikes.vk_pending.contains(key)
                || (track.platform() == Platform::YouTube
                    && self
                        .accounts
                        .youtube_ratings
                        .youtube_dislike_pending(&track.id))
            {
                self.dislikes.failed += 1;
            } else if track.platform() == Platform::YouTube {
                return self.accounts.youtube_set_dislike(track.id.clone(), false);
            } else {
                return self.vk_dislike(track.clone(), false);
            }
            self.dislikes.queue.pop_front();
        }
        self.refresh_library();
        let favorite = self.dislikes.favorite_after.take();
        if self.dislikes.failed > 0 {
            self.dislikes.notice = Some("Не все дизлайки удалось снять. Попробуй ещё раз");
            self.note(format!(
                "Не удалось снять дизлайки: {}. Попробуй ещё раз",
                self.dislikes.failed
            ));
        } else if self.dislikes.disconnected {
            self.dislikes.notice = Some("Чтобы снять оставшиеся дизлайки, подключи аккаунт");
            self.note("Чтобы снять оставшиеся дизлайки, подключи аккаунт");
        } else if let Some(track) = favorite {
            if !self.is_disliked(&track) && !self.is_favorite(&track) {
                return self.toggle_favorite(track);
            }
        } else {
            self.note("Дизлайки сняты");
        }
        Task::none()
    }

    fn delete_dislike(&mut self, key: String) {
        if let Some(library) = &self.library
            && let Err(error) = self.ratings.remove_dislike(library, &key)
        {
            self.library_error("Не удалось снять дизлайк", error);
            self.dislikes.failed += 1;
        }
    }

    pub(super) fn finish_dislike(
        &mut self,
        key: String,
        desired: bool,
        result: Result<bool, String>,
    ) -> Task<Message> {
        if !desired && self.dislikes.queue.front() == Some(&key) {
            self.dislikes.queue.pop_front();
            if matches!(result, Ok(false)) {
                self.delete_dislike(key);
            } else {
                self.dislikes.failed += 1;
            }
            return self.next_removal();
        }
        if let Err(error) = result {
            self.note(format!("Оценка изменена только в плеере ({error})"));
        } else if desired {
            self.note("Дизлайк поставлен");
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::accounts::Action;
    use crate::model::{AccountProfile, SOUNDCLOUD_OWNER, YOUTUBE_OWNER, demo_tracks};

    #[test]
    fn dislike_rows_play_the_displayed_tracks_and_reset_scroll() {
        let mut app = App::new(true);
        app.test_set_page(crate::model::Page::Music);
        for track in demo_tracks().into_iter().take(2) {
            drop(app.handle(Message::Dislike(track)));
        }
        app.track_viewport = (30, 10);
        drop(app.handle(Message::ShowDislikes(true)));
        assert_eq!(app.track_viewport, (0, 0));
        assert!(app.is_mixed_track_list());
        let second = app.music_view().disliked_tracks[1].track.clone();
        assert!(app.page_tracks().nth(1).unwrap().same(&second));
        drop(app.handle(Message::PlayList(app.page(), Some(1))));
        assert!(app.track.as_ref().unwrap().same(&second));
        assert!(app.is_disliked(&second));
        drop(app.handle(Message::ShowDislikes(false)));
        assert!(app.page_tracks().next().is_none());
    }

    #[test]
    fn clear_waits_for_youtube_and_keeps_failed_ratings_for_retry() {
        let mut app = App::new(true);
        let mut youtube = demo_tracks().remove(0);
        youtube.owner = YOUTUBE_OWNER.into();
        let mut local = youtube.clone();
        local.owner = SOUNDCLOUD_OWNER.into();
        let db = app.library.as_ref().unwrap();
        db.set_disliked(&local, true, false).unwrap();
        db.set_disliked(&youtube, true, true).unwrap();
        app.refresh_library();
        drop(app.handle(Message::ShowDislikes(true)));
        assert!(app.music_view().show_dislikes);
        drop(app.handle(Message::ClearDislikes));
        assert!(app.is_disliked(&youtube));
        assert!(!app.is_disliked(&local));

        app.accounts.youtube = Some(crate::youtube::Connection {
            headers: serde_json::json!({}),
            profile: AccountProfile {
                name: "YT".into(),
                artwork: None,
            },
        });
        let generation = app.accounts.youtube_generation;
        let response = |result| {
            Message::Accounts(Action::SongDislikeLoaded(
                generation,
                youtube.id.clone(),
                false,
                result,
            ))
        };
        drop(app.handle(Message::ClearDislikes));
        assert!(app.music_view().removing);
        assert!(app.is_disliked(&youtube));
        drop(app.handle(response(Err("offline".into()))));
        assert!(app.is_disliked(&youtube));
        assert!(!app.music_view().removing);
        drop(app.handle(Message::Dislike(youtube.clone())));
        assert!(
            app.accounts
                .youtube_ratings
                .youtube_dislike_pending(&youtube.id)
        );
        drop(app.handle(response(Ok(false))));
        assert!(app.music_view().disliked_tracks.is_empty());
        assert!(
            app.library
                .as_ref()
                .unwrap()
                .wave_taste()
                .unwrap()
                .disliked_keys
                .is_empty()
        );
    }
}

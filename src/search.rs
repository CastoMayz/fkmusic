use std::collections::HashSet;

use crate::model::{
    Platform, SearchKind, SearchResults, Track, VkArtist, VkPlaylist, deduplicate_tracks,
    normalize_artist,
};

pub const TRACK_PREVIEW: usize = 4;
pub const CARD_PREVIEW: usize = 3;

pub struct Section<T> {
    items: Vec<T>,
    loading: bool,
    error: Option<String>,
    expanded: bool,
    slots: Vec<Vec<T>>,
    pending_slots: usize,
    errors: Vec<String>,
}

impl<T> Default for Section<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            loading: false,
            error: None,
            expanded: false,
            slots: Vec::new(),
            pending_slots: 0,
            errors: Vec::new(),
        }
    }
}

impl<T> Section<T> {
    pub fn visible(&self, preview: usize) -> &[T] {
        if self.expanded {
            &self.items
        } else {
            &self.items[..self.items.len().min(preview)]
        }
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn toggle(&mut self) {
        self.expanded = !self.expanded;
    }

    pub fn enrich_items(&mut self, mut apply: impl FnMut(&mut T)) {
        for item in &mut self.items {
            apply(item);
        }
    }

    #[cfg(test)]
    pub fn set_items(&mut self, items: Vec<T>) {
        self.items = items;
    }

    fn reset_loading(&mut self, slot_count: usize) {
        self.items.clear();
        self.error = None;
        self.errors.clear();
        self.expanded = false;
        self.pending_slots = slot_count;
        self.loading = slot_count > 0;
        self.slots = (0..slot_count).map(|_| Vec::new()).collect();
    }

    fn cancel(&mut self) {
        self.loading = false;
        self.pending_slots = 0;
    }

    fn complete_slot_with(
        &mut self,
        slot: usize,
        items: Result<Vec<T>, String>,
        rebuild: impl FnOnce(&[Vec<T>]) -> Vec<T>,
    ) {
        self.pending_slots = self.pending_slots.saturating_sub(1);
        match items {
            Ok(values) => {
                if slot < self.slots.len() {
                    self.slots[slot] = values;
                }
            }
            Err(message) => self.errors.push(message),
        }
        self.items = rebuild(&self.slots);
        self.loading = self.pending_slots > 0;
        if self.pending_slots == 0 && self.items.is_empty() {
            self.error = self.errors.first().cloned();
        } else {
            self.error = None;
        }
    }
}

#[derive(Default)]
pub struct SearchSections {
    pub tracks: Section<Track>,
    pub artists: Section<VkArtist>,
    pub playlists: Section<VkPlaylist>,
}

impl SearchSections {
    pub fn loading(kinds: &[SearchKind]) -> Self {
        Self::loading_multi(
            usize::from(kinds.contains(&SearchKind::Tracks)),
            usize::from(kinds.contains(&SearchKind::Artists)),
            usize::from(kinds.contains(&SearchKind::Playlists)),
        )
    }

    pub fn loading_multi(
        tracks_slots: usize,
        artists_slots: usize,
        playlists_slots: usize,
    ) -> Self {
        let mut sections = Self::default();
        sections.tracks.reset_loading(tracks_slots);
        sections.artists.reset_loading(artists_slots);
        sections.playlists.reset_loading(playlists_slots);
        sections
    }

    pub fn pending(&self) -> bool {
        self.tracks.is_loading() || self.artists.is_loading() || self.playlists.is_loading()
    }

    pub fn cancel(&mut self) {
        self.tracks.cancel();
        self.artists.cancel();
        self.playlists.cancel();
    }

    pub fn toggle(&mut self, kind: SearchKind) {
        match kind {
            SearchKind::Tracks => self.tracks.toggle(),
            SearchKind::Artists => self.artists.toggle(),
            SearchKind::Playlists => self.playlists.toggle(),
        }
    }

    #[cfg(test)]
    pub fn complete(&mut self, kind: SearchKind, result: Result<SearchResults, String>) {
        self.complete_slot(0, kind, result, &Platform::ALL);
    }

    pub fn complete_slot(
        &mut self,
        slot: usize,
        kind: SearchKind,
        result: Result<SearchResults, String>,
        priority: &[Platform],
    ) {
        match kind {
            SearchKind::Tracks => {
                let values = result.map(|res| match res {
                    SearchResults::Tracks(items) => items,
                    _ => Vec::new(),
                });
                self.tracks.complete_slot_with(slot, values, |slots| {
                    if slots.len() <= 1 {
                        slots.first().cloned().unwrap_or_default()
                    } else {
                        deduplicate_tracks(interleave_slots(slots), priority)
                    }
                });
            }
            SearchKind::Artists => {
                let values = result.map(|res| match res {
                    SearchResults::Artists(items) => items,
                    _ => Vec::new(),
                });
                self.artists.complete_slot_with(slot, values, |slots| {
                    if slots.len() <= 1 {
                        return slots.first().cloned().unwrap_or_default();
                    }
                    let mut seen = HashSet::new();
                    interleave_slots(slots)
                        .into_iter()
                        .filter(|artist| {
                            seen.insert((
                                artist.platform,
                                artist.id.clone(),
                                normalize_artist(&artist.name),
                            ))
                        })
                        .collect()
                });
            }
            SearchKind::Playlists => {
                let values = result.map(|res| match res {
                    SearchResults::Playlists(items) => items,
                    _ => Vec::new(),
                });
                self.playlists.complete_slot_with(slot, values, |slots| {
                    if slots.len() <= 1 {
                        return slots.first().cloned().unwrap_or_default();
                    }
                    let mut seen = HashSet::new();
                    interleave_slots(slots)
                        .into_iter()
                        .filter(|playlist| {
                            seen.insert((
                                playlist.platform(),
                                playlist.owner.clone(),
                                playlist.id.clone(),
                            ))
                        })
                        .collect()
                });
            }
        }
    }
}

fn interleave_slots<T: Clone>(slots: &[Vec<T>]) -> Vec<T> {
    let max_len = slots.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::with_capacity(slots.iter().map(Vec::len).sum());
    for idx in 0..max_len {
        for slot in slots {
            if let Some(item) = slot.get(idx) {
                out.push(item.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SOUNDCLOUD_OWNER, YOUTUBE_OWNER, demo_tracks};

    fn test_track(owner: &str, id: &str, artist: &str, title: &str, seconds: u32) -> Track {
        Track {
            owner: owner.into(),
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            seconds,
            subtitle: None,
            artwork: None,
            artwork_alternates: Vec::new(),
            album: None,
            vk_liked: None,
            release_id: None,
            artists: Vec::new(),
            playlist_item_id: None,
        }
    }

    #[test]
    fn track_results_can_expand_without_waiting_for_other_sections() {
        let mut sections = SearchSections::loading(&[
            SearchKind::Tracks,
            SearchKind::Artists,
            SearchKind::Playlists,
        ]);
        let tracks: Vec<_> = demo_tracks()
            .into_iter()
            .cycle()
            .take(TRACK_PREVIEW + 2)
            .collect();
        sections.complete(SearchKind::Tracks, Ok(SearchResults::Tracks(tracks)));
        assert!(sections.pending());
        assert_eq!(sections.tracks.visible(TRACK_PREVIEW).len(), TRACK_PREVIEW);
        sections.toggle(SearchKind::Tracks);
        assert_eq!(
            sections.tracks.visible(TRACK_PREVIEW).len(),
            TRACK_PREVIEW + 2
        );
        sections.complete(SearchKind::Artists, Err("offline".into()));
        assert_eq!(sections.artists.error(), Some("offline"));
        assert!(sections.playlists.is_loading());
        sections.cancel();
        assert!(!sections.pending());
        assert_eq!(
            sections.tracks.visible(TRACK_PREVIEW).len(),
            TRACK_PREVIEW + 2
        );
    }

    #[test]
    fn multi_slot_search_merges_deduplicates_and_tolerates_partial_errors() {
        let mut sections = SearchSections::loading_multi(3, 1, 2);
        let vk_track = test_track("1", "10", "Artist", "Shared Song", 200);
        let yt_shared = test_track(YOUTUBE_OWNER, "yt1", "Artist", "Shared Song (Audio)", 202);
        let yt_unique = test_track(YOUTUBE_OWNER, "yt2", "Other", "YT Only", 190);
        let sc_unique = test_track(SOUNDCLOUD_OWNER, "sc1", "Indie", "SC Only", 180);

        sections.complete_slot(
            0,
            SearchKind::Tracks,
            Ok(SearchResults::Tracks(vec![vk_track.clone()])),
            &Platform::ALL,
        );
        assert!(sections.tracks.is_loading());
        assert_eq!(sections.tracks.len(), 1);

        sections.complete_slot(
            1,
            SearchKind::Tracks,
            Ok(SearchResults::Tracks(vec![yt_shared, yt_unique.clone()])),
            &Platform::ALL,
        );
        assert!(sections.tracks.is_loading());

        sections.complete_slot(
            2,
            SearchKind::Tracks,
            Err("timeout".into()),
            &Platform::ALL,
        );
        assert!(!sections.tracks.is_loading());
        assert_eq!(sections.tracks.error(), None);
        assert_eq!(sections.tracks.len(), 2);
        assert!(sections.tracks.visible(usize::MAX)[0].same(&vk_track));
        assert!(sections.tracks.visible(usize::MAX)[1].same(&yt_unique));

        let mut all_fail = SearchSections::loading_multi(2, 0, 0);
        all_fail.complete_slot(0, SearchKind::Tracks, Err("err1".into()), &Platform::ALL);
        all_fail.complete_slot(1, SearchKind::Tracks, Err("err2".into()), &Platform::ALL);
        assert!(!all_fail.tracks.is_loading());
        assert_eq!(all_fail.tracks.error(), Some("err1"));

        let mut with_sc = SearchSections::loading_multi(2, 0, 0);
        with_sc.complete_slot(
            0,
            SearchKind::Tracks,
            Ok(SearchResults::Tracks(vec![vk_track])),
            &Platform::ALL,
        );
        with_sc.complete_slot(
            1,
            SearchKind::Tracks,
            Ok(SearchResults::Tracks(vec![sc_unique.clone()])),
            &Platform::ALL,
        );
        assert_eq!(with_sc.tracks.len(), 2);
        assert!(with_sc.tracks.visible(usize::MAX)[1].same(&sc_unique));
    }
}

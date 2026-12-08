use crate::source::{SearchKind, SearchResults, Track, VkArtist, VkPlaylist};

pub const TRACK_PREVIEW: usize = 4;
pub const CARD_PREVIEW: usize = 3;

pub struct Section<T> {
    pub items: Vec<T>,
    pub loading: bool,
    pub error: Option<String>,
    pub expanded: bool,
}

impl<T> Default for Section<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            loading: false,
            error: None,
            expanded: false,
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
}

#[derive(Default)]
pub struct SearchSections {
    pub tracks: Section<Track>,
    pub artists: Section<VkArtist>,
    pub playlists: Section<VkPlaylist>,
}

impl SearchSections {
    pub fn loading(kinds: &[SearchKind]) -> Self {
        let mut sections = Self::default();
        sections.tracks.loading = kinds.contains(&SearchKind::Tracks);
        sections.artists.loading = kinds.contains(&SearchKind::Artists);
        sections.playlists.loading = kinds.contains(&SearchKind::Playlists);
        sections
    }

    pub fn pending(&self) -> bool {
        self.tracks.loading || self.artists.loading || self.playlists.loading
    }

    pub fn cancel(&mut self) {
        self.tracks.loading = false;
        self.artists.loading = false;
        self.playlists.loading = false;
    }

    pub fn toggle(&mut self, kind: SearchKind) {
        let expanded = match kind {
            SearchKind::Tracks => &mut self.tracks.expanded,
            SearchKind::Artists => &mut self.artists.expanded,
            SearchKind::Playlists => &mut self.playlists.expanded,
        };
        *expanded = !*expanded;
    }

    pub fn complete(&mut self, kind: SearchKind, result: Result<SearchResults, String>) {
        let error = match kind {
            SearchKind::Tracks => {
                self.tracks.loading = false;
                &mut self.tracks.error
            }
            SearchKind::Artists => {
                self.artists.loading = false;
                &mut self.artists.error
            }
            SearchKind::Playlists => {
                self.playlists.loading = false;
                &mut self.playlists.error
            }
        };
        match result {
            Ok(SearchResults::Tracks(items)) => self.tracks.items = items,
            Ok(SearchResults::Artists(items)) => self.artists.items = items,
            Ok(SearchResults::Playlists(items)) => self.playlists.items = items,
            Err(message) => *error = Some(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::demo_tracks;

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
        assert_eq!(sections.artists.error.as_deref(), Some("offline"));
        assert!(sections.playlists.loading);
        sections.cancel();
        assert!(!sections.pending());
        assert_eq!(
            sections.tracks.visible(TRACK_PREVIEW).len(),
            TRACK_PREVIEW + 2
        );
    }
}

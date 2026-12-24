//! Local ratings snapshot. A release and its library copy can have different keys.
use crate::{
    library::Library,
    model::{DislikedTrack, Track},
};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Ratings {
    favorites: Vec<Track>,
    liked: HashSet<String>,
    suppressed: HashSet<String>,
    dislikes: Vec<DislikedTrack>,
    disliked: HashSet<String>,
}

pub(super) struct RatingRows<'a> {
    pub(super) favorites: &'a [Track],
    pub(super) dislikes: &'a [DislikedTrack],
}

fn matches(keys: &HashSet<String>, track: &Track) -> bool {
    keys.contains(&track.vk_key())
        || track
            .release_id
            .as_ref()
            .is_some_and(|id| keys.contains(id))
}

impl Ratings {
    pub(super) fn load(library: &Library) -> rusqlite::Result<Self> {
        let favorites = library.favorite_tracks()?;
        let suppressed = library.suppressed_likes()?;
        let dislikes = library.disliked_tracks()?;
        Ok(Self {
            liked: favorites.iter().map(Track::vk_key).collect(),
            disliked: dislikes
                .iter()
                .map(|entry| entry.track_key.clone())
                .collect(),
            favorites,
            suppressed,
            dislikes,
        })
    }

    pub(super) fn rows(&self) -> RatingRows<'_> {
        RatingRows {
            favorites: &self.favorites,
            dislikes: &self.dislikes,
        }
    }

    pub(super) fn liked_key(&self, key: &str) -> bool {
        self.liked.contains(key)
    }
    pub(super) fn suppressed_key(&self, key: &str) -> bool {
        self.suppressed.contains(key)
    }
    pub(super) fn likes(&self, track: &Track) -> bool {
        matches(&self.liked, track)
    }
    pub(super) fn suppresses(&self, track: &Track) -> bool {
        matches(&self.suppressed, track)
    }
    pub(super) fn dislikes_track(&self, track: &Track) -> bool {
        matches(&self.disliked, track)
    }

    pub(super) fn dislike_key(&self, track: &Track) -> String {
        let key = track.vk_key();
        track
            .release_id
            .as_ref()
            .filter(|id| self.disliked.contains(*id) && !self.disliked.contains(&key))
            .cloned()
            .unwrap_or(key)
    }

    pub(super) fn remove_dislike(&mut self, library: &Library, key: &str) -> rusqlite::Result<()> {
        library.remove_disliked_key(key)?;
        // Keep displayed rows stable until the batch finishes and the library reloads.
        self.disliked.remove(key);
        Ok(())
    }

    pub(super) fn set_suppressed(&mut self, library: &Library, key: &str, suppressed: bool) {
        if library.set_suppressed_like(key, suppressed).is_ok() {
            if suppressed {
                self.suppressed.insert(key.to_owned());
            } else {
                self.suppressed.remove(key);
            }
        }
    }

    pub(super) fn import(&self, library: &Library, tracks: &[Track]) -> rusqlite::Result<usize> {
        library.import_favorites(tracks, &self.suppressed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_dislike_precedes_release_alias_during_removal() {
        let mut track = crate::model::demo_tracks().remove(0);
        track.release_id = Some("release".into());
        let mut ratings = Ratings::default();
        ratings.disliked.insert("release".into());
        assert!(ratings.dislikes_track(&track));
        assert_eq!(ratings.dislike_key(&track), "release");
        ratings.disliked.insert(track.vk_key());
        assert_eq!(ratings.dislike_key(&track), track.vk_key());
    }
}

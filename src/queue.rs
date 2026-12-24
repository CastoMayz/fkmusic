use crate::model::{PlaybackCollection, Repeat, Track};

pub enum RepeatChange {
    Cycle,
    Set(Repeat),
}

struct Item {
    position: usize,
    manual: bool,
    track: Track,
    collection: Option<PlaybackCollection>,
}

#[derive(Default)]
pub struct Queue {
    upcoming: Vec<Item>,
    earlier: Vec<Item>,
    history: Vec<Item>,
    current: Option<Item>,
    next_position: usize,
    repeat: Repeat,
    shuffle: bool,
}

impl Queue {
    pub fn tracks(&self) -> impl ExactSizeIterator<Item = &Track> {
        self.upcoming.iter().map(|item| &item.track)
    }

    pub fn len(&self) -> usize {
        self.upcoming.len()
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn change_repeat(&mut self, change: RepeatChange) {
        self.repeat = match change {
            RepeatChange::Cycle => self.repeat.cycle(),
            RepeatChange::Set(mode) => mode,
        };
    }

    pub fn is_repeat_one(&self) -> bool {
        self.repeat == Repeat::One
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        if self.shuffle != shuffle {
            self.toggle_shuffle();
        }
    }

    pub fn next_track(&self) -> Option<&Track> {
        self.tracks().next()
    }

    pub fn previous_track(&self) -> Option<&Track> {
        self.history
            .last()
            .or_else(|| self.earlier.last())
            .map(|item| &item.track)
    }

    pub fn current_collection(&self, track: &Track) -> Option<&PlaybackCollection> {
        self.current
            .as_ref()
            .filter(|item| item.track.same(track))
            .and_then(|item| item.collection.as_ref())
    }

    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty() || !self.earlier.is_empty()
    }

    pub fn previous(&mut self) -> Option<Track> {
        let item = self.history.pop().or_else(|| self.earlier.pop())?;
        let track = item.track.clone();
        if let Some(current) = self.current.replace(item) {
            self.upcoming.insert(0, current);
        }
        Some(track)
    }

    pub fn start(
        &mut self,
        tracks: Vec<Track>,
        selected: usize,
        collection: Option<PlaybackCollection>,
    ) -> Option<Track> {
        if selected >= tracks.len() {
            return None;
        }
        self.upcoming.retain(|item| item.manual);
        self.earlier.clear();
        self.history.clear();
        self.current = None;
        let mut items: Vec<_> = tracks
            .into_iter()
            .map(|track| self.item(track, false, collection.clone()))
            .collect();
        let later = items.split_off(selected + 1);
        self.current = items.pop();
        self.earlier = items;
        self.upcoming.extend(later);
        self.order_upcoming();
        self.current.as_ref().map(|item| item.track.clone())
    }

    pub fn enqueue(&mut self, track: Track, collection: Option<PlaybackCollection>) {
        let item = self.item(track, true, collection);
        let index = self.upcoming.iter().take_while(|item| item.manual).count();
        self.upcoming.insert(index, item);
    }

    pub fn extend(&mut self, tracks: Vec<Track>) {
        let index = self.upcoming.len();
        for track in tracks {
            let item = self.item(track, false, None);
            self.upcoming.push(item);
        }
        if self.shuffle {
            fastrand::shuffle(&mut self.upcoming[index..]);
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.len() {
            self.upcoming.remove(index);
        }
    }

    pub fn play(&mut self, index: usize) -> Option<Track> {
        if index >= self.len() {
            return None;
        }
        let item = self.upcoming.remove(index);
        let track = item.track.clone();
        if let Some(previous) = self.current.replace(item) {
            self.history.push(previous);
        }
        Some(track)
    }

    pub fn can_advance(&self, repeat: bool) -> bool {
        !self.upcoming.is_empty()
            || (repeat
                && self.repeat == Repeat::All
                && (self.current.is_some() || !self.history.is_empty() || !self.earlier.is_empty()))
    }

    pub fn advance(&mut self, repeat: bool) -> Option<Track> {
        if self.upcoming.is_empty() && repeat && self.repeat == Repeat::All {
            let previous = self.current.take();
            let previous_position = previous.as_ref().map(|item| item.position);
            self.upcoming.append(&mut self.history);
            self.upcoming.append(&mut self.earlier);
            self.upcoming.extend(previous);
            self.order_upcoming();
            if self.shuffle
                && self.len() > 1
                && Some(self.upcoming[0].position) == previous_position
            {
                let index = fastrand::usize(1..self.len());
                self.upcoming.swap(0, index);
            }
        }
        self.play(0)
    }

    pub fn discard_current(&mut self) {
        self.current = None;
    }

    pub fn limit_history(&mut self, limit: usize) {
        let excess = self.history.len().saturating_sub(limit);
        self.history.drain(..excess);
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.order_upcoming();
    }

    pub fn retain(&mut self, keep: impl Fn(&Track) -> bool) {
        self.upcoming.retain(|item| keep(&item.track));
        self.history.retain(|item| keep(&item.track));
        self.earlier.retain(|item| keep(&item.track));
        if self.current.as_ref().is_some_and(|item| !keep(&item.track)) {
            self.current = None;
        }
    }

    pub fn retain_upcoming(&mut self, keep: impl Fn(&Track) -> bool) {
        self.upcoming.retain(|item| keep(&item.track));
    }

    fn item(&mut self, track: Track, manual: bool, collection: Option<PlaybackCollection>) -> Item {
        let position = self.next_position;
        self.next_position += 1;
        Item {
            position,
            manual,
            track,
            collection,
        }
    }

    fn order_upcoming(&mut self) {
        self.upcoming
            .sort_by_key(|item| (!item.manual, item.position));
        if self.shuffle {
            self.upcoming.append(&mut self.earlier);
            let index = self.upcoming.iter().take_while(|item| item.manual).count();
            fastrand::shuffle(&mut self.upcoming[index..]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::demo_tracks;

    #[test]
    fn selection_moves_forward_then_repeat_wraps_to_the_first_track() {
        let tracks = demo_tracks();
        let mut queue = Queue::default();
        assert!(
            queue
                .start(tracks.clone(), 1, None)
                .unwrap()
                .same(&tracks[1])
        );
        assert!(queue.advance(true).unwrap().same(&tracks[2]));
        assert!(queue.advance(true).is_none());
        queue.change_repeat(RepeatChange::Set(Repeat::All));
        for expected in &tracks {
            assert!(queue.advance(true).unwrap().same(expected));
        }
    }

    #[test]
    fn shuffle_includes_unplayed_earlier_tracks_and_restores_order() {
        let tracks = demo_tracks();
        let mut queue = Queue::default();
        queue.start(tracks.clone(), 1, None);
        queue.toggle_shuffle();
        assert_eq!(queue.len(), 2);
        assert!(queue.tracks().all(|track| !track.same(&tracks[1])));
        queue.toggle_shuffle();
        assert!(queue.advance(false).unwrap().same(&tracks[0]));
        assert!(queue.advance(false).unwrap().same(&tracks[2]));
        assert!(queue.advance(false).is_none());
    }

    #[test]
    fn manual_requests_keep_priority_and_failed_tracks_are_not_repeated() {
        let tracks = demo_tracks();
        let mut queue = Queue::default();
        queue.enqueue(tracks[2].clone(), None);
        queue.start(tracks[..2].to_vec(), 0, None);
        queue.discard_current();
        assert!(queue.advance(false).unwrap().same(&tracks[2]));
        assert!(queue.advance(false).unwrap().same(&tracks[1]));
        assert!(queue.advance(false).is_none());
        queue.change_repeat(RepeatChange::Set(Repeat::All));
        assert!(queue.advance(true).unwrap().same(&tracks[2]));
        assert!(queue.advance(true).unwrap().same(&tracks[1]));
    }

    #[test]
    fn previous_restores_the_actual_playback_order() {
        let tracks = demo_tracks();
        let mut queue = Queue::default();
        queue.enqueue(tracks[2].clone(), Some(PlaybackCollection::Local(2)));
        queue.start(tracks[..2].to_vec(), 0, Some(PlaybackCollection::Local(1)));
        let queued = queue.play(0).unwrap();
        assert!(queued.same(&tracks[2]));
        assert!(matches!(
            queue.current_collection(&queued),
            Some(PlaybackCollection::Local(2))
        ));
        let previous = queue.previous().unwrap();
        assert!(previous.same(&tracks[0]));
        assert!(matches!(
            queue.current_collection(&previous),
            Some(PlaybackCollection::Local(1))
        ));
        assert!(queue.advance(false).unwrap().same(&tracks[2]));
        assert!(queue.advance(false).unwrap().same(&tracks[1]));
    }

    #[test]
    fn previous_track_reads_earlier_and_history_without_mutating_queue() {
        let tracks = demo_tracks();
        let mut queue = Queue::default();
        assert!(queue.previous_track().is_none());

        queue.start(tracks.clone(), 1, None);
        assert!(queue.previous_track().unwrap().same(&tracks[0]));
        assert!(queue.next_track().unwrap().same(&tracks[2]));

        assert!(queue.advance(false).unwrap().same(&tracks[2]));
        assert!(queue.previous_track().unwrap().same(&tracks[1]));
    }
}

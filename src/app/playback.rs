use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{Task, futures::SinkExt, task::Handle};
use tokio::sync::oneshot;

use crate::{
    audio::{Audio, AudioMeter},
    desktop::media::{LoopStatus, MediaEvent, MediaState, MediaTrack, PlaybackStatus},
    library::{LastPlayback, SavedVolume},
    model::{
        Platform, PlaybackCollection, PlayerScreen, Repeat, SkipDirection, Track, WaveCategory,
        WaveSettings, WaveSource, WaveTaste, canonical_track_key, normalize_artist,
        tracks_equivalent, unified_wave_settings,
    },
    source::wave::{UnifiedWaveRequest, track_blocked_from_wave},
    tray,
};

use super::{
    App, Message,
    transition::{PlayerTransition, TrackSlide},
};

const REFRESH_WINDOW: Duration = Duration::from_secs(18);

/// A cancelled worker may still have messages queued in iced.
#[derive(Default)]
pub(super) struct StreamSession {
    generation: u64,
    worker: Option<Handle>,
}

impl StreamSession {
    pub(super) fn generation(&self) -> u64 { self.generation }

    fn cancel(&mut self) {
        if let Some(task) = self.worker.take() { task.abort(); }
        self.generation = self.generation.wrapping_add(1);
    }

    fn finish(&mut self, id: u64) -> bool {
        if id != self.generation { return false; }
        self.worker = None;
        true
    }
}

pub(super) struct StreamPreparation {
    track: Track,
    requested: Instant,
    ready: oneshot::Receiver<Option<Track>>,
    _task: Handle,
}

#[derive(Default)]
pub(super) struct AdjacentPreparations {
    next: Option<StreamPreparation>,
    previous: Option<StreamPreparation>,
}

impl AdjacentPreparations {
    pub(super) fn clear(&mut self) {
        self.next = None;
        self.previous = None;
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.next.is_none() && self.previous.is_none()
    }

    fn take_matching(&mut self, track: &Track) -> Option<StreamPreparation> {
        if self
            .next
            .as_ref()
            .is_some_and(|preparation| preparation.track.same(track))
        {
            self.next.take()
        } else if self
            .previous
            .as_ref()
            .is_some_and(|preparation| preparation.track.same(track))
        {
            self.previous.take()
        } else {
            None
        }
    }
}

#[derive(Clone)]
pub enum WaveAction {
    SelectSource(WaveSource),
    ToggleSettings,
    LoadSettings(WaveSource),
    SettingsLoaded(WaveSource, u64, Result<WaveSettings, String>),
    ToggleOption {
        source: WaveSource,
        category: String,
        option: String,
    },
    ResetOptions(WaveSource),
    Start,
}

#[derive(Clone)]
pub(super) struct SeenTrack {
    pub(super) owner: String,
    pub(super) id: String,
    pub(super) canonical: String,
}

impl SeenTrack {
    fn from_track(track: &Track) -> Self {
        Self {
            owner: track.owner.clone(),
            id: track.id.clone(),
            canonical: canonical_track_key(track),
        }
    }

    fn matches(&self, track: &Track) -> bool {
        (self.owner == track.owner && self.id == track.id) || {
            let key = canonical_track_key(track);
            !key.is_empty() && key == self.canonical
        }
    }
}

#[derive(Default)]
pub(super) struct Mix {
    pub(super) request: Option<Handle>,
    pub(super) generation: u64,
    pub(super) active: bool,
    pub(super) waiting: bool,
    pub(super) source: WaveSource,
    pub(super) seed: Option<Track>,
    pub(super) active_options: BTreeMap<String, Vec<String>>,
    pub(super) active_fk_platforms: Vec<Platform>,
    pub(super) seen: VecDeque<SeenTrack>,
    pub(super) error: Option<String>,
}

#[derive(Default)]
pub(super) struct WavePlatformTuning {
    pub(super) settings: Option<WaveSettings>,
    pub(super) selected: BTreeMap<String, Vec<String>>,
    pub(super) request: Option<Handle>,
    pub(super) generation: u64,
    pub(super) error: Option<String>,
    pub(super) user_modified: bool,
}

#[derive(Default)]
pub(super) struct WaveTuning {
    pub(super) open: bool,
    pub(super) sources: HashMap<WaveSource, WavePlatformTuning>,
}

impl WaveTuning {
    pub(super) fn ensure_fk(&mut self) {
        let entry = self.sources.entry(WaveSource::Fk).or_default();
        if entry.settings.is_none() {
            entry.settings = Some(unified_wave_settings());
            entry.error = None;
        }
    }

    pub(super) fn get(&self, source: WaveSource) -> Option<&WavePlatformTuning> {
        self.sources.get(&source)
    }

    pub(super) fn categories(&self, source: WaveSource) -> &[WaveCategory] {
        self.sources
            .get(&source)
            .and_then(|entry| entry.settings.as_ref())
            .map_or(&[], |settings| settings.categories.as_slice())
    }

    pub(super) fn selected(&self, source: WaveSource) -> Option<&BTreeMap<String, Vec<String>>> {
        self.sources.get(&source).map(|entry| &entry.selected)
    }

    pub(super) fn selected_clone(&self, source: WaveSource) -> BTreeMap<String, Vec<String>> {
        self.sources
            .get(&source)
            .map(|entry| entry.selected.clone())
            .unwrap_or_default()
    }

    pub(super) fn mix_id(&self, source: WaveSource) -> Option<String> {
        self.sources
            .get(&source)
            .and_then(|entry| entry.settings.as_ref())
            .and_then(|settings| settings.mix_id.clone())
    }

    pub(super) fn invalidate(&mut self, source: WaveSource) {
        if let Some(entry) = self.sources.get_mut(&source) {
            if let Some(handle) = entry.request.take() {
                handle.abort();
            }
            entry.generation = entry.generation.wrapping_add(1);
            entry.settings = if source.is_fk() {
                Some(unified_wave_settings())
            } else {
                None
            };
            entry.error = None;
        }
    }

    pub(super) fn clear_source(&mut self, source: WaveSource) {
        if let Some(mut entry) = self.sources.remove(&source)
            && let Some(handle) = entry.request.take()
        {
            handle.abort();
        }
    }
}

impl App {
    pub(super) fn tray_snapshot(&self, icon: crate::desktop::IconVariant) -> tray::Playback {
        tray::Playback {
            playing: self.audio.as_ref().is_some_and(|audio| !audio.paused()),
            can_toggle: self
                .player_track()
                .is_some_and(|track| self.can_play(track)),
            can_go_back: self.queue.can_go_back() || self.track.is_some(),
            can_advance: self.can_next(),
            icon,
        }
    }

    pub(crate) fn media_snapshot(&self) -> MediaState {
        let status = match &self.audio {
            Some(audio) if !audio.paused() => PlaybackStatus::Playing,
            Some(_) => PlaybackStatus::Paused,
            None => PlaybackStatus::Stopped,
        };
        let track = self.player_track().map(|track| {
            let mut artists: Vec<String> = track
                .artists
                .iter()
                .map(|artist| artist.name.trim())
                .filter(|name| !name.is_empty())
                .map(ToOwned::to_owned)
                .collect();
            if artists.is_empty() && !track.artist.trim().is_empty() {
                artists.push(track.artist.trim().to_owned());
            }
            MediaTrack {
                key: format!("{}_{}", track.owner, track.id),
                title: track.title.clone(),
                artists,
                album: track.album.as_ref().map(|album| album.title.clone()),
                artwork_url: track.artwork.clone(),
                duration: Duration::from_secs(track.seconds.into()),
            }
        });
        let busy_auth = self.login.busy();
        MediaState {
            status,
            buffering: self.audio.as_ref().is_some_and(Audio::buffering),
            position: self.player_position(),
            position_at: Instant::now(),
            seek_generation: self.media_seek_generation,
            track,
            can_play: !busy_auth
                && self
                    .player_track()
                    .is_some_and(|track| self.can_play(track)),
            can_pause: !busy_auth && self.audio.is_some(),
            can_go_previous: !busy_auth && (self.queue.can_go_back() || self.track.is_some()),
            can_go_next: !busy_auth && self.can_next(),
            can_seek: !busy_auth
                && self
                    .player_track()
                    .is_some_and(|track| track.seconds > 0),
            volume: f64::from(self.levels.volume),
            shuffle: self.queue.shuffle(),
            loop_status: match self.queue.repeat() {
                Repeat::Off => LoopStatus::None,
                Repeat::One => LoopStatus::Track,
                Repeat::All => LoopStatus::Playlist,
            },
        }
    }

    pub(super) fn handle_media(&mut self, event: MediaEvent) -> Task<Message> {
        match event {
            MediaEvent::Raise => self.show_window(),
            MediaEvent::Quit => {
                self.checkpoint_playback(true);
                self.persist_volume();
                iced::exit()
            }
            MediaEvent::SetVolume(volume) => {
                self.set_volume(volume.clamp(0.0, 1.0));
                self.persist_volume();
                Task::none()
            }
            MediaEvent::SetShuffle(enabled) => {
                self.queue.set_shuffle(enabled);
                Task::none()
            }
            MediaEvent::SetLoopStatus(status) => {
                let repeat = match status {
                    LoopStatus::None => Repeat::Off,
                    LoopStatus::Track => Repeat::One,
                    LoopStatus::Playlist => Repeat::All,
                };
                self.queue.change_repeat(crate::queue::RepeatChange::Set(repeat));
                Task::none()
            }
            MediaEvent::Play
            | MediaEvent::Pause
            | MediaEvent::PlayPause
            | MediaEvent::Stop
            | MediaEvent::Previous
            | MediaEvent::Next
            | MediaEvent::SeekOffset(_)
            | MediaEvent::SetPosition(_)
                if self.login.busy() =>
            {
                Task::none()
            }
            MediaEvent::Play => {
                if let Some(audio) = &self.audio {
                    audio.play();
                    self.checkpoint_playback(true);
                    Task::none()
                } else if let Some(saved) = self.last_playback.clone()
                    && self.can_play(&saved.track)
                {
                    self.queue
                        .start(vec![saved.track.clone()], 0, saved.collection);
                    self.clear_mix();
                    self.play(saved.track, saved.position, false, None)
                } else {
                    Task::none()
                }
            }
            MediaEvent::Pause => {
                if let Some(audio) = &self.audio {
                    audio.pause();
                    self.checkpoint_playback(true);
                }
                Task::none()
            }
            MediaEvent::PlayPause => {
                if self.audio.is_some()
                    || self
                        .last_playback
                        .as_ref()
                        .is_some_and(|saved| self.can_play(&saved.track))
                {
                    self.handle(Message::Toggle)
                } else {
                    Task::none()
                }
            }
            MediaEvent::Stop => {
                if self.track.is_some() || self.audio.is_some() {
                    self.handle(Message::Stop)
                } else {
                    Task::none()
                }
            }
            MediaEvent::Previous => {
                if self.queue.can_go_back() || self.track.is_some() {
                    self.handle(Message::Previous)
                } else {
                    Task::none()
                }
            }
            MediaEvent::Next => {
                if self.can_next() {
                    self.handle(Message::Next)
                } else {
                    Task::none()
                }
            }
            MediaEvent::SeekOffset(offset_us) => {
                let Some(track) = self.player_track() else {
                    return Task::none();
                };
                let total_secs = track.seconds;
                if total_secs == 0 {
                    return Task::none();
                }
                let duration_us = i64::from(total_secs).saturating_mul(1_000_000);
                let current_us =
                    i64::try_from(self.player_position().as_micros()).unwrap_or(i64::MAX);
                let target_us = current_us.saturating_add(offset_us);
                if target_us >= duration_us && self.can_next() {
                    return self.handle(Message::Next);
                }
                let total = total_secs as f32;
                let target_secs = (target_us.max(0) as f64 / 1_000_000.0) as f32;
                self.seek_preview = Some(target_secs.clamp(0., (total - 0.1).max(0.)));
                self.handle(Message::CommitSeek)
            }
            MediaEvent::SetPosition(position) => {
                let Some(track) = self.player_track() else {
                    return Task::none();
                };
                let total = track.seconds as f32;
                if total <= 0. {
                    return Task::none();
                }
                self.seek_preview = Some(position.as_secs_f32().clamp(0., (total - 0.1).max(0.)));
                self.handle(Message::CommitSeek)
            }
        }
    }

    pub(super) fn play_tracks(
        &mut self,
        tracks: Vec<Track>,
        index: Option<usize>,
        collection: Option<PlaybackCollection>,
    ) -> Task<Message> {
        let index = index.unwrap_or_else(|| {
            if self.queue.shuffle() && !tracks.is_empty() {
                fastrand::usize(..tracks.len())
            } else {
                0
            }
        });
        if tracks.get(index).is_some_and(|track| !self.can_play(track)) {
            self.fail("Подключи ВК в настройках, чтобы слушать этот трек");
            return Task::none();
        }
        if let Some(track) = self.queue.start(tracks, index, collection) {
            self.clear_mix();
            return self.play(track, Duration::ZERO, false, None);
        }
        Task::none()
    }

    pub(super) fn commit_seek(&mut self) -> Task<Message> {
        if let Some(position) = self.seek_preview.take() {
            let position = Duration::from_secs_f32(position);
            if let (Some(track), Some(audio)) = (self.track.clone(), &self.audio) {
                if audio.seek_buffered(position) {
                    self.media_seek_generation = self.media_seek_generation.wrapping_add(1);
                    self.checkpoint_playback(true);
                    return Task::none();
                }
                let paused = audio.paused();
                let hover = self.seek_hover;
                let task = self.play(track, position, paused, None);
                self.seek_hover = hover;
                return task;
            }
            if let Some(saved) = self.last_playback.as_ref() {
                let duration = Duration::from_secs(saved.track.seconds.into());
                self.media_seek_generation = self.media_seek_generation.wrapping_add(1);
                self.save_playback(LastPlayback::new(
                    saved.track.clone(),
                    position.min(duration.saturating_sub(Duration::from_millis(100))),
                    saved.collection.clone(),
                ));
            }
        }
        Task::none()
    }

    pub(super) fn poll_playback(&mut self) -> Task<Message> {
        if self.stream.worker.is_none()
            && let Some(result) = self.audio.as_mut().and_then(Audio::completion)
        {
            return match result {
                Ok(()) => self.next(true),
                Err(error) => self.handle_stream_error(error),
            };
        }
        self.prepare_adjacent_streams()
    }

    pub(super) fn stream_ended(&mut self, id: u64, result: Result<(), String>) -> Task<Message> {
        if !self.stream.finish(id) { return Task::none(); }
        if let Err(error) = result {
            let error = match &mut self.audio {
                Some(audio) => match audio.defer_stream_error(error) {
                    Ok(()) => return Task::none(),
                    Err(error) => error,
                },
                None => error,
            };
            return self.handle_stream_error(error);
        }
        Task::none()
    }

    pub(super) fn stop(&mut self) {
        self.checkpoint_playback(true);
        self.stream.cancel();
        self.audio = None;
        self.track = None;
        self.track_slide = None;
        self.playback_collection = None;
        self.seek_preview = None;
        self.seek_hover = None;
    }

    pub(super) fn save_playback(&mut self, saved: LastPlayback) {
        self.checkpoint_at = Instant::now();
        if let Some(library) = &self.library {
            let _ = library.save_playback(&saved);
        }
        self.last_playback = Some(saved);
    }

    pub(super) fn set_volume(&mut self, volume: f32) {
        self.levels = SavedVolume::new(volume, self.levels.last_audible);
        if let Some(audio) = &self.audio {
            audio.volume(self.levels.volume);
        }
    }

    pub(super) fn persist_volume(&mut self) {
        let current = self.levels;
        if self.saved_volume == current {
            return;
        }
        if let Some(library) = &self.library
            && library.save_volume(current).is_ok()
        {
            self.saved_volume = current;
        }
    }

    pub(super) fn checkpoint_playback(&mut self, force: bool) {
        let (Some(track), Some(audio)) = (&self.track, &self.audio) else {
            return;
        };
        if audio.buffering() && !audio.stream_started() {
            return;
        }
        let position = if audio.finished() {
            Duration::ZERO
        } else {
            audio.position()
        };
        if !force
            && self.last_playback.as_ref().is_some_and(|saved| {
                saved.track.same(track)
                    && (saved.position == position
                        || self.checkpoint_at.elapsed() < Duration::from_secs(2))
            })
        {
            return;
        }
        self.save_playback(LastPlayback::new(
            track.clone(),
            position,
            self.playback_collection.clone(),
        ));
    }

    pub(super) fn player_track(&self) -> Option<&Track> {
        self.track
            .as_ref()
            .or_else(|| self.last_playback.as_ref().map(|saved| &saved.track))
    }

    pub(super) fn player_position(&self) -> Duration {
        self.audio
            .as_ref()
            .map(Audio::position)
            .or_else(|| self.last_playback.as_ref().map(|saved| saved.position))
            .unwrap_or_default()
    }

    pub(super) fn audio_meter(&self) -> Option<Arc<AudioMeter>> {
        self.audio.as_ref().map(Audio::meter)
    }

    pub(crate) fn show_player_screen(&mut self, screen: PlayerScreen) {
        if self.player_screen == screen
            || (matches!(screen, PlayerScreen::Track | PlayerScreen::Lyrics { .. })
                && self.player_track().is_none())
        {
            return;
        }
        self.player_transition =
            PlayerTransition::between(self.player_screen, screen, self.player_transition);
        self.player_screen = screen;
        if matches!(screen, PlayerScreen::Queue { .. }) {
            self.player_queue_viewport = (0, 0);
        }
        self.seek_hover = None;
        self.seek_preview = None;
    }

    pub(super) fn sync_lyrics(&mut self) -> Task<Message> {
        if !matches!(self.player_screen, PlayerScreen::Lyrics { .. }) {
            return Task::none();
        }
        let Some(track) = self.player_track() else {
            return Task::none();
        };
        if !self.lyrics.matches(track) {
            return self
                .lyrics
                .refresh(&self.source, track.clone())
                .map(|(generation, result)| Message::LyricsLoaded(generation, result));
        }
        Task::none()
    }

    pub(super) fn next(&mut self, automatic: bool) -> Task<Message> {
        self.record_track_signal(automatic);
        if automatic
            && self.queue.is_repeat_one()
            && let Some(track) = self.track.clone()
        {
            return self.play(track, Duration::ZERO, false, None);
        }
        if let Some(track) = self.advance_playable(!self.mix.active) {
            return self.play_and_refill(track, Some(SkipDirection::Forward));
        }
        let previous = self.track.clone();
        self.stop();
        if self.mix.request.is_some() {
            self.mix.waiting = true;
            self.note("Загружаем fk волну…");
            return Task::none();
        }
        if self.mix.active {
            self.mix.waiting = true;
            self.note("Загружаем fk волну…");
            return self.load_mix(self.mix.seed.clone(), false);
        }
        if !self.source.is_demo()
            && let Some(seed) = previous
        {
            if self.wave_source.is_fk() {
                self.mix.active = true;
                self.mix.waiting = true;
                self.mix.source = WaveSource::Fk;
                self.mix.active_options.clear();
                self.mix.seed = Some(seed.clone());
                self.mix.seen.push_back(SeenTrack::from_track(&seed));
                self.note("Подбираем похожие треки…");
                return self.load_mix(Some(seed), false);
            }
            if self.source.has_vk_library() && seed.platform().is_vk() {
                self.mix.active = true;
                self.mix.waiting = true;
                self.mix.source = WaveSource::Vk;
                self.mix.active_options.clear();
                self.mix.seed = Some(seed.clone());
                self.mix.seen.push_back(SeenTrack::from_track(&seed));
                self.note("Подбираем похожие треки ВК…");
                return self.load_mix(Some(seed), false);
            }
        }
        self.note("Очередь закончилась");
        Task::none()
    }

    pub(super) fn advance_playable(&mut self, repeat: bool) -> Option<Track> {
        while let Some(track) = self.queue.advance(repeat) {
            if self.can_play(&track) {
                return Some(track);
            }
            self.queue.discard_current();
        }
        None
    }

    pub(super) fn can_next(&self) -> bool {
        self.queue.can_advance(!self.mix.active)
            || self.mix.active
            || (!self.source.is_demo()
                && self.track.as_ref().is_some_and(|track| {
                    self.wave_source.is_fk()
                        || (track.platform().is_vk() && self.source.has_vk_library())
                }))
    }

    pub(super) fn previous(&mut self) -> Task<Message> {
        if let Some(track) = self.queue.previous().or_else(|| self.track.clone()) {
            self.mix.waiting = false;
            return self.play_and_refill(track, Some(SkipDirection::Backward));
        }
        Task::none()
    }

    pub(super) fn record_track_signal(&mut self, automatic: bool) {
        if self.wave_signal_recorded || self.source.is_demo() {
            return;
        }
        let (Some(track), Some(audio), Some(library)) =
            (&self.track, &self.audio, &self.library)
        else {
            return;
        };
        let artist_key = normalize_artist(&track.artist);
        let canonical = canonical_track_key(track);
        if artist_key.is_empty() && canonical.is_empty() {
            return;
        }
        let position = audio.position();
        if automatic
            || (track.seconds >= 20
                && position >= Duration::from_secs_f32(track.seconds as f32 * 0.75))
        {
            let _ = library.record_wave_positive(&artist_key, &canonical, track, 0.8);
            self.wave_signal_recorded = true;
        } else if !automatic
            && audio.stream_started()
            && track.seconds >= 30
            && position >= Duration::from_secs(1)
            && position <= Duration::from_secs(15)
        {
            let _ = library.record_wave_skip(&artist_key, &canonical);
            self.wave_signal_recorded = true;
        }
    }

    pub(super) fn prepare_adjacent_streams(&mut self) -> Task<Message> {
        if !self.settings.preload_adjacent_tracks || self.source.is_demo() {
            self.preparations.clear();
            return Task::none();
        }
        let Some(audio) = self.audio.as_ref().filter(|audio| !audio.paused()) else {
            return Task::none();
        };
        if !audio.stream_started() {
            return Task::none();
        }
        let next = self.queue.next_track().cloned();
        let previous = self
            .queue
            .previous_track()
            .filter(|prev| next.as_ref().is_none_or(|n| !n.same(prev)))
            .cloned();
        let near_end = audio.remaining() <= REFRESH_WINDOW;
        let next_task = self.prepare_slot(true, next, near_end);
        let prev_task = self.prepare_slot(false, previous, false);
        Task::batch([next_task, prev_task])
    }

    fn prepare_slot(
        &mut self,
        is_next: bool,
        target: Option<Track>,
        refresh_near_end: bool,
    ) -> Task<Message> {
        let Some(target) = target else {
            if is_next {
                self.preparations.next = None;
            } else {
                self.preparations.previous = None;
            }
            return Task::none();
        };
        let can_play = self.can_play(&target);
        let slot = if is_next {
            &mut self.preparations.next
        } else {
            &mut self.preparations.previous
        };
        if slot.as_ref().is_some_and(|preparation| {
            preparation.track.same(&target)
                && (!refresh_near_end || preparation.requested.elapsed() < Duration::from_secs(65))
        }) {
            return Task::none();
        }
        // Keep a usable address for manual skips while refreshing for autoplay.
        let minimum = if refresh_near_end {
            REFRESH_WINDOW
        } else {
            Duration::ZERO
        };
        if !can_play || !self.source.cached_stream_for(&target, minimum).is_empty() {
            if !can_play || slot
                .as_ref()
                .is_some_and(|pending| !pending.track.same(&target))
            {
                *slot = None;
            }
            return Task::none();
        }
        let requested_track = target.clone();
        let source = self.source.clone();
        let (ready, prepared) = oneshot::channel();
        let (task, handle) = Task::perform(
            async move {
                let direct = source.direct_stream(&requested_track).await;
                // Source owns URL expiry. Never replay a second copy from an old slot.
                let metadata = if direct.is_empty() {
                    source
                        .resolve_for_playback(requested_track, None)
                        .await
                        .ok()
                        .and_then(|(_, details)| details)
                } else {
                    None
                };
                let _ = ready.send(metadata);
            },
            |()| Message::StreamPrepared,
        )
        .abortable();
        *slot = Some(StreamPreparation {
            track: target,
            requested: Instant::now(),
            ready: prepared,
            _task: handle.abort_on_drop(),
        });
        task
    }

    pub(super) fn play_and_refill(
        &mut self,
        track: Track,
        direction: Option<SkipDirection>,
    ) -> Task<Message> {
        let task = self.play(track, Duration::ZERO, false, direction);
        if self.mix.active && self.queue.len() <= 1 && self.mix.error.is_none() {
            return Task::batch([task, self.load_mix(self.mix.seed.clone(), false)]);
        }
        task
    }

    pub(super) fn can_start_wave(&self, wave_source: WaveSource) -> bool {
        match wave_source {
            WaveSource::Fk => true,
            WaveSource::Vk => self.source.has_vk_library(),
            WaveSource::YouTube | WaveSource::SoundCloud => !self.source.is_demo(),
        }
    }

    pub(super) fn wave_action(&mut self, action: WaveAction) -> Task<Message> {
        match action {
            WaveAction::SelectSource(wave_source) => {
                if self.source.is_demo() && !wave_source.is_fk() && !wave_source.is_vk() {
                    return Task::none();
                }
                if self.wave_source == wave_source {
                    return Task::none();
                }
                self.wave_source = wave_source;
                if !self.source.is_demo() {
                    self.settings.last_wave_source = Some(wave_source);
                    self.persist_settings();
                }
                if wave_source.is_fk() {
                    self.wave_tuning.ensure_fk();
                } else if self.wave_tuning.open && self.can_start_wave(wave_source) {
                    let loaded = self
                        .wave_tuning
                        .get(wave_source)
                        .is_some_and(|entry| entry.settings.is_some());
                    if !loaded {
                        return self.load_wave_settings(wave_source);
                    }
                }
            }
            WaveAction::ToggleSettings => {
                self.wave_tuning.open = !self.wave_tuning.open;
                if self.wave_tuning.open {
                    if self.wave_source.is_fk() {
                        self.wave_tuning.ensure_fk();
                    } else if self.can_start_wave(self.wave_source) {
                        let loaded = self
                            .wave_tuning
                            .get(self.wave_source)
                            .is_some_and(|entry| entry.settings.is_some());
                        if !loaded {
                            return self.load_wave_settings(self.wave_source);
                        }
                    }
                }
            }
            WaveAction::LoadSettings(wave_source) => {
                if wave_source.is_fk() {
                    for platform in Platform::ALL {
                        self.source.invalidate_wave_settings(platform);
                    }
                    self.wave_tuning.invalidate(WaveSource::Fk);
                    self.wave_tuning.ensure_fk();
                } else if self.can_start_wave(wave_source) {
                    return self.load_wave_settings(wave_source);
                }
            }
            WaveAction::SettingsLoaded(wave_source, generation, result) => {
                let Some(entry) = self.wave_tuning.sources.get_mut(&wave_source) else {
                    return Task::none();
                };
                if entry.generation != generation {
                    return Task::none();
                }
                entry.request = None;
                match result {
                    Ok(settings) => {
                        entry.error = None;
                        if !entry.user_modified {
                            let mut defaults = BTreeMap::new();
                            for category in &settings.categories {
                                let chosen: Vec<String> = category
                                    .options
                                    .iter()
                                    .filter(|option| option.selected)
                                    .map(|option| option.id.clone())
                                    .collect();
                                if !chosen.is_empty() {
                                    defaults.insert(category.id.clone(), chosen);
                                }
                            }
                            entry.selected = defaults;
                        }
                        entry.settings = Some(settings);
                    }
                    Err(error) => {
                        entry.error = Some(error);
                    }
                }
            }
            WaveAction::ToggleOption {
                source: wave_source,
                category,
                option,
            } => {
                if wave_source.is_fk() {
                    self.wave_tuning.ensure_fk();
                }
                let entry = self.wave_tuning.sources.entry(wave_source).or_default();
                let multi = entry
                    .settings
                    .as_ref()
                    .and_then(|settings| settings.categories.iter().find(|cat| cat.id == category))
                    .is_some_and(|cat| cat.multi);
                entry.user_modified = true;
                if multi {
                    let list = entry.selected.entry(category.clone()).or_default();
                    if let Some(pos) = list.iter().position(|item| item == &option) {
                        list.remove(pos);
                    } else {
                        list.push(option);
                    }
                    if list.is_empty() {
                        entry.selected.remove(&category);
                    }
                } else {
                    let already = entry
                        .selected
                        .get(&category)
                        .is_some_and(|list| list.iter().any(|item| item == &option));
                    if matches!(wave_source, WaveSource::YouTube | WaveSource::SoundCloud) {
                        entry.selected.clear();
                    }
                    if already {
                        entry.selected.remove(&category);
                    } else {
                        entry.selected.insert(category, vec![option]);
                    }
                }
            }
            WaveAction::ResetOptions(wave_source) => {
                let entry = self.wave_tuning.sources.entry(wave_source).or_default();
                entry.user_modified = true;
                entry.selected.clear();
            }
            WaveAction::Start => return self.start_wave(),
        }
        Task::none()
    }

    pub(super) fn load_wave_settings(&mut self, wave_source: WaveSource) -> Task<Message> {
        if wave_source.is_fk() {
            self.wave_tuning.ensure_fk();
            return Task::none();
        }
        let Some(platform) = wave_source.platform() else {
            return Task::none();
        };
        if !self.can_start_wave(wave_source) {
            return Task::none();
        }
        let source = self.source.clone();
        let headers = self.youtube_headers();
        let entry = self.wave_tuning.sources.entry(wave_source).or_default();
        if let Some(request) = entry.request.take() {
            request.abort();
        }
        entry.error = None;
        entry.generation = entry.generation.wrapping_add(1);
        let generation = entry.generation;
        let (task, handle) = Task::perform(
            async move { source.wave_settings(platform, headers).await },
            move |result| {
                Message::Wave(WaveAction::SettingsLoaded(wave_source, generation, result))
            },
        )
        .abortable();
        entry.request = Some(handle);
        task
    }

    pub(super) fn start_wave(&mut self) -> Task<Message> {
        let wave_source = self.wave_source;
        if !self.can_start_wave(wave_source) {
            return Task::none();
        }
        let options = self.wave_tuning.selected_clone(wave_source);
        self.clear_mix();
        self.mix.source = wave_source;
        self.mix.active_options = options;
        self.load_mix(None, true)
    }

    pub(super) fn clear_mix(&mut self) {
        if let Some(request) = self.mix.request.take() {
            request.abort();
        }
        self.mix = Mix {
            generation: self.mix.generation.wrapping_add(1),
            source: self.wave_source,
            ..Mix::default()
        };
    }

    pub(super) fn load_mix(&mut self, seed: Option<Track>, start: bool) -> Task<Message> {
        let wave_source = self.mix.source;
        if self.mix.request.is_some() || !self.can_start_wave(wave_source) {
            return Task::none();
        }
        if start && wave_source.is_fk() {
            self.mix.active_fk_platforms = self.settings.fk_wave_platforms.clone();
        }
        self.mix.error = None;
        self.mix.generation = self.mix.generation.wrapping_add(1);
        let generation = self.mix.generation;
        let source = self.source.clone();
        let requested_seed = seed.clone();
        let options = self.mix.active_options.clone();
        let append = !start;
        let youtube_headers = self.youtube_headers();
        let soundcloud_user_id = self.soundcloud_user_id();
        let mut seen_ids = HashSet::new();
        let mut exclude_ids: Vec<String> = Vec::new();
        for entry in &self.mix.seen {
            if seen_ids.insert(entry.id.clone()) {
                exclude_ids.push(entry.id.clone());
            }
        }
        for disliked in self.ratings.rows().dislikes {
            if (wave_source.is_fk() || WaveSource::from(disliked.track.platform()) == wave_source)
                && seen_ids.insert(disliked.track.id.clone())
            {
                exclude_ids.push(disliked.track.id.clone());
            }
        }

        if wave_source.is_fk() {
            let mut exclude_keys = HashSet::new();
            for entry in &self.mix.seen {
                exclude_keys.insert(format!("{}_{}", entry.owner, entry.id));
                if !entry.canonical.is_empty() {
                    exclude_keys.insert(entry.canonical.clone());
                }
            }
            for queued in self.queue.tracks().chain(self.player_track()) {
                exclude_keys.insert(queued.vk_key());
                let key = canonical_track_key(queued);
                if !key.is_empty() {
                    exclude_keys.insert(key);
                }
            }
            let known_library_keys = self.known_library_keys();
            let taste = self
                .library
                .as_ref()
                .and_then(|library| library.wave_taste().ok())
                .unwrap_or_default();
            let previous_track = if start {
                self.player_track()
            } else {
                self.queue
                    .tracks()
                    .last()
                    .or_else(|| self.player_track())
            }
            .cloned();
            let request = UnifiedWaveRequest {
                seed: requested_seed,
                options,
                append,
                platforms: self.settings.fk_wave_platforms.clone(),
                youtube_headers,
                soundcloud_user_id,
                exclude_keys,
                exclude_ids,
                known_library_keys,
                taste,
                previous_track,
            };
            let (task, handle) = Task::perform(
                async move { crate::source::wave::generate(&source, request).await },
                move |result| Message::MixResult(generation, seed.clone(), start, result),
            )
            .abortable();
            self.mix.request = Some(handle);
            return task;
        }

        let platform = wave_source.platform().expect("platform wave source");
        let mix_id = self.wave_tuning.mix_id(wave_source);
        let (task, handle) = Task::perform(
            async move {
                source
                    .wave(
                        platform,
                        requested_seed,
                        mix_id,
                        options,
                        append,
                        youtube_headers,
                        soundcloud_user_id,
                        exclude_ids,
                    )
                    .await
            },
            move |result| Message::MixResult(generation, seed.clone(), start, result),
        )
        .abortable();
        self.mix.request = Some(handle);
        task
    }

    pub(super) fn finish_mix(
        &mut self,
        seed: Option<Track>,
        start: bool,
        result: Result<Vec<Track>, String>,
    ) -> Task<Message> {
        self.mix.request = None;
        let waiting = std::mem::take(&mut self.mix.waiting);
        let wave_source = self.mix.source;
        let taste = self
            .library
            .as_ref()
            .and_then(|library| library.wave_taste().ok())
            .unwrap_or_default();
        let result = result.and_then(|mut tracks| {
            let mut batch_seen: Vec<SeenTrack> = Vec::new();
            tracks.retain(|track| {
                if self.ratings.dislikes_track(track)
                    || track_blocked_from_wave(track, &taste)
                    || self.mix.seen.iter().any(|seen| seen.matches(track))
                    || batch_seen.iter().any(|seen| seen.matches(track))
                    || (!start
                        && self
                            .queue
                            .tracks()
                            .any(|queued| tracks_equivalent(queued, track)))
                {
                    return false;
                }
                batch_seen.push(SeenTrack::from_track(track));
                true
            });
            if wave_source == WaveSource::SoundCloud {
                rerank_soundcloud_wave(&mut tracks, &taste);
            }
            for track in &tracks {
                self.mix.seen.push_back(SeenTrack::from_track(track));
                if self.mix.seen.len() > 300 {
                    self.mix.seen.pop_front();
                }
            }
            if tracks.is_empty() {
                Err(format!(
                    "{} — пока нет новых треков.",
                    wave_source.wave_label()
                ))
            } else {
                Ok(tracks)
            }
        });
        let tracks = match result {
            Ok(tracks) => tracks,
            Err(error) => {
                if waiting || !self.can_start_wave(wave_source) {
                    self.mix.active = false;
                    self.fail(error.clone());
                }
                self.mix.error = Some(error);
                return Task::none();
            }
        };
        if !self.can_start_wave(wave_source) {
            return Task::none();
        }
        self.mix.active = true;
        self.mix.seed = seed;
        if start {
            let selected = if self.queue.shuffle() {
                fastrand::usize(..tracks.len())
            } else {
                0
            };
            if let Some(track) = self.queue.start(tracks, selected, None) {
                return self.play_and_refill(track, None);
            }
        } else {
            self.queue.extend(tracks);
            self.queue.limit_history(300);
            if waiting && let Some(track) = self.queue.advance(false) {
                return self.play_and_refill(track, Some(SkipDirection::Forward));
            }
        }
        Task::none()
    }

    pub(super) fn can_play(&self, track: &Track) -> bool {
        !track.platform().is_vk() || self.source.online()
    }

    pub(super) fn handle_stream_error(&mut self, error: String) -> Task<Message> {
        let failed = self.track.as_ref().map(|track| track.title.clone());
        let platform = self.track.as_ref().map(Track::platform);
        self.stop();
        self.queue.discard_current();
        if let Some(track) = self.advance_playable(false) {
            let task = self.play(track, Duration::ZERO, false, Some(SkipDirection::Forward));
            if self.audio.is_some() && let Some(failed) = failed {
                self.note(format!("Не удалось включить «{failed}»"));
            }
            return task;
        }
        self.clear_mix();
        self.fail(playback_error(&error, platform));
        Task::none()
    }

    pub(super) fn play(
        &mut self,
        track: Track,
        offset: Duration,
        paused: bool,
        direction: Option<SkipDirection>,
    ) -> Task<Message> {
        if !self.can_play(&track) {
            self.fail("Войди в ВК, чтобы слушать треки");
            return Task::none();
        }
        self.wave_signal_recorded = false;
        self.checkpoint_playback(true);
        let outgoing = direction.and_then(|direction| {
            let previous = self
                .player_track()
                .filter(|previous| !previous.same(&track))?;
            Some((
                previous.title().to_owned(),
                previous.artwork.clone(),
                direction,
            ))
        });
        let output = self.audio.take().map(Audio::into_output);
        let mut preparation = self.preparations.take_matching(&track);
        let collection = self.queue.current_collection(&track).cloned();
        let restarting_same = self
            .track
            .as_ref()
            .is_some_and(|current| current.same(&track));
        self.stop();
        self.playback_collection = collection;
        self.note("");
        let duration = Duration::from_secs(track.seconds.into());
        let offset = offset.min(duration.saturating_sub(Duration::from_millis(100)));
        let device = self.settings.audio_device.as_deref();
        if self.source.is_demo() {
            match Audio::demo(
                track.id.parse().unwrap_or_default(),
                offset,
                self.levels.volume,
                output,
                device,
            ) {
                Ok(audio) => {
                    if paused {
                        audio.toggle();
                    }
                    self.track = Some(track);
                    self.track_slide = outgoing.map(TrackSlide::new);
                    self.audio = Some(audio);
                    if restarting_same || !offset.is_zero() {
                        self.media_seek_generation = self.media_seek_generation.wrapping_add(1);
                    }
                }
                Err(_) => self.fail(OUTPUT_ERROR),
            }
            return Task::none();
        }
        let (audio, input) = match Audio::streaming(duration, offset, self.levels.volume, output, device) {
            Ok(stream) => stream,
            Err(_) => {
                self.fail(OUTPUT_ERROR);
                return Task::none();
            }
        };
        if paused {
            audio.toggle();
        }
        let generation = self.stream.generation();
        let source = self.source.clone();
        self.track = Some(track.clone());
        self.track_slide = outgoing.map(TrackSlide::new);
        self.audio = Some(audio);
        if restarting_same || !offset.is_zero() {
            self.media_seek_generation = self.media_seek_generation.wrapping_add(1);
        }
        let youtube_cookie = if track.is_youtube() {
            self.youtube_headers()
                .and_then(|headers| headers["cookie"].as_str().map(str::to_owned))
        } else {
            None
        };
        let (task, handle) = Task::run(
            iced::stream::channel(
                2,
                move |mut messages: iced::futures::channel::mpsc::Sender<Message>| async move {
                    let initial = {
                        let source = source.clone();
                        let track = track.clone();
                        let mut messages = messages.clone();
                        async move {
                            let cached = source.cached_stream(&track);
                            if !cached.is_empty() {
                                if let Some(mut pending) = preparation.take()
                                    && let Ok(Some(details)) = pending.ready.try_recv()
                                {
                                    let _ = messages
                                        .send(Message::TrackDetails(generation, details))
                                        .await;
                                }
                                return cached;
                            }
                            if let Some(mut pending) = preparation.take()
                                && let Ok(metadata) = (&mut pending.ready).await
                            {
                                if let Some(details) = metadata {
                                    let _ = messages
                                        .send(Message::TrackDetails(generation, details))
                                        .await;
                                }
                                let urls = source.cached_stream(&track);
                                if !urls.is_empty() {
                                    return urls;
                                }
                            }
                            source.direct_stream(&track).await
                        }
                    };
                    let resolve = || {
                        let source = source.clone();
                        let track = track.clone();
                        let mut messages = messages.clone();
                        let cookie = youtube_cookie.as_deref();
                        async move {
                            let (addresses, metadata) =
                                source.resolve_for_playback(track, cookie).await?;
                            if let Some(track) = metadata {
                                let _ = messages
                                    .send(Message::TrackDetails(generation, track))
                                    .await;
                            }
                            Ok(addresses)
                        }
                    };
                    let result = input
                        .run(initial, resolve, offset, duration, |address| {
                            source.prefer_stream(&track, address);
                        })
                        .await;
                    let _ = messages
                        .send(Message::StreamEnded(generation, result))
                        .await;
                },
            ),
            |message| message,
        )
        .abortable();
        self.stream.worker = Some(handle);
        task
    }

    pub(super) fn stream_status(&self) -> String {
        self.audio
            .as_ref()
            .map(Audio::status_label)
            .unwrap_or_default()
    }
}

const OUTPUT_ERROR: &str = "Нет звука. Проверь устройство вывода в настройках";

fn playback_error(error: &str, platform: Option<Platform>) -> String {
    // Service replies can contain tool names, paths or URLs. Only show our own copy.
    let reason = error.to_lowercase();
    if let Some(platform) = platform
        && (reason.contains("войди") || reason.contains("сохранённый вход"))
    {
        return format!("Войди в {} ещё раз, чтобы слушать музыку", platform.label());
    }
    if ["соединени", "сеть", "вовремя", "timeout", "timed out", "не ответил"]
        .iter()
        .any(|hint| reason.contains(hint))
    {
        return "Не удалось загрузить трек. Проверь подключение к интернету".into();
    }
    "Не удалось включить трек. Попробуй ещё раз позже".into()
}

fn rerank_soundcloud_wave(tracks: &mut Vec<Track>, taste: &WaveTaste) {
    let any_allowed = tracks.iter().any(|track| {
        taste
            .disliked_artist_counts
            .get(&normalize_artist(&track.artist))
            .copied()
            .unwrap_or(0)
            < 2
    });
    if any_allowed {
        tracks.retain(|track| {
            taste
                .disliked_artist_counts
                .get(&normalize_artist(&track.artist))
                .copied()
                .unwrap_or(0)
                < 2
        });
    }
    let mut ranked: Vec<(usize, f32, Track)> = tracks
        .drain(..)
        .enumerate()
        .map(|(idx, track)| {
            let artist_key = normalize_artist(&track.artist);
            let base = taste.artist_scores.get(&artist_key).copied().unwrap_or(0.0) * 0.6;
            let penalty = match taste
                .disliked_artist_counts
                .get(&artist_key)
                .copied()
                .unwrap_or(0)
            {
                0 => 0.0,
                1 => -2.5,
                _ => -8.0,
            };
            (idx, base + penalty - (idx as f32) * 0.15, track)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    tracks.extend(ranked.into_iter().map(|(_, _, track)| track));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        library::Library,
        model::{YOUTUBE_OWNER, demo_tracks},
    };

    #[test]
    fn playback_messages_keep_diagnostics_out_of_the_player() {
        for diagnostic in [
            "YouTube не отдал аудиопоток. Проверь доступ к YouTube и версию yt-dlp.",
            "Не удалось запустить FFmpeg: /usr/bin/ffmpeg",
            "https://example.org/audio?token=private",
        ] {
            assert_eq!(
                playback_error(diagnostic, Some(Platform::YouTube)),
                "Не удалось включить трек. Попробуй ещё раз позже"
            );
        }
        assert!(playback_error("Сервер не ответил", None).contains("интернет"));
        assert_eq!(
            playback_error("Войди через Google ещё раз", Some(Platform::YouTube)),
            "Войди в YouTube Music ещё раз, чтобы слушать музыку"
        );
    }

    #[test]
    fn late_failure_does_not_clear_the_next_stream() {
        let mut app = App::new(true);
        let old = app.stream.generation();
        app.stop();
        let (_task, worker) = Task::<Message>::none().abortable();
        app.stream.worker = Some(worker);
        drop(app.handle(Message::StreamEnded(old, Err("stale".into()))));
        assert!(app.stream.worker.is_some());
        assert!(!app.notice().is_some_and(|n| n.error));
    }

    #[test]
    fn stream_failure_shows_a_short_message_when_the_queue_ends() {
        let mut app = App::new(true);
        let mut track = demo_tracks().remove(0);
        track.owner = YOUTUBE_OWNER.into();
        app.track = Some(track);
        let _ = app.handle(Message::StreamEnded(
            app.stream.generation(),
            Err("YouTube не отдал аудиопоток. Проверь доступ к YouTube и версию yt-dlp.".into()),
        ));
        let notice = app.notice().unwrap();
        assert!(notice.error);
        assert_eq!(notice.text, "Не удалось включить трек. Попробуй ещё раз позже");
    }

    #[test]
    fn refreshes_short_lived_url_only_near_transition() {
        let mut app = App::with_library(false, Library::demo().map_err(|e| e.to_string()));
        let mut track = demo_tracks().remove(0);
        track.owner = YOUTUBE_OWNER.into();
        app.source
            .seed_youtube_stream(&track, Duration::from_secs(60));
        let _fresh = app.prepare_slot(true, Some(track.clone()), true);
        assert!(app.preparations.is_empty());

        app.source
            .seed_youtube_stream(&track, Duration::from_secs(5));
        let _early = app.prepare_slot(true, Some(track.clone()), false);
        assert!(app.preparations.is_empty());
        let _refresh = app.prepare_slot(true, Some(track.clone()), true);
        assert!(app.preparations.next.is_some());
        assert!(!app.source.cached_stream(&track).is_empty());
        let tick = app.prepare_slot(true, Some(track), true);
        assert_eq!(tick.units(), 0);
    }
}

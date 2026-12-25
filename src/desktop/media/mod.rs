#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::MediaControls;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::MediaControls;

use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
pub use linux::start;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackStatus {
    #[default]
    Stopped,
    Paused,
    Playing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoopStatus {
    #[default]
    None,
    Track,
    Playlist,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaTrack {
    pub key: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub artwork_url: Option<String>,
    pub duration: Duration,
}

impl MediaTrack {
    #[cfg(any(target_os = "linux", test))]
    pub fn object_path(&self) -> String {
        use std::fmt::Write;

        let mut path = String::from("/io/github/castomayz/fkmusic/track/t");
        for byte in self.key.as_bytes() {
            if byte.is_ascii_alphanumeric() {
                path.push(*byte as char);
            } else {
                let _ = write!(path, "_{byte:02X}");
            }
        }
        path
    }
}

#[derive(Clone, Debug)]
pub struct MediaState {
    pub status: PlaybackStatus,
    pub buffering: bool,
    pub position: Duration,
    pub position_at: Instant,
    pub seek_generation: u64,
    pub track: Option<MediaTrack>,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_go_previous: bool,
    pub can_go_next: bool,
    pub can_seek: bool,
    pub volume: f64,
    pub shuffle: bool,
    pub loop_status: LoopStatus,
}

impl Default for MediaState {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Stopped,
            buffering: false,
            position: Duration::ZERO,
            position_at: Instant::now(),
            seek_generation: 0,
            track: None,
            can_play: false,
            can_pause: false,
            can_go_previous: false,
            can_go_next: false,
            can_seek: false,
            volume: 1.0,
            shuffle: false,
            loop_status: LoopStatus::None,
        }
    }
}

impl MediaState {
    pub fn current_position_at(&self, now: Instant) -> Duration {
        let raw = if self.status == PlaybackStatus::Playing && !self.buffering {
            self.position
                .saturating_add(now.saturating_duration_since(self.position_at))
        } else {
            self.position
        };
        match self.track.as_ref().map(|track| track.duration) {
            Some(duration) if duration > Duration::ZERO => raw.min(duration),
            _ => raw,
        }
    }

    pub fn current_position(&self) -> Duration {
        self.current_position_at(Instant::now())
    }

    #[cfg(any(target_os = "linux", test))]
    pub fn current_position_us(&self) -> i64 {
        i64::try_from(self.current_position().as_micros()).unwrap_or(i64::MAX)
    }

    pub fn needs_sync(&self, next: &Self) -> bool {
        self.status != next.status
            || self.buffering != next.buffering
            || self.track != next.track
            || self.can_play != next.can_play
            || self.can_pause != next.can_pause
            || self.can_go_previous != next.can_go_previous
            || self.can_go_next != next.can_go_next
            || self.can_seek != next.can_seek
            || self.shuffle != next.shuffle
            || self.loop_status != next.loop_status
            || self.seek_generation != next.seek_generation
            || (self.volume - next.volume).abs() > 1e-4
            || self.current_position_at(next.position_at).abs_diff(next.position)
                >= Duration::from_secs(2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaEvent {
    Raise,
    Quit,
    Play,
    Pause,
    PlayPause,
    Stop,
    Previous,
    Next,
    SeekOffset(i64),
    SetPosition(Duration),
    SetVolume(f32),
    SetShuffle(bool),
    SetLoopStatus(LoopStatus),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track(key: &str, duration_secs: u64) -> MediaTrack {
        MediaTrack {
            key: key.into(),
            title: "Track".into(),
            artists: vec!["Artist".into()],
            album: Some("Album".into()),
            artwork_url: None,
            duration: Duration::from_secs(duration_secs),
        }
    }

    #[test]
    fn track_object_paths_are_valid_and_collision_free() {
        let vk = sample_track("-42_123", 120);
        let yt = sample_track("youtube_dQw-4w9_WgXcQ", 213);
        let empty = sample_track("", 10);
        let dash = sample_track("a-b", 10);
        let underscore = sample_track("a_b", 10);

        for path in [
            vk.object_path(),
            yt.object_path(),
            empty.object_path(),
            dash.object_path(),
            underscore.object_path(),
        ] {
            let segment = path.rsplit('/').next().unwrap();
            assert!(!segment.is_empty());
            assert!(
                segment
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            );
            assert!(path.starts_with("/io/github/castomayz/fkmusic/track/"));
        }
        assert_ne!(dash.object_path(), underscore.object_path());
    }

    #[test]
    fn current_position_advances_only_when_playing_and_not_buffering() {
        let start = Instant::now();
        let mut state = MediaState {
            status: PlaybackStatus::Playing,
            buffering: false,
            position: Duration::from_secs(10),
            position_at: start,
            track: Some(sample_track("1_2", 30)),
            ..MediaState::default()
        };

        assert_eq!(
            state.current_position_at(start + Duration::from_secs(5)),
            Duration::from_secs(15)
        );
        assert_eq!(
            state.current_position_at(start + Duration::from_secs(40)),
            Duration::from_secs(30)
        );

        state.buffering = true;
        assert_eq!(
            state.current_position_at(start + Duration::from_secs(5)),
            Duration::from_secs(10)
        );

        state.buffering = false;
        state.status = PlaybackStatus::Paused;
        assert_eq!(
            state.current_position_at(start + Duration::from_secs(5)),
            Duration::from_secs(10)
        );
    }

    #[test]
    fn needs_sync_ignores_steady_ticks_and_detects_state_or_drift_changes() {
        let t0 = Instant::now();
        let track = sample_track("1_2", 180);
        let base = MediaState {
            status: PlaybackStatus::Playing,
            position: Duration::from_secs(10),
            position_at: t0,
            track: Some(track),
            can_play: true,
            can_pause: true,
            can_seek: true,
            ..MediaState::default()
        };

        let steady_tick = MediaState {
            position: Duration::from_millis(10_500),
            position_at: t0 + Duration::from_millis(500),
            ..base.clone()
        };
        assert!(!base.needs_sync(&steady_tick));

        let drifted = MediaState {
            position: Duration::from_secs(14),
            position_at: t0 + Duration::from_secs(1),
            ..base.clone()
        };
        assert!(base.needs_sync(&drifted));

        let seeked = MediaState {
            seek_generation: 1,
            position_at: t0 + Duration::from_millis(100),
            ..base.clone()
        };
        assert!(base.needs_sync(&seeked));

        let paused = MediaState {
            status: PlaybackStatus::Paused,
            ..base.clone()
        };
        assert!(base.needs_sync(&paused));

        let louder = MediaState {
            volume: 0.8,
            ..base
        };
        assert!(loud_mismatch(&louder));
    }

    fn loud_mismatch(next: &MediaState) -> bool {
        MediaState::default().needs_sync(next)
    }
}

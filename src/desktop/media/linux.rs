use std::{collections::HashMap, time::Duration};

use iced::{Task, futures::SinkExt};
use tokio::sync::{mpsc, watch};
use zbus::{
    fdo, interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedValue, Str, Value},
};

use super::{LoopStatus, MediaEvent, MediaState, PlaybackStatus};

const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const PRIMARY_BUS_NAME: &str = "org.mpris.MediaPlayer2.fkmusic";

struct RootInterface {
    events: mpsc::UnboundedSender<MediaEvent>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl RootInterface {
    fn raise(&self) {
        let _ = self.events.send(MediaEvent::Raise);
    }

    fn quit(&self) {
        let _ = self.events.send(MediaEvent::Quit);
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn identity(&self) -> &'static str {
        "fkmusic"
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn desktop_entry(&self) -> &'static str {
        crate::desktop::APP_ID
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct PlayerInterface {
    events: mpsc::UnboundedSender<MediaEvent>,
    state: MediaState,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerInterface {
    fn next(&self) {
        if self.state.can_go_next {
            let _ = self.events.send(MediaEvent::Next);
        }
    }

    fn previous(&self) {
        if self.state.can_go_previous {
            let _ = self.events.send(MediaEvent::Previous);
        }
    }

    fn pause(&self) {
        if self.state.can_pause {
            let _ = self.events.send(MediaEvent::Pause);
        }
    }

    fn play_pause(&self) {
        if self.state.can_play || self.state.can_pause {
            let _ = self.events.send(MediaEvent::PlayPause);
        }
    }

    fn stop(&self) {
        let _ = self.events.send(MediaEvent::Stop);
    }

    fn play(&self) {
        if self.state.can_play {
            let _ = self.events.send(MediaEvent::Play);
        }
    }

    fn seek(&self, offset: i64) {
        if self.state.can_seek {
            let _ = self.events.send(MediaEvent::SeekOffset(offset));
        }
    }

    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        if !self.state.can_seek || position < 0 {
            return;
        }
        let Some(track) = &self.state.track else {
            return;
        };
        if track.object_path() != track_id.as_str() {
            return;
        }
        let position_us = position as u64;
        if track.duration > Duration::ZERO && u128::from(position_us) > track.duration.as_micros() {
            return;
        }
        let _ = self
            .events
            .send(MediaEvent::SetPosition(Duration::from_micros(position_us)));
    }

    fn open_uri(&self, _uri: &str) {}

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> &'static str {
        match self.state.status {
            PlaybackStatus::Stopped => "Stopped",
            PlaybackStatus::Paused => "Paused",
            PlaybackStatus::Playing => "Playing",
        }
    }

    #[zbus(property)]
    fn loop_status(&self) -> &'static str {
        match self.state.loop_status {
            LoopStatus::None => "None",
            LoopStatus::Track => "Track",
            LoopStatus::Playlist => "Playlist",
        }
    }

    #[zbus(property)]
    fn set_loop_status(&mut self, value: String) -> fdo::Result<()> {
        let status = match value.as_str() {
            "None" => LoopStatus::None,
            "Track" => LoopStatus::Track,
            "Playlist" => LoopStatus::Playlist,
            _ => {
                return Err(fdo::Error::InvalidArgs(format!(
                    "Unsupported LoopStatus: {value}"
                )));
            }
        };
        self.state.loop_status = status;
        let _ = self.events.send(MediaEvent::SetLoopStatus(status));
        Ok(())
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn set_rate(&self, _rate: f64) {}

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.state.shuffle
    }

    #[zbus(property)]
    fn set_shuffle(&mut self, shuffle: bool) {
        self.state.shuffle = shuffle;
        let _ = self.events.send(MediaEvent::SetShuffle(shuffle));
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        build_metadata(&self.state)
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.volume
    }

    #[zbus(property)]
    fn set_volume(&mut self, volume: f64) {
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            return;
        };
        self.state.volume = clamped;
        let _ = self.events.send(MediaEvent::SetVolume(clamped as f32));
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.state.current_position_us()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state.can_go_next
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.state.can_go_previous
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.state.can_play
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.state.can_pause
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.state.can_seek
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn can_control(&self) -> bool {
        true
    }
}

fn build_metadata(state: &MediaState) -> HashMap<String, OwnedValue> {
    let Some(track) = &state.track else {
        return HashMap::new();
    };
    let mut map = HashMap::new();
    let path = track.object_path();
    if let Ok(object_path) = ObjectPath::try_from(path.as_str()) {
        map.insert("mpris:trackid".into(), OwnedValue::from(object_path));
    }
    if track.duration > Duration::ZERO {
        let length_us = i64::try_from(track.duration.as_micros()).unwrap_or(i64::MAX);
        map.insert("mpris:length".into(), OwnedValue::from(length_us));
    }
    map.insert(
        "xesam:title".into(),
        OwnedValue::from(Str::from(track.title.as_str())),
    );
    if !track.artists.is_empty()
        && let Ok(artists) = Value::from(track.artists.clone()).try_into_owned()
    {
        map.insert("xesam:artist".into(), artists);
    }
    if let Some(album) = &track.album {
        map.insert(
            "xesam:album".into(),
            OwnedValue::from(Str::from(album.as_str())),
        );
    }
    if let Some(artwork_url) = &track.artwork_url {
        map.insert(
            "mpris:artUrl".into(),
            OwnedValue::from(Str::from(artwork_url.as_str())),
        );
    }
    map
}

pub fn start(mut state: watch::Receiver<MediaState>) -> Task<MediaEvent> {
    Task::run(
        iced::stream::channel(
            16,
            move |mut output: iced::futures::channel::mpsc::Sender<MediaEvent>| async move {
                let (events, mut receiver) = mpsc::unbounded_channel();
                let initial = state.borrow_and_update().clone();
                let Ok(builder) = zbus::connection::Builder::session() else {
                    return;
                };
                let Ok(builder) = builder
                    .serve_at(
                        MPRIS_PATH,
                        RootInterface {
                            events: events.clone(),
                        },
                    )
                    .and_then(|builder| {
                        builder.serve_at(
                            MPRIS_PATH,
                            PlayerInterface {
                                events,
                                state: initial,
                            },
                        )
                    })
                else {
                    return;
                };
                let Ok(Ok(connection)) =
                    tokio::time::timeout(Duration::from_secs(3), builder.build()).await
                else {
                    return;
                };

                let fallback_name = format!("{PRIMARY_BUS_NAME}.instance{}", std::process::id());
                let primary = tokio::time::timeout(
                    Duration::from_secs(3),
                    connection.request_name(PRIMARY_BUS_NAME),
                )
                .await;
                if !matches!(primary, Ok(Ok(()))) {
                    let fallback = tokio::time::timeout(
                        Duration::from_secs(3),
                        connection.request_name(fallback_name.as_str()),
                    )
                    .await;
                    if !matches!(fallback, Ok(Ok(()))) {
                        return;
                    }
                }

                let Ok(iface_ref) = connection
                    .object_server()
                    .interface::<_, PlayerInterface>(MPRIS_PATH)
                    .await
                else {
                    return;
                };

                loop {
                    tokio::select! {
                        event = receiver.recv() => {
                            let Some(event) = event else { break };
                            if output.send(event).await.is_err() {
                                break;
                            }
                        }
                        changed = state.changed() => {
                            if changed.is_err() {
                                break;
                            }
                            let next = state.borrow_and_update().clone();
                            let emitter = iface_ref.signal_emitter();
                            let mut iface = iface_ref.get_mut().await;
                            let prev = std::mem::replace(&mut iface.state, next);
                            if prev.status != iface.state.status
                                && iface.playback_status_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if prev.loop_status != iface.state.loop_status
                                && iface.loop_status_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if prev.shuffle != iface.state.shuffle
                                && iface.shuffle_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if prev.track != iface.state.track
                                && iface.metadata_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if (prev.volume - iface.state.volume).abs() > 1e-4
                                && iface.volume_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if prev.can_go_next != iface.state.can_go_next
                                && iface.can_go_next_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if prev.can_go_previous != iface.state.can_go_previous
                                && iface.can_go_previous_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if prev.can_play != iface.state.can_play
                                && iface.can_play_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if prev.can_pause != iface.state.can_pause
                                && iface.can_pause_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            if prev.can_seek != iface.state.can_seek
                                && iface.can_seek_changed(emitter).await.is_err()
                            {
                                break;
                            }
                            let became_audible = prev.buffering
                                && !iface.state.buffering
                                && iface.state.status == PlaybackStatus::Playing;
                            if (prev.seek_generation != iface.state.seek_generation || became_audible)
                                && PlayerInterface::seeked(
                                    emitter,
                                    iface.state.current_position_us(),
                                )
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            },
        ),
        std::convert::identity,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::media::MediaTrack;

    fn sample_state() -> MediaState {
        MediaState {
            status: PlaybackStatus::Playing,
            buffering: false,
            position: Duration::from_secs(12),
            track: Some(MediaTrack {
                key: "-42_123".into(),
                title: "Midnight".into(),
                artists: vec!["Artist A".into(), "Artist B".into()],
                album: Some("LP".into()),
                artwork_url: Some("https://example.com/cover.jpg".into()),
                duration: Duration::from_secs(200),
            }),
            can_play: true,
            can_pause: true,
            can_go_previous: true,
            can_go_next: true,
            can_seek: true,
            volume: 0.75,
            shuffle: false,
            loop_status: LoopStatus::None,
            ..MediaState::default()
        }
    }

    #[test]
    fn metadata_uses_dbus_string_array_for_artist_and_empty_when_no_track() {
        assert!(build_metadata(&MediaState::default()).is_empty());

        let state = sample_state();
        let metadata = build_metadata(&state);
        assert_eq!(
            metadata.get("mpris:trackid").unwrap().value_signature().to_string(),
            "o"
        );
        assert_eq!(
            metadata.get("mpris:length").unwrap().value_signature().to_string(),
            "x"
        );
        assert_eq!(
            metadata.get("xesam:artist").unwrap().value_signature().to_string(),
            "as"
        );
        assert_eq!(
            metadata.get("xesam:title").unwrap().value_signature().to_string(),
            "s"
        );
        assert_eq!(
            metadata.get("xesam:album").unwrap().value_signature().to_string(),
            "s"
        );
        assert_eq!(
            metadata.get("mpris:artUrl").unwrap().value_signature().to_string(),
            "s"
        );
    }

    #[test]
    fn root_and_player_interfaces_dispatch_and_validate_events() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let root = RootInterface { events: tx.clone() };
        root.raise();
        root.quit();
        assert_eq!(rx.try_recv().unwrap(), MediaEvent::Raise);
        assert_eq!(rx.try_recv().unwrap(), MediaEvent::Quit);

        let mut player = PlayerInterface {
            events: tx,
            state: sample_state(),
        };
        let track_path = player.state.track.as_ref().unwrap().object_path();
        let valid_path = ObjectPath::try_from(track_path.as_str()).unwrap();
        let wrong_path = ObjectPath::try_from("/io/github/castomayz/fkmusic/track/other").unwrap();

        player.previous();
        player.play_pause();
        player.next();
        player.pause();
        player.play();
        player.stop();
        player.seek(-5_000_000);
        player.set_position(wrong_path, 30_000_000);
        player.set_position(valid_path.clone(), -1);
        player.set_position(valid_path.clone(), 250_000_000);
        player.set_position(valid_path, 30_000_000);
        player.set_volume(1.5);
        player.set_shuffle(true);
        assert!(player.set_loop_status("Track".into()).is_ok());
        assert!(player.set_loop_status("Invalid".into()).is_err());

        let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(
            events,
            vec![
                MediaEvent::Previous,
                MediaEvent::PlayPause,
                MediaEvent::Next,
                MediaEvent::Pause,
                MediaEvent::Play,
                MediaEvent::Stop,
                MediaEvent::SeekOffset(-5_000_000),
                MediaEvent::SetPosition(Duration::from_secs(30)),
                MediaEvent::SetVolume(1.0),
                MediaEvent::SetShuffle(true),
                MediaEvent::SetLoopStatus(LoopStatus::Track),
            ]
        );
        assert_eq!(player.volume(), 1.0);
        assert!(player.shuffle());
        assert_eq!(player.loop_status(), "Track");
    }
}

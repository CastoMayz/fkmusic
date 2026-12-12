use std::{
    ffi::{CString, c_char},
    ptr,
    sync::Mutex,
    time::Duration,
};

use iced::Task;
use tokio::sync::mpsc;

use super::{MediaEvent, MediaState, PlaybackStatus};

static MEDIA_SENDER: Mutex<Option<mpsc::UnboundedSender<MediaEvent>>> = Mutex::new(None);

unsafe extern "C" {
    fn fkmusic_start_macos_media(callback: extern "C" fn(i32, f64));
    fn fkmusic_update_macos_media(
        status: i32,
        can_play: bool,
        can_pause: bool,
        can_prev: bool,
        can_next: bool,
        can_seek: bool,
        position_secs: f64,
        duration_secs: f64,
        title: *const c_char,
        artist: *const c_char,
        album: *const c_char,
    );
}

extern "C" fn handle_macos_media_action(action: i32, value: f64) {
    let event = match action {
        1 => MediaEvent::Play,
        2 => MediaEvent::Pause,
        3 => MediaEvent::PlayPause,
        4 => MediaEvent::Stop,
        5 => MediaEvent::Previous,
        6 => MediaEvent::Next,
        7 if value.is_finite() => MediaEvent::SetPosition(Duration::from_secs_f64(value.max(0.0))),
        _ => return,
    };
    if let Ok(guard) = MEDIA_SENDER.lock()
        && let Some(sender) = guard.as_ref()
    {
        let _ = sender.send(event);
    }
}

pub struct MediaControls {
    state: MediaState,
}

impl MediaControls {
    pub fn start(initial: MediaState) -> (Self, Task<MediaEvent>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        if let Ok(mut guard) = MEDIA_SENDER.lock() {
            *guard = Some(sender);
        }
        unsafe {
            fkmusic_start_macos_media(handle_macos_media_action);
        }
        Self::apply(&initial);
        let events = iced::futures::stream::unfold(receiver, |mut receiver| async {
            receiver.recv().await.map(|event| (event, receiver))
        });
        (
            Self { state: initial },
            Task::run(events, std::convert::identity),
        )
    }

    pub fn update(&mut self, next: MediaState) {
        if !self.state.needs_sync(&next) {
            return;
        }
        self.state = next;
        Self::apply(&self.state);
    }

    fn apply(state: &MediaState) {
        let status = match state.status {
            PlaybackStatus::Stopped => 0,
            PlaybackStatus::Paused => 1,
            PlaybackStatus::Playing => 2,
        };
        let to_cstr = |text: &str| {
            let cleaned = if text.contains('\0') {
                text.replace('\0', "")
            } else {
                text.to_owned()
            };
            CString::new(cleaned).ok()
        };
        let title = state
            .track
            .as_ref()
            .and_then(|track| to_cstr(&track.title));
        let artist = state.track.as_ref().and_then(|track| {
            let joined = track.artists.join(", ");
            (!joined.is_empty())
                .then(|| to_cstr(&joined))
                .flatten()
        });
        let album = state
            .track
            .as_ref()
            .and_then(|track| track.album.as_deref())
            .and_then(to_cstr);
        let duration_secs = state
            .track
            .as_ref()
            .map_or(0.0, |track| track.duration.as_secs_f64());
        let position_secs = state.current_position().as_secs_f64();

        unsafe {
            fkmusic_update_macos_media(
                status,
                state.can_play,
                state.can_pause,
                state.can_go_previous,
                state.can_go_next,
                state.can_seek,
                position_secs,
                duration_secs,
                title.as_ref().map_or(ptr::null(), |value| value.as_ptr()),
                artist.as_ref().map_or(ptr::null(), |value| value.as_ptr()),
                album.as_ref().map_or(ptr::null(), |value| value.as_ptr()),
            );
        }
    }
}

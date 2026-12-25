use super::{MediaEvent, MediaState, PlaybackStatus};
use iced::Task;
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, Playback::MediaPlayer,
        SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as ButtonArgs,
    },
    core::Result,
};

pub struct MediaControls {
    session: Option<Session>,
    state: MediaState,
}

struct Session {
    player: MediaPlayer,
    controls: SystemMediaTransportControls,
    token: i64,
}

impl Session {
    fn open(sender: tokio::sync::mpsc::UnboundedSender<MediaEvent>) -> Result<Self> {
        let player = MediaPlayer::new()?;
        player.CommandManager()?.SetIsEnabled(false)?;
        let controls = player.SystemMediaTransportControls()?;
        let handler =
            TypedEventHandler::<SystemMediaTransportControls, ButtonArgs>::new(move |_, args| {
                let event = match args.ok()?.Button()? {
                    Button::Play => MediaEvent::Play,
                    Button::Pause => MediaEvent::Pause,
                    Button::Stop => MediaEvent::Stop,
                    Button::Previous => MediaEvent::Previous,
                    Button::Next => MediaEvent::Next,
                    _ => return Ok(()),
                };
                let _ = sender.send(event);
                Ok(())
            });
        let token = controls.ButtonPressed(&handler)?;
        Ok(Self {
            player,
            controls,
            token,
        })
    }

    fn apply(&self, state: &MediaState) -> Result<()> {
        let c = &self.controls;
        c.SetIsEnabled(state.track.is_some())?;
        c.SetIsPlayEnabled(state.can_play)?;
        c.SetIsPauseEnabled(state.can_pause)?;
        c.SetIsStopEnabled(state.track.is_some())?;
        c.SetIsPreviousEnabled(state.can_go_previous)?;
        c.SetIsNextEnabled(state.can_go_next)?;
        c.SetPlaybackStatus(match state.status {
            PlaybackStatus::Stopped => MediaPlaybackStatus::Stopped,
            PlaybackStatus::Paused => MediaPlaybackStatus::Paused,
            PlaybackStatus::Playing => MediaPlaybackStatus::Playing,
        })?;
        let display = c.DisplayUpdater()?;
        display.ClearAll()?;
        if let Some(track) = &state.track {
            display.SetType(MediaPlaybackType::Music)?;
            let music = display.MusicProperties()?;
            music.SetTitle(&track.title.as_str().into())?;
            music.SetArtist(&track.artists.join(", ").into())?;
        }
        display.Update()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.token);
        let _ = self.controls.SetIsEnabled(false);
        let _ = self.player.Close();
    }
}

impl MediaControls {
    pub fn start(state: MediaState) -> (Self, Task<MediaEvent>) {
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        let session = Session::open(sender).ok();
        if let Some(session) = &session {
            let _ = session.apply(&state);
        }
        let events = iced::futures::stream::unfold(receiver, |mut receiver| async {
            receiver.recv().await.map(|event| (event, receiver))
        });
        (
            Self { session, state },
            Task::run(events, std::convert::identity),
        )
    }

    pub fn update(&mut self, next: MediaState) {
        if let Some(session) = &self.session
            && self.state.needs_sync(&next)
        {
            let _ = session.apply(&next);
            self.state = next;
        }
    }
}

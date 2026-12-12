use iced::Task;

use crate::{
    desktop::media::MediaEvent,
    model::{Page, PlayerScreen},
};

use super::{App, Message, transition::search_input_id};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Escape,
    TogglePlay,
    MediaPlayPause,
    MediaPlay,
    MediaPause,
    MediaStop,
    MediaPrevious,
    MediaNext,
    MediaSeekStep(i8),
    Seek(i32),
    SeekStep(i8),
    Previous,
    Next,
    ToggleMute,
    TogglePlayer,
    ToggleLyrics,
    ToggleQueue,
    Search,
}

impl Shortcut {
    pub(super) fn is_media_key(self) -> bool {
        matches!(
            self,
            Self::MediaPlayPause
                | Self::MediaPlay
                | Self::MediaPause
                | Self::MediaStop
                | Self::MediaPrevious
                | Self::MediaNext
                | Self::MediaSeekStep(_)
        )
    }
}

fn media_shortcut_from_key(
    key: iced::keyboard::Key<&str>,
    physical_key: iced::keyboard::key::Physical,
) -> Option<Shortcut> {
    use iced::keyboard::{
        Key,
        key::{Code, Named, Physical},
    };

    // On Linux XKB, hardware Play/Pause (evdev KEY_PLAYPAUSE) maps to XF86AudioPlay
    // (`Named::MediaPlay`) while keeping `Code::MediaPlayPause` as the physical key.
    if matches!(key, Key::Named(Named::MediaPlayPause))
        || matches!(physical_key, Physical::Code(Code::MediaPlayPause))
    {
        return Some(Shortcut::MediaPlayPause);
    }
    match key {
        Key::Named(Named::MediaPlay) => Some(Shortcut::MediaPlay),
        Key::Named(Named::MediaPause) => Some(Shortcut::MediaPause),
        Key::Named(Named::MediaStop) => Some(Shortcut::MediaStop),
        Key::Named(Named::MediaTrackPrevious) => Some(Shortcut::MediaPrevious),
        Key::Named(Named::MediaTrackNext) => Some(Shortcut::MediaNext),
        Key::Named(Named::MediaRewind) => Some(Shortcut::MediaSeekStep(-1)),
        Key::Named(Named::MediaFastForward) => Some(Shortcut::MediaSeekStep(1)),
        _ => match physical_key {
            Physical::Code(Code::MediaStop) => Some(Shortcut::MediaStop),
            Physical::Code(Code::MediaTrackPrevious) => Some(Shortcut::MediaPrevious),
            Physical::Code(Code::MediaTrackNext) => Some(Shortcut::MediaNext),
            _ => None,
        },
    }
}

fn latin_letter(
    key: &iced::keyboard::Key,
    physical_key: iced::keyboard::key::Physical,
) -> Option<char> {
    if let iced::keyboard::Key::Character(text) = key.as_ref() {
        let mut chars = text.chars();
        if let (Some(ch), None) = (chars.next(), chars.next())
            && ch.is_ascii_alphabetic()
        {
            return Some(ch.to_ascii_lowercase());
        }
    }
    let iced::keyboard::key::Physical::Code(code) = physical_key else {
        return None;
    };
    match code {
        iced::keyboard::key::Code::KeyF => Some('f'),
        iced::keyboard::key::Code::KeyK => Some('k'),
        iced::keyboard::key::Code::KeyL => Some('l'),
        iced::keyboard::key::Code::KeyM => Some('m'),
        iced::keyboard::key::Code::KeyQ => Some('q'),
        _ => None,
    }
}

pub(super) fn shortcut_from_event(
    event: &iced::Event,
    status: iced::event::Status,
) -> Option<Shortcut> {
    let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
        key,
        physical_key,
        modifiers,
        repeat: false,
        ..
    }) = event
    else {
        return None;
    };

    if matches!(
        key.as_ref(),
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
    ) && modifiers.is_empty()
    {
        return Some(Shortcut::Escape);
    }

    let letter = latin_letter(key, *physical_key);
    let command = modifiers.command() || modifiers.control();
    if command && !modifiers.alt() && !modifiers.shift() && letter == Some('k') {
        return Some(Shortcut::Search);
    }

    if modifiers.is_empty()
        && let Some(media) = media_shortcut_from_key(key.as_ref(), *physical_key)
    {
        return Some(media);
    }

    if status == iced::event::Status::Captured {
        return None;
    }

    if modifiers.is_empty() {
        return match key.as_ref() {
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Space)
            | iced::keyboard::Key::Character(" ") => Some(Shortcut::TogglePlay),
            iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft) => {
                Some(Shortcut::SeekStep(-1))
            }
            iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight) => {
                Some(Shortcut::SeekStep(1))
            }
            _ => match letter {
                Some('m') => Some(Shortcut::ToggleMute),
                Some('f') => Some(Shortcut::TogglePlayer),
                Some('l') => Some(Shortcut::ToggleLyrics),
                Some('q') => Some(Shortcut::ToggleQueue),
                _ => None,
            },
        };
    }

    if *modifiers == iced::keyboard::Modifiers::SHIFT {
        return match key.as_ref() {
            iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowLeft) => {
                Some(Shortcut::Previous)
            }
            iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight) => {
                Some(Shortcut::Next)
            }
            _ => None,
        };
    }

    None
}

impl App {
    pub(super) fn handle_shortcut(&mut self, shortcut: Shortcut) -> Task<Message> {
        match shortcut {
            Shortcut::Escape => {
                if self.player_screen == PlayerScreen::Library && self.playlist_prompt.is_some() {
                    self.playlist_prompt = None;
                    return Task::none();
                }
                if self.player_screen == PlayerScreen::Library
                    && self.remote_playlist_track.is_some()
                    && !self.remote_playlist_busy
                {
                    self.remote_playlist_track = None;
                    return Task::none();
                }
                self.handle(Message::BackFromPlayer)
            }
            Shortcut::Search => {
                if !self.remote_playlist_busy {
                    self.remote_playlist_track = None;
                }
                let task = self.handle(Message::Page(Page::Search));
                let id = search_input_id();
                Task::batch([
                    task,
                    iced::widget::operation::focus(id.clone())
                        .chain(iced::widget::operation::select_all(id)),
                ])
            }
            Shortcut::MediaPlayPause => self.handle_media(MediaEvent::PlayPause),
            Shortcut::MediaPlay => self.handle_media(MediaEvent::Play),
            Shortcut::MediaPause => self.handle_media(MediaEvent::Pause),
            Shortcut::MediaStop => self.handle_media(MediaEvent::Stop),
            Shortcut::MediaPrevious => self.handle_media(MediaEvent::Previous),
            Shortcut::MediaNext => self.handle_media(MediaEvent::Next),
            Shortcut::MediaSeekStep(direction) => {
                let offset_us =
                    i64::from(direction) * i64::from(self.settings.seek_step_secs) * 1_000_000;
                self.handle_media(MediaEvent::SeekOffset(offset_us))
            }
            _ if self.player_screen == PlayerScreen::Library
                && (self.playlist_prompt.is_some() || self.remote_playlist_track.is_some()) =>
            {
                Task::none()
            }
            Shortcut::TogglePlay => {
                if self.player_track().is_some()
                    && !self.restoring_session
                    && !self.forgetting_session
                {
                    return self.handle(Message::Toggle);
                }
                Task::none()
            }
            Shortcut::SeekStep(direction) => {
                let delta = i32::from(direction) * self.settings.seek_step_secs as i32;
                self.handle_shortcut(Shortcut::Seek(delta))
            }
            Shortcut::Seek(delta) => {
                if self.restoring_session || self.forgetting_session {
                    return Task::none();
                }
                let Some(track) = self.player_track() else {
                    return Task::none();
                };
                let total = track.seconds as f32;
                if total <= 0. {
                    return Task::none();
                }
                let current = self
                    .seek_preview
                    .unwrap_or_else(|| self.player_position().as_secs_f32());
                let target = (current + delta as f32).clamp(0., (total - 0.1).max(0.));
                self.seek_preview = Some(target);
                self.handle(Message::CommitSeek)
            }
            Shortcut::Previous => {
                if self.queue.can_go_back() || self.track.is_some() {
                    return self.handle(Message::Previous);
                }
                Task::none()
            }
            Shortcut::Next => {
                if self.can_next() {
                    return self.handle(Message::Next);
                }
                Task::none()
            }
            Shortcut::ToggleMute => self.handle(Message::ToggleMute),
            Shortcut::TogglePlayer => {
                let screen = match self.player_screen {
                    PlayerScreen::Track => PlayerScreen::Library,
                    _ => PlayerScreen::Track,
                };
                self.show_player_screen(screen);
                Task::none()
            }
            Shortcut::ToggleLyrics => {
                match self.player_screen {
                    PlayerScreen::Lyrics { .. } => return self.handle(Message::BackFromPlayer),
                    PlayerScreen::Track => {
                        self.show_player_screen(PlayerScreen::Lyrics { from_track: true });
                    }
                    PlayerScreen::Queue { from_track } => {
                        self.show_player_screen(PlayerScreen::Lyrics { from_track });
                    }
                    PlayerScreen::Library => {
                        self.show_player_screen(PlayerScreen::Lyrics { from_track: false });
                    }
                }
                Task::none()
            }
            Shortcut::ToggleQueue => {
                match self.player_screen {
                    PlayerScreen::Queue { .. } => return self.handle(Message::BackFromPlayer),
                    PlayerScreen::Track => {
                        self.show_player_screen(PlayerScreen::Queue { from_track: true });
                    }
                    PlayerScreen::Lyrics { from_track } => {
                        self.show_player_screen(PlayerScreen::Queue { from_track });
                    }
                    PlayerScreen::Library => {
                        self.show_player_screen(PlayerScreen::Queue { from_track: false });
                    }
                }
                Task::none()
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_os = "macos"))]
pub mod native;

#[cfg(target_os = "linux")]
pub use linux::start;

#[derive(Clone, Copy)]
pub enum Event {
    Availability(bool),
    Show,
    Toggle,
    Previous,
    Next,
    Quit,
}

use crate::desktop::IconVariant;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Playback {
    pub playing: bool,
    pub can_toggle: bool,
    pub can_go_back: bool,
    pub can_advance: bool,
    pub icon: IconVariant,
}

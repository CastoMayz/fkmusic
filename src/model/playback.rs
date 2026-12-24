use super::VkPlaylist;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Deserialize, Serialize)]
pub enum PlaybackCollection {
    Online(Box<VkPlaylist>),
    Local(i64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Line {
    pub text: String,
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Lyrics {
    pub source: String,
    pub lines: Vec<Line>,
    pub url: Option<String>,
}

impl Lyrics {
    pub(crate) fn prepared(mut self) -> Option<Self> {
        self.lines.truncate(600);
        for line in &mut self.lines {
            line.text = line.text.trim().chars().take(1000).collect();
        }
        let timed = self.timed();
        if timed {
            self.lines.retain(|line| line.start_ms.is_some());
            self.lines.sort_by_key(|line| line.start_ms);
        }
        if !timed {
            while self.lines.last().is_some_and(|line| line.text.is_empty()) {
                self.lines.pop();
            }
        }
        (!self.lines.is_empty()).then_some(self)
    }

    pub fn timed(&self) -> bool {
        self.lines
            .iter()
            .any(|line| line.start_ms.is_some() && !line.text.is_empty())
    }

    pub fn line_at(&self, position: Duration) -> Option<usize> {
        let ms = u64::try_from(position.as_millis()).unwrap_or(u64::MAX);
        let index = self.last_started(ms)?;
        let line = &self.lines[index];
        (!line.text.is_empty() && line.end_ms.is_none_or(|end| ms < end)).then_some(index)
    }

    pub fn last_started(&self, ms: u64) -> Option<usize> {
        self.lines
            .partition_point(|line| line.start_ms.is_some_and(|start| start <= ms))
            .checked_sub(1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Search,
    Music,
    Playlists,
    Detail,
    Library(Option<i64>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayerScreen {
    #[default]
    Library,
    Track,
    Queue {
        from_track: bool,
    },
    Lyrics {
        from_track: bool,
    },
}

#[derive(Clone, Copy)]
pub enum SkipDirection {
    Forward,
    Backward,
}

use std::time::{Duration, Instant};

use crate::model::{Page, PlayerScreen, SkipDirection};

pub const TRACK_ROW_HEIGHT: f32 = 60.;
pub const PLAYLIST_CARD_WIDTH: f32 = 180.;
pub const PLAYLIST_COVER_SIZE: f32 = 156.;
pub const PLAYLIST_CARD_SPACING: f32 = 12.;
pub const PLAYLIST_CARD_ROW_HEIGHT: f32 = 240.;

const SIDEBAR_WIDTH: f32 = 228.;
const PAGE_HORIZONTAL_INSET: f32 = 62.;

pub fn page_content_width(window_width: f32) -> f32 {
    (window_width - SIDEBAR_WIDTH - PAGE_HORIZONTAL_INSET).max(360.)
}

pub fn playlist_grid_columns(window_width: f32) -> usize {
    let available = page_content_width(window_width);
    let stride = PLAYLIST_CARD_WIDTH + PLAYLIST_CARD_SPACING;
    ((available + PLAYLIST_CARD_SPACING) / stride)
        .floor()
        .max(1.) as usize
}

pub fn home_track_columns(window_width: f32) -> usize {
    if page_content_width(window_width) >= 1040. {
        2
    } else {
        1
    }
}

pub fn home_track_limit(window: iced::Size, has_other_sections: bool) -> usize {
    if home_track_columns(window.width) == 2 {
        if !has_other_sections {
            16
        } else if window.height >= 1080. {
            12
        } else {
            10
        }
    } else if !has_other_sections || window.height >= 820. {
        8
    } else {
        6
    }
}

pub fn home_playlist_limit(window: iced::Size, allow_two_rows: bool) -> usize {
    let cols = playlist_grid_columns(window.width);
    let rows = if allow_two_rows && window.height >= 1120. {
        2
    } else {
        1
    };
    cols * rows
}

pub fn search_input_id() -> iced::widget::Id {
    iced::widget::Id::new("search_query_input")
}

pub fn track_list_id(page: Page) -> iced::widget::Id {
    format!("tracks-{page:?}").into()
}

const PAGE_DURATION: Duration = Duration::from_millis(210);
const PLAYER_DURATION: Duration = Duration::from_millis(300);
const TRACK_SLIDE_DURATION: Duration = Duration::from_millis(250);

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

pub fn eased_progress(elapsed: Duration, duration: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / duration.as_secs_f32()).min(1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageDirection {
    Push,
    Pop,
}

pub enum OutgoingPage<D> {
    Page(Page),
    PreviousDetail,
    Detail(Box<D>),
}

pub struct PageTransition<D> {
    direction: PageDirection,
    outgoing: OutgoingPage<D>,
    started: Instant,
    duration: Duration,
}

#[derive(Clone, Copy)]
pub struct PageFrame {
    direction: PageDirection,
    started: Instant,
    duration: Duration,
}

impl<D> PageTransition<D> {
    pub fn push(outgoing: OutgoingPage<D>) -> Self {
        Self {
            direction: PageDirection::Push,
            outgoing,
            started: Instant::now(),
            duration: PAGE_DURATION,
        }
    }

    pub fn pop(outgoing: OutgoingPage<D>) -> Self {
        Self {
            direction: PageDirection::Pop,
            outgoing,
            started: Instant::now(),
            duration: PAGE_DURATION,
        }
    }

    pub fn active(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < self.duration
    }

    pub fn map_active<'a, T>(
        &'a self,
        now: Instant,
        render_outgoing: impl FnOnce(&'a OutgoingPage<D>) -> Option<T>,
    ) -> Option<(PageFrame, Option<T>)> {
        self.active(now).then(|| {
            (
                PageFrame {
                    direction: self.direction,
                    started: self.started,
                    duration: self.duration,
                },
                render_outgoing(&self.outgoing),
            )
        })
    }
}

impl PageFrame {
    pub fn direction(self) -> PageDirection {
        self.direction
    }

    pub fn active(self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < self.duration
    }

    #[cfg(test)]
    pub fn test_window(self) -> (Instant, Duration) {
        (self.started, self.duration)
    }

    pub fn progress(self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.started).as_secs_f32()
            / self.duration.as_secs_f32();
        ease_out_cubic(elapsed)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlayerScene {
    Library,
    Track,
    Queue,
    Lyrics,
}

impl From<PlayerScreen> for PlayerScene {
    fn from(screen: PlayerScreen) -> Self {
        match screen {
            PlayerScreen::Library => Self::Library,
            PlayerScreen::Track => Self::Track,
            PlayerScreen::Queue { .. } => Self::Queue,
            PlayerScreen::Lyrics { .. } => Self::Lyrics,
        }
    }
}

#[derive(Clone, Copy)]
pub struct PlayerFrame {
    pub from: PlayerScene,
    pub to: PlayerScene,
    pub progress: f32,
}

impl PlayerFrame {
    pub fn moves_title(self) -> bool {
        matches!(
            (self.from, self.to),
            (PlayerScene::Track, PlayerScene::Lyrics) | (PlayerScene::Lyrics, PlayerScene::Track)
        )
    }
}

#[derive(Clone, Copy)]
pub struct PlayerTransition {
    from: PlayerScreen,
    to: PlayerScreen,
    offset: f32,
    started: Instant,
    duration: Duration,
}

impl PlayerTransition {
    pub fn between(
        previous: PlayerScreen,
        next: PlayerScreen,
        running: Option<Self>,
    ) -> Option<Self> {
        let from = PlayerScene::from(previous);
        let to = PlayerScene::from(next);
        if from == to || from == PlayerScene::Queue || to == PlayerScene::Queue {
            return None;
        }
        let started = Instant::now();
        let offset = running
            .filter(|running| running.active(started) && PlayerScene::from(running.from) == to)
            .map_or(0., |running| 1. - running.frame(started).progress);
        (offset < 1.).then(|| Self {
            from: previous,
            to: next,
            offset,
            started,
            duration: PLAYER_DURATION.mul_f32((1. - offset).max(0.33)),
        })
    }

    pub fn active(self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < self.duration
    }

    pub fn outgoing(self) -> PlayerScreen {
        self.from
    }

    pub fn frame(self, now: Instant) -> PlayerFrame {
        let t = eased_progress(now.saturating_duration_since(self.started), self.duration);
        PlayerFrame {
            from: self.from.into(),
            to: self.to.into(),
            progress: self.offset + (1. - self.offset) * t,
        }
    }
}

pub struct TrackSlide {
    title: String,
    artwork: Option<String>,
    clock: SlideClock,
}

#[derive(Clone, Copy)]
pub struct SlideClock {
    direction: SkipDirection,
    started: Instant,
}

#[derive(Clone, Copy)]
pub struct SlideFrame {
    pub progress: f32,
    direction: SkipDirection,
}

impl TrackSlide {
    pub fn new((title, artwork, direction): (String, Option<String>, SkipDirection)) -> Self {
        Self {
            title,
            artwork,
            clock: SlideClock {
                direction,
                started: Instant::now(),
            },
        }
    }

    pub fn active(&self, now: Instant) -> Option<(&str, Option<&str>, SlideClock)> {
        self.clock
            .active(now)
            .then_some((self.title.as_str(), self.artwork.as_deref(), self.clock))
    }
}

impl SlideClock {
    pub fn active(self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < TRACK_SLIDE_DURATION
    }

    pub fn frame(self, now: Instant) -> Option<SlideFrame> {
        let elapsed = now.saturating_duration_since(self.started);
        (elapsed < TRACK_SLIDE_DURATION).then(|| SlideFrame {
            progress: eased_progress(elapsed, TRACK_SLIDE_DURATION),
            direction: self.direction,
        })
    }
}

impl SlideFrame {
    pub fn offsets(self, distance: f32) -> (f32, f32) {
        let distance = match self.direction {
            SkipDirection::Forward => distance,
            SkipDirection::Backward => -distance,
        };
        (-distance * self.progress, distance * (1. - self.progress))
    }
}

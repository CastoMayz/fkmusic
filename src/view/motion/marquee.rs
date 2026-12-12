use std::time::{Duration, Instant};

use iced::{
    Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse,
        renderer::{self, Renderer as _},
        text::{self, Paragraph as _, Renderer as _},
        widget::{Tree, tree},
    },
    alignment, window,
};

use super::animate::{FRAME_60FPS, eased_progress};

type Paragraph = <Renderer as text::Renderer>::Paragraph;

const FRAME_SOFTWARE: Duration = Duration::from_millis(33);
const OVERFLOW_EPSILON: f32 = 1.0;
const END_PADDING: f32 = 2.0;

const START_PAUSE: Duration = Duration::from_millis(1600);
const END_PAUSE: Duration = Duration::from_millis(1200);
const FADE_OUT: Duration = Duration::from_millis(450);
const RESET_PAUSE: Duration = Duration::from_millis(150);
const FADE_IN: Duration = Duration::from_millis(450);

const SCROLL_SPEED_PX_PER_SEC: f32 = 28.0;
const SCROLL_RAMP_SECS: f32 = 0.45;
const MIN_SCROLL_SECS: f32 = 0.8;

pub(in crate::view) fn text<'a, Message: 'a>(
    content: &'a str,
    size: f32,
    font: Font,
    color: Color,
    animate: bool,
) -> Element<'a, Message> {
    Element::new(Marquee {
        content,
        size,
        font,
        color,
        animate,
    })
}

struct Marquee<'a> {
    content: &'a str,
    size: f32,
    font: Font,
    color: Color,
    animate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    StartPause,
    Scroll,
    EndPause,
    FadeOut,
    ResetPause,
    FadeIn,
}

#[derive(Debug, Clone, Copy)]
struct CycleSample {
    phase: Phase,
    offset: f32,
    alpha: f32,
    remaining_in_phase: Duration,
}

fn scroll_profile(distance: f32) -> (Duration, f32) {
    let raw_secs = (distance / SCROLL_SPEED_PX_PER_SEC).max(0.0);
    let ramp = (raw_secs * 0.5).min(SCROLL_RAMP_SECS);
    let total_secs = (raw_secs + ramp).max(MIN_SCROLL_SECS);
    let ramp = ramp.min(total_secs * 0.5);
    (Duration::from_secs_f32(total_secs), ramp)
}

fn scroll_offset(t: f32, total_secs: f32, ramp: f32, distance: f32) -> f32 {
    if t <= 0.0 || distance <= 0.0 {
        return 0.0;
    }
    if t >= total_secs {
        return distance;
    }
    let cruise_speed = distance / (total_secs - ramp).max(f32::EPSILON);
    if ramp > 0.0 && t < ramp {
        0.5 * (cruise_speed / ramp) * t * t
    } else if ramp > 0.0 && t > total_secs - ramp {
        let rem = total_secs - t;
        distance - 0.5 * (cruise_speed / ramp) * rem * rem
    } else {
        0.5 * cruise_speed * ramp + cruise_speed * (t - ramp)
    }
}

fn sample_cycle(elapsed: Duration, distance: f32) -> CycleSample {
    let (scroll_dur, ramp) = scroll_profile(distance);
    let cycle_dur = START_PAUSE + scroll_dur + END_PAUSE + FADE_OUT + RESET_PAUSE + FADE_IN;
    let cycle_nanos = cycle_dur.as_nanos().max(1);
    let pos = Duration::from_nanos((elapsed.as_nanos() % cycle_nanos) as u64);

    if pos < START_PAUSE {
        return CycleSample {
            phase: Phase::StartPause,
            offset: 0.0,
            alpha: 1.0,
            remaining_in_phase: START_PAUSE - pos,
        };
    }

    let t = pos - START_PAUSE;
    if t < scroll_dur {
        return CycleSample {
            phase: Phase::Scroll,
            offset: scroll_offset(t.as_secs_f32(), scroll_dur.as_secs_f32(), ramp, distance),
            alpha: 1.0,
            remaining_in_phase: scroll_dur - t,
        };
    }

    let t = t - scroll_dur;
    if t < END_PAUSE {
        return CycleSample {
            phase: Phase::EndPause,
            offset: distance,
            alpha: 1.0,
            remaining_in_phase: END_PAUSE - t,
        };
    }

    let t = t - END_PAUSE;
    if t < FADE_OUT {
        return CycleSample {
            phase: Phase::FadeOut,
            offset: distance,
            alpha: 1.0 - eased_progress(t, FADE_OUT),
            remaining_in_phase: FADE_OUT - t,
        };
    }

    let t = t - FADE_OUT;
    if t < RESET_PAUSE {
        return CycleSample {
            phase: Phase::ResetPause,
            offset: 0.0,
            alpha: 0.0,
            remaining_in_phase: RESET_PAUSE - t,
        };
    }

    let t = t - RESET_PAUSE;
    CycleSample {
        phase: Phase::FadeIn,
        offset: 0.0,
        alpha: eased_progress(t, FADE_IN),
        remaining_in_phase: FADE_IN.saturating_sub(t),
    }
}

struct MarqueeState {
    content: String,
    size: f32,
    font: Font,
    paragraph: Option<Paragraph>,
    text_width: f32,
    line_height: f32,
    started: Option<Instant>,
    next_frame: Option<Instant>,
    offset: f32,
    alpha: f32,
}

impl Default for MarqueeState {
    fn default() -> Self {
        Self {
            content: String::new(),
            size: 0.0,
            font: Font::DEFAULT,
            paragraph: None,
            text_width: 0.0,
            line_height: 0.0,
            started: None,
            next_frame: None,
            offset: 0.0,
            alpha: 1.0,
        }
    }
}

impl MarqueeState {
    fn sync(&mut self, content: &str, size: f32, font: Font) {
        if self.paragraph.is_some()
            && self.content == content
            && (self.size - size).abs() < f32::EPSILON
            && self.font == font
        {
            return;
        }
        let line_height = text::LineHeight::default();
        let paragraph = Paragraph::with_text(text::Text {
            content,
            bounds: Size::INFINITE,
            size: Pixels(size),
            line_height,
            font,
            align_x: text::Alignment::Left,
            align_y: alignment::Vertical::Top,
            shaping: text::Shaping::Auto,
            wrapping: text::Wrapping::None,
        });
        let min_line_height = line_height.to_absolute(Pixels(size)).0;
        self.text_width = paragraph.min_width().ceil();
        self.line_height = paragraph.min_height().max(min_line_height).ceil();
        self.content.clear();
        self.content.push_str(content);
        self.size = size;
        self.font = font;
        self.paragraph = Some(paragraph);
        self.reset_motion();
    }

    fn reset_motion(&mut self) {
        self.started = None;
        self.next_frame = None;
        self.offset = 0.0;
        self.alpha = 1.0;
    }

    fn overflow(&self, available_width: f32) -> f32 {
        (self.text_width - available_width).max(0.0)
    }

    fn advance(
        &mut self,
        available_width: f32,
        animate: bool,
        gpu: bool,
        now: Instant,
    ) -> Option<Instant> {
        let overflow = self.overflow(available_width);
        if !animate || overflow <= OVERFLOW_EPSILON {
            self.reset_motion();
            return None;
        }

        let distance = overflow + END_PADDING;
        let started = *self.started.get_or_insert(now);
        let elapsed = now.saturating_duration_since(started);
        let sample = sample_cycle(elapsed, distance);
        self.offset = sample.offset;
        self.alpha = sample.alpha;

        let min_step = Duration::from_millis(1);
        let target = match sample.phase {
            Phase::StartPause | Phase::EndPause | Phase::ResetPause => {
                now + sample.remaining_in_phase.max(min_step)
            }
            Phase::Scroll | Phase::FadeOut | Phase::FadeIn => {
                let interval = if gpu { FRAME_60FPS } else { FRAME_SOFTWARE };
                let step = interval.min(sample.remaining_in_phase).max(min_step);
                let candidate = now + step;
                match self.next_frame {
                    Some(scheduled) if scheduled > now && scheduled <= candidate => scheduled,
                    _ => candidate,
                }
            }
        };
        self.next_frame = Some(target);
        Some(target)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Marquee<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<MarqueeState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(MarqueeState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<MarqueeState>();
        state.sync(self.content, self.size, self.font);
        let size = limits.resolve(
            Length::Fill,
            Length::Shrink,
            Size::new(state.text_width, state.line_height),
        );
        if !self.animate || state.overflow(size.width) <= OVERFLOW_EPSILON {
            state.reset_motion();
        }
        layout::Node::new(size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        renderer: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<MarqueeState>();
        let bounds = layout.bounds();
        if bounds.intersection(viewport).is_none() {
            state.reset_motion();
            return;
        }
        if let Some(next) = state.advance(
            bounds.width,
            self.animate,
            matches!(renderer, Renderer::Primary(_)),
            *now,
        ) {
            shell.request_redraw_at(next);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<MarqueeState>();
        let Some(paragraph) = &state.paragraph else {
            return;
        };
        let overflow = state.overflow(bounds.width);
        let (offset, alpha) = if self.animate && overflow > OVERFLOW_EPSILON {
            (
                state.offset.clamp(0.0, overflow + END_PADDING),
                state.alpha.clamp(0.0, 1.0),
            )
        } else {
            (0.0, 1.0)
        };
        if alpha <= 0.001 {
            return;
        }
        let color = Color {
            a: self.color.a * alpha,
            ..self.color
        };
        renderer.with_layer(clip, |renderer| {
            renderer.fill_paragraph(
                paragraph,
                Point::new(bounds.x - offset, bounds.y),
                color,
                clip,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout::Limits;
    use iced::advanced::widget::Tree;

    use crate::view::style;

    #[test]
    fn fitting_text_stays_stationary_and_schedules_no_redraws() {
        let mut state = MarqueeState {
            text_width: 120.0,
            ..Default::default()
        };
        let now = Instant::now();
        assert!(state.advance(160.0, true, true, now).is_none());
        assert_eq!(state.offset, 0.0);
        assert_eq!(state.alpha, 1.0);
        assert!(state.started.is_none());

        // Within epsilon also stays stationary.
        assert!(state.advance(119.5, true, true, now).is_none());
        assert_eq!(state.offset, 0.0);
        assert_eq!(state.alpha, 1.0);
    }

    #[test]
    fn overflowing_text_scrolls_fades_resets_and_repeats() {
        let mut state = MarqueeState {
            text_width: 240.0,
            ..Default::default()
        };
        let available = 140.0;
        let distance = (240.0 - available) + END_PADDING;
        let (scroll_dur, _) = scroll_profile(distance);
        let t0 = Instant::now();

        // 1. Initial pause at start: offset 0, alpha 1, single redraw at end of pause.
        let next = state.advance(available, true, true, t0).unwrap();
        assert_eq!(state.offset, 0.0);
        assert_eq!(state.alpha, 1.0);
        assert_eq!(next, t0 + START_PAUSE);

        // 2. Halfway through scrolling: offset advances smoothly, alpha stays 1.
        let mid_scroll = t0 + START_PAUSE + scroll_dur / 2;
        let next = state.advance(available, true, true, mid_scroll).unwrap();
        assert!(state.offset > 0.0 && state.offset < distance);
        assert_eq!(state.alpha, 1.0);
        assert_eq!(next, mid_scroll + FRAME_60FPS);

        // Mid-frame redraw keeps the scheduled deadline instead of pushing it out.
        let half_frame = mid_scroll + FRAME_60FPS / 2;
        let kept = state.advance(available, true, true, half_frame).unwrap();
        assert_eq!(kept, next);

        // 3. End pause: full end of title visible, single redraw at end of pause.
        let end_pause_start = t0 + START_PAUSE + scroll_dur;
        let next = state.advance(available, true, true, end_pause_start).unwrap();
        assert!((state.offset - distance).abs() < 0.01);
        assert_eq!(state.alpha, 1.0);
        assert_eq!(next, end_pause_start + END_PAUSE);

        // 4. Fade out at the end of the title.
        let mid_fade_out = end_pause_start + END_PAUSE + FADE_OUT / 2;
        let _ = state.advance(available, true, true, mid_fade_out).unwrap();
        assert!((state.offset - distance).abs() < 0.01);
        assert!(state.alpha > 0.0 && state.alpha < 1.0);

        // 5. Reset pause: text is hidden and already returned to the start.
        let reset_start = end_pause_start + END_PAUSE + FADE_OUT;
        let next = state.advance(available, true, true, reset_start).unwrap();
        assert_eq!(state.offset, 0.0);
        assert_eq!(state.alpha, 0.0);
        assert_eq!(next, reset_start + RESET_PAUSE);

        // 6. Fade in back at the start.
        let mid_fade_in = reset_start + RESET_PAUSE + FADE_IN / 2;
        let _ = state.advance(available, true, true, mid_fade_in).unwrap();
        assert_eq!(state.offset, 0.0);
        assert!(state.alpha > 0.0 && state.alpha < 1.0);

        // 7. Full cycle repeats cleanly from StartPause.
        let cycle_end = reset_start + RESET_PAUSE + FADE_IN;
        let next = state.advance(available, true, true, cycle_end).unwrap();
        assert_eq!(state.offset, 0.0);
        assert_eq!(state.alpha, 1.0);
        assert_eq!(next, cycle_end + START_PAUSE);
    }

    #[test]
    fn disabling_animations_or_widening_resets_and_stops_marquee() {
        let mut state = MarqueeState {
            text_width: 260.0,
            ..Default::default()
        };
        let t0 = Instant::now();
        let _ = state.advance(140.0, true, true, t0).unwrap();
        let _ = state
            .advance(140.0, true, true, t0 + START_PAUSE + Duration::from_secs(1))
            .unwrap();
        assert!(state.offset > 0.0);

        // Disabling animations resets to stationary immediately.
        assert!(state.advance(140.0, false, true, t0 + Duration::from_secs(3)).is_none());
        assert_eq!(state.offset, 0.0);
        assert_eq!(state.alpha, 1.0);

        // Re-enabling and then widening past text_width stops scheduling.
        let _ = state.advance(140.0, true, true, t0 + Duration::from_secs(4)).unwrap();
        assert!(state.advance(300.0, true, true, t0 + Duration::from_secs(5)).is_none());
        assert_eq!(state.offset, 0.0);
        assert_eq!(state.alpha, 1.0);
    }

    #[tokio::test]
    async fn widget_measures_real_titles_resets_on_change_and_skips_offscreen_redraws() {
        let renderer = crate::view::test_renderer().await;
        let limits = Limits::new(Size::ZERO, Size::new(150.0, 40.0));
        let viewport = Rectangle::with_size(Size::new(400.0, 300.0));
        let mut clipboard = iced::advanced::clipboard::Null;

        // Short title fits -> no redraw requested.
        let mut short: Element<'_, ()> = text("Короткий", 14.0, style::STRONG, Color::WHITE, true);
        let mut tree = Tree::new(short.as_widget());
        let node = short.as_widget_mut().layout(&mut tree, &renderer, &limits);
        assert_eq!(node.size().width, 150.0);
        assert!(node.size().height >= 14.0);

        let t0 = Instant::now();
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        short.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(t0)),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        assert_eq!(shell.redraw_request(), window::RedrawRequest::Wait);

        // Long title overflows -> starts cycle and scrolls.
        let long_title = "Очень длинное название трека, которое точно не помещается в карточку волны";
        let mut long: Element<'_, ()> = text(long_title, 14.0, style::STRONG, Color::WHITE, true);
        long.as_widget().diff(&mut tree);
        let node = long.as_widget_mut().layout(&mut tree, &renderer, &limits);
        assert!(tree.state.downcast_ref::<MarqueeState>().text_width > 150.0);

        let mut shell = Shell::new(&mut messages);
        long.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(t0)),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        assert!(matches!(
            shell.redraw_request(),
            window::RedrawRequest::At(_)
        ));

        let mut shell = Shell::new(&mut messages);
        long.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(
                t0 + START_PAUSE + Duration::from_secs(1),
            )),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        assert!(tree.state.downcast_ref::<MarqueeState>().offset > 0.0);

        // Changing to another long title resets offset back to 0.
        let mut other: Element<'_, ()> = text(
            "Другое очень длинное название композиции для проверки сброса бегущей строки",
            14.0,
            style::STRONG,
            Color::WHITE,
            true,
        );
        other.as_widget().diff(&mut tree);
        let node = other.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let state = tree.state.downcast_ref::<MarqueeState>();
        assert_eq!(state.offset, 0.0);
        assert_eq!(state.alpha, 1.0);
        assert!(state.started.is_none());

        // Off-screen widget does not request redraws.
        let offscreen = Rectangle::new(Point::new(0.0, 500.0), Size::new(400.0, 300.0));
        let mut shell = Shell::new(&mut messages);
        other.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(t0)),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &offscreen,
        );
        assert_eq!(shell.redraw_request(), window::RedrawRequest::Wait);
    }
}

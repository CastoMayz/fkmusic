use std::time::{Duration, Instant};

use iced::{
    Border, Color, Element, Event, Fill, Font, Length, Pixels, Point, Rectangle, Renderer, Size,
    Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout,
        renderer::{self, Renderer as _},
        text::{self, Paragraph as _, Renderer as _},
        widget::{Tree, tree},
    },
    alignment, mouse, touch, window,
};

use super::style::{ACCENT, ACCENT_BRIGHT, BORDER_STRONG, MUTED, PAPER, SANS};
use crate::{Message, lyrics::Lyrics};

const INSET: f32 = 16.;
const SCROLL_GUTTER: f32 = 17.;
const ROW_GAP: f32 = 4.;
const FOLLOW_DURATION: Duration = Duration::from_millis(280);
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const MAX_TRAVEL: f32 = 136.;

type Paragraph = <Renderer as text::Renderer>::Paragraph;

pub(super) fn view(
    lyrics: &Lyrics,
    generation: u64,
    position: Duration,
    follow: bool,
    can_seek: bool,
) -> Element<'_, Message> {
    let ms = u64::try_from(position.as_millis()).unwrap_or(u64::MAX);
    Element::new(TimedLyrics {
        lyrics,
        generation,
        anchor: lyrics.last_started(ms).unwrap_or_default(),
        active: lyrics.line_at(position),
        follow,
        can_seek,
    })
}

struct TimedLyrics<'a> {
    lyrics: &'a Lyrics,
    generation: u64,
    anchor: usize,
    active: Option<usize>,
    follow: bool,
    can_seek: bool,
}

struct Row {
    top: f32,
    height: f32,
    paragraph: Option<Paragraph>,
}

impl Row {
    fn center(&self) -> f32 {
        self.top + self.height * 0.5
    }
}

struct Transition {
    started: Instant,
    from: f32,
    to: f32,
    previous_active: Option<usize>,
    progress: f32,
}

#[derive(Default)]
struct State {
    generation: Option<u64>,
    width: f32,
    rows: Vec<Row>,
    offset: f32,
    target: f32,
    active: Option<usize>,
    follow: bool,
    transition: Option<Transition>,
    pressed: Option<usize>,
    scrollbar_drag: Option<f32>,
    touch: Option<TouchDrag>,
}

struct TouchDrag {
    finger: touch::Finger,
    y: f32,
    scrolling: bool,
}

impl State {
    fn measure(&mut self, lyrics: &Lyrics, width: f32) {
        let text_bounds = Size::new((width - 2. * INSET - SCROLL_GUTTER).max(1.), f32::INFINITY);
        if self.rows.is_empty() {
            self.rows = lyrics
                .lines
                .iter()
                .map(|line| Row {
                    top: 0.,
                    height: 0.,
                    paragraph: (!line.text.is_empty()).then(|| {
                        Paragraph::with_text(text::Text {
                            content: &line.text,
                            bounds: text_bounds,
                            size: Pixels(29.),
                            line_height: text::LineHeight::Relative(1.25),
                            font: Font {
                                weight: iced::font::Weight::Bold,
                                ..SANS
                            },
                            align_x: text::Alignment::Left,
                            align_y: alignment::Vertical::Top,
                            shaping: text::Shaping::Auto,
                            wrapping: text::Wrapping::WordOrGlyph,
                        })
                    }),
                })
                .collect();
        }
        let mut top = 0.;
        for row in &mut self.rows {
            row.top = top;
            row.height = if let Some(paragraph) = &mut row.paragraph {
                if paragraph.bounds() != text_bounds {
                    paragraph.resize(text_bounds);
                }
                paragraph.min_height().ceil() + 14.
            } else {
                13.
            };
            top += row.height + ROW_GAP;
        }
        self.width = width;
    }

    fn max_offset(&self) -> f32 {
        self.rows
            .last()
            .map_or(0., |last| last.center() - self.first_center())
    }

    fn first_center(&self) -> f32 {
        self.rows.first().map_or(0., Row::center)
    }

    fn origin(&self, height: f32) -> f32 {
        height * 0.34 - self.first_center() - self.offset
    }

    fn line_at(&self, point: Point, size: Size) -> Option<usize> {
        let y = point.y - self.origin(size.height);
        let index = self.rows.partition_point(|row| row.top + row.height <= y);
        let row = self.rows.get(index)?;
        let paragraph = row.paragraph.as_ref()?;
        (y >= row.top && point.x <= paragraph.min_width() + 2. * INSET).then_some(index)
    }

    fn sync(&mut self, widget: &TimedLyrics<'_>, width: f32) {
        let new_track = self.generation != Some(widget.generation);
        if new_track {
            *self = Self {
                generation: Some(widget.generation),
                ..Self::default()
            };
        }
        let resized = self.width != width;
        if new_track || resized {
            self.measure(widget.lyrics, width);
        }
        let desired = self
            .rows
            .get(widget.anchor)
            .map_or(0., |row| row.center() - self.first_center());
        let target = if widget.follow {
            desired
        } else {
            self.offset.min(self.max_offset())
        };
        if new_track || resized || (self.follow && !widget.follow) {
            self.offset = target;
            self.transition = None;
        } else if (widget.follow && target != self.target) || self.active != widget.active {
            let from = self
                .offset
                .clamp((target - MAX_TRAVEL).max(0.), target + MAX_TRAVEL);
            self.offset = from;
            self.transition = Some(Transition {
                started: Instant::now(),
                from,
                to: target,
                previous_active: self.active,
                progress: 0.,
            });
        }
        self.target = target;
        self.active = widget.active;
        self.follow = widget.follow;
    }

    fn animate(&mut self, now: Instant) -> bool {
        let Some(transition) = &mut self.transition else {
            return false;
        };
        let time = (now
            .saturating_duration_since(transition.started)
            .as_secs_f32()
            / FOLLOW_DURATION.as_secs_f32())
        .min(1.);
        transition.progress = 1. - (1. - time).powi(3);
        self.offset = transition.from + (transition.to - transition.from) * transition.progress;
        if time >= 1. {
            self.transition = None;
        }
        self.transition.is_some()
    }

    fn emphasis(&self, index: usize) -> f32 {
        let current = f32::from(self.active == Some(index));
        let Some(transition) = &self.transition else {
            return current;
        };
        let previous = f32::from(transition.previous_active == Some(index));
        previous + (current - previous) * transition.progress
    }

    fn scroll_to(&mut self, offset: f32) {
        self.offset = offset.clamp(0., self.max_offset());
        self.target = self.offset;
        self.transition = None;
        self.pressed = None;
    }

    fn scrollbar(&self, size: Size) -> Option<Rectangle> {
        let max = self.max_offset();
        if max <= 0. || size.height <= 0. {
            return None;
        }
        let height = (size.height * size.height / (size.height + max))
            .max(25.)
            .min(size.height);
        Some(Rectangle {
            x: size.width - 6.,
            y: self.offset / max * (size.height - height),
            width: 4.,
            height,
        })
    }

    fn drag_scrollbar(&mut self, size: Size, y: f32, grab: f32) {
        if let Some(thumb) = self.scrollbar(size)
            && size.height > thumb.height
        {
            self.scroll_to((y - grab) / (size.height - thumb.height) * self.max_offset());
        }
    }
}

impl TimedLyrics<'_> {
    fn manual_scroll(&self, shell: &mut Shell<'_, Message>) {
        if self.follow {
            shell.publish(Message::FollowLyrics(false));
        }
        shell.capture_event();
        shell.request_redraw();
    }

    fn release(
        &self,
        state: &mut State,
        point: Option<Point>,
        size: Size,
        shell: &mut Shell<'_, Message>,
    ) {
        if let Some(index) = state.pressed.take() {
            if point.and_then(|point| state.line_at(point, size)) == Some(index)
                && let Some(ms) = self.lyrics.lines[index].start_ms
            {
                shell.publish(Message::SeekLyric(ms));
            }
            shell.capture_event();
        }
    }
}

impl Widget<Message, Theme, Renderer> for TimedLyrics<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, tree: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let size = limits.resolve(Fill, Fill, Size::ZERO);
        tree.state.downcast_mut::<State>().sync(self, size.width);
        layout::Node::new(size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let size = bounds.size();
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if state.animate(*now) {
                shell.request_redraw_at(*now + FRAME_INTERVAL);
            }
            return;
        }

        let point = cursor.position_in(bounds);
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if point.is_some() => {
                let pixels = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * 48.,
                    mouse::ScrollDelta::Pixels { y, .. } => *y,
                };
                if pixels.abs() > 0. && state.max_offset() > 0. {
                    state.scroll_to(state.offset - pixels);
                    self.manual_scroll(shell);
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(point) = point {
                    if point.x >= size.width - SCROLL_GUTTER
                        && let Some(thumb) = state.scrollbar(size)
                    {
                        let grab = if (thumb.y..=thumb.y + thumb.height).contains(&point.y) {
                            point.y - thumb.y
                        } else {
                            thumb.height * 0.5
                        };
                        state.scrollbar_drag = Some(grab);
                        state.drag_scrollbar(size, point.y, grab);
                        self.manual_scroll(shell);
                    } else if self.can_seek {
                        state.pressed = state.line_at(point, size);
                        if state.pressed.is_some() {
                            shell.capture_event();
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(grab) = state.scrollbar_drag {
                    state.drag_scrollbar(size, position.y - bounds.y, grab);
                    self.manual_scroll(shell);
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.scrollbar_drag.take().is_some() {
                    shell.capture_event();
                } else {
                    self.release(state, point, size, shell);
                }
            }
            Event::Touch(touch::Event::FingerPressed { id, position })
                if state.touch.is_none() && bounds.contains(*position) =>
            {
                state.touch = Some(TouchDrag {
                    finger: *id,
                    y: position.y,
                    scrolling: false,
                });
                if self.can_seek {
                    let point = Point::new(position.x - bounds.x, position.y - bounds.y);
                    state.pressed = state.line_at(point, size);
                }
                shell.capture_event();
            }
            Event::Touch(touch::Event::FingerMoved { id, position }) => {
                if let Some(drag) = state.touch.as_mut().filter(|drag| drag.finger == *id) {
                    let delta = position.y - drag.y;
                    if drag.scrolling || delta.abs() > 5. {
                        drag.scrolling = true;
                        drag.y = position.y;
                        state.scroll_to(state.offset - delta);
                        self.manual_scroll(shell);
                    }
                }
            }
            Event::Touch(touch::Event::FingerLifted { id, position })
                if state.touch.as_ref().is_some_and(|drag| drag.finger == *id) =>
            {
                state.touch = None;
                let point = bounds
                    .contains(*position)
                    .then(|| Point::new(position.x - bounds.x, position.y - bounds.y));
                self.release(state, point, size, shell);
                shell.capture_event();
            }
            Event::Touch(touch::Event::FingerLost { id, .. })
                if state.touch.as_ref().is_some_and(|drag| drag.finger == *id) =>
            {
                state.touch = None;
                state.pressed = None;
            }
            Event::Window(window::Event::Unfocused) => {
                state.pressed = None;
                state.scrollbar_drag = None;
                state.touch = None;
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        if let Some(point) = cursor.position_in(bounds)
            && ((self.can_seek && state.line_at(point, bounds.size()).is_some())
                || (point.x >= bounds.width - SCROLL_GUTTER && state.max_offset() > 0.))
        {
            return mouse::Interaction::Pointer;
        }
        mouse::Interaction::None
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let size = bounds.size();
        let origin = bounds.y + state.origin(size.height);
        let first = state
            .rows
            .partition_point(|row| origin + row.top + row.height <= clip.y);
        let hovered = if self.can_seek {
            cursor
                .position_in(bounds)
                .and_then(|point| state.line_at(point, size))
        } else {
            None
        };
        renderer.with_layer(clip, |renderer| {
            for (index, row) in state.rows.iter().enumerate().skip(first) {
                let y = origin + row.top;
                if y >= clip.y + clip.height {
                    break;
                }
                let Some(paragraph) = &row.paragraph else {
                    continue;
                };
                let strength = state.emphasis(index);
                let fade = if self.follow {
                    let center = y + row.height * 0.5;
                    ((center - bounds.y).min(bounds.y + size.height - center) / 42.).clamp(0.35, 1.)
                } else {
                    1.
                };
                if strength > 0. || hovered == Some(index) {
                    let background = if hovered == Some(index) { 0.07 } else { 0. };
                    let quad = renderer::Quad {
                        bounds: Rectangle {
                            x: bounds.x,
                            y,
                            width: (size.width - SCROLL_GUTTER).max(1.),
                            height: row.height,
                        },
                        border: Border::default().rounded(10.),
                        ..renderer::Quad::default()
                    };
                    renderer.fill_quad(
                        quad,
                        Color {
                            a: (background + strength * 0.16) * fade,
                            ..ACCENT
                        },
                    );
                    if strength > 0. {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: Rectangle {
                                    x: bounds.x + 4.,
                                    y: y + 9.,
                                    width: 3.5,
                                    height: row.height - 18.,
                                },
                                border: Border::default().rounded(2.),
                                ..renderer::Quad::default()
                            },
                            Color {
                                a: strength * fade,
                                ..ACCENT_BRIGHT
                            },
                        );
                    }
                }
                let color = Color {
                    r: MUTED.r + (PAPER.r - MUTED.r) * strength,
                    g: MUTED.g + (PAPER.g - MUTED.g) * strength,
                    b: MUTED.b + (PAPER.b - MUTED.b) * strength,
                    a: fade * (0.62 + 0.38 * strength),
                };
                renderer.fill_paragraph(
                    paragraph,
                    Point::new(bounds.x + INSET, y + 7.),
                    color,
                    clip,
                );
            }
            if let Some(thumb) = state.scrollbar(size) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: bounds.x + thumb.x,
                            y: bounds.y + thumb.y,
                            ..thumb
                        },
                        border: Border::default().rounded(2.),
                        ..renderer::Quad::default()
                    },
                    BORDER_STRONG,
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::Line;

    #[test]
    fn distant_seeks_ease_into_view_and_manual_mode_stops_the_transition() {
        let lyrics = Lyrics {
            lines: (0..12)
                .map(|index| Line {
                    text: format!("Строка {index}"),
                    start_ms: Some(index * 1000),
                    end_ms: None,
                })
                .collect(),
            ..Lyrics::default()
        };
        let mut widget = TimedLyrics {
            lyrics: &lyrics,
            generation: 1,
            anchor: 0,
            active: Some(0),
            follow: true,
            can_seek: true,
        };
        let mut state = State::default();
        state.sync(&widget, 600.);
        widget.anchor = 10;
        widget.active = Some(10);
        state.sync(&widget, 600.);

        assert_eq!(state.offset, state.target - MAX_TRAVEL);
        let started = state.transition.as_ref().unwrap().started;
        assert!(state.animate(started + FOLLOW_DURATION / 2));
        assert!(state.offset > state.target - MAX_TRAVEL / 2. && state.offset < state.target);
        assert!(state.emphasis(10) > state.emphasis(0));

        let offset = state.offset;
        widget.follow = false;
        state.sync(&widget, 600.);
        assert!(!state.animate(started + FOLLOW_DURATION));
        assert_eq!(state.offset, offset);
    }
}

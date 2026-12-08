use std::time::{Duration, Instant};

use iced::advanced::{
    Clipboard, Layout, Shell, Widget,
    image::{self as core_image, FilterMethod, Handle},
    layout, mouse, overlay,
    renderer::{self, Renderer as _},
    widget::{Operation, Tree, tree},
};
use iced::widget::{canvas, image as widget_image};
use iced::{
    Border, Color, ContentFit, Element, Event, Fill, Length, Point, Rectangle, Renderer, Rotation,
    Size, Theme, Vector, window,
};

use super::style::{ACCENT, BG, PANEL, PRIMARY};

const FRAME_60FPS: Duration = Duration::from_millis(16);
const DECORATIVE_FRAME: Duration = Duration::from_millis(67);
const REVEAL_DURATION: Duration = Duration::from_millis(220);
const IMAGE_FADE_DURATION: Duration = Duration::from_millis(250);
const AMBIENT_DURATION: Duration = Duration::from_millis(450);

fn ease_out_cubic(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: lerp(a.r, b.r, t),
        g: lerp(a.g, b.g, t),
        b: lerp(a.b, b.b, t),
        a: lerp(a.a, b.a, t),
    }
}

pub fn reveal<'a, Message: 'a>(
    key: u64,
    veil_color: Color,
    animate_on_mount: bool,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Reveal {
        key,
        veil_color,
        slide_distance: 10.,
        animate_on_mount,
        content: content.into(),
    })
}

struct Reveal<'a, Message> {
    key: u64,
    veil_color: Color,
    slide_distance: f32,
    animate_on_mount: bool,
    content: Element<'a, Message>,
}

#[derive(Default)]
struct RevealState {
    key: Option<u64>,
    started: Option<Instant>,
    progress: f32,
}

impl<Message> Widget<Message, Theme, Renderer> for Reveal<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RevealState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(RevealState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<RevealState>();
        if state.key != Some(self.key) {
            let should_animate = state.key.is_some() || self.animate_on_mount;
            state.key = Some(self.key);
            if should_animate {
                state.started = Some(Instant::now());
                state.progress = 0.;
            } else {
                state.started = None;
                state.progress = 1.;
            }
        }
        let child = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<RevealState>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(started) = state.started
        {
            let elapsed = now.saturating_duration_since(started).as_secs_f32()
                / REVEAL_DURATION.as_secs_f32();
            if elapsed >= 1. {
                state.started = None;
                state.progress = 1.;
            } else {
                state.progress = ease_out_cubic(elapsed);
                shell.request_redraw_at(*now + FRAME_60FPS);
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap(),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().unwrap(),
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<RevealState>();
        let bounds = layout.bounds();
        let child_layout = layout.children().next().unwrap();
        if state.progress >= 1. || state.started.is_none() {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
            );
            return;
        }
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let offset_y = (1. - state.progress) * self.slide_distance;
        renderer.with_layer(clip, |renderer| {
            renderer.with_translation(Vector::new(0., offset_y), |renderer| {
                self.content.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    child_layout,
                    cursor,
                    &clip,
                );
            });
            let veil_alpha = (1. - state.progress).powi(2) * 0.72;
            if veil_alpha > 0.01 {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: clip,
                        ..renderer::Quad::default()
                    },
                    Color {
                        a: veil_alpha,
                        ..self.veil_color
                    },
                );
            }
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

pub fn fade_image<'a, Message: 'a>(
    handle: Handle,
    width: impl Into<Length>,
    height: impl Into<Length>,
    radius: f32,
    content_fit: ContentFit,
    animate_on_mount: bool,
) -> Element<'a, Message> {
    Element::new(FadeImage {
        handle,
        width: width.into(),
        height: height.into(),
        radius,
        content_fit,
        animate_on_mount,
    })
}

struct FadeImage {
    handle: Handle,
    width: Length,
    height: Length,
    radius: f32,
    content_fit: ContentFit,
    animate_on_mount: bool,
}

#[derive(Default)]
struct FadeImageState {
    id: Option<core_image::Id>,
    started: Option<Instant>,
    progress: f32,
}

impl<Message> Widget<Message, Theme, Renderer> for FadeImage {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<FadeImageState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(FadeImageState::default())
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<FadeImageState>();
        let id = self.handle.id();
        if state.id != Some(id) {
            let should_animate = state.id.is_some() || self.animate_on_mount;
            state.id = Some(id);
            if should_animate {
                state.started = Some(Instant::now());
                state.progress = 0.;
            } else {
                state.started = None;
                state.progress = 1.;
            }
        }
        widget_image::layout(
            renderer,
            limits,
            &self.handle,
            self.width,
            self.height,
            None,
            self.content_fit,
            Rotation::default(),
            false,
        )
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<FadeImageState>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(started) = state.started
        {
            let elapsed = now.saturating_duration_since(started).as_secs_f32()
                / IMAGE_FADE_DURATION.as_secs_f32();
            if elapsed >= 1. {
                state.started = None;
                state.progress = 1.;
            } else {
                state.progress = ease_out_cubic(elapsed);
                shell.request_redraw_at(*now + FRAME_60FPS);
            }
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
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<FadeImageState>();
        let progress = if state.started.is_some() {
            state.progress
        } else {
            1.
        };
        if progress < 1. {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: Border::default().rounded(self.radius),
                    ..renderer::Quad::default()
                },
                PANEL,
            );
        }
        widget_image::draw(
            renderer,
            layout,
            &self.handle,
            None,
            self.radius.into(),
            self.content_fit,
            FilterMethod::Linear,
            Rotation::default(),
            progress,
            lerp(0.96, 1., progress),
        );
    }
}

pub fn equalizer<'a, Message: 'a>(
    position: Duration,
    color: Color,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    canvas::Canvas::new(Equalizer {
        phase: position.as_secs_f32() * 5.2,
        color,
    })
    .width(width)
    .height(height)
    .into()
}

struct Equalizer {
    phase: f32,
    color: Color,
}

impl<Message> canvas::Program<Message> for Equalizer {
    type State = ();

    fn draw(
        &self,
        _: &Self::State,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let bars = 4;
        let gap = (bounds.width * 0.14).max(1.5);
        let bar_w = ((bounds.width - gap * (bars as f32 - 1.)) / bars as f32).max(2.);
        let speeds = [1.0, 1.35, 0.85, 1.2];
        let offsets = [0.2, 1.7, 3.1, 4.5];
        for i in 0..bars {
            let wave = ((self.phase * speeds[i] + offsets[i]).sin() + 1.) * 0.5;
            let ratio = 0.24 + wave * 0.72;
            let bar_h = (bounds.height * ratio).max(2.5);
            let x = i as f32 * (bar_w + gap);
            let y = bounds.height - bar_h;
            frame.fill(
                &canvas::Path::rounded_rectangle(
                    Point::new(x, y),
                    Size::new(bar_w, bar_h),
                    (bar_w * 0.5).into(),
                ),
                self.color,
            );
        }
        vec![frame.into_geometry()]
    }
}

pub fn hero_backdrop<'a, Message: 'a>(active: bool) -> Element<'a, Message> {
    canvas::Canvas::new(HeroBackdrop { active })
        .width(Fill)
        .height(Fill)
        .into()
}

struct HeroBackdrop {
    active: bool,
}

#[derive(Default)]
struct HeroBackdropState {
    idle: canvas::Cache,
    active: canvas::Cache,
}

impl<Message> canvas::Program<Message> for HeroBackdrop {
    type State = HeroBackdropState;

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let (geometry, intensity) = if self.active {
            (&state.active, 1.)
        } else {
            (&state.idle, 0.)
        };
        vec![geometry.draw(renderer, bounds.size(), |frame| {
            let bg = canvas::gradient::Linear::new(
                Point::new(0., 0.),
                Point::new(bounds.width, bounds.height),
            )
            .add_stop(0., Color::from_rgb(0.092, 0.052, 0.078))
            .add_stop(0.55, Color::from_rgb(0.195, 0.055, 0.115))
            .add_stop(1., Color::from_rgb(0.095, 0.062, 0.120));
            frame.fill(
                &canvas::Path::rounded_rectangle(Point::ORIGIN, bounds.size(), 18.0.into()),
                bg,
            );

            let drift_x = 14. * intensity;
            let glow_alpha = 0.12 + 0.08 * intensity;
            frame.fill(
                &canvas::Path::circle(
                    Point::new(bounds.width * 0.78 + drift_x, bounds.height * 0.25),
                    bounds.height * 0.68,
                ),
                Color {
                    a: glow_alpha,
                    ..ACCENT
                },
            );
            frame.fill(
                &canvas::Path::circle(
                    Point::new(bounds.width * 0.22 - drift_x * 0.5, bounds.height * 0.92),
                    bounds.height * 0.52,
                ),
                Color {
                    a: 0.11 + 0.05 * intensity,
                    ..PRIMARY
                },
            );

            let stroke = canvas::Stroke::default().with_width(1.5).with_color(Color {
                a: 0.14 + 0.10 * intensity,
                ..ACCENT
            });
            for layer in 0..3 {
                let amp = 12. + layer as f32 * 8.;
                let phase = layer as f32 * 0.9;
                let wave = canvas::Path::new(|path| {
                    let start_x = bounds.width * 0.48;
                    let base_y = bounds.height * (0.34 + layer as f32 * 0.18);
                    path.move_to(Point::new(start_x, base_y));
                    let steps = 16;
                    for step in 1..=steps {
                        let t = step as f32 / steps as f32;
                        let x = lerp(start_x, bounds.width + 10., t);
                        let y = base_y + (t * std::f32::consts::PI * 2.2 + phase).sin() * amp;
                        path.line_to(Point::new(x, y));
                    }
                });
                frame.stroke(&wave, stroke);
            }
        })]
    }
}

pub fn ambient_backdrop<'a, Message: 'a>(accent: Option<Color>) -> Element<'a, Message> {
    canvas::Canvas::new(AmbientBackdrop {
        target: accent.unwrap_or(PRIMARY),
    })
    .width(Fill)
    .height(Fill)
    .into()
}

struct AmbientBackdrop {
    target: Color,
}

struct AmbientState {
    geometry: canvas::Cache,
    current: Color,
    from: Color,
    target: Color,
    started: Option<Instant>,
}

impl Default for AmbientState {
    fn default() -> Self {
        Self {
            geometry: canvas::Cache::new(),
            current: PRIMARY,
            from: PRIMARY,
            target: PRIMARY,
            started: None,
        }
    }
}

impl<Message> canvas::Program<Message> for AmbientBackdrop {
    type State = AmbientState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if state.target != self.target {
            state.geometry.clear();
            state.from = state.current;
            state.target = self.target;
            state.started = Some(Instant::now());
            return Some(canvas::Action::request_redraw());
        }
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let started = state.started?;
        let elapsed =
            now.saturating_duration_since(started).as_secs_f32() / AMBIENT_DURATION.as_secs_f32();
        if elapsed >= 1. {
            state.current = state.target;
            state.started = None;
            None
        } else {
            state.current = lerp_color(state.from, state.target, ease_out_cubic(elapsed));
            Some(canvas::Action::request_redraw_at(*now + DECORATIVE_FRAME))
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let geometry = if state.started.is_some() {
            let mut frame = canvas::Frame::new(renderer, bounds.size());
            draw_ambient(&mut frame, bounds.size(), state.current);
            frame.into_geometry()
        } else {
            state.geometry.draw(renderer, bounds.size(), |frame| {
                draw_ambient(frame, bounds.size(), self.target);
            })
        };
        vec![geometry]
    }
}

fn draw_ambient(frame: &mut canvas::Frame, size: Size, color: Color) {
    frame.fill_rectangle(Point::ORIGIN, size, BG);
    let grad =
        canvas::gradient::Linear::new(Point::ORIGIN, Point::new(size.width * 0.85, size.height))
            .add_stop(0., Color { a: 0.24, ..color })
            .add_stop(0.45, Color { a: 0.08, ..color })
            .add_stop(1., Color { a: 0.0, ..BG });
    frame.fill_rectangle(Point::ORIGIN, size, grad);

    frame.fill(
        &canvas::Path::circle(
            Point::new(size.width * 0.26, size.height * 0.42),
            size.height.max(size.width) * 0.34,
        ),
        Color { a: 0.14, ..color },
    );
    frame.fill(
        &canvas::Path::circle(
            Point::new(size.width * 0.82, size.height * 0.78),
            size.height.max(size.width) * 0.28,
        ),
        Color { a: 0.09, ..PRIMARY },
    );
}

pub fn pulse_dots<'a, Message: 'a>(color: Color) -> Element<'a, Message> {
    canvas::Canvas::new(PulseDots { color })
        .width(26)
        .height(10)
        .into()
}

struct PulseDots {
    color: Color,
}

#[derive(Default)]
struct PulseDotsState {
    last_tick: Option<Instant>,
    phase: f32,
}

impl<Message> canvas::Program<Message> for PulseDots {
    type State = PulseDotsState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let dt = state
            .last_tick
            .map_or(0.016, |prev| {
                now.saturating_duration_since(prev).as_secs_f32()
            })
            .min(0.1);
        state.last_tick = Some(*now);
        state.phase = (state.phase + dt * 5.0) % std::f32::consts::TAU;
        Some(canvas::Action::request_redraw_at(*now + DECORATIVE_FRAME))
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        for i in 0..3 {
            let wave = ((state.phase - i as f32 * 0.9).sin() + 1.) * 0.5;
            let radius = lerp(2.0, 3.1, wave);
            let alpha = lerp(0.32, 1.0, wave);
            frame.fill(
                &canvas::Path::circle(Point::new(4. + i as f32 * 9., bounds.height * 0.5), radius),
                Color {
                    a: alpha * self.color.a,
                    ..self.color
                },
            );
        }
        vec![frame.into_geometry()]
    }
}

pub fn buffering_rail<'a, Message: 'a>(active: bool, fraction: f32) -> Element<'a, Message> {
    canvas::Canvas::new(BufferingRail { active, fraction })
        .width(Fill)
        .height(Fill)
        .into()
}

struct BufferingRail {
    active: bool,
    fraction: f32,
}

#[derive(Default)]
struct BufferingRailState {
    last_tick: Option<Instant>,
    phase: f32,
}

impl<Message> canvas::Program<Message> for BufferingRail {
    type State = BufferingRailState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if !self.active {
            return None;
        }
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let dt = state
            .last_tick
            .map_or(0.016, |prev| {
                now.saturating_duration_since(prev).as_secs_f32()
            })
            .min(0.1);
        state.last_tick = Some(*now);
        state.phase = (state.phase + dt * 1.15) % 1.0;
        Some(canvas::Action::request_redraw_at(*now + DECORATIVE_FRAME))
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        if !self.active || bounds.width < 4. {
            return Vec::new();
        }
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let rail_h = 4.;
        let y = (bounds.height - rail_h) * 0.5;
        let shimmer_w = (bounds.width * 0.24).clamp(48., 160.);
        let x = lerp(-shimmer_w, bounds.width, state.phase);
        let grad = canvas::gradient::Linear::new(Point::new(x, 0.), Point::new(x + shimmer_w, 0.))
            .add_stop(0., Color::TRANSPARENT)
            .add_stop(0.5, Color { a: 0.65, ..ACCENT })
            .add_stop(1., Color::TRANSPARENT);
        frame.fill(
            &canvas::Path::rounded_rectangle(
                Point::new(0., y),
                Size::new(bounds.width, rail_h),
                2.0.into(),
            ),
            Color { a: 0.22, ..ACCENT },
        );
        let fill_w = (bounds.width * self.fraction.clamp(0., 1.)).max(0.);
        if fill_w > 0. {
            frame.fill(
                &canvas::Path::rounded_rectangle(
                    Point::new(0., y),
                    Size::new(fill_w, rail_h),
                    2.0.into(),
                ),
                Color { a: 0.72, ..ACCENT },
            );
        }
        frame.fill(
            &canvas::Path::rounded_rectangle(
                Point::new(0., y),
                Size::new(bounds.width, rail_h),
                2.0.into(),
            ),
            grad,
        );
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout::Limits;
    use iced::advanced::widget::Tree;
    use iced::widget::{canvas::Program, text};

    #[tokio::test]
    async fn reveal_animates_key_changes_and_stops_when_complete() {
        let renderer = crate::view::test_renderer().await;
        let limits = Limits::new(Size::ZERO, Size::new(400., 300.));
        let mut element: Element<'_, ()> = reveal(1, BG, false, text("Первый экран"));
        let mut tree = Tree::new(element.as_widget());
        let _ = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        assert!(tree.state.downcast_ref::<RevealState>().started.is_none());

        let mut next: Element<'_, ()> = reveal(2, BG, false, text("Второй экран"));
        next.as_widget().diff(&mut tree);
        let node = next.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let started = tree
            .state
            .downcast_ref::<RevealState>()
            .started
            .expect("key change starts reveal");

        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        let mut clipboard = iced::advanced::clipboard::Null;
        let layout = Layout::new(&node);
        let viewport = Rectangle::with_size(Size::new(400., 300.));
        next.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(
                started + REVEAL_DURATION / 2,
            )),
            layout,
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
        assert!(tree.state.downcast_ref::<RevealState>().progress > 0.5);

        let mut shell = Shell::new(&mut messages);
        next.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(started + REVEAL_DURATION)),
            layout,
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        assert!(tree.state.downcast_ref::<RevealState>().started.is_none());
        assert_eq!(tree.state.downcast_ref::<RevealState>().progress, 1.);
    }

    #[test]
    fn ambient_backdrop_settles_and_becomes_idle() {
        let program = AmbientBackdrop { target: ACCENT };
        let mut state = AmbientState::default();
        let bounds = Rectangle::with_size(Size::new(800., 600.));
        assert!(
            <AmbientBackdrop as Program<()>>::update(
                &program,
                &mut state,
                &Event::Mouse(mouse::Event::CursorEntered),
                bounds,
                mouse::Cursor::Unavailable,
            )
            .is_some()
        );
        let started = state.started.unwrap();
        assert!(
            <AmbientBackdrop as Program<()>>::update(
                &program,
                &mut state,
                &Event::Window(window::Event::RedrawRequested(
                    started + AMBIENT_DURATION / 2,
                )),
                bounds,
                mouse::Cursor::Unavailable,
            )
            .is_some()
        );
        assert!(
            <AmbientBackdrop as Program<()>>::update(
                &program,
                &mut state,
                &Event::Window(window::Event::RedrawRequested(started + AMBIENT_DURATION)),
                bounds,
                mouse::Cursor::Unavailable,
            )
            .is_none()
        );
        assert_eq!(state.current, ACCENT);
    }
}

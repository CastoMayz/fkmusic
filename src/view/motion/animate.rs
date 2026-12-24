use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use crate::audio::{AudioMeter, BANDS};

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

use crate::view::style;

const EQUALIZER_FRAME: Duration = Duration::from_nanos(16_666_667);
const EQUALIZER_SOFTWARE_FRAME: Duration = Duration::from_millis(100);
const EQUALIZER_ATTACK_RATE: f32 = 24.;
const EQUALIZER_RELEASE_RATE: f32 = 7.5;
const EQUALIZER_SETTLE_EPSILON: f32 = 0.004;
const DECORATIVE_FRAME: Duration = Duration::from_millis(67);
const REVEAL_DURATION: Duration = Duration::from_millis(220);
const ACCORDION_OPEN_DURATION: Duration = Duration::from_millis(230);
const ACCORDION_CLOSE_DURATION: Duration = Duration::from_millis(185);
const ACCORDION_SLIDE_DISTANCE: f32 = 14.;
const SIDEBAR_GLIDE_DURATION: Duration = Duration::from_millis(190);
pub(super) const IMAGE_FADE_DURATION: Duration = Duration::from_millis(250);

pub(super) fn ease_out_cubic(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

pub(super) fn eased_progress(elapsed: Duration, duration: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / duration.as_secs_f32()).min(1.);
    t * t * (3. - 2. * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(in crate::view) fn lerp_color(a: Color, b: Color, t: f32) -> Color {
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
        animate_on_mount,
        content: content.into(),
    })
}

struct Reveal<'a, Message> {
    key: u64,
    veil_color: Color,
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
                shell.request_redraw();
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
        let offset_y = (1. - state.progress) * 10.;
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

pub fn accordion<'a, Message: 'a>(
    open: bool,
    animated: bool,
    veil_color: Color,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Accordion {
        open,
        animated,
        veil_color,
        content: content.into(),
    })
}

struct Accordion<'a, Message> {
    open: bool,
    animated: bool,
    veil_color: Color,
    content: Element<'a, Message>,
}

struct AccordionState {
    initialized: bool,
    open: bool,
    from_progress: f32,
    progress: f32,
    started: Option<Instant>,
    duration: Duration,
}

impl Default for AccordionState {
    fn default() -> Self {
        Self {
            initialized: false,
            open: false,
            from_progress: 0.,
            progress: 0.,
            started: None,
            duration: ACCORDION_OPEN_DURATION,
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Accordion<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<AccordionState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(AccordionState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<AccordionState>();
        if !state.initialized {
            state.initialized = true;
            state.open = self.open;
            state.progress = if self.open { 1. } else { 0. };
            state.from_progress = state.progress;
            state.started = None;
        } else if state.open != self.open {
            state.open = self.open;
            if self.animated {
                state.from_progress = state.progress;
                state.duration = if self.open {
                    ACCORDION_OPEN_DURATION
                } else {
                    ACCORDION_CLOSE_DURATION
                };
                state.started = Some(Instant::now());
            } else {
                state.progress = if self.open { 1. } else { 0. };
                state.from_progress = state.progress;
                state.started = None;
            }
        }

        let child = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let child_size = child.size();
        let height = if state.progress <= 0.001 && state.started.is_none() {
            0.
        } else if state.progress >= 0.999 && state.started.is_none() {
            child_size.height
        } else {
            child_size.height * ease_out_cubic(state.progress)
        };
        layout::Node::with_children(Size::new(child_size.width, height), vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_ref::<AccordionState>();
        if state.progress > 0.5 && self.open {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.children().next().unwrap(),
                renderer,
                operation,
            );
        }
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
        let state = tree.state.downcast_mut::<AccordionState>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(started) = state.started
        {
            let elapsed = now.saturating_duration_since(started).as_secs_f32()
                / state.duration.as_secs_f32();
            let target = if state.open { 1. } else { 0. };
            if elapsed >= 1. || !self.animated {
                state.started = None;
                state.progress = target;
                state.from_progress = target;
                shell.invalidate_layout();
                shell.request_redraw();
            } else {
                state.progress = lerp(state.from_progress, target, elapsed);
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
        let interactive = tree.state.downcast_ref::<AccordionState>().progress > 0.5 && self.open;
        if interactive {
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
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<AccordionState>();
        if state.progress <= 0.5 || !self.open {
            return mouse::Interaction::default();
        }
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
        let state = tree.state.downcast_ref::<AccordionState>();
        let bounds = layout.bounds();
        if state.progress <= 0.001 || bounds.height <= 0.5 {
            return;
        }
        let child_layout = layout.children().next().unwrap();
        if state.progress >= 0.999 && state.started.is_none() {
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
        let eased = ease_out_cubic(state.progress);
        let offset_y = lerp(-ACCORDION_SLIDE_DISTANCE, 0., eased);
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
            let veil_alpha = (1. - eased).powi(2) * 0.62;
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
        let state = tree.state.downcast_ref::<AccordionState>();
        if state.progress <= 0.5 || !self.open {
            return None;
        }
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

// Leave one source pixel outside the visible frame for linear filtering.
pub(super) fn artwork_crop(handle: &Handle) -> Option<Rectangle<u32>> {
    match handle {
        Handle::Rgba { width, height, .. } if *width >= 32 && *height >= 32 => {
            Some(Rectangle {
                x: 1,
                y: 1,
                width: width - 2,
                height: height - 2,
            })
        }
        _ => None,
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
                shell.request_redraw();
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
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
                style::of(theme).panel,
            );
        }
        widget_image::draw(
            renderer,
            layout,
            &self.handle,
            artwork_crop(&self.handle),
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
    meter: Option<Arc<AudioMeter>>,
    active: bool,
    color: Color,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    Element::new(Equalizer {
        meter,
        active,
        color,
        width,
        height,
    })
}

struct Equalizer {
    meter: Option<Arc<AudioMeter>>,
    active: bool,
    color: Color,
    width: f32,
    height: f32,
}

struct EqualizerState {
    levels: [f32; BANDS],
    last_frame: Option<Instant>,
    next_frame: Option<Instant>,
}

impl EqualizerState {
    fn new(meter: Option<&AudioMeter>, active: bool) -> Self {
        let levels = if active {
            meter.map_or([0.; BANDS], AudioMeter::levels)
        } else {
            [0.; BANDS]
        };
        Self {
            levels,
            last_frame: None,
            next_frame: None,
        }
    }

    fn advance(
        &mut self,
        meter: Option<&AudioMeter>,
        active: bool,
        accelerated: bool,
        now: Instant,
    ) -> Option<Instant> {
        if let Some(next) = self.next_frame
            && now < next
        {
            return Some(next);
        }

        let interval = if accelerated {
            EQUALIZER_FRAME
        } else {
            EQUALIZER_SOFTWARE_FRAME
        };
        let targets = if active {
            meter.map_or([0.; BANDS], AudioMeter::levels)
        } else {
            [0.; BANDS]
        };
        let dt = self
            .last_frame
            .replace(now)
            .map_or(interval.as_secs_f32(), |prev| {
                now.saturating_duration_since(prev)
                    .min(Duration::from_millis(100))
                    .as_secs_f32()
            });
        let mut any_visible = false;
        for (current, target) in self.levels.iter_mut().zip(targets) {
            let rate = if target > *current {
                EQUALIZER_ATTACK_RATE
            } else {
                EQUALIZER_RELEASE_RATE
            };
            let factor = 1. - (-dt * rate).exp();
            *current += (target - *current) * factor;
            if target == 0. && *current < EQUALIZER_SETTLE_EPSILON {
                *current = 0.;
            }
            if *current > 0. {
                any_visible = true;
            }
        }

        let keep_running = active || any_visible;
        if !keep_running {
            self.last_frame = None;
        }
        self.next_frame = keep_running.then_some(now + interval);
        self.next_frame
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Equalizer {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<EqualizerState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(EqualizerState::new(self.meter.as_deref(), self.active))
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(self.height))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && layout.bounds().intersection(viewport).is_some()
            && let Some(next) = tree.state.downcast_mut::<EqualizerState>().advance(
                self.meter.as_deref(),
                self.active,
                matches!(renderer, Renderer::Primary(_)),
                *now,
            )
        {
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
        if bounds.intersection(viewport).is_none() {
            return;
        }
        let state = tree.state.downcast_ref::<EqualizerState>();
        let bars = BANDS;
        let gap = (bounds.width * 0.14).max(1.5);
        let bar_w = ((bounds.width - gap * (bars as f32 - 1.)) / bars as f32).max(2.);
        let radius = bar_w * 0.5;
        let min_h = (bounds.height * 0.18).max(2.2).min(bounds.height);
        for (i, &level) in state.levels.iter().enumerate() {
            let level = level.clamp(0., 1.);
            let bar_h = min_h + (bounds.height - min_h) * level;
            let x = bounds.x + i as f32 * (bar_w + gap);
            let y = bounds.y + bounds.height - bar_h;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(Point::new(x, y), Size::new(bar_w, bar_h)),
                    border: Border {
                        radius: radius.into(),
                        ..Border::default()
                    },
                    ..renderer::Quad::default()
                },
                self.color,
            );
        }
    }
}

pub fn sidebar_nav<'a, Message: 'a>(
    active: Option<usize>,
    animated: bool,
    items: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(SidebarNav {
        active,
        animated,
        spacing: 4.,
        items,
    })
}

struct SidebarNav<'a, Message> {
    active: Option<usize>,
    animated: bool,
    spacing: f32,
    items: Vec<Element<'a, Message>>,
}

#[derive(Default)]
struct SidebarNavState {
    active: Option<usize>,
    initialized: bool,
    from_y: f32,
    current_y: f32,
    target_y: f32,
    item_height: f32,
    started: Option<Instant>,
}

impl<Message> Widget<Message, Theme, Renderer> for SidebarNav<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SidebarNavState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SidebarNavState::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.items);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max_width = limits.max().width;
        let child_limits = layout::Limits::new(
            Size::new(limits.min().width, 0.),
            Size::new(max_width, f32::INFINITY),
        );
        let mut children = Vec::with_capacity(self.items.len());
        let mut y = 0.;
        let mut max_child_width = 0.0_f32;
        for (index, (item, child_tree)) in
            self.items.iter_mut().zip(&mut tree.children).enumerate()
        {
            if index > 0 {
                y += self.spacing;
            }
            let node = item
                .as_widget_mut()
                .layout(child_tree, renderer, &child_limits)
                .move_to(Point::new(0., y));
            let size = node.size();
            max_child_width = max_child_width.max(size.width);
            y += size.height;
            children.push(node);
        }

        let state = tree.state.downcast_mut::<SidebarNavState>();
        if let Some(active_idx) = self.active
            && let Some(node) = children.get(active_idx)
        {
            let target_y = node.bounds().y;
            state.item_height = node.bounds().height;
            if !state.initialized || !self.animated {
                state.initialized = true;
                state.active = Some(active_idx);
                state.from_y = target_y;
                state.current_y = target_y;
                state.target_y = target_y;
                state.started = None;
            } else if state.active != Some(active_idx) {
                if state.active.is_some() {
                    state.from_y = state.current_y;
                    state.target_y = target_y;
                    state.started = Some(Instant::now());
                } else {
                    state.from_y = target_y;
                    state.current_y = target_y;
                    state.target_y = target_y;
                    state.started = None;
                }
                state.active = Some(active_idx);
            } else if state.started.is_none() {
                state.from_y = target_y;
                state.current_y = target_y;
                state.target_y = target_y;
            } else {
                state.target_y = target_y;
            }
        } else {
            state.initialized = true;
            state.active = None;
            state.started = None;
        }

        let width = limits.resolve(Fill, Length::Shrink, Size::new(max_child_width, y)).width;
        layout::Node::with_children(Size::new(width, y), children)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for ((item, child_tree), child_layout) in self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            item.as_widget_mut()
                .operate(child_tree, child_layout, renderer, operation);
        }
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
        let state = tree.state.downcast_mut::<SidebarNavState>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(started) = state.started
        {
            let elapsed = now.saturating_duration_since(started).as_secs_f32()
                / SIDEBAR_GLIDE_DURATION.as_secs_f32();
            if elapsed >= 1. {
                state.started = None;
                state.current_y = state.target_y;
                state.from_y = state.target_y;
            } else {
                let progress = ease_out_cubic(elapsed);
                state.current_y = lerp(state.from_y, state.target_y, progress);
                shell.request_redraw();
            }
        }
        for ((item, child_tree), child_layout) in self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            item.as_widget_mut().update(
                child_tree,
                event,
                child_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((item, child_tree), child_layout)| {
                item.as_widget()
                    .mouse_interaction(child_tree, child_layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        let state = tree.state.downcast_ref::<SidebarNavState>();
        let bounds = layout.bounds();
        let c = style::of(theme);
        if self.active.is_some() && state.item_height > 0. {
            let pill_bounds = Rectangle {
                x: bounds.x,
                y: bounds.y + state.current_y,
                width: bounds.width,
                height: state.item_height,
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: pill_bounds,
                    border: Border {
                        color: c.accent_ring.scale_alpha(0.55),
                        width: 1.,
                        radius: style::BUTTON_RADIUS.into(),
                    },
                    ..renderer::Quad::default()
                },
                c.accent_tint,
            );
            let bar_height = 18.0_f32.min(state.item_height);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: pill_bounds.x + 5.,
                        y: pill_bounds.y + (pill_bounds.height - bar_height) * 0.5,
                        width: 3.,
                        height: bar_height,
                    },
                    border: Border::default().rounded(2),
                    ..renderer::Quad::default()
                },
                c.accent,
            );
        }

        for ((item, child_tree), child_layout) in self
            .items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            item.as_widget().draw(
                child_tree,
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .find_map(|((item, child_tree), child_layout)| {
                item.as_widget_mut()
                    .overlay(child_tree, child_layout, renderer, viewport, translation)
            })
    }
}

pub fn pulse_dots<'a, Message: 'a>(color: Color) -> Element<'a, Message> {
    canvas::Canvas::new(PulseDots { color: Some(color) })
        .width(26)
        .height(10)
        .into()
}

pub fn pulse_dots_accent<'a, Message: 'a>() -> Element<'a, Message> {
    canvas::Canvas::new(PulseDots { color: None })
        .width(26)
        .height(10)
        .into()
}

struct PulseDots {
    color: Option<Color>,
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
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let base = self.color.unwrap_or_else(|| style::of(theme).accent);
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        for i in 0..3 {
            let wave = ((state.phase - i as f32 * 0.9).sin() + 1.) * 0.5;
            let radius = lerp(2.0, 3.1, wave);
            let alpha = lerp(0.32, 1.0, wave);
            frame.fill(
                &canvas::Path::circle(Point::new(4. + i as f32 * 9., bounds.height * 0.5), radius),
                Color {
                    a: alpha * base.a,
                    ..base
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
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        if !self.active || bounds.width < 4. {
            return Vec::new();
        }
        let accent = style::of(theme).accent;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let rail_h = 4.;
        let y = (bounds.height - rail_h) * 0.5;
        let shimmer_w = (bounds.width * 0.24).clamp(48., 160.);
        let x = lerp(-shimmer_w, bounds.width, state.phase);
        let grad = canvas::gradient::Linear::new(Point::new(x, 0.), Point::new(x + shimmer_w, 0.))
            .add_stop(0., Color::TRANSPARENT)
            .add_stop(0.5, Color { a: 0.65, ..accent })
            .add_stop(1., Color::TRANSPARENT);
        frame.fill(
            &canvas::Path::rounded_rectangle(
                Point::new(0., y),
                Size::new(bounds.width, rail_h),
                2.0.into(),
            ),
            Color { a: 0.22, ..accent },
        );
        let fill_w = (bounds.width * self.fraction.clamp(0., 1.)).max(0.);
        if fill_w > 0. {
            frame.fill(
                &canvas::Path::rounded_rectangle(
                    Point::new(0., y),
                    Size::new(fill_w, rail_h),
                    2.0.into(),
                ),
                Color { a: 0.72, ..accent },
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
    use iced::widget::text;

    use crate::model::{AccentColor, ThemeBase};
    use crate::view::style;

    #[tokio::test]
    async fn reveal_animates_key_changes_and_stops_when_complete() {
        let renderer = crate::view::test_renderer().await;
        let bg = style::palette(ThemeBase::Dark, AccentColor::Crimson).bg;
        let limits = Limits::new(Size::ZERO, Size::new(400., 300.));
        let mut element: Element<'_, ()> = reveal(1, bg, false, text("Первый экран"));
        let mut tree = Tree::new(element.as_widget());
        let _ = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        assert!(tree.state.downcast_ref::<RevealState>().started.is_none());

        let mut next: Element<'_, ()> = reveal(2, bg, false, text("Второй экран"));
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
            window::RedrawRequest::NextFrame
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

    #[tokio::test]
    async fn sidebar_nav_glides_indicator_and_stops_when_complete() {
        let renderer = crate::view::test_renderer().await;
        let limits = Limits::new(Size::ZERO, Size::new(200., 300.));
        let build = |active| -> Element<'_, ()> {
            sidebar_nav(
                active,
                true,
                vec![
                    text("Главная").into(),
                    text("Поиск").into(),
                    text("Музыка").into(),
                ],
            )
        };
        let mut element = build(Some(0));
        let mut tree = Tree::new(element.as_widget());
        let _ = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let state = tree.state.downcast_ref::<SidebarNavState>();
        assert!(state.started.is_none());
        assert_eq!(state.current_y, 0.);

        let mut next = build(Some(2));
        next.as_widget().diff(&mut tree);
        let node = next.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let state = tree.state.downcast_ref::<SidebarNavState>();
        let started = state.started.expect("tab change starts sidebar glide");
        let target_y = state.target_y;
        assert!(target_y > 0.);

        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        let mut clipboard = iced::advanced::clipboard::Null;
        let layout = Layout::new(&node);
        let viewport = Rectangle::with_size(Size::new(200., 300.));
        next.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(
                started + SIDEBAR_GLIDE_DURATION / 2,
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
            window::RedrawRequest::NextFrame
        ));
        let mid_y = tree.state.downcast_ref::<SidebarNavState>().current_y;
        assert!(mid_y > 0. && mid_y < target_y);

        let mut shell = Shell::new(&mut messages);
        next.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(
                started + SIDEBAR_GLIDE_DURATION,
            )),
            layout,
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        let state = tree.state.downcast_ref::<SidebarNavState>();
        assert!(state.started.is_none());
        assert_eq!(state.current_y, target_y);
    }

    #[test]
    fn equalizer_smoothly_follows_meter_and_stops_after_pause() {
        let meter = AudioMeter::default();
        let mut state = EqualizerState::new(Some(&meter), true);
        let mut t = Instant::now();

        meter.set([0.9, 0.5, 0.2, 0.]);
        let next = state.advance(Some(&meter), true, true, t).unwrap();
        assert_eq!(next, t + EQUALIZER_FRAME);
        assert_eq!(next, t + Duration::from_secs_f64(1.0 / 60.0));
        assert!(state.levels[0] > 0.0 && state.levels[0] < 0.9);
        assert_eq!(state.levels[3], 0.);

        // Mid-frame redraws keep the scheduled cadence without double-stepping.
        let snapshot = state.levels;
        assert_eq!(
            state.advance(Some(&meter), true, true, t + EQUALIZER_FRAME / 2),
            Some(next)
        );
        assert_eq!(state.levels, snapshot);

        // Pausing smoothly decays all bars to zero and stops scheduling redraws.
        let mut stopped = false;
        t = next;
        for _ in 0..60 {
            if state.advance(Some(&meter), false, true, t).is_none() {
                stopped = true;
                break;
            }
            t += EQUALIZER_FRAME;
        }
        assert!(stopped, "equalizer should settle and stop when paused");
        assert_eq!(state.levels, [0.; BANDS]);
    }

    #[tokio::test]
    async fn accordion_expands_downward_and_collapses_smoothly() {
        let renderer = crate::view::test_renderer().await;
        let bg = style::palette(ThemeBase::Dark, AccentColor::Crimson).bg;
        let limits = Limits::new(Size::ZERO, Size::new(400., 300.));
        let mut closed: Element<'_, ()> = accordion(false, true, bg, text("Настройка волны"));
        let mut tree = Tree::new(closed.as_widget());
        let closed_node = closed
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        assert_eq!(closed_node.size().height, 0.);
        assert!(tree.state.downcast_ref::<AccordionState>().started.is_none());

        // Opening starts height animation and requests native NextFrame redraws.
        let mut opening: Element<'_, ()> = accordion(true, true, bg, text("Настройка волны"));
        opening.as_widget().diff(&mut tree);
        let open_node = opening
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let started = tree
            .state
            .downcast_ref::<AccordionState>()
            .started
            .expect("opening starts accordion");
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        let mut clipboard = iced::advanced::clipboard::Null;
        let viewport = Rectangle::with_size(Size::new(400., 300.));
        opening.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(
                started + ACCORDION_OPEN_DURATION / 2,
            )),
            Layout::new(&open_node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        assert!(matches!(
            shell.redraw_request(),
            window::RedrawRequest::NextFrame
        ));
        let mid_node = opening
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        assert!(mid_node.size().height > 0.);

        // Complete opening.
        let mut shell = Shell::new(&mut messages);
        opening.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(
                started + ACCORDION_OPEN_DURATION,
            )),
            Layout::new(&mid_node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        let full_node = opening
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        assert!(tree.state.downcast_ref::<AccordionState>().started.is_none());
        assert!(full_node.size().height > mid_node.size().height);

        // Closing collapses back to 0 height smoothly.
        let mut closing: Element<'_, ()> = accordion(false, true, bg, text("Настройка волны"));
        closing.as_widget().diff(&mut tree);
        let _ = closing
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let close_started = tree
            .state
            .downcast_ref::<AccordionState>()
            .started
            .expect("closing starts accordion");
        let mut shell = Shell::new(&mut messages);
        closing.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(
                close_started + ACCORDION_CLOSE_DURATION,
            )),
            Layout::new(&full_node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        let collapsed_node = closing
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        assert!(tree.state.downcast_ref::<AccordionState>().started.is_none());
        assert_eq!(collapsed_node.size().height, 0.);
    }
}

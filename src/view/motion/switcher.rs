use std::time::{Duration, Instant};

use iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, overlay,
    renderer::{self, Renderer as _},
    widget::{Operation, Tree, tree},
};
use iced::{
    Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, window,
};

use crate::view::style;

use super::animate::{ease_out_cubic, lerp_color};

const GLIDE_DURATION: Duration = Duration::from_millis(235);
const MAX_STRETCH_PX: f32 = 14.;
const PATH_DRIFT_PX: f32 = 5.2;
const DEST_DRIFT_PX: f32 = 3.2;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn sliding_switch<'a, Message: 'a>(
    active: Option<usize>,
    active_color: Color,
    animated: bool,
    spacing: f32,
    items: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(SlidingSwitch {
        active,
        active_color,
        animated,
        spacing,
        items,
    })
}

struct SlidingSwitch<'a, Message> {
    active: Option<usize>,
    active_color: Color,
    animated: bool,
    spacing: f32,
    items: Vec<Element<'a, Message>>,
}

struct SlidingSwitchState {
    active: Option<usize>,
    from_index: Option<usize>,
    initialized: bool,
    from_x: f32,
    current_x: f32,
    target_x: f32,
    from_w: f32,
    current_w: f32,
    target_w: f32,
    from_color: Color,
    current_color: Color,
    target_color: Color,
    raw_progress: f32,
    item_height: f32,
    started: Option<Instant>,
}

impl Default for SlidingSwitchState {
    fn default() -> Self {
        Self {
            active: None,
            from_index: None,
            initialized: false,
            from_x: 0.,
            current_x: 0.,
            target_x: 0.,
            from_w: 0.,
            current_w: 0.,
            target_w: 0.,
            from_color: Color::TRANSPARENT,
            current_color: Color::TRANSPARENT,
            target_color: Color::TRANSPARENT,
            raw_progress: 1.,
            item_height: 0.,
            started: None,
        }
    }
}

impl SlidingSwitchState {
    fn pill_geometry(&self, max_width: f32) -> (f32, f32, f32) {
        let envelope = if self.started.is_some() {
            (self.raw_progress.clamp(0., 1.) * std::f32::consts::PI).sin()
        } else {
            0.
        };
        let travel_dist = (self.target_x - self.from_x).abs();
        let stretch = envelope * (travel_dist * 0.14).min(MAX_STRETCH_PX);
        let draw_w = (self.current_w + stretch).min(max_width);
        let draw_x = (self.current_x - stretch * 0.5).clamp(0., (max_width - draw_w).max(0.));
        (draw_x, draw_w, envelope)
    }

    fn item_drift_x(
        &self,
        index: usize,
        child_center_x: f32,
        child_width: f32,
        pill_center_x: f32,
        envelope: f32,
    ) -> f32 {
        if envelope <= 0.001 {
            return 0.;
        }
        let (Some(from_idx), Some(to_idx)) = (self.from_index, self.active) else {
            return 0.;
        };
        if from_idx == to_idx || index == from_idx {
            return 0.;
        }
        let min_idx = from_idx.min(to_idx);
        let max_idx = from_idx.max(to_idx);
        if index < min_idx || index > max_idx {
            return 0.;
        }
        let dir = (self.target_x - self.from_x).signum();
        if dir == 0. {
            return 0.;
        }
        let spread = (child_width * 0.95).max(16.);
        let dist = (child_center_x - pill_center_x) / spread;
        let proximity = (-(dist * dist)).exp();
        let amplitude = if index == to_idx {
            DEST_DRIFT_PX
        } else {
            PATH_DRIFT_PX
        };
        dir * amplitude * proximity * envelope
    }
}

impl<Message> Widget<Message, Theme, Renderer> for SlidingSwitch<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SlidingSwitchState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SlidingSwitchState::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.items);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child_limits = layout::Limits::new(Size::ZERO, limits.max());
        let mut children = Vec::with_capacity(self.items.len());
        let mut x = 0.;
        let mut max_height = 0.0_f32;
        for (index, (item, child_tree)) in
            self.items.iter_mut().zip(&mut tree.children).enumerate()
        {
            if index > 0 {
                x += self.spacing;
            }
            let node = item
                .as_widget_mut()
                .layout(child_tree, renderer, &child_limits)
                .move_to(Point::new(x, 0.));
            let size = node.size();
            max_height = max_height.max(size.height);
            x += size.width;
            children.push(node);
        }

        for node in &mut children {
            let dy = ((max_height - node.size().height) * 0.5).max(0.);
            if dy > 0. {
                let bounds = node.bounds();
                node.move_to_mut(Point::new(bounds.x, dy));
            }
        }

        let state = tree.state.downcast_mut::<SlidingSwitchState>();
        if let Some(active_idx) = self.active
            && let Some(node) = children.get(active_idx)
        {
            let target_x = node.bounds().x;
            let target_w = node.bounds().width;
            let target_color = self.active_color;
            state.item_height = max_height;
            if !state.initialized {
                state.initialized = true;
                state.active = Some(active_idx);
                state.from_index = Some(active_idx);
                state.from_x = target_x;
                state.current_x = target_x;
                state.target_x = target_x;
                state.from_w = target_w;
                state.current_w = target_w;
                state.target_w = target_w;
                state.from_color = target_color;
                state.current_color = target_color;
                state.target_color = target_color;
                state.raw_progress = 1.;
                state.started = None;
            } else if state.active != Some(active_idx) || state.target_color != target_color {
                if state.active.is_some() && self.animated {
                    state.from_index = state.active;
                    state.from_x = state.current_x;
                    state.target_x = target_x;
                    state.from_w = state.current_w;
                    state.target_w = target_w;
                    state.from_color = state.current_color;
                    state.target_color = target_color;
                    state.raw_progress = 0.;
                    state.started = Some(Instant::now());
                } else {
                    state.from_index = Some(active_idx);
                    state.from_x = target_x;
                    state.current_x = target_x;
                    state.target_x = target_x;
                    state.from_w = target_w;
                    state.current_w = target_w;
                    state.target_w = target_w;
                    state.from_color = target_color;
                    state.current_color = target_color;
                    state.target_color = target_color;
                    state.raw_progress = 1.;
                    state.started = None;
                }
                state.active = Some(active_idx);
            } else if state.started.is_none() {
                state.from_index = Some(active_idx);
                state.from_x = target_x;
                state.current_x = target_x;
                state.target_x = target_x;
                state.from_w = target_w;
                state.current_w = target_w;
                state.target_w = target_w;
                state.from_color = target_color;
                state.current_color = target_color;
                state.target_color = target_color;
                state.raw_progress = 1.;
            } else {
                state.target_x = target_x;
                state.target_w = target_w;
                state.target_color = target_color;
            }
        } else {
            state.initialized = true;
            state.active = None;
            state.from_index = None;
            state.raw_progress = 1.;
            state.started = None;
        }

        let size = limits.resolve(Length::Shrink, Length::Shrink, Size::new(x, max_height));
        layout::Node::with_children(size, children)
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
        let state = tree.state.downcast_mut::<SlidingSwitchState>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(started) = state.started
        {
            let elapsed = now.saturating_duration_since(started).as_secs_f32()
                / GLIDE_DURATION.as_secs_f32();
            if elapsed >= 1. || !self.animated {
                state.started = None;
                state.from_index = state.active;
                state.raw_progress = 1.;
                state.current_x = state.target_x;
                state.from_x = state.target_x;
                state.current_w = state.target_w;
                state.from_w = state.target_w;
                state.current_color = state.target_color;
                state.from_color = state.target_color;
            } else {
                state.raw_progress = elapsed;
                let progress = ease_out_cubic(elapsed);
                state.current_x = lerp(state.from_x, state.target_x, progress);
                state.current_w = lerp(state.from_w, state.target_w, progress);
                state.current_color = lerp_color(state.from_color, state.target_color, progress);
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
        let state = tree.state.downcast_ref::<SlidingSwitchState>();
        let bounds = layout.bounds();
        let palette = style::of(theme);
        let (draw_x, draw_w, envelope) = state.pill_geometry(bounds.width);
        let pill_center_x = draw_x + draw_w * 0.5;

        if self.active.is_some() && state.item_height > 0. && draw_w > 0. {
            let color = state.current_color;
            let tint = Color {
                a: if palette.is_light { 0.13 } else { 0.16 },
                ..color
            };
            let ring = Color {
                a: if palette.is_light { 0.36 } else { 0.38 },
                ..color
            };
            let pill_bounds = Rectangle {
                x: bounds.x + draw_x,
                y: bounds.y,
                width: draw_w,
                height: state.item_height,
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: pill_bounds,
                    border: Border {
                        color: ring,
                        width: 1.,
                        radius: 9.0.into(),
                    },
                    ..renderer::Quad::default()
                },
                tint,
            );
            let bar_w = (pill_bounds.width * 0.42).clamp(12., 22.).min(pill_bounds.width);
            let bar_h = 2.5;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: pill_bounds.x + (pill_bounds.width - bar_w) * 0.5,
                        y: pill_bounds.y + pill_bounds.height - bar_h - 2.,
                        width: bar_w,
                        height: bar_h,
                    },
                    border: Border::default().rounded(2),
                    ..renderer::Quad::default()
                },
                color,
            );
        }

        for (index, ((item, child_tree), child_layout)) in self
            .items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
        {
            let child_bounds = child_layout.bounds();
            let child_center_x = (child_bounds.x - bounds.x) + child_bounds.width * 0.5;
            let drift_x = state.item_drift_x(
                index,
                child_center_x,
                child_bounds.width,
                pill_center_x,
                envelope,
            );
            if drift_x.abs() > 0.05 {
                renderer.with_translation(Vector::new(drift_x, 0.), |renderer| {
                    item.as_widget().draw(
                        child_tree,
                        renderer,
                        theme,
                        style,
                        child_layout,
                        cursor,
                        viewport,
                    );
                });
            } else {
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

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout::Limits;
    use iced::advanced::widget::Tree;
    use iced::widget::text;

    #[tokio::test]
    async fn sliding_switch_glides_stretches_drifts_path_and_stops() {
        let renderer = crate::view::test_renderer().await;
        let limits = Limits::new(Size::ZERO, Size::new(400., 80.));
        let vk_blue = Color::from_rgb(0.15, 0.53, 1.0);
        let local_teal = Color::from_rgb(0.16, 0.82, 0.60);
        let build = |active, color, animated| -> Element<'_, ()> {
            sliding_switch(
                active,
                color,
                animated,
                4.,
                vec![
                    text("VK").into(),
                    text("YT").into(),
                    text("SC").into(),
                    text("PC").into(),
                ],
            )
        };

        let mut element = build(Some(0), vk_blue, true);
        let mut tree = Tree::new(element.as_widget());
        let _ = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let state = tree.state.downcast_ref::<SlidingSwitchState>();
        assert!(state.started.is_none());
        assert_eq!(state.current_x, 0.);
        assert_eq!(state.current_color, vk_blue);

        // Jump from 0 -> 3 so intermediate icons (1, 2) lie on the travel path.
        let mut next = build(Some(3), local_teal, true);
        next.as_widget().diff(&mut tree);
        let node = next.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let state = tree.state.downcast_ref::<SlidingSwitchState>();
        let started = state.started.expect("tab change starts horizontal glide");
        let target_x = state.target_x;
        let base_w = state.target_w;
        assert!(target_x > 0.);

        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        let mut clipboard = iced::advanced::clipboard::Null;
        let layout = Layout::new(&node);
        let viewport = Rectangle::with_size(Size::new(400., 80.));
        next.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(started + GLIDE_DURATION / 2)),
            layout,
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        // Native monitor refresh rate (NextFrame, not capped at 60 FPS).
        assert!(matches!(
            shell.redraw_request(),
            window::RedrawRequest::NextFrame
        ));
        let mid = tree.state.downcast_ref::<SlidingSwitchState>();
        assert!(mid.current_x > 0. && mid.current_x < target_x);
        assert!(mid.current_color.g > vk_blue.g && mid.current_color.g < local_teal.g);

        // Pill gently stretches mid-flight and nudges items on the travel path rightward.
        let (draw_x, draw_w, envelope) = mid.pill_geometry(node.size().width);
        assert!(draw_w > base_w, "pill should subtly stretch mid-flight");
        let pill_center = draw_x + draw_w * 0.5;
        let path_child = layout.children().nth(2).unwrap().bounds();
        let drift = mid.item_drift_x(
            2,
            path_child.x + path_child.width * 0.5,
            path_child.width,
            pill_center,
            envelope,
        );
        assert!(drift > 0., "path item should drift in travel direction");
        assert_eq!(
            mid.item_drift_x(0, 10., 20., pill_center, envelope),
            0.,
            "origin item stays stationary"
        );

        let mut shell = Shell::new(&mut messages);
        next.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(started + GLIDE_DURATION)),
            layout,
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        let end = tree.state.downcast_ref::<SlidingSwitchState>();
        assert!(end.started.is_none());
        assert_eq!(end.current_x, target_x);
        assert_eq!(end.current_color, local_teal);
        assert_eq!(end.pill_geometry(node.size().width).2, 0.);

        // When animations are disabled, switches snap immediately without scheduling redraws.
        let mut instant = build(Some(1), vk_blue, false);
        instant.as_widget().diff(&mut tree);
        let _ = instant
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let snapped = tree.state.downcast_ref::<SlidingSwitchState>();
        assert!(snapped.started.is_none());
        assert_eq!(snapped.current_x, snapped.target_x);
        assert_eq!(snapped.current_color, vk_blue);
    }
}

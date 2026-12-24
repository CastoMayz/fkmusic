use std::time::{Duration, Instant};

use iced::advanced::{
    Clipboard, Layout, Shell, Widget,
    graphics::geometry::Renderer as _,
    layout, mouse, overlay,
    renderer::{self, Renderer as _},
    widget::{Tree, tree},
};
use iced::{
    Border, Color, Element, Event, Fill, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    keyboard, touch,
    widget::{canvas, container, scrollable},
    window,
};

use crate::view::style;

pub(in crate::view) fn dropdown<'a, Message: Clone + 'a>(
    animated: bool,
    refresh: Message,
    label: impl Into<Element<'a, Message>>,
    options: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Dropdown {
        animated,
        refresh,
        field: container(label)
            .width(Fill)
            .padding(iced::Padding::from([10, 12]).right(36))
            .into(),
        list: container(scrollable(options).style(style::scroll_style).width(Fill))
            .padding(6)
            .into(),
    })
}

struct Dropdown<'a, Message> {
    animated: bool,
    refresh: Message,
    field: Element<'a, Message>,
    list: Element<'a, Message>,
}

#[derive(Default)]
struct State {
    open: bool,
    above: bool,
    menu_height: f32,
    hover: bool,
    progress: f32,
    motion: Option<(Instant, f32)>,
}

impl State {
    fn toggle(&mut self, open: bool, animated: bool, now: Instant) {
        self.open = open;
        let target = if open { 1. } else { 0. };
        self.motion = (animated && self.progress != target).then_some((now, self.progress));
        if self.motion.is_none() {
            self.progress = target;
        }
    }

    fn advance(&mut self, now: Instant) {
        let Some((start, from)) = self.motion else {
            return;
        };
        let (target, millis) = if self.open { (1_f32, 190) } else { (0., 155) };
        let duration =
            Duration::from_millis(millis).mul_f64(f64::from((target - from).abs().sqrt()));
        let elapsed = now.saturating_duration_since(start);
        if elapsed >= duration {
            self.progress = target;
            self.motion = None;
        } else {
            self.progress =
                from + (target - from) * super::animate::eased_progress(elapsed, duration);
        }
    }

    fn visible(&self, mut bounds: Rectangle) -> Rectangle {
        let height = bounds.height * self.progress;
        if self.above {
            bounds.y += bounds.height - height;
        }
        bounds.height = height;
        bounds
    }
}

fn pressed(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
    )
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Dropdown<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.field), Tree::new(&self.list)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.children[0].diff(&self.field);
        tree.children[1].diff(&self.list);
    }
    fn size(&self) -> Size<Length> {
        self.field.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.field
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let over = cursor.is_over(layout.bounds()) && cursor.is_over(*viewport);
        if state.hover != over {
            state.hover = over;
            shell.request_redraw();
        }
        if over && pressed(event) {
            state.toggle(!state.open, self.animated, Instant::now());
            if state.open {
                shell.publish(self.refresh.clone());
            }
            shell.capture_event();
            shell.invalidate_layout();
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) && cursor.is_over(*viewport) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let c = style::of(theme);
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let mut frame = bounds;
        let extension = state.menu_height * state.progress;
        if state.above {
            frame.y -= extension;
        }
        frame.height += extension;
        let border = super::animate::lerp_color(c.border_strong, c.accent, state.progress);
        let bg = if state.hover {
            c.input_hover_bg
        } else {
            c.input_bg
        };
        renderer.with_layer(clip, |renderer| {
            panel(
                renderer,
                frame,
                border,
                super::animate::lerp_color(bg, c.panel_elevated, state.progress),
            );
            self.field.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                defaults,
                layout,
                cursor,
                viewport,
            );
            let mut arrow = canvas::Frame::new(renderer, Size::new(16., 16.));
            arrow.translate(Vector::new(8., 8.));
            arrow.rotate(std::f32::consts::PI * state.progress);
            let path = canvas::Path::new(|p| {
                p.move_to(Point::new(-4., -2.));
                p.line_to(Point::new(0., 2.));
                p.line_to(Point::new(4., -2.));
            });
            arrow.stroke(
                &path,
                canvas::Stroke::default()
                    .with_width(1.6)
                    .with_color(super::animate::lerp_color(
                        c.muted,
                        c.accent_bright,
                        state.progress,
                    )),
            );
            renderer.with_translation(
                Vector::new(bounds.x + bounds.width - 28., bounds.center_y() - 8.),
                |renderer| renderer.draw_geometry(arrow.into_geometry()),
            );
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        _: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let state = tree.state.downcast_mut::<State>();
        if !state.open && state.motion.is_none() {
            return None;
        }
        if !(layout.bounds() + translation).intersects(viewport) {
            *state = State::default();
            return None;
        }
        Some(overlay::Element::new(Box::new(Menu {
            state,
            animated: self.animated,
            field: layout.bounds() + translation,
            list: &mut self.list,
            tree: &mut tree.children[1],
        })))
    }
}

fn panel(renderer: &mut Renderer, bounds: Rectangle, color: Color, bg: Color) {
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            border: Border {
                color,
                width: 1.,
                radius: 10.into(),
            },
            ..Default::default()
        },
        bg,
    );
}

struct Menu<'a, 'b, Message> {
    state: &'a mut State,
    animated: bool,
    field: Rectangle,
    list: &'a mut Element<'b, Message>,
    tree: &'a mut Tree,
}

impl<Message> overlay::Overlay<Message, Theme, Renderer> for Menu<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let below = bounds.height - self.field.y - self.field.height;
        let above = self.field.y;
        let limits = layout::Limits::new(
            Size::ZERO,
            Size::new(self.field.width, above.max(below).clamp(0., 320.)),
        )
        .width(self.field.width);
        let node = self
            .list
            .as_widget_mut()
            .layout(self.tree, renderer, &limits);
        self.state.menu_height = node.size().height;
        self.state.above = node.size().height > below && above > below;
        let y = if self.state.above {
            above - node.size().height
        } else {
            above + self.field.height
        };
        node.move_to(Point::new(self.field.x, y))
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            self.state.advance(*now);
            if self.state.motion.is_some() {
                shell.request_redraw();
            } else if !self.state.open {
                shell.invalidate_layout();
            }
        }
        let bounds = layout.bounds();
        if !self.state.open {
            if pressed(event) && cursor.is_over(self.state.visible(bounds)) {
                shell.capture_event();
            }
            return;
        }
        let escape = matches!(
            event,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            })
        );
        if escape
            || matches!(event, Event::Window(window::Event::Unfocused))
            || (pressed(event) && !cursor.is_over(bounds))
        {
            self.state.toggle(false, self.animated, Instant::now());
            shell.request_redraw();
            if escape || pressed(event) {
                shell.capture_event();
            }
            return;
        }
        let clip = self.state.visible(bounds);
        if pressed(event) && !cursor.is_over(clip) {
            shell.capture_event();
            return;
        }
        let mut messages = Vec::new();
        let mut local = Shell::new(&mut messages);
        self.list.as_widget_mut().update(
            self.tree, event, layout, cursor, renderer, clipboard, &mut local, &clip,
        );
        if !local.is_empty() {
            self.state.toggle(false, self.animated, Instant::now());
            shell.request_redraw();
        }
        shell.merge(local, std::convert::identity);
        if pressed(event) && cursor.is_over(bounds) {
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let clip = self.state.visible(layout.bounds());
        if self.state.open && cursor.is_over(clip) {
            self.list
                .as_widget()
                .mouse_interaction(self.tree, layout, cursor, &clip, renderer)
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let c = style::of(theme);
        let clip = self.state.visible(layout.bounds());
        if clip.height < 0.5 {
            return;
        }
        // Both halves share the same outline. Only the outer corners are rounded.
        renderer.with_layer(clip, |renderer| {
            panel(
                renderer,
                self.field.union(&clip),
                super::animate::lerp_color(c.border_strong, c.accent, self.state.progress),
                c.panel_elevated,
            );
            let y = if self.state.above {
                self.field.y - 1.
            } else {
                clip.y
            };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: clip.x + 12.,
                        y,
                        width: (clip.width - 24.).max(0.),
                        height: 1.,
                    },
                    ..Default::default()
                },
                c.border_strong,
            );
            if clip.height > 12. {
                let inner = clip.shrink(6.);
                renderer.with_layer(inner, |renderer| {
                    self.list
                        .as_widget()
                        .draw(self.tree, renderer, theme, defaults, layout, cursor, &inner)
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_and_reopen_continue_from_the_last_visible_frame() {
        let mut state = State::default();
        let start = Instant::now();
        state.toggle(true, true, start);
        state.advance(start + Duration::from_millis(190));
        assert_eq!(state.progress, 1.);
        let close = start + Duration::from_millis(200);
        state.toggle(false, true, close);
        state.advance(close + Duration::from_millis(75));
        let halfway = state.progress;
        assert!((0.45..0.55).contains(&halfway));
        let reopen = close + Duration::from_millis(75);
        state.toggle(true, true, reopen);
        state.advance(reopen);
        assert_eq!(state.progress, halfway);
        state.advance(reopen + Duration::from_millis(190));
        assert_eq!(state.progress, 1.);
        state.toggle(false, true, reopen + Duration::from_millis(200));
        state.advance(reopen + Duration::from_millis(355));
        assert_eq!(state.progress, 0.);
        assert!(state.motion.is_none());
    }

    #[test]
    fn both_directions_stay_attached_to_the_field() {
        let bounds = Rectangle {
            x: 0.,
            y: 50.,
            width: 200.,
            height: 120.,
        };
        let mut state = State {
            progress: 0.5,
            ..State::default()
        };
        assert_eq!(state.visible(bounds).y, 50.);
        state.above = true;
        assert_eq!(state.visible(bounds).y, 110.);
        assert_eq!(state.visible(bounds).height, 60.);
    }
}

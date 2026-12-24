use std::{cell::Cell, rc::Rc, time::Instant};

use iced::{
    Color, Element, Event, Fill, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay,
        renderer::{self, Renderer as _},
        widget::{Operation, Tree, tree},
    },
    window,
};

use super::ambient;
use crate::{
    app::{
        Message,
        transition::{
            PlayerFrame as Frame, PlayerScene as Scene, PlayerTransition as Transition,
        },
    },
    model::PlayerScreen,
    view::style,
};

pub(in crate::view) type FrameProgress = Rc<Cell<Option<Frame>>>;

pub(in crate::view) fn surfaces<'a>(
    content: [Option<Element<'a, Message>>; 4],
    backdrop: Option<Element<'a, Message>>,
    screen: PlayerScreen,
    transition: Option<Transition>,
    progress: FrameProgress,
) -> Element<'a, Message> {
    Element::new(Surfaces {
        content,
        backdrop,
        active: Scene::from(screen),
        transition,
        progress,
    })
}

struct Surfaces<'a> {
    content: [Option<Element<'a, Message>>; 4],
    backdrop: Option<Element<'a, Message>>,
    active: Scene,
    transition: Option<Transition>,
    progress: FrameProgress,
}

impl Surfaces<'_> {
    fn moving(&self, now: Instant) -> bool {
        self.transition
            .is_some_and(|transition| transition.active(now))
    }
}

impl Widget<Message, Theme, Renderer> for Surfaces<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Surfaces<'static>>()
    }

    fn children(&self) -> Vec<Tree> {
        self.content
            .iter()
            .chain(std::iter::once(&self.backdrop))
            .map(|content| content.as_ref().map_or_else(Tree::empty, Tree::new))
            .collect()
    }

    fn diff(&self, tree: &mut Tree) {
        // Retain the inactive screen's widget state, including scroll position.
        let layers = self.content.iter().chain(std::iter::once(&self.backdrop));
        for (content, state) in layers.zip(&mut tree.children) {
            if let Some(content) = content {
                state.diff(content);
            }
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.resolve(Fill, Fill, Size::ZERO);
        let children = self
            .content
            .iter_mut()
            .chain(std::iter::once(&mut self.backdrop))
            .zip(&mut tree.children)
            .map(|(content, state)| {
                content.as_mut().map_or_else(
                    || layout::Node::new(Size::ZERO),
                    |content| content.as_widget_mut().layout(state, renderer, limits),
                )
            })
            .collect();
        layout::Node::with_children(size, children)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(content) = &mut self.content[self.active as usize] {
            content.as_widget_mut().operate(
                &mut tree.children[self.active as usize],
                layout.children().nth(self.active as usize).unwrap(),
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
        if let Some(backdrop) = &mut self.backdrop {
            let index = self.content.len();
            backdrop.as_widget_mut().update(
                &mut tree.children[index],
                event,
                layout.children().nth(index).unwrap(),
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        if self.moving(Instant::now()) {
            if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
                for ((content, state), layout) in self
                    .content
                    .iter_mut()
                    .zip(&mut tree.children)
                    .zip(layout.children())
                {
                    if let Some(content) = content {
                        content.as_widget_mut().update(
                            state,
                            event,
                            layout,
                            mouse::Cursor::Unavailable,
                            renderer,
                            clipboard,
                            shell,
                            viewport,
                        );
                    }
                }
                shell.request_redraw();
            }
        } else if let Some(content) = &mut self.content[self.active as usize] {
            content.as_widget_mut().update(
                &mut tree.children[self.active as usize],
                event,
                layout.children().nth(self.active as usize).unwrap(),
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
        if self.moving(Instant::now()) {
            return mouse::Interaction::None;
        }
        self.content[self.active as usize]
            .as_ref()
            .map_or(mouse::Interaction::None, |content| {
                content.as_widget().mouse_interaction(
                    &tree.children[self.active as usize],
                    layout.children().nth(self.active as usize).unwrap(),
                    cursor,
                    viewport,
                    renderer,
                )
            })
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
        let Some(bounds) = layout.bounds().intersection(viewport) else {
            return;
        };
        let solid_background = |renderer: &mut Renderer, opacity| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    ..renderer::Quad::default()
                },
                Color {
                    a: opacity,
                    ..style::of(theme).bg
                },
            );
        };
        let backdrop = |renderer: &mut Renderer, opacity| {
            if self.backdrop.is_some() {
                ambient::draw(
                    &tree.children[self.content.len()],
                    renderer,
                    layout.bounds(),
                    viewport,
                    opacity,
                );
            } else {
                solid_background(renderer, opacity);
            }
        };
        let draw = |renderer: &mut Renderer, scene: Scene, cursor| {
            let index = scene as usize;
            if let Some(content) = &self.content[index] {
                let foreground = |renderer: &mut Renderer| {
                    content.as_widget().draw(
                        &tree.children[index],
                        renderer,
                        theme,
                        style,
                        layout.children().nth(index).unwrap(),
                        cursor,
                        viewport,
                    );
                };
                if scene == Scene::Library {
                    foreground(renderer);
                } else {
                    backdrop(renderer, 1.);
                    renderer.with_layer(bounds, foreground);
                }
            }
        };
        let now = Instant::now();
        let Some(transition) = self.transition.filter(|transition| transition.active(now)) else {
            self.progress.set(None);
            draw(renderer, self.active, cursor);
            return;
        };
        let frame = transition.frame(now);
        self.progress.set(Some(frame));
        let scene = if frame.progress < 0.5 {
            frame.from
        } else {
            frame.to
        };
        draw(renderer, scene, mouse::Cursor::Unavailable);

        let opacity = 1. - (2. * frame.progress - 1.).abs();
        renderer.with_layer(bounds, |renderer| {
            if frame.moves_title() {
                // Fade the foreground into the current backdrop texture.
                backdrop(renderer, opacity);
            } else {
                solid_background(renderer, opacity);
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
        if self.moving(Instant::now()) {
            return None;
        }
        self.content[self.active as usize]
            .as_mut()?
            .as_widget_mut()
            .overlay(
                &mut tree.children[self.active as usize],
                layout.children().nth(self.active as usize).unwrap(),
                renderer,
                viewport,
                translation,
            )
    }
}

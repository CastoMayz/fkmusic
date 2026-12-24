use std::time::Instant;

use iced::{
    Color, Element, Event, Fill, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay,
        renderer::{self, Renderer as _},
        widget::{Operation, Tree, tree},
    },
    window,
};

use crate::{
    app::{
        Message,
        transition::{PageFrame as ActiveFrame, PageMotion},
    },
    view::style,
};

pub(in crate::view) fn surfaces<'a>(
    current: Element<'a, Message>,
    outgoing: Option<Element<'a, Message>>,
    frame: Option<ActiveFrame>,
) -> Element<'a, Message> {
    Element::new(Surfaces {
        current,
        outgoing,
        frame,
    })
}

struct Surfaces<'a> {
    current: Element<'a, Message>,
    outgoing: Option<Element<'a, Message>>,
    frame: Option<ActiveFrame>,
}

impl Surfaces<'_> {
    fn moving(&self, now: Instant) -> bool {
        self.outgoing.is_some() && self.frame.is_some_and(|frame| frame.active(now))
    }
}

impl Widget<Message, Theme, Renderer> for Surfaces<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Surfaces<'static>>()
    }

    fn children(&self) -> Vec<Tree> {
        vec![
            Tree::new(&self.current),
            self.outgoing.as_ref().map_or_else(Tree::empty, Tree::new),
        ]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.children[0].diff(&self.current);
        if let Some(outgoing) = &self.outgoing {
            tree.children[1].diff(outgoing);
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
        let current = self
            .current
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let outgoing = self.outgoing.as_mut().map_or_else(
            || layout::Node::new(Size::ZERO),
            |outgoing| {
                outgoing
                    .as_widget_mut()
                    .layout(&mut tree.children[1], renderer, limits)
            },
        );
        layout::Node::with_children(size, vec![current, outgoing])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.current.as_widget_mut().operate(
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
        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let mut children = layout.children();
        let current_layout = children.next().unwrap();
        let outgoing_layout = children.next().unwrap();

        if self.moving(now) {
            if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
                self.current.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    current_layout,
                    mouse::Cursor::Unavailable,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
                if let Some(outgoing) = &mut self.outgoing {
                    outgoing.as_widget_mut().update(
                        &mut tree.children[1],
                        event,
                        outgoing_layout,
                        mouse::Cursor::Unavailable,
                        renderer,
                        clipboard,
                        shell,
                        viewport,
                    );
                }
                shell.request_redraw();
            }
            return;
        }

        self.current.as_widget_mut().update(
            &mut tree.children[0],
            event,
            current_layout,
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
        if self.moving(Instant::now()) {
            return mouse::Interaction::None;
        }
        self.current.as_widget().mouse_interaction(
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
        let Some(clip) = layout.bounds().intersection(viewport) else {
            return;
        };
        let mut children = layout.children();
        let current_layout = children.next().unwrap();
        let outgoing_layout = children.next().unwrap();

        let now = Instant::now();
        let Some(frame) = self
            .frame
            .filter(|frame| frame.active(now) && self.outgoing.is_some())
        else {
            self.current.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                current_layout,
                cursor,
                viewport,
            );
            return;
        };

        let outgoing = self.outgoing.as_ref().unwrap();
        let bounds = layout.bounds();
        let progress = frame.progress(now);
        let shift_back = (bounds.width * 0.18).min(120.);

        let (
            under_el,
            under_tree,
            under_layout,
            under_x,
            dim_alpha,
            over_el,
            over_tree,
            over_layout,
            over_x,
        ) = match frame.motion() {
            PageMotion::Fade => {
                let (page, tree, layout) = if progress < 0.5 {
                    (outgoing, &tree.children[1], outgoing_layout)
                } else {
                    (&self.current, &tree.children[0], current_layout)
                };
                renderer.with_layer(clip, |renderer| {
                    page.as_widget().draw(
                        tree,
                        renderer,
                        theme,
                        style,
                        layout,
                        mouse::Cursor::Unavailable,
                        &clip,
                    );
                });
                renderer.with_layer(clip, |renderer| {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: clip,
                            border: iced::Border::default().rounded(style::STAGE_RADIUS),
                            ..renderer::Quad::default()
                        },
                        Color {
                            a: 1. - (2. * progress - 1.).abs(),
                            ..style::of(theme).bg
                        },
                    );
                });
                return;
            }
            PageMotion::Push => (
                outgoing,
                &tree.children[1],
                outgoing_layout,
                -progress * shift_back,
                progress * 0.42,
                &self.current,
                &tree.children[0],
                current_layout,
                (1. - progress) * bounds.width,
            ),
            PageMotion::Pop => (
                &self.current,
                &tree.children[0],
                current_layout,
                -(1. - progress) * shift_back,
                (1. - progress) * 0.42,
                outgoing,
                &tree.children[1],
                outgoing_layout,
                progress * bounds.width,
            ),
        };

        renderer.with_layer(clip, |renderer| {
            // Underlying receding / returning page.
            renderer.with_translation(Vector::new(under_x, 0.), |renderer| {
                under_el.as_widget().draw(
                    under_tree,
                    renderer,
                    theme,
                    style,
                    under_layout,
                    mouse::Cursor::Unavailable,
                    &clip,
                );
            });
            let c = style::of(theme);
            if dim_alpha > 0.01 {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: clip,
                        border: iced::Border::default().rounded(style::STAGE_RADIUS),
                        ..renderer::Quad::default()
                    },
                    Color {
                        a: dim_alpha,
                        ..c.bg
                    },
                );
            }

            // Soft depth edge shadow to the left of the sliding top page.
            let edge_x = bounds.x + over_x;
            for (width, alpha) in [(22., 0.14), (10., 0.18), (3., 0.22)] {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: edge_x - width,
                            y: clip.y,
                            width,
                            height: clip.height,
                        },
                        ..renderer::Quad::default()
                    },
                    Color::from_rgba(0., 0., 0., alpha),
                );
            }

            // Top sliding page with solid background so there is never bleed-through.
            renderer.with_translation(Vector::new(over_x, 0.), |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds,
                        border: iced::Border::default().rounded(style::STAGE_RADIUS),
                        ..renderer::Quad::default()
                    },
                    c.bg,
                );
                over_el.as_widget().draw(
                    over_tree,
                    renderer,
                    theme,
                    style,
                    over_layout,
                    mouse::Cursor::Unavailable,
                    &clip,
                );
            });

            // Subtle 1px edge line on the sliding page's leading edge.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: edge_x,
                        y: clip.y,
                        width: 1.,
                        height: clip.height,
                    },
                    ..renderer::Quad::default()
                },
                c.border_subtle,
            );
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
        self.current.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::transition::{OutgoingPage, PageTransition},
        model::Page,
    };
    use iced::advanced::layout::Limits;
    use iced::widget::text;

    #[tokio::test]
    async fn playlist_fade_schedules_frames_and_stops_when_complete() {
        let renderer = crate::view::test_renderer().await;
        let limits = Limits::new(Size::ZERO, Size::new(640., 400.));
        let transition: PageTransition<()> =
            PageTransition::fade(OutgoingPage::Page(Page::Playlists));
        let (frame, _) = transition
            .map_active(Instant::now(), |_| Some(()))
            .expect("active frame");
        let (started, duration) = frame.test_window();

        let mut el = surfaces(
            text("Детали").into(),
            Some(text("Плейлисты").into()),
            Some(frame),
        );
        let mut tree = Tree::new(el.as_widget());
        let node = el.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let layout = Layout::new(&node);
        let viewport = Rectangle::with_size(Size::new(640., 400.));
        let mut clipboard = iced::advanced::clipboard::Null;

        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        el.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(started + duration / 2)),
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

        let mut shell = Shell::new(&mut messages);
        el.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(started + duration)),
            layout,
            mouse::Cursor::Unavailable,
            &renderer,
            &mut clipboard,
            &mut shell,
            &viewport,
        );
        assert!(matches!(
            shell.redraw_request(),
            window::RedrawRequest::Wait
        ));
    }
}

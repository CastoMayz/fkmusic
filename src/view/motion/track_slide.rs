use std::time::Instant;

use iced::{
    Color, Element, Font, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        Layout, Widget, layout, mouse,
        renderer::{self, Renderer as _},
        widget::{Tree, tree},
    },
    widget::text,
};

use crate::{
    app::{App, Message, transition::SlideClock},
    view::style,
};

const TITLE_FADE_PORTION: f32 = 0.58;

pub(in crate::view) fn title<'a>(
    app: &'a App,
    label: &'a str,
    size: f32,
    font: Font,
    wrapping: text::Wrapping,
) -> Element<'a, Message> {
    let current = text(label).size(size).font(font).wrapping(wrapping);
    if let Some((outgoing_title, _, clock)) = app.active_track_slide(Instant::now()) {
        Element::new(SlidingTitle {
            current: current.into(),
            outgoing: text(outgoing_title)
                .size(size)
                .font(font)
                .wrapping(wrapping)
                .into(),
            clock,
            distance: (size * 1.7).clamp(28., 66.),
        })
    } else {
        current.color(style::colors(app).paper).into()
    }
}

struct SlidingTitle<'a> {
    current: Element<'a, Message>,
    outgoing: Element<'a, Message>,
    clock: SlideClock,
    distance: f32,
}

impl Widget<Message, Theme, Renderer> for SlidingTitle<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SlidingTitle<'static>>()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.current), Tree::new(&self.outgoing)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[self.current.as_widget(), self.outgoing.as_widget()]);
    }

    fn size(&self) -> Size<Length> {
        self.current.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let current = self
            .current
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let outgoing =
            self.outgoing
                .as_widget_mut()
                .layout(&mut tree.children[1], renderer, limits);
        layout::Node::with_children(current.size(), vec![current, outgoing])
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let mut children = layout.children();
        let current = children.next().unwrap();
        let outgoing = children.next().unwrap();
        let draw = |renderer: &mut Renderer,
                    title: &Element<'_, Message>,
                    index,
                    layout,
                    offset,
                    alpha: f32| {
            if alpha <= 0. {
                return;
            }
            renderer.with_translation(Vector::new(offset, 0.), |renderer| {
                title.as_widget().draw(
                    &tree.children[index],
                    renderer,
                    theme,
                    &renderer::Style {
                        text_color: Color {
                            a: alpha,
                            ..style::of(theme).paper
                        },
                    },
                    layout,
                    mouse::Cursor::Unavailable,
                    viewport,
                );
            });
        };
        if let Some(frame) = self.clock.frame(Instant::now()) {
            let (old_x, new_x) = frame.offsets(self.distance);
            let outgoing_alpha = 1. - frame.progress / TITLE_FADE_PORTION;
            let incoming_alpha = 1. - (1. - frame.progress) / TITLE_FADE_PORTION;
            draw(renderer, &self.outgoing, 1, outgoing, old_x, outgoing_alpha);
            draw(renderer, &self.current, 0, current, new_x, incoming_alpha);
        } else {
            draw(renderer, &self.current, 0, current, 0., 1.);
        }
    }
}

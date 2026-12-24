use std::{cell::Cell, rc::Rc};

use iced::advanced::{
    Clipboard, Layout, Shell, Widget,
    graphics::geometry::Renderer as _,
    layout, mouse, overlay,
    renderer::{self, Renderer as _},
    widget::{Operation, Tree, tree},
};
use iced::{
    Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
};

use crate::view::{icons::Icon, style};

#[derive(Clone)]
pub(in crate::view) struct Probe(Rc<Cell<bool>>);

impl Probe {
    pub(in crate::view) fn overlay<'a, Message: 'a>(
        &self,
        cover: Element<'a, Message>,
        indicator: Element<'a, Message>,
        radius: f32,
        playing: bool,
    ) -> Element<'a, Message> {
        Element::new(CoverOverlay {
            cover,
            indicator,
            radius,
            playing,
            flag: self.0.clone(),
        })
    }
}

pub(in crate::view) fn row<'a, Message: 'a>(
    active: bool,
    build: impl FnOnce(Probe) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let flag = Rc::new(Cell::new(false));
    let content = build(Probe(flag.clone()));
    Element::new(HoverRow {
        active,
        flag,
        content,
    })
}

struct HoverRowTag;

struct HoverRow<'a, Message> {
    active: bool,
    flag: Rc<Cell<bool>>,
    content: Element<'a, Message>,
}

impl<Message> Widget<Message, Theme, Renderer> for HoverRow<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<HoverRowTag>()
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
        if matches!(
            event,
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft)
        ) && self.flag.get() != cursor.is_over(layout.bounds())
        {
            shell.request_redraw();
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
        renderer_style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let hovered = cursor.is_over(bounds);
        self.flag.set(hovered);
        let c = style::of(theme);
        if self.active {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        color: c.accent_ring,
                        width: 1.,
                        radius: style::BUTTON_RADIUS.into(),
                    },
                    ..renderer::Quad::default()
                },
                c.accent_tint,
            );
        } else if hovered {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        color: c.border_subtle,
                        width: 1.,
                        radius: style::BUTTON_RADIUS.into(),
                    },
                    ..renderer::Quad::default()
                },
                c.surface_hover
                    .scale_alpha(if c.is_light { 0.72 } else { 0.62 }),
            );
        }
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            renderer_style,
            layout.children().next().unwrap(),
            cursor,
            viewport,
        );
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

struct CoverOverlayTag;

struct CoverOverlay<'a, Message> {
    cover: Element<'a, Message>,
    indicator: Element<'a, Message>,
    radius: f32,
    playing: bool,
    flag: Rc<Cell<bool>>,
}

impl<Message> Widget<Message, Theme, Renderer> for CoverOverlay<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<CoverOverlayTag>()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.cover), Tree::new(&self.indicator)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[self.cover.as_widget(), self.indicator.as_widget()]);
    }

    fn size(&self) -> Size<Length> {
        self.cover.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let cover = self
            .cover
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let size = cover.size();
        let indicator = self.indicator.as_widget_mut().layout(
            &mut tree.children[1],
            renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        let offset = Point::new(
            (size.width - indicator.size().width) * 0.5,
            (size.height - indicator.size().height) * 0.5,
        );
        layout::Node::with_children(size, vec![cover, indicator.move_to(offset)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let mut children = layout.children();
        self.cover.as_widget_mut().operate(
            &mut tree.children[0],
            children.next().unwrap(),
            renderer,
            operation,
        );
        self.indicator.as_widget_mut().operate(
            &mut tree.children[1],
            children.next().unwrap(),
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
        let mut children = layout.children();
        self.cover.as_widget_mut().update(
            &mut tree.children[0],
            event,
            children.next().unwrap(),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        self.indicator.as_widget_mut().update(
            &mut tree.children[1],
            event,
            children.next().unwrap(),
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
        self.cover.as_widget().mouse_interaction(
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
        renderer_style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let mut children = layout.children();
        let cover_layout = children.next().unwrap();
        let indicator_layout = children.next().unwrap();
        self.cover.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            renderer_style,
            cover_layout,
            cursor,
            viewport,
        );
        let hovered = self.flag.get() || cursor.is_over(bounds);
        if !self.playing && !hovered {
            return;
        }
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        // Keep the shade and glyph above the image in the GPU renderer's draw order.
        renderer.with_layer(clip, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    // Image antialiasing extends past the rounded edge. Keep the
                    // corner centers fixed and clip the extra shade to the cover.
                    bounds: bounds.expand(1.),
                    border: Border::default().rounded(self.radius + 1.),
                    snap: true,
                    ..renderer::Quad::default()
                },
                Color::BLACK.scale_alpha(if hovered { 0.58 } else { 0.38 }),
            );
            if self.playing && hovered {
                let glyph = Icon::Pause.geometry(renderer, Size::new(18., 18.), Color::WHITE);
                renderer.with_translation(
                    Vector::new(bounds.center_x() - 9., bounds.center_y() - 9.),
                    |renderer| renderer.draw_geometry(glyph),
                );
                return;
            }
            self.indicator.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                renderer_style,
                indicator_layout,
                cursor,
                &clip,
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
        let mut children = layout.children();
        self.cover.as_widget_mut().overlay(
            &mut tree.children[0],
            children.next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccentColor, ThemeBase};
    use iced::widget::{container, space};

    #[tokio::test]
    async fn shade_covers_fractional_edges_without_spilling_into_the_row() {
        use iced::advanced::renderer::Headless;

        let mut renderer = crate::view::test_renderer().await;
        let theme = style::theme(ThemeBase::Dark, AccentColor::Crimson);
        let probe = Probe(Rc::new(Cell::new(true)));
        let mut el: Element<'_, ()> = probe.overlay(
            space().width(40).height(40).into(),
            space().into(),
            8.,
            false,
        );
        let mut tree = Tree::new(el.as_widget());
        let limits = layout::Limits::new(Size::ZERO, Size::new(48., 48.));
        let node = el
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits)
            .move_to(Point::new(4.2, 4.2));
        el.as_widget().draw(
            &tree,
            &mut renderer,
            &theme,
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(limits.max()),
        );
        let pixels = renderer.screenshot(Size::new(48, 48), 1., Color::WHITE);
        let red = |x: usize, y: usize| pixels[4 * (48 * y + x)];
        assert!(red(24, 24) < 128, "cover should be shaded");
        for (x, y) in [(4, 24), (43, 24), (24, 4), (24, 43), (6, 6)] {
            assert_eq!(red(x, y), red(24, 24), "shade at ({x}, {y})");
        }
        for (x, y) in [(3, 24), (44, 24), (24, 3), (24, 44), (4, 4)] {
            assert_eq!(red(x, y), 255, "outside cover at ({x}, {y})");
        }
    }

    #[tokio::test]
    async fn row_hover_toggles_probe_state_across_cursor_moves() {
        let mut renderer = crate::view::test_renderer().await;
        let theme = style::theme(ThemeBase::Dark, AccentColor::Crimson);
        let probe_ref = Rc::new(Cell::new(None::<Probe>));
        let mut el: Element<'_, ()> = row(false, |probe| {
            probe_ref.set(Some(probe.clone()));
            let cover = container(space().width(40).height(40)).into();
            let indicator = container(space().width(16).height(16)).into();
            container(probe.overlay(cover, indicator, 8., false))
                .width(120)
                .height(48)
                .into()
        });
        let probe = probe_ref.take().expect("probe passed to builder");
        let mut tree = Tree::new(el.as_widget());
        let limits = layout::Limits::new(Size::ZERO, Size::new(200., 100.));
        let node = el.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let bounds = node.bounds();

        for (cursor, expected) in [
            (mouse::Cursor::Available(bounds.center()), true),
            (
                mouse::Cursor::Available(Point::new(bounds.x + bounds.width + 20., bounds.y + 5.)),
                false,
            ),
            (mouse::Cursor::Available(bounds.center()), true),
            (mouse::Cursor::Unavailable, false),
        ] {
            el.as_widget().draw(
                &tree,
                &mut renderer,
                &theme,
                &renderer::Style::default(),
                Layout::new(&node),
                cursor,
                &bounds,
            );
            assert_eq!(probe.0.get(), expected);
        }
    }
}

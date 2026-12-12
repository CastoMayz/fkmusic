use std::{cell::Cell, rc::Rc};

use iced::{
    Element, Event, Fill, Length, Pixels, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        text::{self, Renderer as _},
        widget::Tree,
    },
    window,
};

use super::{player::FrameProgress, track_slide};
use crate::{
    app::{App, Message, transition::PlayerScene as Scene},
    view::style,
};

#[derive(Clone, Copy)]
struct Placement {
    bounds: Rectangle,
    size: f32,
}

#[derive(Clone)]
pub(in crate::view) struct Motion {
    slots: [Rc<Cell<Option<Placement>>>; 4],
    progress: FrameProgress,
}

impl Motion {
    pub(in crate::view) fn new(progress: FrameProgress) -> Self {
        Self {
            slots: Default::default(),
            progress,
        }
    }

    pub(in crate::view) fn title<'a>(
        &self,
        app: &'a App,
        label: &'a str,
        scene: Scene,
        size: f32,
    ) -> Element<'a, Message> {
        Element::new(Marker {
            title: track_slide::title(app, label, size, style::DISPLAY, text::Wrapping::default()),
            slot: self.slots[scene as usize].clone(),
            size,
            progress: self.progress.clone(),
        })
    }

    pub(in crate::view) fn layer<'a>(self, label: &'a str) -> Element<'a, Message> {
        Element::new(Layer {
            label,
            motion: self,
        })
    }
}

struct Marker<'a> {
    title: Element<'a, Message>,
    slot: Rc<Cell<Option<Placement>>>,
    size: f32,
    progress: FrameProgress,
}

impl Widget<Message, Theme, Renderer> for Marker<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.title)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.title));
    }

    fn size(&self) -> Size<Length> {
        self.title.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let title = self
            .title
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(title.size(), vec![title])
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        _: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            self.slot.set(Some(Placement {
                bounds: layout.bounds(),
                size: self.size,
            }));
        }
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
        if !self.progress.get().is_some_and(|frame| frame.moves_title()) {
            self.title.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout.children().next().unwrap(),
                cursor,
                viewport,
            );
        }
    }
}

struct Layer<'a> {
    label: &'a str,
    motion: Motion,
}

impl Widget<Message, Theme, Renderer> for Layer<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let Some(frame) = self
            .motion
            .progress
            .get()
            .filter(|frame| frame.moves_title())
        else {
            return;
        };
        let Some(from) = self.motion.slots[frame.from as usize].get() else {
            return;
        };
        let Some(to) = self.motion.slots[frame.to as usize].get() else {
            return;
        };
        let mix = |from, to| from + (to - from) * frame.progress;
        renderer.fill_text(
            text::Text {
                content: self.label.to_owned(),
                bounds: Size::new(
                    mix(from.bounds.width, to.bounds.width) + 1.,
                    mix(from.bounds.height, to.bounds.height),
                ),
                size: Pixels(mix(from.size, to.size)),
                line_height: text::LineHeight::default(),
                font: style::DISPLAY,
                align_x: text::Alignment::Default,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::default(),
                wrapping: text::Wrapping::default(),
            },
            iced::Point::new(
                mix(from.bounds.x, to.bounds.x),
                mix(from.bounds.y, to.bounds.y),
            ),
            style::of(theme).paper,
            *viewport,
        );
    }
}

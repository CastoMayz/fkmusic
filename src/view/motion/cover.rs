use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use iced::advanced::{
    Clipboard, Layout, Shell, Widget,
    image::{FilterMethod, Handle, Id},
    layout, mouse,
    renderer::{self, Renderer as _},
    widget::{Tree, tree},
};
use iced::{
    Border, ContentFit, Element, Event, Fill, Length, Point, Rectangle, Renderer, Rotation, Size,
    Theme, Vector, window,
};

use super::{
    animate::{IMAGE_FADE_DURATION, artwork_crop, ease_out_cubic},
    player::FrameProgress,
};
use crate::{
    app::{
        App, Message,
        transition::{PlayerScene as Scene, SlideClock},
    },
    model::{PlayerScreen, Track},
    view::{icons, style},
};

#[derive(Clone, Copy)]
struct Placement {
    bounds: Rectangle,
    radius: f32,
}

impl Placement {
    fn shifted(self, x: f32) -> Self {
        Self {
            bounds: self.bounds + Vector::new(x, 0.),
            ..self
        }
    }

    fn interpolate(self, to: Self, progress: f32) -> Self {
        let mix = |from, to| from + (to - from) * progress;
        Self {
            bounds: Rectangle::new(
                Point::new(
                    mix(self.bounds.x, to.bounds.x),
                    mix(self.bounds.y, to.bounds.y),
                ),
                Size::new(
                    mix(self.bounds.width, to.bounds.width),
                    mix(self.bounds.height, to.bounds.height),
                ),
            ),
            radius: mix(self.radius, to.radius),
        }
    }
}

// The cover reserves its space in either layout. One layer above both layouts
// paints it so the image can cross the player bar and the page bounds.
#[derive(Clone, Default)]
pub(in crate::view) struct Slot(Rc<Cell<Option<Placement>>>);

impl Slot {
    pub(in crate::view) fn at(&self, edge: f32, radius: f32) -> Element<'static, Message> {
        Element::new(Marker {
            slot: self.clone(),
            edge,
            radius,
        })
    }
}

struct Marker {
    slot: Slot,
    edge: f32,
    radius: f32,
}

impl Marker {
    fn record_layout(&self, layout: Layout<'_>) {
        self.slot.0.set(Some(Placement {
            bounds: layout.bounds(),
            radius: self.radius,
        }));
    }
}

impl Widget<Message, Theme, Renderer> for Marker {
    fn size(&self) -> Size<Length> {
        Size::new(self.edge.into(), self.edge.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(self.edge, self.edge, Size::ZERO))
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
        // During the fade only one screen draws, but the cover needs both placements.
        if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            self.record_layout(layout);
        }
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        self.record_layout(layout);
    }
}

pub(in crate::view) fn layer(
    app: &App,
    slots: [Slot; 4],
    progress: FrameProgress,
) -> Element<'_, Message> {
    let screen = app.player_screen();
    let playback = app.playback_view();
    let track = (!matches!(screen, PlayerScreen::Queue { .. }))
        .then_some(playback.track)
        .flatten();
    let artwork = |url: &str| app.artwork_cover(url).or_else(|| app.artwork_thumb(url));
    let handle = track
        .and_then(|track| track.artwork.as_deref())
        .and_then(artwork);
    let slide = app.active_track_slide(Instant::now());
    Element::new(CoverLayer {
        slots,
        progress,
        screen,
        track,
        handle,
        slide: slide.map(|(_, _, clock)| clock),
        outgoing: slide
            .and_then(|(_, artwork, _)| artwork)
            .and_then(artwork),
    })
}

struct CoverLayer<'a> {
    slots: [Slot; 4],
    progress: FrameProgress,
    screen: PlayerScreen,
    track: Option<&'a Track>,
    handle: Option<Handle>,
    slide: Option<SlideClock>,
    outgoing: Option<Handle>,
}

#[derive(Default)]
struct CoverState {
    track: Option<(String, String)>,
    image: Option<Id>,
    fading_since: Option<Instant>,
}

impl Widget<Message, Theme, Renderer> for CoverLayer<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RefCell<CoverState>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(RefCell::new(CoverState::default()))
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let state = tree.state.downcast_ref::<RefCell<CoverState>>().borrow();
            if state.fading_since.is_some()
                || self.handle.as_ref().map(Handle::id) != state.image
                || self.slide.is_some_and(|slide| slide.frame(*now).is_some())
            {
                shell.request_redraw();
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        renderer_style: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let mut state = tree
            .state
            .downcast_ref::<RefCell<CoverState>>()
            .borrow_mut();
        let now = Instant::now();
        let progress = self.progress.get();
        let placements = self.slots.each_ref().map(|slot| slot.0.take());
        let placement = if let Some(frame) = progress {
            let from = placements[frame.from as usize];
            let to = placements[frame.to as usize];
            match (from, to) {
                (Some(from), Some(to)) => Some(from.interpolate(to, frame.progress)),
                _ => to.or(from),
            }
        } else {
            placements[Scene::from(self.screen) as usize]
        };
        let Some(placement) = placement else {
            *state = CoverState::default();
            return;
        };
        let same_track = state.track.as_ref().is_some_and(|(owner, id)| {
            self.track
                .is_some_and(|track| track.owner == *owner && track.id == *id)
        });
        if !same_track {
            state.track = self
                .track
                .map(|track| (track.owner.clone(), track.id.clone()));
        }

        let slide = self.slide.and_then(|slide| slide.frame(now));
        let image = self.handle.as_ref().map(Handle::id);
        if image != state.image {
            state.image = image;
            state.fading_since = image
                .filter(|_| progress.is_none() && (slide.is_none() || same_track))
                .map(|_| now);
        }
        let mut opacity = 1.;
        if let Some(started) = state.fading_since {
            opacity =
                ease_out_cubic((now - started).as_secs_f32() / IMAGE_FADE_DURATION.as_secs_f32());
            if opacity >= 1. {
                state.fading_since = None;
            }
        }
        let draw = |renderer: &mut Renderer, placement, handle, opacity| {
            draw_cover(
                renderer,
                theme,
                renderer_style,
                viewport,
                placement,
                handle,
                opacity,
            );
        };
        if let Some(frame) = slide
            && let Some(clip) = placement.bounds.intersection(viewport)
        {
            let (old_x, new_x) = frame.offsets(placement.bounds.width);
            renderer.with_layer(clip, |renderer| {
                draw(
                    renderer,
                    placement.shifted(old_x),
                    self.outgoing.as_ref(),
                    1.,
                );
                draw(
                    renderer,
                    placement.shifted(new_x),
                    self.handle.as_ref(),
                    opacity,
                );
            });
        } else {
            draw(renderer, placement, self.handle.as_ref(), opacity);
        }
    }
}

fn draw_cover(
    renderer: &mut Renderer,
    theme: &Theme,
    renderer_style: &renderer::Style,
    viewport: &Rectangle,
    Placement { bounds, radius }: Placement,
    handle: Option<&Handle>,
    opacity: f32,
) {
    let c = style::of(theme);
    let lift = ((bounds.width - 56.) / 180.).clamp(0., 1.);
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            border: Border {
                color: c.border_subtle,
                width: 1.,
                radius: radius.into(),
            },
            shadow: if lift > 0. {
                iced::Shadow {
                    color: iced::Color::from_rgba(
                        0.,
                        0.,
                        0.,
                        (if c.is_light { 0.16 } else { 0.42 }) * lift,
                    ),
                    offset: Vector::new(0., 10. * lift),
                    blur_radius: 28. * lift,
                }
            } else {
                iced::Shadow::default()
            },
            ..renderer::Quad::default()
        },
        c.panel_elevated,
    );
    if let Some(handle) = handle {
        let node = layout::Node::new(bounds.size()).move_to(bounds.position());
        iced::widget::image::draw(
            renderer,
            Layout::new(&node),
            handle,
            artwork_crop(handle),
            radius.into(),
            ContentFit::Cover,
            FilterMethod::Linear,
            Rotation::default(),
            opacity,
            1.,
        );
    } else {
        let edge = (bounds.width * 0.42).clamp(14., 42.);
        let icon: Element<'_, Message> =
            icons::draw_sized(icons::Icon::Music, c.dim, edge).into();
        let node = layout::Node::new(Size::new(edge, edge)).move_to(Point::new(
            bounds.center_x() - edge / 2.,
            bounds.center_y() - edge / 2.,
        ));
        icon.as_widget().draw(
            &Tree::new(&icon),
            renderer,
            theme,
            renderer_style,
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            viewport,
        );
    }
}

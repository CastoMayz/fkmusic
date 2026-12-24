use super::{animate::lerp_color, motion_value::Motion};
use crate::{
    model::Track,
    view::{
        icons::{Icon, paint_repeat, shape},
        style,
    },
};
use iced::advanced::{
    Clipboard, Layout, Shell, Widget,
    graphics::geometry::Renderer as _,
    layout, mouse,
    renderer::{self, Renderer as _},
    widget::{Tree, tree},
};
use iced::{
    Background, Color, Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, touch,
    widget::{button, canvas::Frame},
    window,
};
use std::time::Instant;

pub(in crate::view) fn control<Message: Clone + 'static>(
    icon: Icon,
    active: bool,
    track: Option<&Track>,
    animated: bool,
    action: Option<Message>,
) -> Element<'static, Message> {
    button(Element::new(Control {
        icon,
        active,
        animated,
        enabled: action.is_some(),
        track: track.map(|t| (t.owner.clone(), t.id.clone())),
    }))
    .padding(0)
    .style(|_, _| button::Style::default())
    .on_press_maybe(action)
    .into()
}

struct Control {
    icon: Icon,
    active: bool,
    animated: bool,
    enabled: bool,
    track: Option<(String, String)>,
}

impl Control {
    fn primary(&self) -> bool {
        matches!(self.icon, Icon::Play | Icon::Pause)
    }
    fn dimensions(&self) -> (f32, f32) {
        if self.primary() {
            (40., 20.)
        } else if self.track.is_some() {
            (30., 15.)
        } else {
            (34., 18.)
        }
    }
    fn selected(&self) -> bool {
        self.active
            || matches!(
                self.icon,
                Icon::Pause | Icon::HeartFilled | Icon::ThumbDownFilled | Icon::VolumeMuted
            )
    }
    fn state_for_control(&self) -> State {
        State {
            track: self.track.clone(),
            selection: Motion::fixed(self.selected()),
            one: Motion::fixed(self.icon == Icon::RepeatOne),
            ..State::default()
        }
    }
}

#[derive(Default)]
struct State {
    track: Option<(String, String)>,
    down: bool,
    press: Motion,
    hover: Motion,
    selection: Motion,
    one: Motion,
}

impl State {
    fn advance(&mut self, control: &Control, over: bool, now: Instant) -> bool {
        let animated = control.animated;
        self.press.press(self.down && over, animated, now, 65, 125);
        self.hover.update(over, animated, now, 120, 140);
        self.selection.update(
            control.selected(),
            animated,
            now,
            if control.icon == Icon::HeartFilled {
                250
            } else {
                180
            },
            160,
        );
        self.one
            .update(control.icon == Icon::RepeatOne, animated, now, 180, 160);
        [&self.press, &self.hover, &self.selection, &self.one]
            .iter()
            .any(|v| v.transition.is_some())
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Control {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(self.state_for_control())
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if self.track != state.track || !self.animated {
            *state = self.state_for_control();
        }
    }
    fn size(&self) -> Size<Length> {
        let (side, _) = self.dimensions();
        Size::new(side.into(), side.into())
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let (side, _) = self.dimensions();
        layout::atomic(limits, side, side)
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
        let over = self.enabled && cursor.is_over(layout.bounds()) && cursor.is_over(*viewport);
        let now = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if over =>
            {
                state.down = true;
                Instant::now()
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
            | Event::Window(window::Event::Unfocused) => {
                if state.down {
                    shell.request_redraw();
                }
                state.down = false;
                return;
            }
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => return,
        };
        if state.advance(self, over, now) {
            shell.request_redraw();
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
        viewport: &Rectangle,
    ) {
        let area = layout.bounds();
        if !area.intersects(viewport) {
            return;
        }
        let s = tree.state.downcast_ref::<State>();
        let c = style::of(theme);
        let t = s.selection.value;
        let h = s.hover.value;
        let press = s.press.value;
        let primary = self.primary();
        let rating = self.track.is_some();
        let toggle = matches!(
            self.icon,
            Icon::Shuffle | Icon::Repeat | Icon::RepeatOne | Icon::Lyrics | Icon::Queue
        );
        let status = if self.enabled {
            button::Status::Active
        } else {
            button::Status::Disabled
        };
        let mut base = if primary {
            style::primary_circle_button(theme, status)
        } else if rating {
            style::ghost_button(false)(theme, status)
        } else {
            style::transport_ghost_button(self.active)(theme, status)
        };
        let mut bg = if primary && self.enabled {
            lerp_color(
                lerp_color(c.accent, c.accent_bright, h),
                c.primary_pressed,
                press,
            )
        } else if !self.enabled {
            match base.background {
                Some(Background::Color(color)) => color,
                _ => Color::TRANSPARENT,
            }
        } else {
            lerp_color(c.surface_hover.scale_alpha(h), c.panel_elevated, press)
        };
        if toggle {
            bg = lerp_color(bg, c.accent_tint, t);
            base.border.color = c.accent_ring.scale_alpha(t);
            base.border.width = t;
        }
        let scale = 1. - 0.08 * press;

        let inset = area.width * (1. - scale) * 0.5;
        if bg.a > 0. || base.border.width > 0. {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: area.shrink(inset),
                    border: base.border,
                    shadow: base.shadow,
                    ..Default::default()
                },
                bg,
            );
        }
        let color = if !self.enabled {
            c.dim
        } else if primary {
            c.on_accent
        } else if rating {
            let target = if matches!(self.icon, Icon::ThumbDown | Icon::ThumbDownFilled) {
                c.error
            } else {
                c.accent_bright
            };
            lerp_color(c.muted, target, (t * 2.).min(1.))
        } else if toggle {
            lerp_color(c.paper, c.accent_bright, t)
        } else {
            c.paper
        };
        let (_, size) = self.dimensions();
        let mut frame = Frame::new(renderer, area.size());
        let direction = match self.icon {
            Icon::Previous => -1.,
            Icon::Next => 1.,
            Icon::Shuffle => 0.6,
            _ => 0.,
        };
        frame.translate(Vector::new(
            area.width / 2. + direction * 3.5 * press,
            area.height / 2.,
        ));
        let pulse = |x: f32| 4. * x * (1. - x);
        let mut zoom = if self.animated {
            scale * (1. + 0.04 * h)
        } else {
            1.
        };
        match self.icon {
            Icon::HeartFilled | Icon::Heart => zoom *= 1. + 0.18 * pulse(t) - 0.05 * press,
            Icon::ThumbDown | Icon::ThumbDownFilled => frame.rotate(-0.22 * pulse(t)),
            _ => {}
        }
        let unit = size * zoom / 24.;
        frame.scale(unit);
        frame.translate(Vector::new(-12., -12.));
        match self.icon {
            Icon::Pause | Icon::Play => match t {
                0. => Icon::Play.paint(&mut frame, color, unit),
                1. => Icon::Pause.paint(&mut frame, color, unit),
                _ => play_pause(&mut frame, color, t),
            },
            Icon::Heart | Icon::HeartFilled => {
                if t < 1. {
                    Icon::Heart.paint(&mut frame, color.scale_alpha(1. - t.powi(3)), unit);
                }
                if t > 0. {
                    frame.translate(Vector::new(12., 12.));
                    frame.scale((t * 1.45).min(1.));
                    frame.translate(Vector::new(-12., -12.));
                    Icon::HeartFilled.paint(&mut frame, color, unit);
                }
            }
            Icon::ThumbDown | Icon::ThumbDownFilled => {
                Icon::ThumbDown.paint(&mut frame, color.scale_alpha(1. - t), unit);
                Icon::ThumbDownFilled.paint(&mut frame, color.scale_alpha(t), unit);
            }
            Icon::Volume | Icon::VolumeMuted => {
                Icon::Volume.paint(&mut frame, color.scale_alpha(1. - t), unit);
                Icon::VolumeMuted.paint(&mut frame, color.scale_alpha(t), unit);
            }
            Icon::Repeat | Icon::RepeatOne => paint_repeat(&mut frame, color, s.one.value),
            _ => self.icon.paint(&mut frame, color, unit),
        }
        let geometry = frame.into_geometry();
        renderer.with_translation(Vector::new(area.x, area.y), |r| r.draw_geometry(geometry));
    }
}

// Split the triangle at x=14 and interpolate each half into a pause bar.
fn play_pause(frame: &mut Frame, color: Color, t: f32) {
    let bar = |left: f32, right: f32, a: f32, b: f32| {
        let x = left + (a - left) * t;
        let y = right + (b - right) * t;
        let top = |u: f32| {
            let v = 4.5 + (u - 8.) * 0.625;
            v + (5. - v) * t
        };
        shape(&[
            (x, top(left)),
            (y, top(right)),
            (y, 24. - top(right)),
            (x, 24. - top(left)),
        ])
    };
    frame.fill(&bar(8., 14., 6., 10.), color);
    frame.fill(&bar(14., 20., 14., 18.), color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn sample(icon: Icon) -> Control {
        Control {
            icon,
            active: false,
            animated: true,
            enabled: true,
            track: None,
        }
    }

    #[test]
    fn reversal_continues_from_current_frame_and_stops_redrawing() {
        let play = sample(Icon::Play);
        let pause = sample(Icon::Pause);
        let mut state = play.state_for_control();
        let start = Instant::now();
        assert!(!state.advance(&play, false, start));
        assert!(state.advance(&pause, false, start));
        let halfway = start + Duration::from_millis(90);
        assert!(state.advance(&play, false, halfway));
        assert_eq!(state.selection.value, 0.5);
        assert!(!state.advance(&play, false, halfway + Duration::from_millis(160)));
        assert_eq!(state.selection.value, 0.);
        assert!(state.advance(&pause, true, halfway + Duration::from_millis(200)));
        let disabled = Control {
            animated: false,
            ..pause
        };
        assert!(!state.advance(&disabled, true, halfway + Duration::from_millis(210)));
        assert_eq!(state.selection.value, 1.);
    }

    #[test]
    fn recycled_row_does_not_animate_another_tracks_like() {
        let mut heart = sample(Icon::Heart);
        heart.track = Some(("vk".into(), "1".into()));
        let mut row = Tree {
            tag: <Control as Widget<(), Theme, Renderer>>::tag(&heart),
            state: <Control as Widget<(), Theme, Renderer>>::state(&heart),
            children: vec![],
        };
        heart.track = Some(("vk".into(), "2".into()));
        heart.icon = Icon::HeartFilled;
        <Control as Widget<(), Theme, Renderer>>::diff(&heart, &mut row);
        let state = row.state.downcast_mut::<State>();
        assert!(!state.advance(&heart, false, Instant::now()));
        assert_eq!(state.selection.value, 1.);
    }

    #[tokio::test]
    async fn controls_render_distinct_intermediate_frames() {
        use crate::model::{AccentColor, ThemeBase};
        use iced::advanced::{clipboard, renderer::Headless};
        let mut r = crate::view::test_renderer().await;
        let theme = style::theme(ThemeBase::Dark, AccentColor::Blue);
        for (from, to) in [
            (Icon::Play, Icon::Pause),
            (Icon::Heart, Icon::HeartFilled),
            (Icon::Repeat, Icon::RepeatOne),
        ] {
            let mut ctrl = sample(from);
            ctrl.active = from == Icon::Repeat;
            if from == Icon::Heart {
                ctrl.track = Some(("vk".into(), "1".into()));
            }
            let mut tree = Tree::empty();
            let mut el: Element<'_, ()> = Element::new(ctrl);
            tree.diff(el.as_widget());
            let rect = Rectangle::with_size(Size::new(48., 48.));
            let node = el.as_widget_mut().layout(
                &mut tree,
                &r,
                &layout::Limits::new(Size::ZERO, rect.size()),
            );
            let mut next = sample(to);
            next.active = to == Icon::RepeatOne;
            if from == Icon::Heart {
                next.track = Some(("vk".into(), "1".into()));
            }
            el = Element::new(next);
            tree.diff(el.as_widget());
            let start = Instant::now();
            let mut frames = vec![];
            for ms in [0, 95, 260, 350] {
                el.as_widget_mut().update(
                    &mut tree,
                    &Event::Window(window::Event::RedrawRequested(
                        start + Duration::from_millis(ms),
                    )),
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    &r,
                    &mut clipboard::Null,
                    &mut Shell::new(&mut vec![]),
                    &rect,
                );
                r.reset(rect);
                el.as_widget().draw(
                    &tree,
                    &mut r,
                    &theme,
                    &renderer::Style::default(),
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    &rect,
                );
                frames.push(r.screenshot(Size::new(96, 96), 2., Color::BLACK));
            }
            assert!(frames[0] != frames[1] && frames[1] != frames[2] && frames[0] != frames[2]);
            assert!(frames[2] == frames[3]);
            if from == Icon::Repeat {
                // At 2x the 34px button is centered at (34, 34). Only the numeral fades.
                for frame in &frames[1..] {
                    for (i, pixel) in frame.as_chunks::<4>().0.iter().enumerate() {
                        if !(29..=39).contains(&(i % 96)) || !(28..=40).contains(&(i / 96)) {
                            assert_eq!(pixel, &frames[0][4 * i..4 * i + 4]);
                        }
                    }
                }
            }
        }
    }
}

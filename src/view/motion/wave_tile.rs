#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

use iced::advanced::{
    Clipboard, Layout, Shell, Widget,
    graphics::geometry::Renderer as _,
    layout, mouse,
    renderer::{self, Renderer as _},
    widget::{Tree, tree},
};
use iced::{
    Border, Element, Event, Fill, Length, Rectangle, Renderer, Size, Theme, Vector, touch,
    widget::button, window,
};

use super::{animate::lerp_color, motion_value::Motion};
use crate::{
    model::Platform,
    view::{icons::platform_icon, style},
};

pub(in crate::view) fn wave_tile<'a, Message: Clone + 'a>(
    platform: Platform,
    enabled: bool,
    can_toggle: bool,
    animated: bool,
    message: Message,
) -> Element<'a, Message> {
    button(Element::new(Tile {
        platform,
        enabled,
        can_toggle,
        animated,
    }))
    .width(Fill)
    .padding(0)
    .style(|_, _| button::Style::default())
    .on_press(message)
    .into()
}

struct Tile {
    platform: Platform,
    enabled: bool,
    can_toggle: bool,
    animated: bool,
}

#[derive(Default)]
struct State {
    down: bool,
    press: Motion,
    hover: Motion,
    selection: Motion,
}

impl State {
    fn update_press(&mut self, over: bool, animated: bool, now: Instant) {
        self.press.press(self.down && over, animated, now, 140, 240);
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Tile {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State {
            selection: Motion::fixed(self.enabled),
            ..State::default()
        })
    }
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Length::Fixed(76.))
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, 76.)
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
                state.down = false;
                // The parent button publishes the change after this child returns.
                // Wait for the rebuilt view before choosing the next target.
                shell.request_redraw();
                return;
            }
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => return,
        };
        state.update_press(over, self.animated, now);
        state.hover.update(over, self.animated, now, 150, 150);
        let preview = self.animated && self.can_toggle && state.down && over;
        state
            .selection
            .update(self.enabled ^ preview, self.animated, now, 420, 340);
        if [&state.hover, &state.selection, &state.press]
            .iter()
            .any(|m| m.transition.is_some())
        {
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
        let state = tree.state.downcast_ref::<State>();
        let c = style::of(theme);
        let tone = style::platform_tone(self.platform, c.is_light);
        let t = state.selection.value;
        let center = area.center();
        // Only the painted bounds change. Layout and hit testing stay fixed.
        let scale = 1. - 0.026 * state.press.value;
        let area = Rectangle {
            x: center.x - area.width * scale / 2.,
            y: center.y - area.height * scale / 2.,
            width: area.width * scale,
            height: area.height * scale,
        };
        let radius = 14. * scale;
        let border = lerp_color(c.border_subtle, tone.ring, t * t);
        let hover = state.hover.value;
        renderer.fill_quad(
            renderer::Quad {
                bounds: area,
                border: Border {
                    radius: radius.into(),
                    ..Default::default()
                },
                shadow: iced::Shadow {
                    color: tone.accent.scale_alpha(if c.is_light {
                        0.
                    } else {
                        0.12 * ((t - 0.70) / 0.30).clamp(0., 1.)
                    }),
                    blur_radius: 16.,
                    ..Default::default()
                },
                ..Default::default()
            },
            c.surface_subtle,
        );
        // Overlapping rounded contours soften the moving edge. Once the wave
        // reaches the top and bottom, it continues sideways into the corners.
        if t > 0. {
            let layers = 8;
            let opacity = 1. - (1. - tone.tint.a).powf(1. / layers as f32);
            let reach = area.width.max(area.height) / 2.;
            let feather = 14.;
            for i in 0..layers {
                let r = (reach + feather) * t - feather * i as f32 / layers as f32;
                if r <= 0. {
                    continue;
                }
                let width = area.width.min(2. * r);
                let height = area.height.min(2. * r);
                let corner = (height.min(width) / 2.).min(radius + (reach - r).max(0.));
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: center.x - width / 2.,
                            y: center.y - height / 2.,
                            width,
                            height,
                        },
                        border: Border {
                            radius: corner.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    tone.accent.scale_alpha(opacity),
                );
            }
        }
        renderer.fill_quad(
            renderer::Quad {
                bounds: area,
                border: Border {
                    width: 1.,
                    radius: radius.into(),
                    color: lerp_color(border, tone.bright, 0.12 * hover),
                },
                ..Default::default()
            },
            iced::Color::TRANSPARENT,
        );
        let size = 40. * scale;
        let icon_progress = (t * 2.5).min(1.);
        let glyph = platform_icon(self.platform).geometry(
            renderer,
            Size::new(size, size),
            lerp_color(c.dim, tone.bright, icon_progress),
        );
        renderer.with_translation(
            Vector::new(center.x - size / 2., center.y - size / 2.),
            |renderer| renderer.draw_geometry(glyph),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversing_selection_continues_from_the_visible_color() {
        let start = Instant::now();
        let mut selection = Motion::fixed(false);
        let mut step = |ms, on| {
            selection.update(on, true, start + Duration::from_millis(ms), 300, 250);
            selection.value
        };
        assert_eq!(step(0, true), 0.);
        assert_eq!(step(150, true), 0.5);
        assert_eq!(step(150, false), 0.5);
        assert!((0.0..0.5).contains(&step(210, false)));
        assert_eq!(step(400, false), 0.);
        assert!(selection.transition.is_none());
    }

    #[test]
    fn quick_tap_finishes_the_inward_motion_then_returns_smoothly() {
        let start = Instant::now();
        let mut state = State::default();
        for (ms, down, expected) in [
            (0, true, 0.),
            (70, false, 0.5),
            (140, false, 1.),
            (260, false, 0.5),
            (380, false, 0.),
        ] {
            state.down = down;
            state.update_press(true, true, start + Duration::from_millis(ms));
            assert!((state.press.value - expected).abs() < 0.001);
        }
        assert!(state.press.transition.is_none());
    }

    #[test]
    fn repeated_press_keeps_current_scale_and_respects_disabled_motion() {
        let start = Instant::now();
        let mut state = State {
            down: true,
            ..State::default()
        };
        state.update_press(true, true, start);
        state.down = false;
        let now = start + Duration::from_millis(260);
        state.update_press(true, true, now);
        assert_eq!(state.press.value, 0.5);
        state.down = true;
        state.update_press(true, true, now);
        assert_eq!(state.press.value, 0.5);
        state.update_press(true, false, now);
        assert_eq!(state.press.value, 0.);
        assert!(state.press.transition.is_none());
    }
}

#[cfg(test)]
#[tokio::test]
async fn held_wave_tile_fills_from_center_and_matches_released_color() {
    use crate::model::{AccentColor, ThemeBase};
    use iced::advanced::{clipboard, renderer::Headless};
    let mut r = crate::view::test_renderer().await;
    let theme = style::theme(ThemeBase::Dark, AccentColor::Blue);
    let mut el = wave_tile(Platform::Vk, false, true, true, ());
    let mut tree = Tree::new(el.as_widget());
    let rect = Rectangle::with_size(Size::new(184., 100.));
    let node = el
        .as_widget_mut()
        .layout(
            &mut tree,
            &r,
            &layout::Limits::new(Size::ZERO, Size::new(160., 76.)),
        )
        .move_to(iced::Point::new(12., 12.));
    let cursor = mouse::Cursor::Available(rect.center());
    let mut messages = vec![];
    el.as_widget_mut().update(
        &mut tree,
        &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Layout::new(&node),
        cursor,
        &r,
        &mut clipboard::Null,
        &mut Shell::new(&mut messages),
        &rect,
    );
    let start = tree.children[0]
        .state
        .downcast_ref::<State>()
        .selection
        .transition
        .unwrap()
        .0;
    let mut snapshots = Vec::new();
    for frame in [0, 21, 42, 44, 68] {
        if frame == 44 {
            assert!(messages.is_empty());
            el.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                Layout::new(&node),
                cursor,
                &r,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &rect,
            );
            assert_eq!(messages.len(), 1);
            el = wave_tile(Platform::Vk, true, false, true, ());
            tree.diff(el.as_widget());
        }
        let now = start + Duration::from_millis(frame * 10);
        el.as_widget_mut().update(
            &mut tree,
            &Event::Window(window::Event::RedrawRequested(now)),
            Layout::new(&node),
            cursor,
            &r,
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &rect,
        );
        r.reset(rect);
        el.as_widget().draw(
            &tree,
            &mut r,
            &theme,
            &renderer::Style::default(),
            Layout::new(&node),
            cursor,
            &rect,
        );
        let data = r.screenshot(Size::new(368, 200), 2., iced::Color::from_rgb8(14, 14, 16));
        snapshots.push(data);
    }
    let blue = |frame: usize, x: usize| snapshots[frame][4 * (100 * 368 + x) + 2];
    // Sample outside the icon, first near its edge and then near the border.
    assert!(blue(1, 232) > blue(0, 232));
    assert_eq!(blue(1, 310), blue(0, 310));
    assert!(blue(2, 310) > blue(1, 310));
    assert!(snapshots[2] == snapshots[3]);
    assert_eq!(blue(2, 310), blue(4, 310));
    assert!(blue(4, 26) > blue(2, 26));
}

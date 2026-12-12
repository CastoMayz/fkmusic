use std::{
    f32::consts::TAU,
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Event, Fill, Length, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::{Handle, Image, Renderer as _},
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
    window,
};

use super::animate::{eased_progress, lerp_color};
use crate::{artwork::Palette, audio::AudioMeter, view::style};

fn default_palette(accent: Color) -> Palette {
    [
        accent,
        Color::from_rgb(0.31, 0.21, 0.53),
        Color::from_rgb(0.20, 0.32, 0.46),
    ]
}
const FRAME_INTERVAL: Duration = Duration::from_millis(42);
const FADE_DURATION: Duration = Duration::from_millis(900);
const MOTION_PERIOD: f32 = 9.;
const ACCEL_RATE: f32 = 4.8;
const BRAKE_RATE: f32 = 3.2;
const SPEED_STOP_EPSILON: f32 = 0.015;
const SPEED_FULL_EPSILON: f32 = 0.01;
const PULSE_ATTACK_RATE: f32 = 6.5;
const PULSE_RELEASE_RATE: f32 = 2.6;
const PULSE_STOP_EPSILON: f32 = 0.005;

#[derive(Clone, Copy, PartialEq)]
struct Surface {
    bg: Color,
    light: bool,
}

pub(in crate::view) fn backdrop<'a, Message: 'a>(
    palette: Option<Palette>,
    theme_colors: style::Palette,
    moving: bool,
    meter: Option<Arc<AudioMeter>>,
) -> Element<'a, Message> {
    Element::new(Backdrop {
        palette: palette.unwrap_or_else(|| default_palette(theme_colors.primary)),
        surface: Surface {
            bg: theme_colors.bg,
            light: theme_colors.is_light,
        },
        moving,
        radius: 0.,
        card: false,
        meter,
    })
}

pub(in crate::view) fn card_backdrop<'a, Message: 'a>(
    palette: Option<Palette>,
    theme_colors: style::Palette,
    moving: bool,
    radius: f32,
    meter: Option<Arc<AudioMeter>>,
) -> Element<'a, Message> {
    Element::new(Backdrop {
        palette: palette.unwrap_or_else(|| default_palette(theme_colors.primary)),
        surface: Surface {
            bg: theme_colors.bg,
            light: theme_colors.is_light,
        },
        moving,
        radius,
        card: true,
        meter,
    })
}

struct Backdrop {
    palette: Palette,
    surface: Surface,
    moving: bool,
    radius: f32,
    card: bool,
    meter: Option<Arc<AudioMeter>>,
}

struct State {
    palette: Palette,
    target: Palette,
    surface: Surface,
    fade: Option<(Palette, Instant)>,
    phase: f32,
    speed: f32,
    pulse: f32,
    card: bool,
    last_motion: Option<Instant>,
    next_frame: Option<Instant>,
    texture: Handle,
}

impl State {
    fn new(palette: Palette, surface: Surface, moving: bool, card: bool) -> Self {
        let speed = if moving { 1. } else { 0. };
        Self {
            palette,
            target: palette,
            surface,
            fade: None,
            phase: 0.,
            speed,
            pulse: 0.,
            card,
            last_motion: None,
            next_frame: None,
            texture: render_texture(palette, surface, 0., speed, 0., card),
        }
    }

    fn advance(
        &mut self,
        target: Palette,
        surface: Surface,
        moving: bool,
        meter: Option<&AudioMeter>,
        accelerated: bool,
        now: Instant,
    ) -> Option<Instant> {
        let surface_changed = self.surface != surface;
        self.surface = surface;
        let target_speed = if moving && accelerated { 1. } else { 0. };
        if !accelerated {
            let changed = surface_changed
                || self.palette != target
                || self.speed != target_speed
                || self.pulse != 0.;
            self.palette = target;
            self.target = target;
            self.speed = target_speed;
            self.pulse = 0.;
            self.fade = None;
            self.last_motion = None;
            self.next_frame = None;
            if changed {
                self.texture = render_texture(
                    self.palette,
                    self.surface,
                    self.phase,
                    self.speed,
                    0.,
                    self.card,
                );
            }
            return None;
        }

        if self.target != target {
            self.target = target;
            self.fade = Some((self.palette, now));
        }
        let animating_motion = moving || self.speed > 0. || self.pulse > 0.;
        if !animating_motion {
            self.last_motion = None;
        }
        if !animating_motion && self.fade.is_none() && !surface_changed {
            self.next_frame = None;
            return None;
        }
        if !surface_changed
            && let Some(next) = self.next_frame
            && now < next
        {
            return Some(next);
        }

        if animating_motion {
            let dt = self
                .last_motion
                .replace(now)
                .map_or(0., |last| {
                    now.saturating_duration_since(last)
                        .min(FRAME_INTERVAL * 2)
                        .as_secs_f32()
                });
            if dt > 0. {
                let rate = if moving { ACCEL_RATE } else { BRAKE_RATE };
                self.speed += (target_speed - self.speed) * (dt * rate).min(1.);
                if !moving && self.speed < SPEED_STOP_EPSILON {
                    self.speed = 0.;
                } else if moving && (1. - self.speed) < SPEED_FULL_EPSILON {
                    self.speed = 1.;
                }
                let target_pulse = if moving {
                    meter.map_or(0., AudioMeter::bass)
                } else {
                    0.
                };
                let pulse_rate = if target_pulse > self.pulse {
                    PULSE_ATTACK_RATE
                } else {
                    PULSE_RELEASE_RATE
                };
                self.pulse += (target_pulse - self.pulse) * (1. - (-dt * pulse_rate).exp());
                if !moving && self.pulse < PULSE_STOP_EPSILON {
                    self.pulse = 0.;
                }
                let drift_boost = 1. + 0.32 * self.pulse;
                self.phase =
                    (self.phase + dt * self.speed * drift_boost * TAU / MOTION_PERIOD) % TAU;
            }
        }
        if let Some((from, started)) = self.fade {
            let elapsed = now.saturating_duration_since(started);
            if elapsed >= FADE_DURATION {
                self.palette = self.target;
                self.fade = None;
            } else {
                let progress = eased_progress(elapsed, FADE_DURATION);
                self.palette =
                    std::array::from_fn(|i| lerp_color(from[i], self.target[i], progress));
            }
        }
        let still_animating = moving || self.speed > 0. || self.pulse > 0. || self.fade.is_some();
        if !still_animating {
            self.last_motion = None;
        }
        self.texture = render_texture(
            self.palette,
            self.surface,
            self.phase,
            self.speed,
            self.pulse,
            self.card,
        );
        self.next_frame = still_animating.then_some(now + FRAME_INTERVAL);
        self.next_frame
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Backdrop {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(
            self.palette,
            self.surface,
            self.moving,
            self.card,
        ))
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        renderer: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(next) = tree.state.downcast_mut::<State>().advance(
                self.palette,
                self.surface,
                self.moving,
                self.meter.as_deref(),
                matches!(renderer, Renderer::Primary(_)),
                *now,
            )
        {
            shell.request_redraw_at(next);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        draw_rounded(tree, renderer, layout.bounds(), viewport, 1., self.radius);
    }
}

pub(super) fn draw(
    tree: &Tree,
    renderer: &mut Renderer,
    bounds: Rectangle,
    viewport: &Rectangle,
    opacity: f32,
) {
    draw_rounded(tree, renderer, bounds, viewport, opacity, 0.);
}

fn draw_rounded(
    tree: &Tree,
    renderer: &mut Renderer,
    bounds: Rectangle,
    viewport: &Rectangle,
    opacity: f32,
    radius: f32,
) {
    if let Some(clip) = bounds.intersection(viewport) {
        let state = tree.state.downcast_ref::<State>();
        let mut image = Image::from(&state.texture).opacity(opacity);
        if radius > 0. {
            image.border_radius = radius.into();
        }
        renderer.draw_image(image, bounds, clip);
    }
}

fn render_texture(
    palette: Palette,
    surface: Surface,
    phase: f32,
    speed: f32,
    pulse: f32,
    card: bool,
) -> Handle {
    let Surface {
        bg,
        light: is_light,
    } = surface;
    // Let the renderer upscale one small texture instead of shading the entire window on the CPU.
    let (width, height) = if card { (320, 120) } else { (480, 270) };
    let pulse = pulse.clamp(0., 1.);
    let columns: Vec<[Wave; 2]> = (0..width)
        .map(|column| waves(column as f32 / (width - 1) as f32, phase, pulse))
        .collect();
    let colors = palette.map(|color| {
        let lift = (1. - color.r.max(color.g).max(color.b) * 2.5).max(0.) * 0.17;
        [color.r, color.g, color.b].map(|channel| channel + lift * (1. - channel))
    });
    let energy = 0.84 + 0.14 * speed.clamp(0., 1.) + 0.18 * pulse;

    let mut pixels = Vec::with_capacity(4 * width * height);
    // Break up 8-bit gradient bands without a visible grid or noise that flickers between frames.
    let mut dither = fastrand::Rng::with_seed(0);
    for row in 0..height {
        let y = row as f32 / (height - 1) as f32;
        let shade = if card {
            // Keep the wave hero luminous across the entire card without a heavy bottom blackout.
            let edge = (y - 0.5).abs() * 2.;
            energy * (0.94 - 0.18 * edge.powi(3))
        } else {
            let footer = ((y - 0.70) / 0.30).max(0.);
            energy * (1. - 0.36 * (1. - y).powi(5) - 0.86 * footer.powi(2))
        };
        for &[front, back] in &columns {
            let (front_body, front_edge) = front.light_at(y);
            let (back_body, back_edge) = back.light_at(y);
            let weights = [front_body, back_body, 0.085 + front_edge + back_edge];
            let [r, g, b] = std::array::from_fn(|channel| {
                shade
                    * (weights[0] * colors[0][channel]
                        + weights[1] * colors[1][channel]
                        + weights[2] * colors[2][channel])
            });
            let rounding = dither.f32();
            if is_light {
                let total_weight = (weights[0] + weights[1] + weights[2]).max(0.001);
                let tint = [
                    (weights[0] * colors[0][0]
                        + weights[1] * colors[1][0]
                        + weights[2] * colors[2][0])
                        / total_weight,
                    (weights[0] * colors[0][1]
                        + weights[1] * colors[1][1]
                        + weights[2] * colors[2][1])
                        / total_weight,
                    (weights[0] * colors[0][2]
                        + weights[1] * colors[1][2]
                        + weights[2] * colors[2][2])
                        / total_weight,
                ];
                let strength = (shade * total_weight * if card { 0.30 } else { 0.24 }).clamp(0., 0.34);
                let channel = |base: f32, target: f32| {
                    ((base + (target - base) * strength).clamp(0., 1.) * 255. + rounding) as u8
                };
                pixels.extend_from_slice(&[
                    channel(bg.r, tint[0]),
                    channel(bg.g, tint[1]),
                    channel(bg.b, tint[2]),
                    255,
                ]);
            } else {
                let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                // Compress bright peaks so the moving waves stay visible behind the labels.
                let excess = (luminance - 0.18).max(0.);
                let contrast = 1. - excess.powi(2) / ((0.09 + excess) * luminance.max(0.18));
                let channel = |base: f32, light: f32| {
                    ((base + light * contrast * (1. - base)) * 255. + rounding) as u8
                };
                pixels.extend_from_slice(&[channel(bg.r, r), channel(bg.g, g), channel(bg.b, b), 255]);
            }
        }
    }
    Handle::from_rgba(width as u32, height as u32, pixels)
}

#[derive(Clone, Copy)]
struct Wave {
    center: f32,
    width: f32,
    strength: f32,
}

impl Wave {
    fn light_at(self, y: f32) -> (f32, f32) {
        let distance = (y - self.center) / self.width;
        let glow = falloff(distance * 0.40);
        let body = falloff(distance);
        let edge = falloff((distance + 0.59) * 2.6);
        (
            self.strength * (0.22 * glow + 0.61 * body),
            self.strength * 0.27 * edge,
        )
    }
}

fn falloff(distance: f32) -> f32 {
    (1. - distance.powi(2)).max(0.).powi(2)
}

fn waves(x: f32, phase: f32, pulse: f32) -> [Wave; 2] {
    let front = 5.2 * x - phase;
    let back = 5.0 * x + phase;
    let sway = 1. + 0.14 * pulse;
    let bloom = 1. + 0.18 * pulse;
    let lift = 1. + 0.12 * pulse;
    [
        Wave {
            center: 0.64 - 0.38 * x
                + sway * (0.17 * (front - 0.5).sin() + 0.045 * (10.3 * x + phase).cos()),
            width: bloom * (0.107 + 0.028 * front.cos()),
            strength: lift * (0.84 + 0.16 * (TAU * x - phase).sin()),
        },
        Wave {
            center: 0.17 + 0.48 * x
                + sway * (0.13 * (back + 0.7).sin() + 0.035 * (13. * x - phase).sin()),
            width: bloom * (0.081 + 0.025 * back.sin()),
            strength: lift * (0.68 + 0.21 * (TAU * x + phase + 1.9).cos()),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccentColor, ThemeBase};

    fn test_colors() -> (style::Palette, Surface) {
        let colors = style::palette(ThemeBase::Dark, AccentColor::Crimson);
        let surface = Surface {
            bg: colors.bg,
            light: colors.is_light,
        };
        (colors, surface)
    }

    #[test]
    fn waves_move_across_the_background_even_with_a_single_cover_color() {
        let (_, surface) = test_colors();
        let palette = [Color::from_rgb(0.39, 0.26, 0.58); 3];
        let Handle::Rgba { pixels: start, .. } =
            render_texture(palette, surface, 0., 1., 0., false)
        else {
            panic!("expected an RGBA texture");
        };
        let Handle::Rgba {
            pixels: after_one_second,
            ..
        } = render_texture(palette, surface, TAU / MOTION_PERIOD, 1., 0., false)
        else {
            panic!("expected an RGBA texture");
        };
        let start = start.as_chunks::<4>().0;
        let changed_pixels = start
            .iter()
            .zip(after_one_second.as_chunks::<4>().0)
            .filter(|(before, after)| before.iter().zip(*after).any(|(a, b)| a.abs_diff(*b) >= 16))
            .count();
        assert!(changed_pixels * 5 >= start.len());
    }

    #[test]
    fn palette_transition_ends_without_scheduling_frames_while_paused() {
        let (colors, surface) = test_colors();
        let initial = default_palette(colors.primary);
        let mut state = State::new(initial, surface, false, false);
        let target = [Color::from_rgb(0.18, 0.54, 0.24); 3];
        let now = Instant::now();

        assert!(state.advance(target, surface, false, None, true, now).is_some());
        assert_eq!(state.palette, initial);
        assert!(
            state
                .advance(target, surface, false, None, true, now + FADE_DURATION / 2)
                .is_some()
        );
        let midway = state.palette;
        assert_ne!(midway, initial);
        assert_ne!(midway, target);
        assert!(
            state
                .advance(target, surface, false, None, true, now + FADE_DURATION)
                .is_none()
        );
        assert_eq!(state.palette, target);
        assert_eq!(state.phase, 0.);
    }

    #[test]
    fn drift_coasts_to_stop_on_pause_and_software_rendering_does_not_schedule_frames() {
        let (colors, surface) = test_colors();
        let initial = default_palette(colors.primary);
        let mut state = State::new(initial, surface, true, false);
        let now = Instant::now();
        let next = state
            .advance(initial, surface, true, None, true, now)
            .unwrap();
        let initial_image = state.texture.id();
        assert_eq!(
            state.advance(initial, surface, true, None, true, now + FRAME_INTERVAL / 2),
            Some(next)
        );
        assert_eq!(state.texture.id(), initial_image);
        state.advance(initial, surface, true, None, true, next);
        let phase_at_pause = state.phase;
        let image_at_pause = state.texture.id();
        assert!(phase_at_pause > 0.);
        assert_ne!(image_at_pause, initial_image);

        // Pausing smoothly decelerates instead of freezing abruptly.
        let mut t = next + FRAME_INTERVAL;
        let first_coast = state.advance(initial, surface, false, None, true, t);
        assert!(first_coast.is_some());
        assert!(state.speed > 0. && state.speed < 1.);
        assert!(state.phase > phase_at_pause);

        let mut stopped = false;
        for _ in 0..80 {
            t += FRAME_INTERVAL;
            if state
                .advance(initial, surface, false, None, true, t)
                .is_none()
            {
                stopped = true;
                break;
            }
        }
        assert!(stopped, "ambient waves should settle to a complete stop");
        assert_eq!(state.speed, 0.);
        let settled_phase = state.phase;
        let settled_image = state.texture.id();
        assert!(
            state
                .advance(initial, surface, false, None, true, t + FRAME_INTERVAL)
                .is_none()
        );
        assert_eq!(state.phase, settled_phase);
        assert_eq!(state.texture.id(), settled_image);

        // Software rendering snaps immediately without scheduling frames.
        let target = [Color::from_rgb(0.18, 0.54, 0.24); 3];
        assert!(
            state
                .advance(target, surface, true, None, false, t + Duration::from_secs(1))
                .is_none()
        );
        assert_eq!(state.palette, target);
        let image = state.texture.id();
        assert!(
            state
                .advance(target, surface, true, None, false, t + Duration::from_secs(2))
                .is_none()
        );
        assert_eq!(state.texture.id(), image);
    }

    #[test]
    fn bass_pulse_swells_smoothly_and_settles_on_pause() {
        let (colors, surface) = test_colors();
        let initial = default_palette(colors.primary);
        let meter = AudioMeter::default();
        meter.set([1., 0.8, 0.3, 0.1]);
        let mut state = State::new(initial, surface, true, false);
        let mut t = Instant::now();
        state.advance(initial, surface, true, Some(&meter), true, t);
        for _ in 0..6 {
            t += FRAME_INTERVAL;
            state.advance(initial, surface, true, Some(&meter), true, t);
        }
        assert!(
            state.pulse > 0.5 && state.pulse < 1.,
            "pulse should swell smoothly with bass: {}",
            state.pulse
        );

        let mut settled = false;
        for _ in 0..80 {
            t += FRAME_INTERVAL;
            if state
                .advance(initial, surface, false, Some(&meter), true, t)
                .is_none()
            {
                settled = true;
                break;
            }
        }
        assert!(settled, "bass pulse should settle completely on pause");
        assert_eq!(state.pulse, 0.);
    }
}

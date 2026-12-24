use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, mouse};

use super::style;
use crate::model::Platform;

pub(in crate::view) fn platform_icon(platform: Platform) -> Icon {
    match platform {
        Platform::Vk => Icon::PlatformVk,
        Platform::YouTube => Icon::PlatformYouTube,
        Platform::SoundCloud => Icon::PlatformSoundCloud,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Previous,
    Next,
    Stop,
    Shuffle,
    Repeat,
    RepeatOne,
    Volume,
    VolumeMuted,
    Lyrics,
    Queue,
    Back,
    Home,
    Search,
    Music,
    Playlists,
    Heart,
    HeartFilled,
    ThumbDown,
    ThumbDownFilled,
    Plus,
    Close,
    Settings,
    Panel(bool),
    Flask,
    Artist,
    ChevronRight,
    Palette,
    Monitor,
    Info,
    Check,
    Refresh,
    Sliders,
    PlatformFk,
    PlatformVk,
    PlatformYouTube,
    PlatformSoundCloud,
}

pub fn draw_sized<Message>(icon: Icon, color: Color, size: f32) -> canvas::Canvas<Glyph, Message> {
    canvas::Canvas::new(Glyph(icon, GlyphColor::Fixed(color)))
        .width(size)
        .height(size)
}

pub fn draw_themed<Message>(
    icon: Icon,
    color: fn(style::Palette) -> Color,
    size: f32,
) -> canvas::Canvas<Glyph, Message> {
    canvas::Canvas::new(Glyph(icon, GlyphColor::Themed(color)))
        .width(size)
        .height(size)
}

enum GlyphColor {
    Fixed(Color),
    Themed(fn(style::Palette) -> Color),
}

pub struct Glyph(Icon, GlyphColor);

impl<Message> canvas::Program<Message> for Glyph {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let color = match self.1 {
            GlyphColor::Fixed(color) => color,
            GlyphColor::Themed(select) => select(style::of(theme)),
        };
        vec![self.0.geometry(renderer, bounds.size(), color)]
    }
}

impl Icon {
    pub(super) fn geometry(self, renderer: &Renderer, size: Size, color: Color) -> Geometry {
        let mut frame = Frame::new(renderer, size);
        let scale = (size.width.min(size.height) / 24.).max(0.1);
        frame.scale(scale);
        self.paint(&mut frame, color, scale);
        frame.into_geometry()
    }

    pub(super) fn paint(self, frame: &mut Frame, color: Color, scale: f32) {
        let stroke = Stroke::default()
            .with_color(color)
            .with_width(1.7)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round);
        match self {
            Icon::Play => frame.fill(&shape(&[(8., 4.5), (20., 12.), (8., 19.5)]), color),
            Icon::Pause => {
                frame.fill_rectangle(Point::new(6., 5.), Size::new(4., 14.), color);
                frame.fill_rectangle(Point::new(14., 5.), Size::new(4., 14.), color);
            }
            Icon::Previous => {
                frame.fill(&shape(&[(19., 5.), (8., 12.), (19., 19.)]), color);
                frame.fill_rectangle(Point::new(5., 5.), Size::new(2., 14.), color);
            }
            Icon::Next => {
                frame.fill(&shape(&[(5., 5.), (16., 12.), (5., 19.)]), color);
                frame.fill_rectangle(Point::new(17., 5.), Size::new(2., 14.), color);
            }
            Icon::Stop => frame.fill_rectangle(Point::new(6., 6.), Size::new(12., 12.), color),
            Icon::Shuffle => {
                for points in [
                    &[(3., 6.), (7., 6.), (17., 18.), (21., 18.)][..],
                    &[(3., 18.), (7., 18.), (10., 14.5)],
                    &[(14., 9.5), (17., 6.), (21., 6.)],
                    &[(18., 3.), (21., 6.), (18., 9.)],
                    &[(18., 15.), (21., 18.), (18., 21.)],
                ] {
                    frame.stroke(&line(points), stroke);
                }
            }
            Icon::Repeat | Icon::RepeatOne => {
                paint_repeat(frame, color, if self == Icon::RepeatOne { 1. } else { 0. });
            }
            Icon::Volume => {
                frame.stroke(
                    &shape(&[
                        (4., 9.),
                        (7.5, 9.),
                        (12., 5.),
                        (12., 19.),
                        (7.5, 15.),
                        (4., 15.),
                    ]),
                    stroke,
                );
                let waves = Path::new(|path| {
                    path.move_to(Point::new(15., 9.));
                    path.quadratic_curve_to(Point::new(18., 12.), Point::new(15., 15.));
                    path.move_to(Point::new(18., 6.));
                    path.quadratic_curve_to(Point::new(24., 12.), Point::new(18., 18.));
                });
                frame.stroke(&waves, stroke);
            }
            Icon::VolumeMuted => {
                frame.stroke(&line(&[(9., 7.5), (12., 5.), (12., 10.)]), stroke);
                frame.stroke(
                    &line(&[
                        (12., 15.),
                        (12., 19.),
                        (7.5, 15.),
                        (4., 15.),
                        (4., 9.),
                        (6.5, 9.),
                    ]),
                    stroke,
                );
                frame.stroke(&line(&[(3., 3.), (21., 21.)]), stroke);
            }
            Icon::Lyrics => {
                frame.stroke(
                    &shape(&[
                        (4., 4.),
                        (20., 4.),
                        (20., 16.),
                        (10., 16.),
                        (6., 20.),
                        (6., 16.),
                        (4., 16.),
                    ]),
                    stroke,
                );
                frame.stroke(&line(&[(8., 8.), (16., 8.)]), stroke);
                frame.stroke(&line(&[(8., 12.), (14., 12.)]), stroke);
            }
            Icon::Queue => {
                for y in [6., 12., 18.] {
                    frame.stroke(&line(&[(9., y), (20., y)]), stroke);
                    frame.fill(&Path::circle(Point::new(4.5, y), 1.15), color);
                }
            }
            Icon::Back => {
                frame.stroke(&line(&[(11., 6.), (5., 12.), (11., 18.)]), stroke);
                frame.stroke(&line(&[(5., 12.), (20., 12.)]), stroke);
            }
            Icon::Home => {
                frame.stroke(&line(&[(3.5, 10.5), (12., 3.5), (20.5, 10.5)]), stroke);
                frame.stroke(
                    &line(&[(5.5, 9.5), (5.5, 20.), (18.5, 20.), (18.5, 9.5)]),
                    stroke,
                );
                frame.stroke(
                    &line(&[(9.5, 20.), (9.5, 14.), (14.5, 14.), (14.5, 20.)]),
                    stroke,
                );
            }
            Icon::Search => {
                frame.stroke(&Path::circle(Point::new(10.5, 10.5), 6.2), stroke);
                frame.stroke(&line(&[(15.2, 15.2), (20., 20.)]), stroke);
            }
            Icon::Music => {
                frame.stroke(
                    &line(&[(9., 17.5), (9., 5.5), (19., 4.), (19., 15.5)]),
                    stroke,
                );
                frame.stroke(&Path::circle(Point::new(6.8, 17.8), 2.3), stroke);
                frame.stroke(&Path::circle(Point::new(16.8, 15.8), 2.3), stroke);
            }
            Icon::Playlists => {
                frame.stroke(
                    &Path::rounded_rectangle(Point::new(4., 7.), Size::new(16., 13.), 2.5.into()),
                    stroke,
                );
                frame.stroke(&line(&[(6.5, 4.), (17.5, 4.)]), stroke);
                frame.stroke(&line(&[(9., 11.5), (15., 11.5)]), stroke);
                frame.stroke(&line(&[(9., 15.5), (13.5, 15.5)]), stroke);
            }
            Icon::Heart | Icon::HeartFilled => {
                let heart = Path::new(|path| {
                    path.move_to(Point::new(12., 19.8));
                    path.bezier_curve_to(
                        Point::new(5., 15.),
                        Point::new(3.2, 10.5),
                        Point::new(5.2, 7.2),
                    );
                    path.quadratic_curve_to(Point::new(8.2, 4.2), Point::new(12., 7.8));
                    path.quadratic_curve_to(Point::new(15.8, 4.2), Point::new(18.8, 7.2));
                    path.bezier_curve_to(
                        Point::new(20.8, 10.5),
                        Point::new(19., 15.),
                        Point::new(12., 19.8),
                    );
                    path.close();
                });
                if matches!(self, Icon::HeartFilled) {
                    frame.fill(&heart, color);
                } else {
                    frame.stroke(&heart, stroke);
                }
            }
            Icon::ThumbDown | Icon::ThumbDownFilled => {
                let thumb = Path::new(|path| {
                    path.move_to(Point::new(15.5, 5.0));
                    path.line_to(Point::new(7.2, 5.0));
                    path.quadratic_curve_to(Point::new(5.5, 5.0), Point::new(5.0, 6.8));
                    path.line_to(Point::new(3.8, 11.8));
                    path.quadratic_curve_to(Point::new(3.5, 13.5), Point::new(5.4, 13.5));
                    path.line_to(Point::new(10.2, 13.5));
                    path.line_to(Point::new(9.2, 18.2));
                    path.quadratic_curve_to(Point::new(9.0, 19.6), Point::new(10.4, 20.0));
                    path.quadratic_curve_to(Point::new(11.6, 20.0), Point::new(12.2, 18.8));
                    path.line_to(Point::new(15.5, 13.2));
                    path.close();
                });
                let cuff = Path::rounded_rectangle(
                    Point::new(17.0, 4.8),
                    Size::new(3.4, 9.0),
                    1.2.into(),
                );
                if matches!(self, Icon::ThumbDownFilled) {
                    frame.fill(&thumb, color);
                    frame.fill(&cuff, color);
                } else {
                    frame.stroke(&thumb, stroke);
                    frame.stroke(&cuff, stroke);
                }
            }
            Icon::Plus => {
                frame.stroke(&line(&[(12., 5.5), (12., 18.5)]), stroke);
                frame.stroke(&line(&[(5.5, 12.), (18.5, 12.)]), stroke);
            }
            Icon::Close => {
                frame.stroke(&line(&[(6.5, 6.5), (17.5, 17.5)]), stroke);
                frame.stroke(&line(&[(17.5, 6.5), (6.5, 17.5)]), stroke);
            }
            Icon::Flask => {
                frame.stroke(&line(&[(9.0, 4.5), (15.0, 4.5)]), stroke);
                let flask = Path::new(|path| {
                    path.move_to(Point::new(10.0, 4.5));
                    path.line_to(Point::new(10.0, 9.5));
                    path.line_to(Point::new(5.2, 17.5));
                    path.quadratic_curve_to(Point::new(4.4, 19.2), Point::new(6.4, 19.2));
                    path.line_to(Point::new(17.6, 19.2));
                    path.quadratic_curve_to(Point::new(19.6, 19.2), Point::new(18.8, 17.5));
                    path.line_to(Point::new(14.0, 9.5));
                    path.line_to(Point::new(14.0, 4.5));
                });
                frame.stroke(&flask, stroke);
                frame.stroke(&line(&[(7.3, 14.5), (16.7, 14.5)]), stroke);
            }
            Icon::Settings => draw_gear(frame, stroke),
            Icon::Panel(expand) => {
                frame.stroke(
                    &Path::rounded_rectangle(Point::new(2., 4.), Size::new(20., 16.), 3.into()),
                    stroke,
                );
                frame.stroke(&line(&[(9., 4.), (9., 20.)]), stroke);
                let d = if expand { 1. } else { -1. };
                frame.stroke(
                    &line(&[(15. - d, 9.), (15. + 2. * d, 12.), (15. - d, 15.)]),
                    stroke,
                );
            }
            Icon::Artist => {
                frame.stroke(&Path::circle(Point::new(12., 8.5), 3.6), stroke);
                let shoulders = Path::new(|path| {
                    path.move_to(Point::new(5.2, 19.5));
                    path.quadratic_curve_to(Point::new(12., 13.5), Point::new(18.8, 19.5));
                });
                frame.stroke(&shoulders, stroke);
            }
            Icon::ChevronRight => {
                frame.stroke(&line(&[(9., 6.), (15., 12.), (9., 18.)]), stroke);
            }
            Icon::Palette => {
                frame.stroke(&Path::circle(Point::new(12., 12.), 8.2), stroke);
                for (x, y) in [(8.8, 9.4), (12., 7.8), (15.4, 9.6), (15.2, 14.2)] {
                    frame.fill(&Path::circle(Point::new(x, y), 1.25), color);
                }
            }
            Icon::Monitor => {
                frame.stroke(
                    &Path::rounded_rectangle(Point::new(3.8, 5.), Size::new(16.4, 11.2), 2.0.into()),
                    stroke,
                );
                frame.stroke(&line(&[(12., 16.2), (12., 19.5)]), stroke);
                frame.stroke(&line(&[(8.2, 19.5), (15.8, 19.5)]), stroke);
            }
            Icon::Info => {
                frame.stroke(&Path::circle(Point::new(12., 12.), 8.2), stroke);
                frame.fill(&Path::circle(Point::new(12., 8.3), 1.15), color);
                frame.stroke(&line(&[(12., 11.2), (12., 16.4)]), stroke);
            }
            Icon::Check => {
                frame.stroke(&line(&[(5.5, 12.5), (10., 17.), (18.5, 7.5)]), stroke);
            }
            Icon::Refresh => {
                let arc = Path::new(|path| {
                    path.move_to(Point::new(18.5, 9.5));
                    path.quadratic_curve_to(Point::new(16.5, 4.5), Point::new(11., 5.));
                    path.quadratic_curve_to(Point::new(5., 5.6), Point::new(5., 12.));
                    path.quadratic_curve_to(Point::new(5., 18.4), Point::new(11.5, 19.));
                    path.quadratic_curve_to(Point::new(16.2, 19.3), Point::new(18.3, 15.5));
                });
                frame.stroke(&arc, stroke);
                frame.stroke(&line(&[(15.5, 9.5), (18.8, 9.8), (18.8, 6.4)]), stroke);
            }
            Icon::Sliders => {
                frame.stroke(&line(&[(4., 7.), (9., 7.)]), stroke);
                frame.stroke(&line(&[(13., 7.), (20., 7.)]), stroke);
                frame.stroke(&Path::circle(Point::new(11., 7.), 2.0), stroke);
                frame.stroke(&line(&[(4., 12.), (14., 12.)]), stroke);
                frame.stroke(&line(&[(18., 12.), (20., 12.)]), stroke);
                frame.stroke(&Path::circle(Point::new(16., 12.), 2.0), stroke);
                frame.stroke(&line(&[(4., 17.), (7., 17.)]), stroke);
                frame.stroke(&line(&[(11., 17.), (20., 17.)]), stroke);
                frame.stroke(&Path::circle(Point::new(9., 17.), 2.0), stroke);
            }
            Icon::PlatformFk => {
                let bold = Stroke::default()
                    .with_color(color)
                    .with_width(2.05)
                    .with_line_cap(LineCap::Round)
                    .with_line_join(LineJoin::Round);
                // Stylized `f` + `k` enclosing a play triangle from assets/fkmusic-logo.png
                let f_stem = Path::new(|path| {
                    path.move_to(Point::new(10.6, 5.4));
                    path.quadratic_curve_to(Point::new(7.0, 5.4), Point::new(7.0, 9.0));
                    path.line_to(Point::new(7.0, 18.6));
                });
                frame.stroke(&f_stem, bold);
                frame.stroke(&line(&[(4.4, 11.8), (10.0, 11.8)]), bold);

                let k_stem = Path::new(|path| {
                    path.move_to(Point::new(12.8, 5.6));
                    path.line_to(Point::new(12.8, 18.4));
                });
                let k_play = Path::new(|path| {
                    path.move_to(Point::new(12.8, 7.6));
                    path.line_to(Point::new(19.3, 12.0));
                    path.line_to(Point::new(12.8, 16.4));
                });
                frame.stroke(&k_stem, bold);
                frame.stroke(&k_play, bold);
                frame.stroke(&line(&[(16.5, 9.9), (19.5, 6.2)]), bold);
                frame.stroke(&line(&[(16.2, 14.1), (19.5, 18.4)]), bold);
            }
            Icon::PlatformVk => {
                let bold = Stroke::default()
                    .with_color(color)
                    .with_width(2.15 * scale.max(1.))
                    .with_line_cap(LineCap::Round)
                    .with_line_join(LineJoin::Round);
                // Stylized VK monogram
                let v = Path::new(|path| {
                    path.move_to(Point::new(3.2, 7.0));
                    path.quadratic_curve_to(Point::new(5.5, 16.5), Point::new(10.6, 17.2));
                    path.line_to(Point::new(11.6, 17.2));
                    path.line_to(Point::new(11.6, 7.0));
                });
                frame.stroke(&v, bold);
                let k_top = Path::new(|path| {
                    path.move_to(Point::new(19.8, 7.0));
                    path.quadratic_curve_to(Point::new(17.5, 11.4), Point::new(13.2, 12.2));
                });
                let k_bot = Path::new(|path| {
                    path.move_to(Point::new(13.2, 12.2));
                    path.quadratic_curve_to(Point::new(17.8, 12.8), Point::new(20.4, 17.2));
                });
                frame.stroke(&k_top, bold);
                frame.stroke(&k_bot, bold);
            }
            Icon::PlatformYouTube => {
                frame.stroke(
                    &Path::circle(Point::new(12., 12.), 8.8),
                    stroke.with_width(1.7 * scale.max(1.)),
                );
                let thin = Stroke::default()
                    .with_color(Color {
                        a: color.a * 0.55,
                        ..color
                    })
                    .with_width(1.1);
                frame.stroke(&Path::circle(Point::new(12., 12.), 5.9), thin);
                frame.fill(&shape(&[(10.2, 8.7), (15.8, 12.), (10.2, 15.3)]), color);
            }
            Icon::PlatformSoundCloud => {
                let bar = Stroke::default()
                    .with_color(color)
                    .with_width(1.75 * scale.max(1.))
                    .with_line_cap(LineCap::Round);
                frame.stroke(&line(&[(3.0, 13.4), (3.0, 16.8)]), bar);
                frame.stroke(&line(&[(5.8, 10.8), (5.8, 16.8)]), bar);
                frame.stroke(&line(&[(8.6, 8.8), (8.6, 16.8)]), bar);
                let cloud = Path::new(|path| {
                    path.move_to(Point::new(11.4, 17.2));
                    path.line_to(Point::new(19.0, 17.2));
                    path.bezier_curve_to(
                        Point::new(21.6, 17.2),
                        Point::new(22.0, 13.4),
                        Point::new(19.2, 12.4),
                    );
                    path.bezier_curve_to(
                        Point::new(19.3, 8.3),
                        Point::new(14.3, 6.2),
                        Point::new(11.4, 9.2),
                    );
                    path.close();
                });
                frame.fill(&cloud, color);
            }
        }
    }
}

pub(super) fn paint_repeat(frame: &mut Frame, color: Color, one: f32) {
    let stroke = Stroke::default()
        .with_color(color)
        .with_width(1.7)
        .with_line_cap(LineCap::Round)
        .with_line_join(LineJoin::Round);
    for points in [
        &[(4., 11.), (4., 7.), (6., 5.), (20., 5.)][..],
        &[(17., 2.), (20., 5.), (17., 8.)],
        &[(20., 13.), (20., 17.), (18., 19.), (4., 19.)],
        &[(7., 16.), (4., 19.), (7., 22.)],
    ] {
        frame.stroke(&line(points), stroke);
    }
    if one > 0. {
        frame.stroke(
            &line(&[(10.5, 11.), (12., 9.5), (12., 14.5)]),
            stroke.with_color(color.scale_alpha(one)),
        );
    }
}

fn line(points: &[(f32, f32)]) -> Path {
    path(points, false)
}

pub(super) fn shape(points: &[(f32, f32)]) -> Path {
    path(points, true)
}

fn path(points: &[(f32, f32)], closed: bool) -> Path {
    Path::new(|path| {
        let (x, y) = points[0];
        path.move_to(Point::new(x, y));
        for &(x, y) in &points[1..] {
            path.line_to(Point::new(x, y));
        }
        if closed {
            path.close();
        }
    })
}

fn draw_gear(frame: &mut Frame, stroke: Stroke<'_>) {
    let mut teeth = [(0., 0.); 32];
    for (index, point) in teeth.iter_mut().enumerate() {
        let (offset, radius) = [(-0.31, 7.4), (-0.16, 10.), (0.16, 10.), (0.31, 7.4)][index % 4];
        let angle = (index / 4) as f32 * std::f32::consts::FRAC_PI_4 + offset;
        *point = (12. + radius * angle.cos(), 12. + radius * angle.sin());
    }
    frame.stroke(&shape(&teeth), stroke);
    frame.stroke(&Path::circle(Point::new(12., 12.), 3.2), stroke);
}

pub fn gear<Message: 'static>(
    color: Color,
    animated: bool,
    width: f32,
) -> iced::Element<'static, Message> {
    if !animated {
        return draw_sized(Icon::Settings, color, 20.).into();
    }
    canvas::Canvas::new(Gear { color, width })
        .width(20)
        .height(20)
        .into()
}

struct Gear {
    color: Color,
    width: f32,
}

#[derive(Default)]
struct GearState {
    progress: f32,
    last: Option<std::time::Instant>,
}

impl<Message> canvas::Program<Message> for Gear {
    type State = GearState;

    fn update(
        &self,
        state: &mut GearState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let button = Rectangle {
            x: bounds.x - 14.,
            y: bounds.y - 11.,
            width: self.width,
            height: 42.,
        };
        let target = if cursor.is_over(button) { 1. } else { 0. };
        let dt = state
            .last
            .map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());
        state.progress += (target - state.progress).clamp(-dt * 5., dt * 5.);
        state.last = (state.progress != target).then_some(*now);
        state.last.map(|_| canvas::Action::request_redraw())
    }

    fn draw(
        &self,
        state: &GearState,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        frame.translate(iced::Vector::new(10., 10.));
        let t = state.progress;
        frame.rotate(0.55 * t * t * (3. - 2. * t));
        frame.scale(20_f32 / 24.);
        frame.translate(iced::Vector::new(-12., -12.));
        draw_gear(
            &mut frame,
            Stroke::default()
                .with_color(self.color)
                .with_width(1.7)
                .with_line_join(LineJoin::Round),
        );
        vec![frame.into_geometry()]
    }
}

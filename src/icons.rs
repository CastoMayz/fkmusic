use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, mouse};

#[derive(Clone, Copy)]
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
    Library,
    Heart,
    HeartFilled,
    Plus,
    Close,
    Settings,
    Artist,
    ChevronRight,
}

pub fn draw_sized<Message>(icon: Icon, color: Color, size: f32) -> canvas::Canvas<Glyph, Message> {
    canvas::Canvas::new(Glyph(icon, color))
        .width(size)
        .height(size)
}

pub struct Glyph(Icon, Color);

impl<Message> canvas::Program<Message> for Glyph {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let scale = (bounds.width.min(bounds.height) / 24.).max(0.1);
        frame.scale(scale);
        let color = self.1;
        let stroke = Stroke::default()
            .with_color(color)
            .with_width(1.7)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round);
        match self.0 {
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
                for points in [
                    &[(4., 11.), (4., 7.), (6., 5.), (20., 5.)][..],
                    &[(17., 2.), (20., 5.), (17., 8.)],
                    &[(20., 13.), (20., 17.), (18., 19.), (4., 19.)],
                    &[(7., 16.), (4., 19.), (7., 22.)],
                ] {
                    frame.stroke(&line(points), stroke);
                }
                if matches!(self.0, Icon::RepeatOne) {
                    frame.stroke(&line(&[(10.5, 11.), (12., 9.5), (12., 14.5)]), stroke);
                }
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
            Icon::Library => {
                frame.stroke(
                    &shape(&[
                        (3.5, 6.5),
                        (9.5, 6.5),
                        (11.5, 8.5),
                        (20.5, 8.5),
                        (20.5, 18.5),
                        (3.5, 18.5),
                    ]),
                    stroke,
                );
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
                if matches!(self.0, Icon::HeartFilled) {
                    frame.fill(&heart, color);
                } else {
                    frame.stroke(&heart, stroke);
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
            Icon::Settings => {
                frame.stroke(&Path::circle(Point::new(12., 12.), 3.3), stroke);
                for step in 0..8 {
                    let angle = step as f32 * std::f32::consts::FRAC_PI_4;
                    let (sin, cos) = angle.sin_cos();
                    let p1 = Point::new(12. + cos * 5.8, 12. + sin * 5.8);
                    let p2 = Point::new(12. + cos * 8.4, 12. + sin * 8.4);
                    frame.stroke(&line(&[(p1.x, p1.y), (p2.x, p2.y)]), stroke);
                }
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
        }
        vec![frame.into_geometry()]
    }
}

fn line(points: &[(f32, f32)]) -> Path {
    path(points, false)
}

fn shape(points: &[(f32, f32)]) -> Path {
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

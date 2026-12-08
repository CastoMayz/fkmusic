use iced::widget::{button, container, scrollable, slider, text_input};
use iced::{Border, Color, Font, Theme};

pub const SANS: Font = Font::with_name("DejaVu Sans");
pub const MONO: Font = Font::MONOSPACE;

pub const BG: Color = Color::from_rgb(0.043, 0.040, 0.050);
pub const SIDEBAR: Color = Color::from_rgb(0.062, 0.057, 0.070);
pub const PANEL: Color = Color::from_rgb(0.082, 0.076, 0.094);
pub const PANEL_ELEVATED: Color = Color::from_rgb(0.106, 0.098, 0.120);
pub const SURFACE_HOVER: Color = Color::from_rgb(0.130, 0.120, 0.148);
pub const BORDER_SUBTLE: Color = Color::from_rgba(1., 1., 1., 0.075);
pub const BORDER_STRONG: Color = Color::from_rgba(1., 1., 1., 0.15);
pub const PAPER: Color = Color::from_rgb(0.965, 0.945, 0.960);
pub const MUTED: Color = Color::from_rgb(0.66, 0.62, 0.68);
pub const DIM: Color = Color::from_rgb(0.45, 0.42, 0.47);
pub const ACCENT: Color = Color::from_rgb(0.94, 0.22, 0.35);
pub const ACCENT_BRIGHT: Color = Color::from_rgb(1.0, 0.32, 0.44);
pub const PRIMARY: Color = Color::from_rgb(0.76, 0.10, 0.24);
pub const ACCENT_TINT: Color = Color::from_rgba(0.94, 0.22, 0.35, 0.13);
pub const ACCENT_RING: Color = Color::from_rgba(0.94, 0.22, 0.35, 0.32);
pub const CONNECTED: Color = Color::from_rgb(0.46, 0.85, 0.62);
pub const ERROR: Color = Color::from_rgb(1., 0.54, 0.45);
pub const WARNING: Color = Color::from_rgb(0.99, 0.75, 0.40);

pub fn panel(_: &Theme) -> container::Style {
    container::Style::default()
        .background(PANEL)
        .border(Border {
            color: BORDER_SUBTLE,
            width: 1.,
            radius: 12.0.into(),
        })
}

pub fn sidebar_surface(_: &Theme) -> container::Style {
    container::Style::default()
        .background(SIDEBAR)
        .border(Border {
            color: BORDER_SUBTLE,
            width: 1.,
            radius: 0.0.into(),
        })
}

pub fn bottom_bar(_: &Theme) -> container::Style {
    container::Style::default()
        .background(SIDEBAR)
        .border(Border {
            color: BORDER_SUBTLE,
            width: 1.,
            radius: 0.0.into(),
        })
}

pub fn tooltip_box(_: &Theme) -> container::Style {
    container::Style::default()
        .background(PANEL_ELEVATED)
        .border(Border {
            color: BORDER_STRONG,
            width: 1.,
            radius: 8.0.into(),
        })
}

pub fn pill_badge(tint: Color, border_color: Color) -> container::Style {
    container::Style::default().background(tint).border(Border {
        color: border_color,
        width: 1.,
        radius: 999.0.into(),
    })
}

pub fn track_row_style(active: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        if active {
            container::Style::default()
                .background(ACCENT_TINT)
                .border(Border {
                    color: ACCENT_RING,
                    width: 1.,
                    radius: 10.0.into(),
                })
        } else {
            container::Style::default()
                .background(Color::from_rgba(1., 1., 1., 0.02))
                .border(Border {
                    color: Color::TRANSPARENT,
                    width: 0.,
                    radius: 10.0.into(),
                })
        }
    }
}

pub fn card_button(theme: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let background = match status {
        button::Status::Pressed => Color::from_rgb(0.11, 0.10, 0.13),
        button::Status::Hovered => SURFACE_HOVER,
        _ => PANEL,
    };
    let mut style = button::text(theme, status).with_background(background);
    style.text_color = PAPER;
    style.border = Border {
        color: if hovered {
            BORDER_STRONG
        } else {
            BORDER_SUBTLE
        },
        width: 1.,
        radius: 14.0.into(),
    };
    style
}

pub fn nav_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let background = if active {
            ACCENT_TINT
        } else {
            match status {
                button::Status::Hovered => SURFACE_HOVER,
                button::Status::Pressed => PANEL_ELEVATED,
                _ => Color::TRANSPARENT,
            }
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = if active { PAPER } else { MUTED };
        if matches!(status, button::Status::Hovered) && !active {
            style.text_color = PAPER;
        }
        style.border = Border {
            color: if active {
                ACCENT_RING
            } else {
                Color::TRANSPARENT
            },
            width: if active { 1. } else { 0. },
            radius: 10.0.into(),
        };
        style
    }
}

pub fn primary_pill(theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => Color::from_rgb(0.88, 0.15, 0.30),
        button::Status::Pressed => Color::from_rgb(0.64, 0.08, 0.19),
        button::Status::Disabled => PANEL_ELEVATED,
        _ => PRIMARY,
    };
    let mut style = button::primary(theme, status).with_background(background);
    style.text_color = if status == button::Status::Disabled {
        DIM
    } else {
        PAPER
    };
    style.border = Border::default().rounded(999);
    style
}

pub fn secondary_pill(theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => SURFACE_HOVER,
        button::Status::Pressed => PANEL,
        button::Status::Disabled => PANEL,
        _ => PANEL_ELEVATED,
    };
    let mut style = button::text(theme, status).with_background(background);
    style.text_color = if status == button::Status::Disabled {
        DIM
    } else {
        PAPER
    };
    style.border = Border {
        color: if status == button::Status::Hovered {
            BORDER_STRONG
        } else {
            BORDER_SUBTLE
        },
        width: 1.,
        radius: 999.0.into(),
    };
    style
}

pub fn ghost_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let background = if active {
            ACCENT_TINT
        } else {
            match status {
                button::Status::Hovered => SURFACE_HOVER,
                button::Status::Pressed => PANEL_ELEVATED,
                _ => Color::TRANSPARENT,
            }
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = if status == button::Status::Disabled {
            DIM
        } else if active {
            ACCENT_BRIGHT
        } else {
            PAPER
        };
        style.border = Border {
            color: if active {
                ACCENT_RING
            } else {
                Color::TRANSPARENT
            },
            width: if active { 1. } else { 0. },
            radius: 10.0.into(),
        };
        style
    }
}

pub fn input_style(_: &Theme, status: text_input::Status) -> text_input::Style {
    let (border_color, bg) = match status {
        text_input::Status::Focused { .. } => (ACCENT, Color::from_rgb(0.068, 0.062, 0.080)),
        text_input::Status::Hovered => (BORDER_STRONG, Color::from_rgb(0.068, 0.062, 0.078)),
        text_input::Status::Disabled => (BORDER_SUBTLE, BG),
        text_input::Status::Active => (BORDER_SUBTLE, Color::from_rgb(0.060, 0.056, 0.070)),
    };
    text_input::Style {
        background: bg.into(),
        border: Border {
            color: border_color,
            width: 1.,
            radius: 10.0.into(),
        },
        icon: MUTED,
        placeholder: DIM,
        value: PAPER,
        selection: ACCENT_TINT,
    }
}

pub fn scroll_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut base = scrollable::default(theme, status);
    let thumb_color = match status {
        scrollable::Status::Dragged { .. } => ACCENT,
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered: true,
            ..
        } => MUTED,
        _ => Color::from_rgba(1., 1., 1., 0.16),
    };
    let rail = scrollable::Rail {
        background: Some(Color::TRANSPARENT.into()),
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: thumb_color.into(),
            border: Border::default().rounded(4),
        },
    };
    base.vertical_rail = rail;
    base.horizontal_rail = rail;
    base.gap = None;
    base
}

pub fn volume_slider_style(theme: &Theme, status: slider::Status) -> slider::Style {
    let hovered = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
    let style =
        slider::default(theme, status).with_circular_handle(if hovered { 6.5 } else { 4.5 });
    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                if hovered { ACCENT_BRIGHT } else { ACCENT }.into(),
                BORDER_STRONG.into(),
            ),
            width: if hovered { 5. } else { 3.5 },
            border: Border::default().rounded(3),
        },
        handle: slider::Handle {
            background: PAPER.into(),
            border_width: if hovered { 1.5 } else { 0. },
            border_color: ACCENT,
            ..style.handle
        },
    }
}

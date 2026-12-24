use iced::theme::Base as _;
use iced::widget::{button, container, scrollable, slider, text, text_input};
use iced::{Border, Color, Font, Theme, font::Weight};

use crate::{
    app::App,
    model::{AccentColor, BrowseSource, Platform, ThemeBase, WaveSource},
};

pub const FONT_FILES: [&[u8]; 3] = [
    include_bytes!("../../assets/fonts/manrope/Manrope-Regular.ttf"),
    include_bytes!("../../assets/fonts/manrope/Manrope-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/manrope/Manrope-ExtraBold.ttf"),
];
pub const SANS: Font = Font::with_name("Manrope");
pub const STRONG: Font = Font {
    weight: Weight::Semibold,
    ..SANS
};
pub const DISPLAY: Font = Font {
    weight: Weight::ExtraBold,
    ..SANS
};
pub const MONO: Font = Font::MONOSPACE;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub shell: Color,
    pub bg: Color,
    pub sidebar: Color,
    pub dock: Color,
    pub glass: Color,
    pub panel: Color,
    pub panel_elevated: Color,
    pub surface_hover: Color,
    pub surface_pressed: Color,
    pub surface_subtle: Color,
    pub input_bg: Color,
    pub input_hover_bg: Color,
    pub input_focus_bg: Color,
    pub border_subtle: Color,
    pub border_strong: Color,
    pub paper: Color,
    pub muted: Color,
    pub dim: Color,
    pub accent: Color,
    pub accent_bright: Color,
    pub primary: Color,
    pub primary_hover: Color,
    pub primary_pressed: Color,
    pub on_accent: Color,
    pub accent_tint: Color,
    pub accent_ring: Color,
    pub scrollbar: Color,
    pub connected: Color,
    pub error: Color,
    pub warning: Color,
    pub is_light: bool,
}

#[derive(Clone, Copy)]
struct AccentTokens {
    accent: Color,
    accent_bright: Color,
    primary: Color,
    primary_hover: Color,
    primary_pressed: Color,
    on_accent: Color,
}

pub fn accent_swatch(accent: AccentColor) -> Color {
    match accent {
        AccentColor::Crimson => Color::from_rgb(0.94, 0.22, 0.35),
        AccentColor::Violet => Color::from_rgb(0.62, 0.42, 0.98),
        AccentColor::Blue => Color::from_rgb(0.24, 0.56, 0.98),
        AccentColor::Emerald => Color::from_rgb(0.16, 0.78, 0.52),
        AccentColor::Amber => Color::from_rgb(0.96, 0.64, 0.16),
        AccentColor::Coral => Color::from_rgb(0.95, 0.34, 0.62),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SourceTone {
    pub accent: Color,
    pub bright: Color,
    pub tint: Color,
    pub ring: Color,
}

fn make_tone(accent: Color, bright: Color, light: bool) -> SourceTone {
    SourceTone {
        accent,
        bright,
        tint: Color {
            a: if light { 0.13 } else { 0.16 },
            ..accent
        },
        ring: Color {
            a: if light { 0.36 } else { 0.38 },
            ..accent
        },
    }
}

pub fn platform_tone(platform: Platform, light: bool) -> SourceTone {
    match (platform, light) {
        (Platform::Vk, false) => make_tone(
            Color::from_rgb(0.15, 0.53, 1.0),
            Color::from_rgb(0.36, 0.68, 1.0),
            false,
        ),
        (Platform::Vk, true) => make_tone(
            Color::from_rgb(0.0, 0.47, 1.0),
            Color::from_rgb(0.0, 0.40, 0.90),
            true,
        ),
        (Platform::YouTube, false) => make_tone(
            Color::from_rgb(1.0, 0.20, 0.27),
            Color::from_rgb(1.0, 0.36, 0.42),
            false,
        ),
        (Platform::YouTube, true) => make_tone(
            Color::from_rgb(0.88, 0.08, 0.16),
            Color::from_rgb(0.78, 0.05, 0.13),
            true,
        ),
        (Platform::SoundCloud, false) => make_tone(
            Color::from_rgb(1.0, 0.41, 0.10),
            Color::from_rgb(1.0, 0.54, 0.24),
            false,
        ),
        (Platform::SoundCloud, true) => make_tone(
            Color::from_rgb(0.92, 0.33, 0.03),
            Color::from_rgb(0.80, 0.27, 0.02),
            true,
        ),
    }
}

pub fn source_tone(source: BrowseSource, c: Palette) -> SourceTone {
    match source {
        BrowseSource::Fk => make_tone(c.accent, c.accent_bright, c.is_light),
        BrowseSource::Vk => platform_tone(Platform::Vk, c.is_light),
        BrowseSource::YouTube => platform_tone(Platform::YouTube, c.is_light),
        BrowseSource::SoundCloud => platform_tone(Platform::SoundCloud, c.is_light),
    }
}

pub fn wave_tone(source: WaveSource, c: Palette) -> SourceTone {
    match source {
        WaveSource::Fk => make_tone(c.accent, c.accent_bright, c.is_light),
        WaveSource::Vk => platform_tone(Platform::Vk, c.is_light),
        WaveSource::YouTube => platform_tone(Platform::YouTube, c.is_light),
        WaveSource::SoundCloud => platform_tone(Platform::SoundCloud, c.is_light),
    }
}

fn accent_tokens(accent: AccentColor, light: bool) -> AccentTokens {
    if light {
        match accent {
            AccentColor::Crimson => AccentTokens {
                accent: Color::from_rgb(0.82, 0.14, 0.28),
                accent_bright: Color::from_rgb(0.76, 0.10, 0.24),
                primary: Color::from_rgb(0.80, 0.13, 0.27),
                primary_hover: Color::from_rgb(0.88, 0.18, 0.32),
                primary_pressed: Color::from_rgb(0.68, 0.09, 0.21),
                on_accent: Color::WHITE,
            },
            AccentColor::Violet => AccentTokens {
                accent: Color::from_rgb(0.47, 0.27, 0.86),
                accent_bright: Color::from_rgb(0.41, 0.21, 0.80),
                primary: Color::from_rgb(0.47, 0.27, 0.86),
                primary_hover: Color::from_rgb(0.55, 0.34, 0.92),
                primary_pressed: Color::from_rgb(0.39, 0.20, 0.76),
                on_accent: Color::WHITE,
            },
            AccentColor::Blue => AccentTokens {
                accent: Color::from_rgb(0.13, 0.44, 0.88),
                accent_bright: Color::from_rgb(0.09, 0.38, 0.80),
                primary: Color::from_rgb(0.13, 0.44, 0.88),
                primary_hover: Color::from_rgb(0.20, 0.50, 0.94),
                primary_pressed: Color::from_rgb(0.09, 0.36, 0.76),
                on_accent: Color::WHITE,
            },
            AccentColor::Emerald => AccentTokens {
                accent: Color::from_rgb(0.07, 0.58, 0.38),
                accent_bright: Color::from_rgb(0.05, 0.50, 0.32),
                primary: Color::from_rgb(0.07, 0.58, 0.38),
                primary_hover: Color::from_rgb(0.11, 0.65, 0.44),
                primary_pressed: Color::from_rgb(0.05, 0.48, 0.31),
                on_accent: Color::WHITE,
            },
            AccentColor::Amber => AccentTokens {
                accent: Color::from_rgb(0.80, 0.46, 0.04),
                accent_bright: Color::from_rgb(0.70, 0.39, 0.02),
                primary: Color::from_rgb(0.82, 0.48, 0.05),
                primary_hover: Color::from_rgb(0.88, 0.55, 0.09),
                primary_pressed: Color::from_rgb(0.69, 0.39, 0.03),
                on_accent: Color::WHITE,
            },
            AccentColor::Coral => AccentTokens {
                accent: Color::from_rgb(0.82, 0.20, 0.49),
                accent_bright: Color::from_rgb(0.74, 0.15, 0.42),
                primary: Color::from_rgb(0.82, 0.20, 0.49),
                primary_hover: Color::from_rgb(0.88, 0.26, 0.55),
                primary_pressed: Color::from_rgb(0.70, 0.14, 0.40),
                on_accent: Color::WHITE,
            },
        }
    } else {
        match accent {
            AccentColor::Crimson => AccentTokens {
                accent: Color::from_rgb(0.94, 0.22, 0.35),
                accent_bright: Color::from_rgb(1.0, 0.32, 0.44),
                primary: Color::from_rgb(0.76, 0.10, 0.24),
                primary_hover: Color::from_rgb(0.88, 0.15, 0.30),
                primary_pressed: Color::from_rgb(0.64, 0.08, 0.19),
                on_accent: Color::from_rgb(0.965, 0.945, 0.960),
            },
            AccentColor::Violet => AccentTokens {
                accent: Color::from_rgb(0.66, 0.46, 1.0),
                accent_bright: Color::from_rgb(0.76, 0.58, 1.0),
                primary: Color::from_rgb(0.49, 0.29, 0.88),
                primary_hover: Color::from_rgb(0.58, 0.37, 0.96),
                primary_pressed: Color::from_rgb(0.41, 0.23, 0.76),
                on_accent: Color::from_rgb(0.98, 0.97, 1.0),
            },
            AccentColor::Blue => AccentTokens {
                accent: Color::from_rgb(0.28, 0.60, 1.0),
                accent_bright: Color::from_rgb(0.44, 0.71, 1.0),
                primary: Color::from_rgb(0.16, 0.46, 0.88),
                primary_hover: Color::from_rgb(0.23, 0.54, 0.96),
                primary_pressed: Color::from_rgb(0.12, 0.38, 0.76),
                on_accent: Color::from_rgb(0.97, 0.98, 1.0),
            },
            AccentColor::Emerald => AccentTokens {
                accent: Color::from_rgb(0.18, 0.82, 0.56),
                accent_bright: Color::from_rgb(0.32, 0.90, 0.66),
                primary: Color::from_rgb(0.10, 0.62, 0.42),
                primary_hover: Color::from_rgb(0.14, 0.72, 0.49),
                primary_pressed: Color::from_rgb(0.08, 0.52, 0.35),
                on_accent: Color::from_rgb(0.96, 0.99, 0.98),
            },
            AccentColor::Amber => AccentTokens {
                accent: Color::from_rgb(0.98, 0.68, 0.20),
                accent_bright: Color::from_rgb(1.0, 0.77, 0.34),
                primary: Color::from_rgb(0.80, 0.48, 0.08),
                primary_hover: Color::from_rgb(0.90, 0.56, 0.12),
                primary_pressed: Color::from_rgb(0.68, 0.40, 0.06),
                on_accent: Color::from_rgb(0.99, 0.98, 0.96),
            },
            AccentColor::Coral => AccentTokens {
                accent: Color::from_rgb(0.96, 0.36, 0.64),
                accent_bright: Color::from_rgb(1.0, 0.48, 0.73),
                primary: Color::from_rgb(0.78, 0.20, 0.48),
                primary_hover: Color::from_rgb(0.88, 0.27, 0.56),
                primary_pressed: Color::from_rgb(0.66, 0.16, 0.40),
                on_accent: Color::from_rgb(0.99, 0.96, 0.98),
            },
        }
    }
}

pub fn palette(base: ThemeBase, accent_color: AccentColor) -> Palette {
    let is_light = base == ThemeBase::Light;
    let a = accent_tokens(accent_color, is_light);
    let accent_tint = Color {
        a: if is_light { 0.11 } else { 0.13 },
        ..a.accent
    };
    let accent_ring = Color {
        a: if is_light { 0.34 } else { 0.32 },
        ..a.accent
    };

    match base {
        ThemeBase::Dark => Palette {
            shell: Color::from_rgb(0.029, 0.027, 0.035),
            bg: Color::from_rgb(0.047, 0.044, 0.055),
            sidebar: Color::from_rgb(0.029, 0.027, 0.035),
            dock: Color::from_rgb(0.088, 0.082, 0.104),
            glass: Color::from_rgba(0.075, 0.070, 0.090, 0.74),
            panel: Color::from_rgb(0.082, 0.076, 0.094),
            panel_elevated: Color::from_rgb(0.106, 0.098, 0.120),
            surface_hover: Color::from_rgb(0.130, 0.120, 0.148),
            surface_pressed: Color::from_rgb(0.110, 0.100, 0.130),
            surface_subtle: Color::from_rgba(1., 1., 1., 0.02),
            input_bg: Color::from_rgb(0.060, 0.056, 0.070),
            input_hover_bg: Color::from_rgb(0.068, 0.062, 0.078),
            input_focus_bg: Color::from_rgb(0.068, 0.062, 0.080),
            border_subtle: Color::from_rgba(1., 1., 1., 0.075),
            border_strong: Color::from_rgba(1., 1., 1., 0.15),
            paper: Color::from_rgb(0.965, 0.945, 0.960),
            muted: Color::from_rgb(0.66, 0.62, 0.68),
            dim: Color::from_rgb(0.45, 0.42, 0.47),
            accent: a.accent,
            accent_bright: a.accent_bright,
            primary: a.primary,
            primary_hover: a.primary_hover,
            primary_pressed: a.primary_pressed,
            on_accent: a.on_accent,
            accent_tint,
            accent_ring,
            scrollbar: Color::from_rgba(1., 1., 1., 0.16),
            connected: Color::from_rgb(0.46, 0.85, 0.62),
            error: Color::from_rgb(1., 0.54, 0.45),
            warning: Color::from_rgb(0.99, 0.75, 0.40),
            is_light: false,
        },
        ThemeBase::Oled => Palette {
            shell: Color::BLACK,
            bg: Color::BLACK,
            sidebar: Color::BLACK,
            dock: Color::from_rgb(0.058, 0.058, 0.068),
            glass: Color::from_rgba(0.045, 0.045, 0.055, 0.78),
            panel: Color::from_rgb(0.052, 0.052, 0.060),
            panel_elevated: Color::from_rgb(0.082, 0.082, 0.094),
            surface_hover: Color::from_rgb(0.112, 0.112, 0.128),
            surface_pressed: Color::from_rgb(0.090, 0.090, 0.104),
            surface_subtle: Color::from_rgba(1., 1., 1., 0.025),
            input_bg: Color::from_rgb(0.036, 0.036, 0.044),
            input_hover_bg: Color::from_rgb(0.050, 0.050, 0.060),
            input_focus_bg: Color::from_rgb(0.056, 0.056, 0.068),
            border_subtle: Color::from_rgba(1., 1., 1., 0.09),
            border_strong: Color::from_rgba(1., 1., 1., 0.18),
            paper: Color::from_rgb(0.97, 0.97, 0.98),
            muted: Color::from_rgb(0.65, 0.65, 0.70),
            dim: Color::from_rgb(0.44, 0.44, 0.48),
            accent: a.accent,
            accent_bright: a.accent_bright,
            primary: a.primary,
            primary_hover: a.primary_hover,
            primary_pressed: a.primary_pressed,
            on_accent: a.on_accent,
            accent_tint,
            accent_ring,
            scrollbar: Color::from_rgba(1., 1., 1., 0.18),
            connected: Color::from_rgb(0.42, 0.88, 0.62),
            error: Color::from_rgb(1., 0.52, 0.44),
            warning: Color::from_rgb(0.99, 0.75, 0.40),
            is_light: false,
        },
        ThemeBase::Light => Palette {
            shell: Color::from_rgb(0.916, 0.910, 0.936),
            bg: Color::from_rgb(0.972, 0.970, 0.982),
            sidebar: Color::from_rgb(0.916, 0.910, 0.936),
            dock: Color::WHITE,
            glass: Color::from_rgba(1.0, 1.0, 1.0, 0.82),
            panel: Color::from_rgb(0.996, 0.995, 1.0),
            panel_elevated: Color::from_rgb(0.942, 0.936, 0.958),
            surface_hover: Color::from_rgb(0.902, 0.894, 0.926),
            surface_pressed: Color::from_rgb(0.870, 0.860, 0.898),
            surface_subtle: Color::from_rgba(0., 0., 0., 0.025),
            input_bg: Color::from_rgb(0.995, 0.994, 1.0),
            input_hover_bg: Color::from_rgb(0.976, 0.973, 0.986),
            input_focus_bg: Color::WHITE,
            border_subtle: Color::from_rgba(0.08, 0.06, 0.14, 0.09),
            border_strong: Color::from_rgba(0.08, 0.06, 0.14, 0.19),
            paper: Color::from_rgb(0.11, 0.10, 0.14),
            muted: Color::from_rgb(0.38, 0.36, 0.43),
            dim: Color::from_rgb(0.56, 0.53, 0.61),
            accent: a.accent,
            accent_bright: a.accent_bright,
            primary: a.primary,
            primary_hover: a.primary_hover,
            primary_pressed: a.primary_pressed,
            on_accent: a.on_accent,
            accent_tint,
            accent_ring,
            scrollbar: Color::from_rgba(0.08, 0.06, 0.14, 0.22),
            connected: Color::from_rgb(0.10, 0.58, 0.34),
            error: Color::from_rgb(0.80, 0.18, 0.16),
            warning: Color::from_rgb(0.76, 0.46, 0.04),
            is_light: true,
        },
    }
}

pub fn colors(app: &App) -> Palette {
    let (base, accent) = app.appearance();
    palette(base, accent)
}

pub fn theme(base: ThemeBase, accent: AccentColor) -> Theme {
    let c = palette(base, accent);
    Theme::custom(
        theme_name(base, accent),
        iced::theme::Palette {
            background: c.bg,
            text: c.paper,
            primary: c.accent,
            success: c.connected,
            danger: c.error,
            warning: c.warning,
        },
    )
}

pub fn of(theme: &Theme) -> Palette {
    let (base, accent) = parse_theme_name(theme.name());
    palette(base, accent)
}

fn theme_name(base: ThemeBase, accent: AccentColor) -> &'static str {
    match (base, accent) {
        (ThemeBase::Dark, AccentColor::Crimson) => "fkmusic:dark:crimson",
        (ThemeBase::Dark, AccentColor::Violet) => "fkmusic:dark:violet",
        (ThemeBase::Dark, AccentColor::Blue) => "fkmusic:dark:blue",
        (ThemeBase::Dark, AccentColor::Emerald) => "fkmusic:dark:emerald",
        (ThemeBase::Dark, AccentColor::Amber) => "fkmusic:dark:amber",
        (ThemeBase::Dark, AccentColor::Coral) => "fkmusic:dark:coral",
        (ThemeBase::Oled, AccentColor::Crimson) => "fkmusic:oled:crimson",
        (ThemeBase::Oled, AccentColor::Violet) => "fkmusic:oled:violet",
        (ThemeBase::Oled, AccentColor::Blue) => "fkmusic:oled:blue",
        (ThemeBase::Oled, AccentColor::Emerald) => "fkmusic:oled:emerald",
        (ThemeBase::Oled, AccentColor::Amber) => "fkmusic:oled:amber",
        (ThemeBase::Oled, AccentColor::Coral) => "fkmusic:oled:coral",
        (ThemeBase::Light, AccentColor::Crimson) => "fkmusic:light:crimson",
        (ThemeBase::Light, AccentColor::Violet) => "fkmusic:light:violet",
        (ThemeBase::Light, AccentColor::Blue) => "fkmusic:light:blue",
        (ThemeBase::Light, AccentColor::Emerald) => "fkmusic:light:emerald",
        (ThemeBase::Light, AccentColor::Amber) => "fkmusic:light:amber",
        (ThemeBase::Light, AccentColor::Coral) => "fkmusic:light:coral",
    }
}

fn parse_theme_name(name: &str) -> (ThemeBase, AccentColor) {
    let Some(rest) = name.strip_prefix("fkmusic:") else {
        return (ThemeBase::Dark, AccentColor::Crimson);
    };
    let Some((base_str, accent_str)) = rest.split_once(':') else {
        return (ThemeBase::Dark, AccentColor::Crimson);
    };
    let base = match base_str {
        "oled" => ThemeBase::Oled,
        "light" => ThemeBase::Light,
        _ => ThemeBase::Dark,
    };
    let accent = match accent_str {
        "violet" => AccentColor::Violet,
        "blue" => AccentColor::Blue,
        "emerald" => AccentColor::Emerald,
        "amber" => AccentColor::Amber,
        "coral" => AccentColor::Coral,
        _ => AccentColor::Crimson,
    };
    (base, accent)
}

pub const SHELL_GAP: f32 = 10.;
pub const SHELL_SIDE: f32 = 12.;
pub const DOCK_GAP: f32 = 8.;
pub const PAGE_INSET: f32 = 24.;
pub const STAGE_RIGHT_PAD: f32 = 4.;
pub const PANEL_PADDING: f32 = 18.;
pub const CARD_PADDING: f32 = 12.;
pub const HERO_RADIUS: f32 = 18.;
pub const STAGE_RADIUS: f32 = 16.;
pub const DOCK_RADIUS: f32 = 16.;
pub const CARD_RADIUS: f32 = 14.;
pub const PANEL_RADIUS: f32 = 12.;

pub fn scroll_padding() -> iced::Padding {
    iced::Padding {
        top: 0.,
        right: SCROLL_GUTTER,
        bottom: PAGE_INSET,
        left: 0.,
    }
}

pub fn shell_surface(theme: &Theme) -> container::Style {
    container::Style::default().background(of(theme).shell)
}

pub fn stage_surface(theme: &Theme) -> container::Style {
    let c = of(theme);
    container::Style {
        background: Some(c.bg.into()),
        border: Border {
            color: c.border_subtle,
            width: 1.,
            radius: STAGE_RADIUS.into(),
        },
        shadow: if c.is_light {
            iced::Shadow {
                color: Color::from_rgba(0.06, 0.04, 0.14, 0.04),
                offset: iced::Vector::new(0., 2.),
                blur_radius: 12.,
            }
        } else {
            iced::Shadow::default()
        },
        ..Default::default()
    }
}

pub fn text_paper(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(of(theme).paper),
    }
}

pub fn text_muted(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(of(theme).muted),
    }
}

pub fn text_dim(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(of(theme).dim),
    }
}

pub fn text_error(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(of(theme).error),
    }
}

pub fn panel(theme: &Theme) -> container::Style {
    let c = of(theme);
    container::Style::default()
        .background(c.panel)
        .border(Border {
            color: c.border_subtle,
            width: 1.,
            radius: PANEL_RADIUS.into(),
        })
}

pub fn sidebar_surface(theme: &Theme) -> container::Style {
    container::Style::default().background(of(theme).sidebar)
}

pub fn sidebar_footer_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = of(theme);
    let background = match status {
        button::Status::Hovered => c.surface_hover,
        button::Status::Pressed => c.panel_elevated,
        _ => Color::TRANSPARENT,
    };
    let mut style = button::text(theme, status).with_background(background);
    style.text_color = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        c.paper
    } else {
        c.muted
    };
    style.border = Border::default().rounded(BUTTON_RADIUS);
    style
}

pub fn player_dock(theme: &Theme) -> container::Style {
    let c = of(theme);
    container::Style {
        background: Some(c.dock.into()),
        border: Border {
            color: if c.is_light {
                c.border_subtle
            } else {
                Color::from_rgba(1., 1., 1., 0.11)
            },
            width: 1.,
            radius: DOCK_RADIUS.into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0., 0., 0., if c.is_light { 0.08 } else { 0.36 }),
            offset: iced::Vector::new(0., 6.),
            blur_radius: 20.,
        },
        ..Default::default()
    }
}

pub fn glass_dock(theme: &Theme) -> container::Style {
    let c = of(theme);
    container::Style {
        background: Some(c.glass.into()),
        border: Border {
            color: c.border_subtle,
            width: 1.,
            radius: DOCK_RADIUS.into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0., 0., 0., if c.is_light { 0.07 } else { 0.28 }),
            offset: iced::Vector::new(0., 6.),
            blur_radius: 18.,
        },
        ..Default::default()
    }
}

pub fn glass_pill_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = of(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (background, border_color, text_color) = if status == button::Status::Disabled {
            (c.glass, c.border_subtle, c.dim)
        } else if active {
            (c.accent_tint, c.accent_ring, c.accent_bright)
        } else if hovered {
            (c.surface_hover, c.border_strong, c.paper)
        } else {
            (c.glass, c.border_subtle, c.paper)
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = text_color;
        style.border = Border {
            color: border_color,
            width: 1.,
            radius: BUTTON_RADIUS.into(),
        };
        style
    }
}

pub fn tooltip_box(theme: &Theme) -> container::Style {
    let c = of(theme);
    container::Style::default()
        .background(c.panel_elevated)
        .border(Border {
            color: c.border_strong,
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

pub fn card_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = of(theme);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let background = match status {
        button::Status::Pressed => c.surface_pressed,
        button::Status::Hovered => c.surface_hover,
        _ => c.panel,
    };
    let mut style = button::text(theme, status).with_background(background);
    style.text_color = c.paper;
    style.border = Border {
        color: if hovered {
            c.border_strong
        } else {
            c.border_subtle
        },
        width: 1.,
        radius: CARD_RADIUS.into(),
    };
    style
}

pub fn nav_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = of(theme);
        let background = if active {
            Color::TRANSPARENT
        } else {
            match status {
                button::Status::Hovered => c.surface_hover,
                button::Status::Pressed => c.panel_elevated,
                _ => Color::TRANSPARENT,
            }
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = if active { c.paper } else { c.muted };
        if matches!(status, button::Status::Hovered) && !active {
            style.text_color = c.paper;
        }
        style.border = Border {
            color: Color::TRANSPARENT,
            width: 0.,
            radius: BUTTON_RADIUS.into(),
        };
        style
    }
}

pub(in crate::view) const BUTTON_RADIUS: f32 = 10.;

pub fn settings_tab_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = of(theme);
        let background = if active {
            c.accent_tint
        } else {
            match status {
                button::Status::Hovered => c.surface_hover,
                button::Status::Pressed => c.panel_elevated,
                _ => Color::TRANSPARENT,
            }
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = if active || matches!(status, button::Status::Hovered) {
            c.paper
        } else {
            c.muted
        };
        style.border = Border {
            color: if active {
                c.accent_ring
            } else {
                Color::TRANSPARENT
            },
            width: if active { 1. } else { 0. },
            radius: BUTTON_RADIUS.into(),
        };
        style
    }
}

pub fn primary_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = of(theme);
    let background = match status {
        button::Status::Hovered => c.primary_hover,
        button::Status::Pressed => c.primary_pressed,
        button::Status::Disabled => c.panel_elevated,
        _ => c.primary,
    };
    let mut style = button::primary(theme, status).with_background(background);
    style.text_color = if status == button::Status::Disabled {
        c.dim
    } else {
        c.on_accent
    };
    style.border = Border::default().rounded(BUTTON_RADIUS);
    if status != button::Status::Disabled {
        style.shadow = iced::Shadow {
            color: c.accent.scale_alpha(if c.is_light { 0.20 } else { 0.28 }),
            offset: iced::Vector::new(0., 4.),
            blur_radius: 14.,
        };
    }
    style
}

pub fn primary_circle_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = of(theme);
    let background = match status {
        button::Status::Hovered => c.accent_bright,
        button::Status::Pressed => c.primary_pressed,
        button::Status::Disabled => c.panel_elevated,
        _ => c.accent,
    };
    let mut style = button::primary(theme, status).with_background(background);
    style.text_color = if status == button::Status::Disabled {
        c.dim
    } else {
        c.on_accent
    };
    style.border = Border::default().rounded(999);
    if status != button::Status::Disabled {
        style.shadow = iced::Shadow {
            color: c.accent.scale_alpha(if c.is_light { 0.22 } else { 0.30 }),
            offset: iced::Vector::new(0., 4.),
            blur_radius: 14.,
        };
    }
    style
}

pub fn secondary_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = of(theme);
    let background = match status {
        button::Status::Hovered => c.surface_hover,
        button::Status::Pressed => c.panel,
        button::Status::Disabled => c.panel,
        _ => c.panel_elevated,
    };
    let mut style = button::text(theme, status).with_background(background);
    style.text_color = if status == button::Status::Disabled {
        c.dim
    } else {
        c.paper
    };
    style.border = Border {
        color: if status == button::Status::Hovered {
            c.border_strong
        } else {
            c.border_subtle
        },
        width: 1.,
        radius: BUTTON_RADIUS.into(),
    };
    style
}

pub fn switch_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = of(theme);
        let background = if active {
            Color::TRANSPARENT
        } else {
            match status {
                button::Status::Hovered => c.surface_hover,
                button::Status::Pressed => c.panel_elevated,
                _ => Color::TRANSPARENT,
            }
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = if matches!(status, button::Status::Disabled) {
            c.dim
        } else if active || matches!(status, button::Status::Hovered) {
            c.paper
        } else {
            c.muted
        };
        style.border = Border {
            color: Color::TRANSPARENT,
            width: 0.,
            radius: 9.0.into(),
        };
        style
    }
}

pub fn wave_chip(active: bool, tone: SourceTone) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = of(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let background = if active {
            tone.tint
        } else if hovered {
            c.surface_hover
        } else {
            c.panel_elevated
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = if matches!(status, button::Status::Disabled) {
            c.dim
        } else if active {
            tone.bright
        } else if hovered {
            c.paper
        } else {
            c.muted
        };
        style.border = Border {
            color: if active {
                tone.ring
            } else if hovered {
                c.border_strong
            } else {
                c.border_subtle
            },
            width: 1.,
            radius: BUTTON_RADIUS.into(),
        };
        style
    }
}

pub fn choice_card(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = of(theme);
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let background = if active {
            c.accent_tint
        } else if hovered {
            c.surface_hover
        } else {
            c.panel_elevated
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = c.paper;
        style.border = Border {
            color: if active {
                c.accent
            } else if hovered {
                c.border_strong
            } else {
                c.border_subtle
            },
            width: if active { 1.5 } else { 1. },
            radius: PANEL_RADIUS.into(),
        };
        style
    }
}

pub fn ghost_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    rounded_ghost_button(active, BUTTON_RADIUS)
}

pub fn transport_ghost_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    rounded_ghost_button(active, 999.)
}

fn rounded_ghost_button(
    active: bool,
    radius: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = of(theme);
        let background = if active {
            c.accent_tint
        } else {
            match status {
                button::Status::Hovered => c.surface_hover,
                button::Status::Pressed => c.panel_elevated,
                _ => Color::TRANSPARENT,
            }
        };
        let mut style = button::text(theme, status).with_background(background);
        style.text_color = if status == button::Status::Disabled {
            c.dim
        } else if active {
            c.accent_bright
        } else {
            c.paper
        };
        style.border = Border {
            color: if active {
                c.accent_ring
            } else {
                Color::TRANSPARENT
            },
            width: if active { 1. } else { 0. },
            radius: radius.into(),
        };
        style
    }
}

pub fn input_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let c = of(theme);
    let (border_color, bg) = match status {
        text_input::Status::Focused { .. } => (c.accent, c.input_focus_bg),
        text_input::Status::Hovered => (c.border_strong, c.input_hover_bg),
        text_input::Status::Disabled => (c.border_subtle, c.bg),
        text_input::Status::Active => (c.border_subtle, c.input_bg),
    };
    text_input::Style {
        background: bg.into(),
        border: Border {
            color: border_color,
            width: 1.,
            radius: 10.0.into(),
        },
        icon: c.muted,
        placeholder: c.dim,
        value: c.paper,
        selection: c.accent_tint,
    }
}

pub const SCROLLBAR_WIDTH: f32 = 6.;
pub const SCROLL_GUTTER: f32 = 20.;

pub fn vertical_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(SCROLLBAR_WIDTH)
            .scroller_width(SCROLLBAR_WIDTH)
            .margin(2.),
    )
}

pub fn horizontal_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Horizontal(
        scrollable::Scrollbar::new()
            .width(SCROLLBAR_WIDTH)
            .scroller_width(SCROLLBAR_WIDTH)
            .margin(2.),
    )
}

pub fn scroll_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let c = of(theme);
    let mut base = scrollable::default(theme, status);
    let thumb_color = match status {
        scrollable::Status::Dragged { .. } => c.accent,
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered: true,
            ..
        }
        | scrollable::Status::Hovered {
            is_horizontal_scrollbar_hovered: true,
            ..
        } => c.muted,
        _ => c.scrollbar,
    };
    let rail = scrollable::Rail {
        background: Some(Color::TRANSPARENT.into()),
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: thumb_color.into(),
            border: Border::default().rounded(3),
        },
    };
    base.vertical_rail = rail;
    base.horizontal_rail = rail;
    base.gap = None;
    base
}

pub fn volume_slider_style(theme: &Theme, status: slider::Status) -> slider::Style {
    let c = of(theme);
    let hovered = matches!(status, slider::Status::Hovered | slider::Status::Dragged);
    let style =
        slider::default(theme, status).with_circular_handle(if hovered { 6.5 } else { 4.5 });
    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                if hovered { c.accent_bright } else { c.accent }.into(),
                c.border_strong.into(),
            ),
            width: if hovered { 5. } else { 3.5 },
            border: Border::default().rounded(3),
        },
        handle: slider::Handle {
            background: c.paper.into(),
            border_width: if hovered { 1.5 } else { 0. },
            border_color: c.accent,
            ..style.handle
        },
    }
}

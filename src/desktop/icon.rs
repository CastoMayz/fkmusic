use std::sync::{LazyLock, OnceLock};

use iced::{widget::image::Handle, window};
use image::{Rgba, RgbaImage, imageops::FilterType};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconVariant {
    #[default]
    Crimson,
    Violet,
    Blue,
    Emerald,
    Amber,
    Coral,
    Monochrome,
}

impl IconVariant {
    fn index(self) -> usize {
        match self {
            Self::Crimson => 0,
            Self::Violet => 1,
            Self::Blue => 2,
            Self::Emerald => 3,
            Self::Amber => 4,
            Self::Coral => 5,
            Self::Monochrome => 6,
        }
    }
}

static BASE_LOGO: LazyLock<RgbaImage> = LazyLock::new(|| {
    image::load_from_memory(include_bytes!("../../assets/fkmusic-logo.png"))
        .expect("embedded fkmusic logo")
        .into_rgba8()
});

static VARIANT_IMAGES: [OnceLock<RgbaImage>; 7] = [const { OnceLock::new() }; 7];
static VARIANT_HANDLES: [OnceLock<Handle>; 7] = [const { OnceLock::new() }; 7];

pub(super) fn rendered_logo(variant: IconVariant) -> &'static RgbaImage {
    VARIANT_IMAGES[variant.index()].get_or_init(|| recolor_logo(&BASE_LOGO, variant))
}

pub fn logo_handle(variant: IconVariant) -> Handle {
    VARIANT_HANDLES[variant.index()]
        .get_or_init(|| {
            let image = rendered_logo(variant);
            Handle::from_rgba(image.width(), image.height(), image.as_raw().clone())
        })
        .clone()
}

pub fn window_icon(variant: IconVariant) -> Option<window::Icon> {
    let icon = image::imageops::resize(rendered_logo(variant), 128, 128, FilterType::CatmullRom);
    window::icon::from_rgba(icon.into_raw(), 128, 128).ok()
}

#[cfg(target_os = "linux")]
pub fn tray_icon(variant: IconVariant) -> ksni::Icon {
    let size = 48;
    let mut image =
        image::imageops::resize(rendered_logo(variant), size, size, FilterType::CatmullRom)
            .into_raw();
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    ksni::Icon {
        width: size as i32,
        height: size as i32,
        data: image,
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub fn native_tray_icon(variant: IconVariant) -> Option<tray_icon::Icon> {
    let size = 32;
    let image = image::imageops::resize(rendered_logo(variant), size, size, FilterType::CatmullRom);
    tray_icon::Icon::from_rgba(image.into_raw(), size, size).ok()
}

fn recolor_logo(base: &RgbaImage, variant: IconVariant) -> RgbaImage {
    if variant == IconVariant::Crimson {
        return base.clone();
    }
    let mut output = base.clone();
    for Rgba([r, g, b, a]) in output.pixels_mut() {
        if *a == 0 {
            continue;
        }
        let max = (*r).max(*g).max(*b);
        let min = (*r).min(*g).min(*b);
        let chroma = max - min;
        if chroma < 4 {
            continue;
        }
        let (h, s, l) = rgb_to_hsl(*r, *g, *b);
        let (new_r, new_g, new_b) = match variant {
            IconVariant::Crimson => (*r, *g, *b),
            IconVariant::Monochrome => {
                let boosted = (l * 1.38 + (chroma as f32 / 255.0) * 0.14).clamp(0.0, 0.96);
                hsl_to_rgb(0.0, 0.0, boosted)
            }
            _ => {
                let (target_hue, sat_scale, light_scale) = match variant {
                    IconVariant::Violet => (272.0, 0.96, 1.08),
                    IconVariant::Blue => (214.0, 0.98, 1.06),
                    IconVariant::Emerald => (152.0, 0.90, 0.98),
                    IconVariant::Amber => (34.0, 1.02, 1.05),
                    IconVariant::Coral => (324.0, 0.96, 1.06),
                    IconVariant::Crimson | IconVariant::Monochrome => unreachable!(),
                };
                // Original ribbon is centered around crimson (~352 deg); preserve internal warm/cool gradient.
                let shifted_hue = (h + (target_hue - 352.0)).rem_euclid(360.0);
                let new_s = (s * sat_scale).clamp(0.0, 1.0);
                let new_l = (l * light_scale).clamp(0.0, 0.92);
                hsl_to_rgb(shifted_hue, new_s, new_l)
            }
        };
        *r = new_r;
        *g = new_g;
        *b = new_b;
    }
    output
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = f32::from(r) / 255.0;
    let gf = f32::from(g) / 255.0;
    let bf = f32::from(b) / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;
    let l = (max + min) * 0.5;
    if delta <= f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let s = delta / (1.0 - (2.0 * l - 1.0).abs());
    let mut h = if (max - rf).abs() <= f32::EPSILON {
        ((gf - bf) / delta).rem_euclid(6.0)
    } else if (max - gf).abs() <= f32::EPSILON {
        (bf - rf) / delta + 2.0
    } else {
        (rf - gf) / delta + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    if s <= f32::EPSILON {
        let value = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return (value, value, value);
    }
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c * 0.5;
    let (rf, gf, bf) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to_u8 = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to_u8(rf), to_u8(gf), to_u8(bf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recolor_preserves_transparent_corners_and_changes_ribbon_hue() {
        let crimson = rendered_logo(IconVariant::Crimson);
        let blue = rendered_logo(IconVariant::Blue);
        let mono = rendered_logo(IconVariant::Monochrome);

        assert_eq!(crimson.dimensions(), blue.dimensions());
        // Corner pixel remains transparent.
        assert_eq!(blue.get_pixel(0, 0)[3], 0);
        // Find a vibrant red pixel in the original monogram.
        let (x, y, _) = crimson
            .enumerate_pixels()
            .find(|(_, _, Rgba([r, g, b, a]))| *a == 255 && *r > 180 && *g < 50 && *b < 80)
            .expect("ribbon pixel in embedded logo");
        let Rgba([br, bg, bb, ba]) = *blue.get_pixel(x, y);
        assert_eq!(ba, 255);
        assert!(bb > br, "blue variant should dominate blue channel: {br},{bg},{bb}");

        let Rgba([mr, mg, mb, ma]) = *mono.get_pixel(x, y);
        assert_eq!(ma, 255);
        assert_eq!(mr, mg);
        assert_eq!(mg, mb);
        assert!(mr > 120, "monochrome ribbon should remain bright silver: {mr}");
    }
}

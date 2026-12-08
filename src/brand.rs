use std::sync::LazyLock;

use iced::{widget::image::Handle, window};
use image::{RgbaImage, imageops::FilterType};

static LOGO: LazyLock<RgbaImage> = LazyLock::new(|| {
    let original = image::load_from_memory(include_bytes!("../assets/fkmusic-logo.jpg"))
        .expect("embedded fkmusic logo");
    // The supplied artwork is centered on a checkerboard matte. Sample the
    // rounded tile for the app surfaces and keep its corners transparent.
    let mut tile = original.crop_imm(660, 356, 1080, 1080).into_rgba8();
    for (x, y, pixel) in tile.enumerate_pixels_mut() {
        let dx = 226. - x.min(1079 - x) as f32;
        let dy = 226. - y.min(1079 - y) as f32;
        let distance = dx.max(0.).hypot(dy.max(0.));
        pixel.0[3] = ((225.5 - distance).clamp(0., 1.) * 255.) as u8;
    }
    image::imageops::resize(&tile, 128, 128, FilterType::Lanczos3)
});

pub fn window_icon() -> Option<window::Icon> {
    window::icon::from_rgba(LOGO.as_raw().clone(), LOGO.width(), LOGO.height()).ok()
}

pub fn handle() -> Handle {
    static HANDLE: LazyLock<Handle> =
        LazyLock::new(|| Handle::from_rgba(LOGO.width(), LOGO.height(), LOGO.as_raw().clone()));
    HANDLE.clone()
}

#[cfg(target_os = "linux")]
pub fn tray_icon() -> ksni::Icon {
    let size = 48;
    let mut image = image::imageops::resize(&*LOGO, size, size, FilterType::Lanczos3).into_raw();
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    ksni::Icon {
        width: size as i32,
        height: size as i32,
        data: image,
    }
}

#[cfg(target_os = "linux")]
pub fn save(path: &std::path::Path) -> image::ImageResult<()> {
    LOGO.save(path)
}

#[cfg(target_os = "macos")]
pub fn macos_tray_icon() -> Option<tray_icon::Icon> {
    let size = 32;
    let image = image::imageops::resize(&*LOGO, size, size, FilterType::Lanczos3);
    tray_icon::Icon::from_rgba(image.into_raw(), size, size).ok()
}

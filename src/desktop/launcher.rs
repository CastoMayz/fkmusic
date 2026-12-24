use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::Command,
};

use image::{ImageFormat, imageops::FilterType};
use tempfile::NamedTempFile;

use super::{APP_ID, IconVariant, data_dir, icon};

pub fn sync_installed_icon(variant: IconVariant) {
    let Ok(data) = data_dir() else { return };
    let Some(root) = data.parent() else { return };
    match sync(root, variant) {
        Ok(true) => {
            let _ = Command::new("gtk-update-icon-cache")
                .args(["-f", "-t"])
                .arg(root.join("icons/hicolor"))
                .output();
        }
        Ok(false) => {}
        Err(error) => eprintln!("Не удалось обновить значок fkmusic: {error}"),
    }
}

fn launcher_icon(contents: &str) -> Option<std::ops::Range<usize>> {
    let mut offset = 0;
    let mut entry = false;
    for line in contents.split_inclusive('\n') {
        if line.starts_with('[') {
            entry = line.trim_end() == "[Desktop Entry]";
        }
        if entry && line.starts_with("Icon=") {
            return Some(offset + "Icon=".len()..offset + line.trim_end().len());
        }
        offset += line.len();
    }
    None
}

fn sync(root: &Path, variant: IconVariant) -> io::Result<bool> {
    let apps = root.join("applications");
    let launcher = apps.join(format!("{APP_ID}.desktop"));
    match launcher.symlink_metadata() {
        Ok(meta) if !meta.is_file() => return Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        result => {
            result?;
        }
    }
    let original = fs::read_to_string(&launcher)?;
    let Some(range) = launcher_icon(&original) else {
        return Ok(false);
    };
    let old = &original[range.clone()];
    let variants = [
        IconVariant::Crimson,
        IconVariant::Violet,
        IconVariant::Blue,
        IconVariant::Emerald,
        IconVariant::Amber,
        IconVariant::Coral,
        IconVariant::Monochrome,
    ];
    let icon_name = |v: IconVariant| format!("{APP_ID}-{v:?}").to_ascii_lowercase();
    if old != APP_ID && !variants.into_iter().any(|v| old == icon_name(v)) {
        return Ok(false);
    }

    // A distinct theme name per colour avoids stale pixmaps in desktop shells.
    let name = icon_name(variant);
    let mut changed = false;
    for size in [128, 256] {
        let dir = root.join(format!("icons/hicolor/{size}x{size}/apps"));
        let path = dir.join(format!("{name}.png"));
        if path.is_file() {
            continue;
        }
        fs::create_dir_all(&dir)?;
        let logo = icon::rendered_logo(variant);
        let mut file = NamedTempFile::new_in(&dir)?;
        image::imageops::resize(logo, size, size, FilterType::CatmullRom)
            .write_to(&mut file, ImageFormat::Png)
            .map_err(io::Error::other)?;
        file.persist(path)?;
        changed = true;
    }
    if old != name {
        let mut updated = original;
        updated.replace_range(range, &name);
        let mut file = NamedTempFile::new_in(&apps)?;
        file.write_all(updated.as_bytes())?;
        file.as_file()
            .set_permissions(launcher.metadata()?.permissions())?;
        file.persist(launcher)?;
        changed = true;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_icons_preserves_actions_and_repairs_missing_files_on_restart() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let apps = root.join("applications");
        fs::create_dir(&apps).unwrap();
        let path = apps.join(format!("{APP_ID}.desktop"));
        let entry = |suffix: &str| {
            format!(
                "[Desktop Entry]\r\nExec=/opt/fkmusic\r\nIcon={APP_ID}{suffix}\r\n[Desktop Action Play]\r\nIcon={APP_ID}\r\n"
            )
        };
        fs::write(&path, entry("")).unwrap();
        for (variant, suffix) in [
            (IconVariant::Blue, "-blue"),
            (IconVariant::Crimson, "-crimson"),
        ] {
            assert!(sync(root, variant).unwrap());
            assert_eq!(fs::read_to_string(&path).unwrap(), entry(suffix));
            assert!(!sync(root, variant).unwrap());
            let file = |size| {
                root.join(format!(
                    "icons/hicolor/{size}x{size}/apps/{APP_ID}{suffix}.png"
                ))
            };
            assert_eq!(image::image_dimensions(file(128)).unwrap(), (128, 128));
            assert_eq!(
                &image::open(file(256)).unwrap().into_rgba8(),
                icon::rendered_logo(variant)
            );
            fs::remove_file(file(128)).unwrap();
            assert!(sync(root, variant).unwrap());
            assert!(file(128).is_file());
        }
    }

    #[test]
    fn missing_and_custom_launchers_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(!sync(root, IconVariant::Amber).unwrap());
        fs::create_dir(root.join("applications")).unwrap();
        let path = root.join(format!("applications/{APP_ID}.desktop"));
        let custom =
            format!("[Desktop Entry]\nIcon=/custom.png\n[Desktop Action Play]\nIcon={APP_ID}");
        fs::write(&path, &custom).unwrap();
        assert!(!sync(root, IconVariant::Amber).unwrap());
        assert_eq!(fs::read_to_string(path).unwrap(), custom);
        assert!(!root.join("icons").exists());
    }
}

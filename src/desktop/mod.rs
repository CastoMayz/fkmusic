mod icon;
mod instance;
pub mod media;

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
#[cfg(target_os = "linux")]
use std::{env, fs, io};

#[cfg(target_os = "linux")]
use image::imageops::FilterType;

pub use icon::{IconVariant, logo_handle, window_icon};
#[cfg(target_os = "macos")]
pub use icon::macos_tray_icon;
#[cfg(target_os = "linux")]
pub use icon::tray_icon;
pub use instance::{ActivationReceiver, InstanceAcquisition, SingleInstance};

pub const APP_ID: &str = "io.github.castomayz.fkmusic";

#[cfg(target_os = "macos")]
pub const OPEN_URL: &str = "/usr/bin/open";
#[cfg(not(target_os = "macos"))]
pub const OPEN_URL: &str = "xdg-open";

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const HOMEBREW_BIN: &str = "/opt/homebrew/bin";
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
pub const HOMEBREW_BIN: &str = "/usr/local/bin";

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn fkmusic_set_macos_app_icon(rgba: *const u8, width: u32, height: u32);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolStatus {
    pub available: bool,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentInfo {
    pub ffmpeg: ToolStatus,
    pub vk_python: ToolStatus,
    pub yt_python: ToolStatus,
}

pub fn apply_runtime_icon(variant: IconVariant) {
    #[cfg(target_os = "macos")]
    {
        let logo = icon::rendered_logo(variant);
        unsafe {
            fkmusic_set_macos_app_icon(logo.as_raw().as_ptr(), logo.width(), logo.height());
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = variant;
    }
}

/// On Linux, keeps already-installed launcher icons in sync when the user changes icon color.
#[cfg(target_os = "linux")]
pub fn sync_installed_icon(variant: IconVariant) {
    let Ok(data) = data_dir() else {
        return;
    };
    let Some(user_data) = data.parent() else {
        return;
    };
    let hicolor = user_data.join("icons/hicolor");
    let icon_128 = hicolor.join(format!("128x128/apps/{APP_ID}.png"));
    let icon_256 = hicolor.join(format!("256x256/apps/{APP_ID}.png"));
    if !icon_128.is_file() && !icon_256.is_file() {
        return;
    }
    let logo = icon::rendered_logo(variant);
    let mut updated = false;
    if icon_128.is_file() {
        let resized = image::imageops::resize(logo, 128, 128, FilterType::CatmullRom);
        updated |= resized.save(&icon_128).is_ok();
    }
    if icon_256.is_file() {
        updated |= logo.save(&icon_256).is_ok();
    }
    if updated {
        let _ = Command::new("gtk-update-icon-cache")
            .arg("-f")
            .arg("-t")
            .arg(&hicolor)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(not(target_os = "linux"))]
pub fn sync_installed_icon(_variant: IconVariant) {}

pub fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        std::fs::create_dir_all(path)
            .map_err(|error| format!("Не удалось создать папку данных: {error}"))?;
    }
    Command::new(OPEN_URL)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось открыть папку: {error}"))
}

pub fn check_environment() -> EnvironmentInfo {
    EnvironmentInfo {
        ffmpeg: check_ffmpeg(),
        vk_python: check_python_tool("FKMUSIC_VK_PYTHON", "vk", "vkpymusic"),
        yt_python: check_python_tool("FKMUSIC_YOUTUBE_PYTHON", "youtube", "ytmusicapi"),
    }
}

fn check_ffmpeg() -> ToolStatus {
    let mut command = Command::new(ffmpeg_program());
    command
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    match command.output() {
        Ok(output) if output.status.success() => {
            let first_line = String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .unwrap_or("Доступен")
                .trim()
                .to_owned();
            let short = first_line
                .split(" Copyright")
                .next()
                .unwrap_or(&first_line)
                .trim()
                .to_owned();
            ToolStatus {
                available: true,
                detail: if short.is_empty() {
                    "Доступен".into()
                } else {
                    short
                },
            }
        }
        _ => ToolStatus {
            available: false,
            detail: "Не найден в PATH".into(),
        },
    }
}

fn ffmpeg_program() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(bundled) = bundled_bin() {
            let candidate = bundled.join("ffmpeg");
            if candidate.is_file() {
                return candidate;
            }
        }
        let brew = Path::new(HOMEBREW_BIN).join("ffmpeg");
        if brew.is_file() {
            return brew;
        }
    }
    PathBuf::from("ffmpeg")
}

fn check_python_tool(override_variable: &str, service: &str, module: &str) -> ToolStatus {
    let binary = python(override_variable, service);
    let snippet = format!("import sys, {module}; print(sys.version.split()[0])");
    let output = Command::new(&binary)
        .args(["-c", &snippet])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() => {
            let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            let detail = if version.is_empty() {
                format!("Готов ({module})")
            } else {
                format!("Python {version} · {module}")
            };
            ToolStatus {
                available: true,
                detail,
            }
        }
        _ => ToolStatus {
            available: false,
            detail: format!("Нет модуля {module} ({})", binary.display()),
        },
    }
}

#[cfg(target_os = "macos")]
pub fn data_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|home| home.join("Library/Application Support").join(APP_ID))
        .ok_or_else(|| "Не задан каталог данных пользователя".into())
}

#[cfg(not(target_os = "macos"))]
pub fn data_dir() -> Result<PathBuf, String> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .map(|root| root.join("fkmusic"))
        .ok_or_else(|| "Не задан каталог данных пользователя".into())
}

#[cfg(target_os = "macos")]
fn bundle_resource(relative: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    if macos.file_name()? != "MacOS" || contents.file_name()? != "Contents" {
        return None;
    }
    let resource = contents.join("Resources").join(relative);
    resource.exists().then_some(resource)
}

#[cfg(target_os = "macos")]
pub fn bundled_bin() -> Option<PathBuf> {
    bundle_resource("bin")
}

pub fn python(override_variable: &str, service: &str) -> PathBuf {
    use std::env;

    if let Some(path) = env::var_os(override_variable) {
        return PathBuf::from(path);
    }
    #[cfg(target_os = "macos")]
    if let Some(python) = bundle_resource("python/bin/python3.13") {
        return python;
    }
    let relative = format!(".local/{service}/bin/python");
    #[cfg(target_os = "macos")]
    if let Ok(data) = data_dir() {
        let python = data.join(&relative);
        if python.is_file() {
            return python;
        }
    }
    if let Ok(exe) = env::current_exe()
        && let Some(python) = exe
            .ancestors()
            .skip(1)
            .map(|path| path.join(&relative))
            .find(|path| path.is_file())
    {
        return python;
    }
    "python3".into()
}

#[cfg(target_os = "linux")]
pub fn install() -> Result<(), Box<dyn std::error::Error>> {
    let data = data_dir()?;
    let user_data = data.parent().ok_or("Недоступен каталог данных Linux")?;
    let apps = user_data.join("applications");
    let icons = user_data.join("icons/hicolor/128x128/apps");
    let icons_hi = user_data.join("icons/hicolor/256x256/apps");
    let executable = env::current_exe()?;
    let path = executable
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .ok_or_else(|| io::Error::other("Путь к fkmusic нельзя записать в меню"))?;
    fs::create_dir_all(&apps)?;
    fs::create_dir_all(&icons)?;
    fs::create_dir_all(&icons_hi)?;
    let logo = icon::rendered_logo(IconVariant::Crimson);
    image::imageops::resize(logo, 128, 128, FilterType::CatmullRom)
        .save(icons.join(format!("{APP_ID}.png")))?;
    logo.save(icons_hi.join(format!("{APP_ID}.png")))?;

    let path = path
        .replace('\\', r"\\")
        .replace('"', r#"\""#)
        .replace('$', r"\$")
        .replace('`', r"\`")
        .replace('%', "%%");
    let exec = path.replace('\\', r"\\");
    let launcher = apps.join(format!("{APP_ID}.desktop"));
    fs::write(
        &launcher,
        format!(
            "[Desktop Entry]\nType=Application\nName=fkmusic\nGenericName=Music Player\nGenericName[ru]=Музыкальный плеер\nExec=\"{exec}\"\nIcon={APP_ID}\nStartupWMClass={APP_ID}\nTerminal=false\nCategories=AudioVideo;Audio;Player;\n"
        ),
    )?;
    println!("Пункт меню fkmusic установлен в {}", launcher.display());
    Ok(())
}

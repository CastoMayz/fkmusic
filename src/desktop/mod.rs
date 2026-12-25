mod icon;
mod instance;
pub mod media;

#[cfg(target_os = "linux")]
use std::{env, fs, io};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[cfg(target_os = "linux")]
use image::imageops::FilterType;

#[cfg(any(windows, target_os = "macos"))]
pub use icon::native_tray_icon;
#[cfg(target_os = "linux")]
pub use icon::tray_icon;
pub use icon::{IconVariant, logo_handle, window_icon};
pub use instance::{ActivationReceiver, InstanceAcquisition, SingleInstance};

pub const APP_ID: &str = "io.github.castomayz.fkmusic";

#[cfg(target_os = "macos")]
pub const OPEN_URL: &str = "/usr/bin/open";
#[cfg(windows)]
pub const OPEN_URL: &str = "explorer.exe";
#[cfg(not(any(windows, target_os = "macos")))]
pub const OPEN_URL: &str = "xdg-open";

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const HOMEBREW_BIN: &str = "/opt/homebrew/bin";
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
pub const HOMEBREW_BIN: &str = "/usr/local/bin";

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn fkmusic_set_macos_app_icon(rgba: *const u8, width: u32, height: u32);
}

#[cfg(target_os = "macos")]
pub fn place_settings_window(id: iced::window::Id) -> iced::Task<()> {
    unsafe extern "C" {
        fn fkmusic_place_settings(view: *mut std::ffi::c_void);
    }
    iced::window::run(id, |window| {
        if let Ok(handle) = window.window_handle()
            && let raw_window_handle::RawWindowHandle::AppKit(appkit) = handle.as_raw()
        {
            // iced runs this callback on the window thread while the view is alive.
            unsafe { fkmusic_place_settings(appkit.ns_view.as_ptr()) };
        }
    })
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

#[cfg(target_os = "linux")]
mod launcher;
#[cfg(target_os = "linux")]
pub use launcher::sync_installed_icon;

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

#[cfg(windows)]
fn portable(relative: &str) -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.parent()?.join(relative);
    path.exists().then_some(path)
}

pub fn background(program: impl AsRef<std::ffi::OsStr>) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(program);
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command.kill_on_drop(true);
    command
}

pub fn bridge(service: &str, name: &str, source: &str) -> tokio::process::Command {
    let variable = if service == "youtube" {
        "FKMUSIC_YOUTUBE_PYTHON"
    } else {
        "FKMUSIC_VK_PYTHON"
    };
    let mut command = background(python(variable, service));
    command.args(["-I", "-B", "-u", "-X", "utf8"]);
    // Large scripts exceed CreateProcessW's command-line limit.
    #[cfg(windows)]
    {
        if let Some(bin) = portable("bin") {
            let path = std::env::var_os("PATH").unwrap_or_default();
            if let Ok(paths) =
                std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&path)))
            {
                command.env("PATH", paths);
            }
        }
        if let Some(path) = portable(&format!("scripts/{name}.py")) {
            command.arg(path);
            return command;
        }
    }
    #[cfg(not(windows))]
    let _ = name;
    command.args(["-c", source]);
    command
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
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x08000000);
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

pub fn ffmpeg_program() -> PathBuf {
    #[cfg(windows)]
    if let Some(path) = portable("bin/ffmpeg.exe") {
        return path;
    }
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
    let mut command = Command::new(&binary);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x08000000);
    if module == "vkpymusic" {
        command.args([
            "-I",
            "-B",
            "-c",
            include_str!("../../scripts/vk_bridge.py"),
            "--check",
        ]);
    } else {
        command.args([
            "-c",
            &format!("import sys, {module}; print(sys.version.split()[0])"),
        ]);
    }
    let output = command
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
            detail: format!("Не удалось загрузить {module} ({})", binary.display()),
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

#[cfg(windows)]
pub fn data_dir() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|root| root.join("fkmusic"))
        .ok_or_else(|| "Не задан LOCALAPPDATA".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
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
    #[cfg(windows)]
    if let Some(path) = portable("python/python.exe") {
        return path;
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

#[cfg(target_os = "linux")]
use std::{env, fs, io};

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
fn bundle_resource(relative: &str) -> Option<std::path::PathBuf> {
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
pub fn bundled_bin() -> Option<std::path::PathBuf> {
    bundle_resource("bin")
}

pub fn python(override_variable: &str, service: &str) -> std::path::PathBuf {
    use std::{env, path::PathBuf};

    if let Some(path) = env::var_os(override_variable) {
        return PathBuf::from(path);
    }
    #[cfg(target_os = "macos")]
    if let Some(python) = bundle_resource("python/bin/python3.13") {
        return python;
    }
    let relative = format!(".local/{service}/bin/python");
    #[cfg(target_os = "macos")]
    if let Ok(data) = crate::library::default_dir() {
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
    let data = crate::library::default_dir()?;
    let user_data = data.parent().ok_or("Недоступен каталог данных Linux")?;
    let apps = user_data.join("applications");
    let icons = user_data.join("icons/hicolor/128x128/apps");
    let executable = env::current_exe()?;
    let path = executable
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .ok_or_else(|| io::Error::other("Путь к fkmusic нельзя записать в меню"))?;
    fs::create_dir_all(&apps)?;
    fs::create_dir_all(&icons)?;
    crate::brand::save(&icons.join(format!("{APP_ID}.png")))?;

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

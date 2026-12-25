#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod app;
mod artwork;
mod audio;
mod desktop;
mod keyring;
mod library;
mod lyrics;
mod model;
mod queue;
mod search;
mod source;
mod tray;
mod view;
mod youtube;

use app::App;

fn main() -> iced::Result {
    let mut args = std::env::args_os().skip(1);
    let demo = match (args.next(), args.next(), args.next()) {
        (None, None, None) => false,
        (Some(arg), None, None) if arg == "--demo" => true,
        #[cfg(target_os = "linux")]
        (Some(arg), None, None) if arg == "--install-desktop" => {
            if let Err(error) = desktop::install() {
                eprintln!("Не удалось установить пункт меню fkmusic. {error}");
                std::process::exit(1);
            }
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        (Some(flag), Some(profile), None) if flag == "--youtube-login" => {
            let reply = youtube::run_helper(std::path::Path::new(&profile));
            println!("{reply}");
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        (Some(flag), Some(store_id), None) if flag == "--youtube-login-clear" => {
            let cleared = store_id.to_str().is_some_and(youtube::run_clear_helper);
            if !cleared {
                std::process::exit(1);
            }
            return Ok(());
        }
        _ => {
            #[cfg(target_os = "linux")]
            eprintln!("Usage: fkmusic [--demo | --install-desktop]");
            #[cfg(not(target_os = "linux"))]
            eprintln!("Usage: fkmusic [--demo]");
            std::process::exit(2);
        }
    };
    #[cfg(target_os = "linux")]
    let antialiasing = {
        use iced::wgpu::Backends;
        let backends = Backends::from_env().unwrap_or_else(|| {
            // SAFETY: startup is still single-threaded, before the instance
            // listener, iced runtime or audio workers have been started.
            unsafe { std::env::set_var("WGPU_BACKEND", "vulkan") };
            Backends::VULKAN
        });
        canvas_antialiasing(backends)
    };
    let (_instance_guard, activations) = match desktop::SingleInstance::acquire() {
        Ok(desktop::InstanceAcquisition::Primary(instance, receiver)) => (Some(instance), receiver),
        Ok(desktop::InstanceAcquisition::ActivatedExisting) => return Ok(()),
        Err(error) => {
            eprintln!("Не удалось проверить запущенные копии fkmusic: {error}");
            (None, None)
        }
    };
    let activations = std::sync::Mutex::new(activations);
    iced::daemon(
        move || {
            let receiver = activations.lock().ok().and_then(|mut slot| slot.take());
            App::boot(demo, receiver)
        },
        App::update,
        view::window,
    )
    .title(|app: &App, id| {
        if app.is_settings_window(id) {
            "Настройки · fkmusic"
        } else {
            "fkmusic"
        }
        .to_owned()
    })
    .theme(|app: &App, _| view::theme(app))
    .subscription(App::subscription)
    .settings(iced::Settings {
        #[cfg(target_os = "linux")]
        antialiasing,
        fonts: view::FONT_FILES.into_iter().map(Into::into).collect(),
        default_font: view::SANS,
        ..iced::Settings::default()
    })
    .run()
}

#[cfg(target_os = "linux")]
fn canvas_antialiasing(backends: iced::wgpu::Backends) -> bool {
    // The iced MSAA resolve on GL can lose canvas icons and retain old frames.
    !backends.contains(iced::wgpu::Backends::GL)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn canvas_msaa_is_disabled_when_gl_can_be_selected() {
    use iced::wgpu::Backends;
    for list in ["gl", "OpenGL", "gles", "vulkan, gl"] {
        assert!(!canvas_antialiasing(Backends::from_comma_list(list)));
    }
    assert!(canvas_antialiasing(Backends::VULKAN));
}

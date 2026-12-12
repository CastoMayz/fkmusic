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
    let mut instance_guard = match desktop::SingleInstance::acquire() {
        Ok(desktop::InstanceAcquisition::Primary(instance)) => Some(instance),
        Ok(desktop::InstanceAcquisition::ActivatedExisting) => return Ok(()),
        Err(error) => {
            eprintln!("Не удалось проверить запущенные копии fkmusic: {error}");
            None
        }
    };
    let activations = std::sync::Mutex::new(
        instance_guard
            .as_mut()
            .and_then(desktop::SingleInstance::take_activations),
    );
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
            fonts: view::FONT_FILES.into_iter().map(Into::into).collect(),
            default_font: view::SANS,
            ..iced::Settings::default()
        })
        .run()
}

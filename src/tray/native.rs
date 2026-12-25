use std::sync::Arc;

use iced::Task;
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use super::{Event, Playback};
use crate::desktop;

pub struct Tray {
    icon: TrayIcon,
    previous: MenuItem,
    toggle: MenuItem,
    next: MenuItem,
    playback: Playback,
}

impl Tray {
    pub fn start(icon_variant: desktop::IconVariant) -> Option<(Self, Task<Event>)> {
        let menu = Menu::new();
        let show = MenuItem::with_id("show", "Показать fkmusic", true, None);
        let previous = MenuItem::with_id("previous", "Предыдущий трек", false, None);
        let toggle = MenuItem::with_id("toggle", "Воспроизвести", false, None);
        let next = MenuItem::with_id("next", "Следующий трек", false, None);
        let quit = MenuItem::with_id("quit", "Выход", true, None);
        menu.append_items(&[
            &show,
            &PredefinedMenuItem::separator(),
            &previous,
            &toggle,
            &next,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .ok()?;

        let icon = TrayIconBuilder::new()
            .with_tooltip("fkmusic")
            .with_icon(desktop::native_tray_icon(icon_variant)?)
            .with_menu(Box::new(menu))
            .build()
            .ok()?;
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let event = match event.id().as_ref() {
                "show" => Event::Show,
                "previous" => Event::Previous,
                "toggle" => Event::Toggle,
                "next" => Event::Next,
                "quit" => Event::Quit,
                _ => return,
            };
            let _ = sender.send(event);
        })));
        let events = iced::futures::stream::unfold(receiver, |mut receiver| async {
            receiver.recv().await.map(|event| (event, receiver))
        });
        Some((
            Self {
                icon,
                previous,
                toggle,
                next,
                playback: Playback {
                    icon: icon_variant,
                    ..Playback::default()
                },
            },
            Task::batch([
                Task::done(Event::Availability(true)),
                Task::run(events, std::convert::identity),
            ]),
        ))
    }

    pub fn update(&mut self, playback: Playback) {
        if self.playback == playback {
            return;
        }
        let icon_changed = self.playback.icon != playback.icon;
        self.playback = playback;
        if icon_changed {
            let _ = self.icon.set_icon(desktop::native_tray_icon(playback.icon));
        }
        self.previous.set_enabled(playback.can_go_back);
        self.next.set_enabled(playback.can_advance);
        self.toggle.set_enabled(playback.can_toggle);
        self.toggle.set_text(if playback.playing {
            "Пауза"
        } else {
            "Воспроизвести"
        });
    }
}

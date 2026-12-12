use std::time::Duration;

use iced::{Task, futures::SinkExt};
use ksni::{MenuItem, TrayMethods, menu::StandardItem};
use tokio::sync::{mpsc, watch};

use crate::desktop;
use super::{Event, Playback};

struct Tray {
    events: mpsc::UnboundedSender<Event>,
    playback: Playback,
}

impl Tray {
    fn item(label: &str, icon: &str, enabled: bool, action: Event) -> MenuItem<Self> {
        StandardItem {
            label: label.into(),
            icon_name: icon.into(),
            enabled,
            activate: Box::new(move |tray: &mut Self| {
                let _ = tray.events.send(action);
            }),
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        desktop::APP_ID.into()
    }

    fn title(&self) -> String {
        "fkmusic".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![desktop::tray_icon(self.playback.icon)]
    }

    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.events.send(Event::Show);
    }

    fn watcher_online(&self) {
        let _ = self.events.send(Event::Availability(true));
    }

    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        let _ = self.events.send(Event::Availability(false));
        true
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let (label, icon) = if self.playback.playing {
            ("Пауза", "media-playback-pause")
        } else {
            ("Воспроизвести", "media-playback-start")
        };
        vec![
            Self::item("Показать fkmusic", "window-restore", true, Event::Show),
            MenuItem::Separator,
            Self::item(
                "Предыдущий трек",
                "media-skip-backward",
                self.playback.can_go_back,
                Event::Previous,
            ),
            Self::item(label, icon, self.playback.can_toggle, Event::Toggle),
            Self::item(
                "Следующий трек",
                "media-skip-forward",
                self.playback.can_advance,
                Event::Next,
            ),
            MenuItem::Separator,
            Self::item("Выход", "application-exit", true, Event::Quit),
        ]
    }
}

pub fn start(mut playback: watch::Receiver<Playback>) -> Task<Event> {
    Task::run(
        iced::stream::channel(
            16,
            move |mut output: iced::futures::channel::mpsc::Sender<Event>| async move {
                let (events, mut receiver) = mpsc::unbounded_channel();
                let initial = *playback.borrow_and_update();
                let tray = Tray {
                    events,
                    playback: initial,
                };
                let Ok(Ok(handle)) =
                    tokio::time::timeout(Duration::from_secs(3), tray.spawn()).await
                else {
                    return;
                };
                if output.send(Event::Availability(true)).await.is_err() {
                    return;
                }
                loop {
                    tokio::select! {
                        event = receiver.recv() => {
                            let Some(event) = event else { break };
                            if output.send(event).await.is_err() {
                                break;
                            }
                        }
                        changed = playback.changed() => {
                            if changed.is_err() {
                                break;
                            }
                            let state = *playback.borrow_and_update();
                            let updated = tokio::time::timeout(Duration::from_secs(3), handle.update(|tray| {
                                tray.playback = state;
                            })).await;
                            if !matches!(updated, Ok(Some(()))) {
                                break;
                            }
                        }
                    }
                }
                let _ = output.send(Event::Availability(false)).await;
            },
        ),
        std::convert::identity,
    )
}

use std::time::{Duration, Instant};

use iced::Task;

use crate::{
    audio,
    desktop::{self, EnvironmentInfo, IconVariant},
    model::{
        AccentColor, AppIconChoice, BrowseSource, CloseBehavior, Platform, SEEK_STEP_OPTIONS,
        SettingsTab, ThemeBase, WaveSource,
    },
};

use super::{App, Message};

#[derive(Default)]
pub struct SettingsUi {
    #[cfg(target_os = "linux")]
    syncing_icon: bool,
    pub(super) window: Option<iced::window::Id>,
    pub(super) tab: SettingsTab,
    pub(super) audio_devices: Vec<audio::OutputDevice>,
    pub(super) audio_devices_loading: bool,
    pub(super) environment: Option<EnvironmentInfo>,
    pub(super) checking_environment: bool,
    pub(super) notice: Option<(String, bool)>,
}

#[derive(Clone)]
pub enum Action {
    Open(Option<SettingsTab>),
    SelectTab(SettingsTab),
    SetAudioDevice(Option<String>),
    RefreshAudioDevices,
    AudioDevicesLoaded(Vec<audio::OutputDevice>),
    SetRestoreLastTrack(bool),
    SetPreloadAdjacentTracks(bool),
    SetSleepTimer(Option<u8>),
    SetSeekStep(u32),
    SetDefaultSource(BrowseSource),
    ToggleFkWavePlatform(Platform),
    SetThemeBase(ThemeBase),
    SetAccent(AccentColor),
    SetIcon(AppIconChoice),
    SetAmbientBackdrop(bool),
    SetAnimations(bool),
    ToggleSidebar,
    SetCloseBehavior(CloseBehavior),
    OpenDataDir,
    ClearArtworkCache,
    CheckEnvironment,
    EnvironmentChecked(EnvironmentInfo),
    #[cfg(target_os = "linux")]
    IconSynced(IconVariant),
}

pub fn resolve_icon(choice: AppIconChoice, accent: AccentColor) -> IconVariant {
    match choice {
        AppIconChoice::MatchTheme => match accent {
            AccentColor::Crimson => IconVariant::Crimson,
            AccentColor::Violet => IconVariant::Violet,
            AccentColor::Blue => IconVariant::Blue,
            AccentColor::Emerald => IconVariant::Emerald,
            AccentColor::Amber => IconVariant::Amber,
            AccentColor::Coral => IconVariant::Coral,
        },
        AppIconChoice::Crimson => IconVariant::Crimson,
        AppIconChoice::Violet => IconVariant::Violet,
        AppIconChoice::Blue => IconVariant::Blue,
        AppIconChoice::Emerald => IconVariant::Emerald,
        AppIconChoice::Amber => IconVariant::Amber,
        AppIconChoice::Coral => IconVariant::Coral,
        AppIconChoice::Monochrome => IconVariant::Monochrome,
    }
}

fn action(action: Action) -> Message {
    Message::Settings(action)
}

pub fn scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("settings_content")
}

impl App {
    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_slide.as_ref().map_or_else(
            || super::transition::sidebar_width(self.settings.sidebar_collapsed),
            super::transition::SidebarSlide::width,
        )
    }

    pub(super) fn advance_sidebar(&mut self, now: std::time::Instant) {
        if let Some(slide) = &mut self.sidebar_slide
            && !slide.advance(self.settings.sidebar_collapsed, now)
        {
            self.sidebar_slide = None;
        }
    }

    pub(super) fn toggle_sidebar(&mut self, now: std::time::Instant) {
        let width = self.sidebar_width();
        self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
        self.sidebar_slide = self
            .settings
            .animations
            .then(|| super::transition::SidebarSlide::new(width, now));
        self.persist_settings();
    }

    pub(super) fn resolved_icon_variant(&self) -> IconVariant {
        resolve_icon(self.settings.icon, self.settings.accent)
    }

    pub(super) fn apply_icon_update(&mut self, variant: IconVariant) -> Task<Message> {
        desktop::apply_runtime_icon(variant);
        let mut tasks = Vec::new();
        for window in [self.window, self.settings_ui.window].into_iter().flatten() {
            if let Some(icon) = desktop::window_icon(variant) {
                tasks.push(iced::window::set_icon(window, icon));
            }
        }
        #[cfg(target_os = "linux")]
        tasks.push(self.sync_launcher_icon());
        Task::batch(tasks)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn sync_launcher_icon(&mut self) -> Task<Message> {
        if self.source.is_demo() || self.library.is_none() || self.settings_ui.syncing_icon {
            return Task::none();
        }
        self.settings_ui.syncing_icon = true;
        let variant = self.resolved_icon_variant();
        Task::perform(
            async move {
                if let Err(error) =
                    tokio::task::spawn_blocking(move || desktop::sync_installed_icon(variant)).await
                {
                    eprintln!("Сбой обновления значка fkmusic: {error}");
                }
            },
            move |()| action(Action::IconSynced(variant)),
        )
    }

    fn load_audio_devices(&mut self) -> Task<Message> {
        if self.settings_ui.audio_devices_loading {
            return Task::none();
        }
        self.settings_ui.audio_devices_loading = true;
        Task::perform(
            async {
                tokio::task::spawn_blocking(audio::output_devices)
                    .await
                    .unwrap_or_default()
            },
            |devices| action(Action::AudioDevicesLoaded(devices)),
        )
    }

    fn check_environment(&mut self) -> Task<Message> {
        if self.settings_ui.checking_environment {
            return Task::none();
        }
        self.settings_ui.checking_environment = true;
        Task::perform(
            async {
                tokio::task::spawn_blocking(desktop::check_environment)
                    .await
                    .unwrap_or_else(|_| desktop::check_environment())
            },
            |info| action(Action::EnvironmentChecked(info)),
        )
    }

    fn ensure_tab_data(&mut self) -> Task<Message> {
        match self.settings_ui.tab {
            SettingsTab::Playback => self.load_audio_devices(),
            SettingsTab::System if self.settings_ui.environment.is_none() => {
                self.check_environment()
            }
            _ => Task::none(),
        }
    }

    pub(super) fn open_settings_window(&mut self, tab: Option<SettingsTab>) -> Task<Message> {
        if let Some(tab) = tab {
            self.settings_ui.tab = tab;
        }
        self.settings_ui.notice = None;
        let data_task = self.ensure_tab_data();
        if let Some(id) = self.settings_ui.window {
            return Task::batch([iced::window::gain_focus(id), data_task]);
        }
        let (id, task) = iced::window::open(iced::window::Settings {
            size: iced::Size::new(760., 580.),
            min_size: Some(iced::Size::new(580., 440.)),
            position: iced::window::Position::Centered,
            icon: desktop::window_icon(self.resolved_icon_variant()),
            exit_on_close_request: false,
            ..Default::default()
        });
        #[cfg(target_os = "macos")]
        let task = task.then(desktop::place_settings_window);
        self.settings_ui.window = Some(id);
        Task::batch([task.discard(), data_task])
    }

    pub(super) fn settings_action(&mut self, message: Action) -> Task<Message> {
        match message {
            Action::Open(tab) => return self.open_settings_window(tab),
            Action::SelectTab(tab) => {
                self.settings_ui.tab = tab;
                self.settings_ui.notice = None;
                return Task::batch([
                    self.ensure_tab_data(),
                    iced::widget::operation::snap_to(
                        scroll_id(),
                        iced::widget::scrollable::RelativeOffset::START,
                    ),
                ]);
            }
            Action::SetAudioDevice(device) => {
                let normalized = device.filter(|name| !name.trim().is_empty());
                if self.settings.audio_device == normalized {
                    return Task::none();
                }
                self.settings.audio_device = normalized;
                self.persist_settings();
                if let Some(track) = self.track.clone() {
                    let position = self.player_position();
                    let paused = self.audio.as_ref().is_some_and(|audio| audio.paused());
                    // Drop the current audio sink so play() opens the newly selected device.
                    self.audio = None;
                    return self.play(track, position, paused, None);
                }
            }
            Action::RefreshAudioDevices => return self.load_audio_devices(),
            Action::AudioDevicesLoaded(devices) => {
                self.settings_ui.audio_devices = devices;
                self.settings_ui.audio_devices_loading = false;
            }
            Action::SetRestoreLastTrack(enabled) => {
                self.settings.restore_last_track = enabled;
                self.persist_settings();
            }
            Action::SetPreloadAdjacentTracks(enabled) => {
                self.settings.preload_adjacent_tracks = enabled;
                if !enabled {
                    self.preparations.clear();
                }
                self.persist_settings();
            }
            Action::SetSleepTimer(minutes) => {
                self.sleep_timer = minutes.map(|minutes| {
                    (minutes, Instant::now() + Duration::from_secs(u64::from(minutes) * 60))
                });
            }
            Action::SetSeekStep(step) => {
                if SEEK_STEP_OPTIONS.contains(&step) {
                    self.settings.seek_step_secs = step;
                    self.persist_settings();
                }
            }
            Action::SetDefaultSource(source) => {
                self.settings.default_source = source;
                if !self.source.is_demo() {
                    let wave: WaveSource = source.into();
                    self.settings.last_wave_source = Some(wave);
                    self.settings.last_library_source = Some(source);
                    self.settings.last_playlists_source = Some(source);
                    self.settings.last_search_source = Some(source);
                    self.wave_source = wave;
                    self.search_source = source;
                    self.library_source = source;
                    self.playlists_source = source;
                    if wave.is_fk() {
                        self.wave_tuning.ensure_fk();
                    }
                }
                self.persist_settings();
            }
            Action::ToggleFkWavePlatform(platform) => {
                if self.settings.fk_wave_has(platform) {
                    if !self.settings.can_toggle_fk_wave_platform(platform) {
                        self.settings_ui.notice = Some((
                            "Для общей волны fk нужно оставить минимум 2 площадки".into(),
                            true,
                        ));
                        return Task::none();
                    }
                    self.settings
                        .fk_wave_platforms
                        .retain(|item| *item != platform);
                } else {
                    self.settings.fk_wave_platforms.push(platform);
                    self.settings.fk_wave_platforms = Platform::ALL
                        .into_iter()
                        .filter(|item| self.settings.fk_wave_platforms.contains(item))
                        .collect();
                }
                if self.settings_ui.notice.as_ref().is_some_and(|(_, err)| *err) {
                    self.settings_ui.notice = None;
                }
                self.persist_settings();
            }
            Action::SetThemeBase(base) => {
                if self.settings.theme_base != base {
                    self.settings.theme_base = base;
                    self.persist_settings();
                }
            }
            Action::SetAccent(accent) => {
                if self.settings.accent != accent {
                    let previous_icon = self.resolved_icon_variant();
                    self.settings.accent = accent;
                    self.persist_settings();
                    let next_icon = self.resolved_icon_variant();
                    if previous_icon != next_icon {
                        return self.apply_icon_update(next_icon);
                    }
                }
            }
            Action::SetIcon(choice) => {
                if self.settings.icon != choice {
                    let previous_icon = self.resolved_icon_variant();
                    self.settings.icon = choice;
                    self.persist_settings();
                    let next_icon = self.resolved_icon_variant();
                    if previous_icon != next_icon {
                        return self.apply_icon_update(next_icon);
                    }
                }
            }
            Action::SetAmbientBackdrop(enabled) => {
                self.settings.ambient_backdrop = enabled;
                self.persist_settings();
            }
            Action::ToggleSidebar => self.toggle_sidebar(std::time::Instant::now()),
            Action::SetAnimations(enabled) => {
                self.settings.animations = enabled;
                if !enabled {
                    self.sidebar_slide = None;
                    self.player_transition = None;
                    self.page_transition = None;
                    self.track_slide = None;
                }
                self.persist_settings();
            }
            Action::SetCloseBehavior(behavior) => {
                self.settings.close_behavior = behavior;
                self.persist_settings();
            }
            Action::OpenDataDir => match desktop::data_dir().and_then(|dir| desktop::open_path(&dir))
            {
                Ok(()) => {
                    self.settings_ui.notice = Some(("Папка данных открыта".into(), false));
                }
                Err(error) => {
                    self.settings_ui.notice = Some((error, true));
                }
            },
            Action::ClearArtworkCache => {
                let removed = self.artwork.cached_count();
                self.artwork.clear();
                self.settings_ui.notice = Some((
                    if removed == 0 {
                        "Кэш обложек уже пуст".into()
                    } else {
                        format!("Очищено обложек из памяти: {removed}")
                    },
                    false,
                ));
            }
            Action::CheckEnvironment => return self.check_environment(),
            Action::EnvironmentChecked(info) => {
                self.settings_ui.environment = Some(info);
                self.settings_ui.checking_environment = false;
            }
            #[cfg(target_os = "linux")]
            Action::IconSynced(written) => {
                self.settings_ui.syncing_icon = false;
                // Apply only the latest choice if it changed during disk I/O.
                if written != self.resolved_icon_variant() {
                    return self.sync_launcher_icon();
                }
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod sleep_timer_tests {
    use super::*;

    #[test]
    fn timer_stops_once_and_ignores_late_stream_events() {
        let mut app = App::new(true);
        app.set_volume(0.);
        drop(app.play_tracks(crate::model::demo_tracks(), Some(0), None));
        drop(app.handle(action(Action::SetSleepTimer(Some(15)))));
        drop(app.handle(Message::Next));
        assert!(app.playback_view().playing);
        let generation = app.stream.generation();
        let (_, deadline) = app.sleep_timer.unwrap();
        drop(app.handle(Message::Tick(deadline - Duration::from_millis(1))));
        assert_eq!(app.stream.generation(), generation);
        drop(app.handle(Message::Tick(deadline)));
        assert!(app.sleep_timer_remaining().is_none());
        assert!(app.audio.is_none());
        let stopped = app.stream.generation();
        assert_ne!(stopped, generation);
        drop(app.handle(Message::StreamEnded(generation, Err("late".into()))));
        drop(app.handle(Message::Tick(deadline + Duration::from_secs(1))));
        assert_eq!(app.stream.generation(), stopped);
        assert!(!app.notice().is_some_and(|n| n.error));
    }

    #[test]
    fn replacing_and_cancelling_timer_prevents_stop() {
        let mut app = App::new(true);
        let generation = app.stream.generation();
        drop(app.handle(action(Action::SetSleepTimer(Some(15)))));
        let (_, first) = app.sleep_timer.unwrap();
        drop(app.handle(action(Action::SetSleepTimer(Some(30)))));
        drop(app.handle(Message::Tick(first)));
        assert_eq!(app.sleep_timer_remaining().unwrap().0, 30);
        drop(app.handle(action(Action::SetSleepTimer(None))));
        drop(app.handle(Message::Tick(first + Duration::from_secs(3600))));
        assert_eq!(app.stream.generation(), generation);
    }
}

use super::{BrowseSource, Platform, WaveSource};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Playback,
    Accounts,
    Appearance,
    System,
    Experimental,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 6] = [
        Self::Playback,
        Self::Accounts,
        Self::Appearance,
        Self::System,
        Self::Experimental,
        Self::About,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum ThemeBase {
    #[default]
    Dark,
    Oled,
    Light,
}

impl ThemeBase {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Oled, Self::Light];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum AccentColor {
    #[default]
    Crimson,
    Violet,
    Blue,
    Emerald,
    Amber,
    Coral,
}

impl AccentColor {
    pub const ALL: [Self; 6] = [
        Self::Crimson,
        Self::Violet,
        Self::Blue,
        Self::Emerald,
        Self::Amber,
        Self::Coral,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum AppIconChoice {
    #[default]
    MatchTheme,
    Crimson,
    Violet,
    Blue,
    Emerald,
    Amber,
    Coral,
    Monochrome,
}

impl AppIconChoice {
    pub const ALL: [Self; 8] = [
        Self::MatchTheme,
        Self::Crimson,
        Self::Violet,
        Self::Blue,
        Self::Emerald,
        Self::Amber,
        Self::Coral,
        Self::Monochrome,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum CloseBehavior {
    #[default]
    MinimizeToTray,
    Quit,
}

pub const SEEK_STEP_OPTIONS: [u32; 3] = [5, 10, 15];
pub const FK_WAVE_MIN_PLATFORMS: usize = 2;

fn default_true() -> bool {
    true
}

fn default_seek_step() -> u32 {
    5
}

fn default_fk_wave_platforms() -> Vec<Platform> {
    Platform::ALL.to_vec()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct AppSettings {
    pub audio_device: Option<String>,
    #[serde(default = "default_true")]
    pub restore_last_track: bool,
    #[serde(default = "default_seek_step")]
    pub seek_step_secs: u32,
    #[serde(default, alias = "default_platform")]
    pub default_source: BrowseSource,
    #[serde(default = "default_true")]
    pub preload_adjacent_tracks: bool,
    #[serde(default = "default_fk_wave_platforms")]
    pub fk_wave_platforms: Vec<Platform>,
    pub last_wave_source: Option<WaveSource>,
    pub last_library_source: Option<BrowseSource>,
    pub last_playlists_source: Option<BrowseSource>,
    pub last_search_source: Option<BrowseSource>,
    pub theme_base: ThemeBase,
    pub accent: AccentColor,
    pub icon: AppIconChoice,
    #[serde(default = "default_true")]
    pub ambient_backdrop: bool,
    #[serde(default = "default_true")]
    pub animations: bool,
    pub sidebar_collapsed: bool,
    pub close_behavior: CloseBehavior,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            audio_device: None,
            restore_last_track: true,
            seek_step_secs: 5,
            default_source: BrowseSource::Fk,
            preload_adjacent_tracks: true,
            fk_wave_platforms: default_fk_wave_platforms(),
            last_wave_source: None,
            last_library_source: None,
            last_playlists_source: None,
            last_search_source: None,
            theme_base: ThemeBase::Dark,
            accent: AccentColor::Crimson,
            icon: AppIconChoice::MatchTheme,
            ambient_backdrop: true,
            animations: true,
            sidebar_collapsed: false,
            close_behavior: CloseBehavior::MinimizeToTray,
        }
    }
}

impl AppSettings {
    pub fn sanitized(mut self) -> Self {
        if !SEEK_STEP_OPTIONS.contains(&self.seek_step_secs) {
            self.seek_step_secs = default_seek_step();
        }
        if self
            .audio_device
            .as_deref()
            .is_some_and(|name| name.trim().is_empty())
        {
            self.audio_device = None;
        }
        let mut platforms = Vec::with_capacity(Platform::ALL.len());
        for platform in Platform::ALL {
            if self.fk_wave_platforms.contains(&platform) {
                platforms.push(platform);
            }
        }
        if platforms.len() < FK_WAVE_MIN_PLATFORMS {
            platforms = default_fk_wave_platforms();
        }
        self.fk_wave_platforms = platforms;
        self
    }

    pub fn fk_wave_has(&self, platform: Platform) -> bool {
        self.fk_wave_platforms.contains(&platform)
    }

    pub fn can_toggle_fk_wave_platform(&self, platform: Platform) -> bool {
        !self.fk_wave_has(platform) || self.fk_wave_platforms.len() > FK_WAVE_MIN_PLATFORMS
    }
}

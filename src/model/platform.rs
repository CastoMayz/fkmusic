use serde::{Deserialize, Serialize};

pub const YOUTUBE_OWNER: &str = "youtube";
pub const SOUNDCLOUD_OWNER: &str = "soundcloud";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Deserialize, Serialize)]
pub enum Platform {
    #[default]
    Vk,
    YouTube,
    SoundCloud,
}

impl Platform {
    pub const ALL: [Self; 3] = [Self::Vk, Self::YouTube, Self::SoundCloud];

    pub fn is_vk(self) -> bool {
        self == Self::Vk
    }

    pub fn is_soundcloud(self) -> bool {
        self == Self::SoundCloud
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Vk => "ВК",
            Self::YouTube => "YouTube Music",
            Self::SoundCloud => "SoundCloud",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Deserialize, Serialize)]
pub enum WaveSource {
    #[default]
    Fk,
    Vk,
    YouTube,
    SoundCloud,
}

impl WaveSource {
    pub const ALL: [Self; 4] = [Self::Fk, Self::Vk, Self::YouTube, Self::SoundCloud];

    pub fn is_fk(self) -> bool {
        self == Self::Fk
    }

    pub fn is_vk(self) -> bool {
        self == Self::Vk
    }

    pub fn platform(self) -> Option<Platform> {
        match self {
            Self::Fk => None,
            Self::Vk => Some(Platform::Vk),
            Self::YouTube => Some(Platform::YouTube),
            Self::SoundCloud => Some(Platform::SoundCloud),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fk => "fk",
            Self::Vk => "ВК",
            Self::YouTube => "YouTube Music",
            Self::SoundCloud => "SoundCloud",
        }
    }

    pub fn started_label(self) -> &'static str {
        match self {
            Self::Fk => "fk волна запущена",
            Self::Vk => "VK Микс запущен",
            Self::YouTube => "Волна YouTube Music запущена",
            Self::SoundCloud => "Волна SoundCloud запущена",
        }
    }

    pub fn wave_label(self) -> &'static str {
        match self {
            Self::Fk => "fk волна",
            Self::Vk => "VK Микс",
            Self::YouTube => "YouTube Music",
            Self::SoundCloud => "SoundCloud",
        }
    }
}

impl From<Platform> for WaveSource {
    fn from(platform: Platform) -> Self {
        match platform {
            Platform::Vk => Self::Vk,
            Platform::YouTube => Self::YouTube,
            Platform::SoundCloud => Self::SoundCloud,
        }
    }
}

impl From<BrowseSource> for WaveSource {
    fn from(source: BrowseSource) -> Self {
        match source {
            BrowseSource::Fk => Self::Fk,
            BrowseSource::Vk => Self::Vk,
            BrowseSource::YouTube => Self::YouTube,
            BrowseSource::SoundCloud => Self::SoundCloud,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Deserialize, Serialize)]
pub enum BrowseSource {
    #[default]
    #[serde(alias = "Local")]
    Fk,
    Vk,
    YouTube,
    SoundCloud,
}

impl BrowseSource {
    pub const ALL: [Self; 4] = [Self::Fk, Self::Vk, Self::YouTube, Self::SoundCloud];

    pub fn is_fk(self) -> bool {
        self == Self::Fk
    }

    pub fn is_vk(self) -> bool {
        self == Self::Vk
    }

    pub fn is_youtube(self) -> bool {
        self == Self::YouTube
    }

    pub fn is_soundcloud(self) -> bool {
        self == Self::SoundCloud
    }

    pub fn platform(self) -> Option<Platform> {
        match self {
            Self::Fk => None,
            Self::Vk => Some(Platform::Vk),
            Self::YouTube => Some(Platform::YouTube),
            Self::SoundCloud => Some(Platform::SoundCloud),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fk => "fk",
            Self::Vk => "ВК",
            Self::YouTube => "YouTube Music",
            Self::SoundCloud => "SoundCloud",
        }
    }
}

impl From<Platform> for BrowseSource {
    fn from(platform: Platform) -> Self {
        match platform {
            Platform::Vk => Self::Vk,
            Platform::YouTube => Self::YouTube,
            Platform::SoundCloud => Self::SoundCloud,
        }
    }
}

use super::{Platform, SOUNDCLOUD_OWNER, YOUTUBE_OWNER};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Track {
    pub owner: String,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub seconds: u32,
    pub subtitle: Option<String>,
    pub artwork: Option<String>,
    #[serde(default, skip_serializing)]
    pub artwork_alternates: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<Box<VkPlaylist>>,
    pub vk_liked: Option<bool>,
    pub release_id: Option<String>,
    #[serde(default)]
    pub artists: Vec<VkArtist>,
    #[serde(default, skip_serializing)]
    pub playlist_item_id: Option<String>,
}

impl Track {
    pub fn same(&self, other: &Self) -> bool {
        self.owner == other.owner && self.id == other.id
    }

    pub fn is_youtube(&self) -> bool {
        self.owner == YOUTUBE_OWNER
    }

    pub fn is_soundcloud(&self) -> bool {
        self.owner == SOUNDCLOUD_OWNER
    }

    pub fn platform(&self) -> Platform {
        if self.is_youtube() {
            Platform::YouTube
        } else if self.is_soundcloud() {
            Platform::SoundCloud
        } else {
            Platform::Vk
        }
    }

    pub fn vk_key(&self) -> String {
        format!("{}_{}", self.owner, self.id)
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn byline(&self) -> String {
        self.subtitle.as_ref().map_or_else(
            || self.artist.clone(),
            |subtitle| format!("{} · {subtitle}", self.artist),
        )
    }

    pub fn artist_links(&self) -> Vec<VkArtist> {
        if self.artists.is_empty() && !self.artist.trim().is_empty() {
            return vec![VkArtist {
                id: None,
                name: self.artist.trim().into(),
                artwork: None,
                platform: self.platform(),
            }];
        }
        self.artists.clone()
    }

    pub fn enrich(&mut self, metadata: &Self) {
        if let Some(artwork) = &metadata.artwork {
            if Some(artwork) != self.artwork.as_ref() || !metadata.artwork_alternates.is_empty() {
                self.artwork_alternates
                    .clone_from(&metadata.artwork_alternates);
            }
            self.artwork = Some(artwork.clone());
        }
        if let Some(album) = &metadata.album {
            self.album = Some(album.clone());
        }
        self.subtitle = metadata.subtitle.clone().or(self.subtitle.take());
        self.vk_liked = metadata.vk_liked.or(self.vk_liked);
        self.release_id = metadata.release_id.clone().or(self.release_id.take());
        if !metadata.artists.is_empty() {
            self.artists.clone_from(&metadata.artists);
        }
    }

    pub fn thumbnail(&self) -> Option<(&str, &[String])> {
        Some((self.artwork.as_deref()?, &self.artwork_alternates))
    }

    pub fn is_snippet(&self) -> bool {
        has_snippet_marker(&self.title) || self.subtitle.as_deref().is_some_and(has_snippet_marker)
    }

    pub(crate) fn valid(&self) -> bool {
        self.owner.parse::<i64>().is_ok() && self.id.parse::<i64>().is_ok()
    }
}

pub fn has_snippet_marker(input: &str) -> bool {
    let lower = input.to_lowercase().replace('ё', "е");
    lower
        .split(|ch: char| !ch.is_alphabetic())
        .any(|word| matches!(word, "snippet" | "сниппет" | "снипет"))
}

#[derive(Clone, Deserialize)]
pub struct AccountProfile {
    pub name: String,
    pub artwork: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct LibraryPage {
    pub tracks: Vec<Track>,
    pub next_offset: Option<u32>,
    pub total: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct VkPlaylist {
    pub owner: String,
    pub id: String,
    pub title: String,
    pub access_key: Option<String>,
    pub description: Option<String>,
    pub artwork: Option<String>,
    pub subtitle: Option<String>,
    pub count: Option<u32>,
    pub year: Option<u32>,
    pub kind: Option<String>,
    pub editable: Option<bool>,
}

impl VkPlaylist {
    pub fn is_youtube(&self) -> bool {
        self.owner == YOUTUBE_OWNER
    }

    pub fn is_soundcloud(&self) -> bool {
        self.owner == SOUNDCLOUD_OWNER
    }

    pub fn platform(&self) -> Platform {
        if self.is_youtube() {
            Platform::YouTube
        } else if self.is_soundcloud() {
            Platform::SoundCloud
        } else {
            Platform::Vk
        }
    }

    pub fn same(&self, other: &Self) -> bool {
        self.owner == other.owner && self.id == other.id
    }

    pub fn is_album(&self) -> bool {
        self.kind.as_deref() == Some("album")
    }
}

#[derive(Clone, Deserialize)]
pub struct PlaylistPage {
    pub items: Vec<VkPlaylist>,
    pub next_offset: Option<u32>,
    pub total: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct VkArtist {
    pub id: Option<String>,
    pub name: String,
    pub artwork: Option<String>,
    #[serde(default)]
    pub platform: Platform,
}

impl VkArtist {
    pub fn is_soundcloud(&self) -> bool {
        self.platform == Platform::SoundCloud
    }
}

#[derive(Clone, Deserialize)]
pub struct ArtistPage {
    pub artist: VkArtist,
    pub bio: Option<String>,
    pub releases: Vec<VkPlaylist>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    Tracks,
    Artists,
    Playlists,
}

#[derive(Clone)]
pub enum SearchResults {
    Tracks(Vec<Track>),
    Artists(Vec<VkArtist>),
    Playlists(Vec<VkPlaylist>),
}

#[derive(Clone, Deserialize)]
pub struct FavoriteChange {
    pub liked: bool,
    pub owned_copy: Option<String>,
    #[serde(default)]
    pub removed: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct DislikedTrack {
    pub remote: bool,
    pub track_key: String,
    pub track: Track,
}

#[derive(Clone)]
pub enum PlaylistChange {
    Create(String),
    Add {
        playlist_id: String,
        track_id: String,
    },
    Remove {
        playlist: VkPlaylist,
        track: Box<Track>,
    },
    Rename {
        playlist: VkPlaylist,
        title: String,
    },
    Delete {
        playlist: VkPlaylist,
    },
}

#[derive(Clone)]
pub enum PlaylistPrompt {
    RenameLocal { id: i64, name: String },
    DeleteLocal { id: i64 },
    RenameRemote { playlist: VkPlaylist, name: String },
    DeleteRemote { playlist: VkPlaylist },
}

pub fn demo_tracks() -> Vec<Track> {
    [
        ("no one", "ONDA ANDAR", "demo:wonderland33"),
        ("Come As You Are", "Nirvana", "demo:come-as-you-are"),
        ("Memories (feat. Kid Cudi)", "David Guetta", "demo:memories"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (title, artist, cover))| Track {
        owner: "0".into(),
        id: index.to_string(),
        title: title.into(),
        artist: artist.into(),
        seconds: 24,
        subtitle: None,
        artwork: Some(cover.into()),
        artwork_alternates: Vec::new(),
        album: None,
        vk_liked: None,
        release_id: None,
        artists: vec![VkArtist {
            id: Some(format!("demo-{index}")),
            name: artist.into(),
            artwork: Some(cover.into()),
            platform: Platform::Vk,
        }],
        playlist_item_id: None,
    })
    .collect()
}

pub(crate) fn demo_playlist(id: &str, title: &str, album: bool) -> VkPlaylist {
    VkPlaylist {
        owner: "0".into(),
        id: id.into(),
        title: title.into(),
        access_key: None,
        description: None,
        artwork: None,
        subtitle: None,
        count: Some(3),
        year: None,
        kind: album.then(|| "album".into()),
        editable: None,
    }
}

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use url::Url;

pub const YOUTUBE_OWNER: &str = "youtube";
pub const SOUNDCLOUD_OWNER: &str = "soundcloud";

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

#[derive(Clone, Deserialize, Serialize)]
pub enum PlaybackCollection {
    Online(Box<VkPlaylist>),
    Local(i64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Line {
    pub text: String,
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Lyrics {
    pub source: String,
    pub lines: Vec<Line>,
    pub url: Option<String>,
}

impl Lyrics {
    pub(crate) fn prepared(mut self) -> Option<Self> {
        self.lines.truncate(600);
        for line in &mut self.lines {
            line.text = line.text.trim().chars().take(1000).collect();
        }
        let timed = self.timed();
        if timed {
            self.lines.retain(|line| line.start_ms.is_some());
            self.lines.sort_by_key(|line| line.start_ms);
        }
        if !timed {
            while self.lines.last().is_some_and(|line| line.text.is_empty()) {
                self.lines.pop();
            }
        }
        (!self.lines.is_empty()).then_some(self)
    }

    pub fn timed(&self) -> bool {
        self.lines
            .iter()
            .any(|line| line.start_ms.is_some() && !line.text.is_empty())
    }

    pub fn line_at(&self, position: Duration) -> Option<usize> {
        let ms = u64::try_from(position.as_millis()).unwrap_or(u64::MAX);
        let index = self.last_started(ms)?;
        let line = &self.lines[index];
        (!line.text.is_empty() && line.end_ms.is_none_or(|end| ms < end)).then_some(index)
    }

    pub fn last_started(&self, ms: u64) -> Option<usize> {
        self.lines
            .partition_point(|line| line.start_ms.is_some_and(|start| start <= ms))
            .checked_sub(1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Search,
    Music,
    Playlists,
    Detail,
    Library(Option<i64>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayerScreen {
    #[default]
    Library,
    Track,
    Queue {
        from_track: bool,
    },
    Lyrics {
        from_track: bool,
    },
}

#[derive(Clone, Copy)]
pub enum SkipDirection {
    Forward,
    Backward,
}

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
            Self::Fk => "fk (Общая)",
            Self::Vk => "ВК",
            Self::YouTube => "YouTube Music",
            Self::SoundCloud => "SoundCloud",
        }
    }

    pub fn wave_label(self) -> &'static str {
        match self {
            Self::Fk => "Общая",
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
            Self::Fk => "fk (Общая)",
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

#[derive(Clone, Debug)]
pub struct DislikedTrack {
    pub track_key: String,
    pub track: Track,
}

#[derive(Clone, Debug, Default)]
pub struct WaveTaste {
    pub artist_scores: HashMap<String, f32>,
    pub cooldown_keys: HashSet<String>,
    pub disliked_keys: HashSet<String>,
    pub disliked_artist_counts: HashMap<String, usize>,
    pub seeds: Vec<Track>,
}

pub fn normalize_artist(raw: &str) -> String {
    let lower = raw.trim().to_lowercase().replace('ё', "е");
    let stripped = strip_bracketed_all(&lower);
    let mut head = stripped.as_str();
    for marker in [
        " feat.",
        " feat ",
        " ft.",
        " ft ",
        " featuring ",
        " prod. by",
        " prod by",
        " prod.",
        " x ",
        " × ",
        ",",
        "&",
        ";",
    ] {
        if let Some(pos) = head.find(marker) {
            head = &head[..pos];
        }
    }
    clean_words(head)
}

pub fn normalize_title_and_version(raw: &str) -> (String, u8) {
    let lower = raw.trim().to_lowercase().replace('ё', "е");
    let version_bits = detect_version_bits(&lower);
    let without_brackets = strip_noise_or_version_brackets(&lower);
    let mut head = without_brackets.as_str();
    for marker in [" feat.", " feat ", " ft.", " ft ", " featuring ", " prod. by", " prod."] {
        if let Some(pos) = head.find(marker) {
            head = &head[..pos];
        }
    }
    let mut words: Vec<&str> = Vec::new();
    let cleaned = clean_words(head);
    for token in cleaned.split_whitespace() {
        words.push(token);
    }
    // Strip trailing noise/version tokens so "Song - Live" and "Song (Live)" match.
    while let Some(&last) = words.last() {
        if is_trailing_noise_token(last) || is_version_token(last) {
            words.pop();
        } else {
            break;
        }
    }
    // Also strip known multi-word trailing tails like "official music video", "sped up", "speed up".
    let result = if words.is_empty() {
        cleaned
    } else {
        words.join(" ")
    };
    (result, version_bits)
}

pub fn canonical_track_key(track: &Track) -> String {
    let artist = normalize_artist(&track.artist);
    let (title, version_bits) = normalize_title_and_version(&track.title);
    if artist.is_empty() || title.is_empty() {
        return String::new();
    }
    format!("{artist}|{title}|{version_bits}")
}

pub fn tracks_equivalent(a: &Track, b: &Track) -> bool {
    if a.same(b) {
        return true;
    }
    let artist_a = normalize_artist(&a.artist);
    let artist_b = normalize_artist(&b.artist);
    if artist_a.is_empty() || artist_a != artist_b {
        return false;
    }
    let (title_a, bits_a) = normalize_title_and_version(&a.title);
    let (title_b, bits_b) = normalize_title_and_version(&b.title);
    if title_a.is_empty() || title_a != title_b || bits_a != bits_b {
        return false;
    }
    if a.seconds > 0 && b.seconds > 0 {
        a.seconds.abs_diff(b.seconds) <= 8
    } else {
        true
    }
}

pub fn deduplicate_tracks(tracks: Vec<Track>, priority: &[Platform]) -> Vec<Track> {
    let rank = |platform: Platform| {
        priority
            .iter()
            .position(|item| *item == platform)
            .unwrap_or(usize::MAX)
    };
    let mut out: Vec<Track> = Vec::with_capacity(tracks.len());
    for candidate in tracks {
        if let Some(existing) = out
            .iter_mut()
            .find(|existing| tracks_equivalent(existing, &candidate))
        {
            if rank(candidate.platform()) < rank(existing.platform()) {
                *existing = candidate;
            }
        } else {
            out.push(candidate);
        }
    }
    out
}

fn strip_bracketed_all(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut depth_round = 0usize;
    let mut depth_square = 0usize;
    for ch in input.chars() {
        match ch {
            '(' => depth_round += 1,
            ')' if depth_round > 0 => depth_round -= 1,
            '[' => depth_square += 1,
            ']' if depth_square > 0 => depth_square -= 1,
            _ if depth_round == 0 && depth_square == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn strip_noise_or_version_brackets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch == '(' || ch == '[' {
            let close = if ch == '(' { ')' } else { ']' };
            let mut inner = String::new();
            let mut closed = false;
            for (_, next_ch) in chars.by_ref() {
                if next_ch == close {
                    closed = true;
                    break;
                }
                inner.push(next_ch);
            }
            if !closed || !bracket_has_noise_or_version(&inner) {
                out.push(' ');
                out.push_str(&inner);
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn bracket_has_noise_or_version(inner: &str) -> bool {
    let cleaned = clean_words(inner);
    if cleaned.is_empty() {
        return true;
    }
    if detect_version_bits(inner) != 0 {
        return true;
    }
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    if tokens.first().is_some_and(|first| {
        matches!(*first, "feat" | "ft" | "featuring" | "prod" | "with")
    }) {
        return true;
    }
    tokens.iter().any(|token| is_trailing_noise_token(token))
}

fn detect_version_bits(input: &str) -> u8 {
    let cleaned = clean_words(input);
    let mut bits = 0u8;
    let mut prev = "";
    for token in cleaned.split_whitespace() {
        if matches!(token, "remix" | "ремикс" | "rmx" | "vip") {
            bits |= 1 << 0;
        }
        if matches!(token, "live" | "лайв" | "концерт") {
            bits |= 1 << 1;
        }
        if token == "acoustic" || token.starts_with("акустик") {
            bits |= 1 << 2;
        }
        if matches!(token, "slowed" | "reverb" | "nightcore")
            || (token == "up" && matches!(prev, "sped" | "speed"))
        {
            bits |= 1 << 3;
        }
        if matches!(token, "cover" | "кавер") {
            bits |= 1 << 4;
        }
        if matches!(
            token,
            "instrumental" | "инструментал" | "минус" | "minus" | "karaoke" | "караоке"
        ) {
            bits |= 1 << 5;
        }
        if matches!(token, "demo" | "демо") {
            bits |= 1 << 6;
        }
        prev = token;
    }
    bits
}

fn is_version_token(token: &str) -> bool {
    matches!(
        token,
        "remix"
            | "ремикс"
            | "rmx"
            | "vip"
            | "live"
            | "лайв"
            | "концерт"
            | "acoustic"
            | "slowed"
            | "sped"
            | "speed"
            | "up"
            | "reverb"
            | "nightcore"
            | "cover"
            | "кавер"
            | "instrumental"
            | "инструментал"
            | "минус"
            | "minus"
            | "karaoke"
            | "караоке"
            | "demo"
            | "демо"
            | "version"
            | "версия"
            | "edit"
    ) || token.starts_with("акустик")
}

fn is_trailing_noise_token(token: &str) -> bool {
    matches!(
        token,
        "official"
            | "video"
            | "audio"
            | "music"
            | "lyric"
            | "lyrics"
            | "remaster"
            | "remastered"
            | "explicit"
            | "clean"
            | "hd"
            | "4k"
            | "visualizer"
            | "clip"
            | "клип"
            | "премьера"
            | "radio"
    )
}

fn clean_words(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_space = true;
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WaveOption {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct WaveCategory {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub multi: bool,
    pub options: Vec<WaveOption>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WaveSettings {
    #[serde(default)]
    pub mix_id: Option<String>,
    #[serde(default)]
    pub categories: Vec<WaveCategory>,
}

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

pub(crate) fn checked_artwork(raw: &str) -> Option<Url> {
    checked_url_for(
        raw,
        &[
            "vkuserphoto.ru",
            "vkuserphoto.com",
            "ytimg.com",
            "ggpht.com",
            "googleusercontent.com",
            "sndcdn.com",
        ],
    )
}

pub(crate) fn checked_url(raw: &str) -> Option<Url> {
    checked_url_for(raw, &[])
}

fn checked_url_for(raw: &str, additional_domains: &[&str]) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    let trusted = [
        "vk.com",
        "vk.ru",
        "vkuseraudio.ru",
        "vkuseraudio.com",
        "vkuseraudio.net",
        "userapi.com",
        "vk-cdn.net",
        "vkuser.net",
        "okcdn.ru",
    ];
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && trusted
            .into_iter()
            .chain(additional_domains.iter().copied())
            .any(|base| {
                host == base
                    || host
                        .strip_suffix(base)
                        .is_some_and(|left| left.ends_with('.'))
            }))
    .then_some(url)
}

pub fn demo_tracks() -> Vec<Track> {
    ["Синий час", "Медленный свет", "После дождя"]
        .into_iter()
        .enumerate()
        .map(|(index, title)| Track {
            owner: "0".into(),
            id: index.to_string(),
            title: title.into(),
            artist: "Тестовые сигналы".into(),
            seconds: 24,
            subtitle: None,
            artwork: None,
            artwork_alternates: Vec::new(),
            album: None,
            vk_liked: None,
            release_id: None,
            artists: vec![VkArtist {
                id: Some("demo".into()),
                name: "Тестовые сигналы".into(),
                artwork: None,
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
        subtitle: album.then(|| "Тестовые сигналы".into()),
        count: Some(3),
        year: album.then_some(2026),
        kind: album.then(|| "album".into()),
        editable: None,
    }
}

pub fn unified_wave_settings() -> WaveSettings {
    wave_settings_template(
        None,
        &[
            ("energetic", "Бодро"),
            ("happy", "Весело"),
            ("calm", "Спокойно"),
            ("sad", "Грустно"),
            ("focus", "Фокус"),
        ],
    )
}

pub(crate) fn demo_wave_settings() -> WaveSettings {
    wave_settings_template(
        Some("vk_mix".into()),
        &[
            ("energetic", "Бодро"),
            ("happy", "Весело"),
            ("calm", "Спокойно"),
            ("sad", "Грустно"),
        ],
    )
}

fn wave_settings_template(mix_id: Option<String>, moods: &[(&str, &str)]) -> WaveSettings {
    let option = |id: &str, title: &str| WaveOption {
        id: id.into(),
        title: title.into(),
        selected: false,
    };
    WaveSettings {
        mix_id,
        categories: vec![
            WaveCategory {
                id: "mood".into(),
                title: "Настроение".into(),
                multi: false,
                options: moods
                    .iter()
                    .map(|(id, title)| option(id, title))
                    .collect(),
            },
            WaveCategory {
                id: "diversity".into(),
                title: "Узнаваемость".into(),
                multi: false,
                options: vec![
                    option("favorite", "Любимое"),
                    option("familiar", "Знакомое"),
                    option("discovery", "Новое"),
                ],
            },
            WaveCategory {
                id: "language".into(),
                title: "Язык".into(),
                multi: false,
                options: vec![
                    option("ru", "Русский"),
                    option("foreign", "Иностранный"),
                    option("instrumental", "Без слов"),
                ],
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_track(owner: &str, id: &str, artist: &str, title: &str, seconds: u32) -> Track {
        Track {
            owner: owner.into(),
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            seconds,
            subtitle: None,
            artwork: None,
            artwork_alternates: Vec::new(),
            album: None,
            vk_liked: None,
            release_id: None,
            artists: Vec::new(),
            playlist_item_id: None,
        }
    }

    #[test]
    fn track_normalization_strips_noise_and_preserves_versions() {
        assert_eq!(normalize_artist("Ёжик feat. Гость (2025)"), "ежик");
        assert_eq!(normalize_artist("Artist A & Artist B"), "artist a");

        assert_eq!(
            normalize_title_and_version("Синий час (Official Music Video)"),
            ("синий час".into(), 0)
        );
        assert_eq!(
            normalize_title_and_version("Синий час [Explicit]"),
            ("синий час".into(), 0)
        );
        assert_eq!(
            normalize_title_and_version("Track (Club Remix)"),
            ("track".into(), 1)
        );
        assert_eq!(
            normalize_title_and_version("Track - Live"),
            ("track".into(), 2)
        );
        assert_ne!(
            normalize_title_and_version("Track").1,
            normalize_title_and_version("Track (Slowed & Reverb)").1
        );
        assert_eq!(
            normalize_title_and_version("Deliver Me").1,
            0,
            "live inside deliver must not trigger version flag"
        );
        assert_eq!(
            canonical_track_key(&test_track("1", "1", "", "Only Title", 10)),
            ""
        );
        assert_eq!(
            canonical_track_key(&test_track("1", "2", "Only Artist", "", 10)),
            ""
        );
    }

    #[test]
    fn deduplicate_tracks_respects_platform_priority_and_duration() {
        let yt = test_track(YOUTUBE_OWNER, "yt1", "Артист", "Тёплый свет (Official Audio)", 184);
        let vk = test_track("1", "10", "Артист feat. Другой", "Теплый свет", 181);
        let remix = test_track("soundcloud", "sc1", "Артист", "Тёплый свет (Remix)", 182);
        let long_diff = test_track(YOUTUBE_OWNER, "yt2", "Артист", "Тёплый свет", 250);

        assert!(tracks_equivalent(&yt, &vk));
        assert!(!tracks_equivalent(&yt, &remix));
        assert!(!tracks_equivalent(&yt, &long_diff));

        let deduped = deduplicate_tracks(
            vec![yt, vk.clone(), remix.clone(), long_diff.clone()],
            &[Platform::Vk, Platform::YouTube, Platform::SoundCloud],
        );
        assert_eq!(deduped.len(), 3);
        assert!(deduped[0].same(&vk));
        assert!(deduped[1].same(&remix));
        assert!(deduped[2].same(&long_diff));
    }

    #[test]
    fn old_app_settings_json_deserializes_with_aliases_and_defaults() {
        let legacy = r#"{
            "audio_device": null,
            "restore_last_track": false,
            "seek_step_secs": 10,
            "default_platform": "YouTube",
            "theme_base": "Oled",
            "accent": "Blue",
            "icon": "MatchTheme",
            "ambient_backdrop": true,
            "animations": false,
            "close_behavior": "Quit"
        }"#;
        let parsed: AppSettings = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.default_source, BrowseSource::YouTube);
        assert!(parsed.preload_adjacent_tracks);
        assert_eq!(parsed.last_wave_source, None);
        assert_eq!(parsed.last_library_source, None);
        assert_eq!(parsed.last_playlists_source, None);
        assert_eq!(parsed.last_search_source, None);
        assert!(!parsed.restore_last_track);
        assert_eq!(parsed.seek_step_secs, 10);
        assert_eq!(parsed.fk_wave_platforms, Platform::ALL);

        let local_legacy = r#"{"default_platform": "Local"}"#;
        let parsed_local: AppSettings = serde_json::from_str(local_legacy).unwrap();
        assert_eq!(parsed_local.default_source, BrowseSource::Fk);
        assert_eq!(parsed_local.fk_wave_platforms, Platform::ALL);
    }

    #[test]
    fn track_is_snippet_matches_word_boundaries_only() {
        let mut track = test_track("1", "1", "Artist", "Intro (Snippet)", 40);
        assert!(track.is_snippet());

        track.title = "Сниппет альбома".into();
        assert!(track.is_snippet());

        track.title = "Новый снипет — 2025".into();
        assert!(track.is_snippet());

        track.title = "Обычный трек".into();
        track.subtitle = Some("Snippet".into());
        assert!(track.is_snippet());

        track.title = "Sniper".into();
        track.subtitle = Some("Snip Version".into());
        assert!(!track.is_snippet());
    }

    #[test]
    fn fk_wave_platforms_sanitize_order_duplicates_and_min_two() {
        let reordered = AppSettings {
            fk_wave_platforms: vec![
                Platform::SoundCloud,
                Platform::Vk,
                Platform::SoundCloud,
            ],
            ..AppSettings::default()
        }
        .sanitized();
        assert_eq!(
            reordered.fk_wave_platforms,
            vec![Platform::Vk, Platform::SoundCloud]
        );
        assert!(reordered.fk_wave_has(Platform::Vk));
        assert!(!reordered.fk_wave_has(Platform::YouTube));
        assert!(!reordered.can_toggle_fk_wave_platform(Platform::Vk));
        assert!(reordered.can_toggle_fk_wave_platform(Platform::YouTube));

        let too_few = AppSettings {
            fk_wave_platforms: vec![Platform::YouTube],
            ..AppSettings::default()
        }
        .sanitized();
        assert_eq!(too_few.fk_wave_platforms, Platform::ALL);
    }
}

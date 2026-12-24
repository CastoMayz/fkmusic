pub mod soundcloud;
pub mod wave;

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    process::Stdio,
    sync::{Arc, Mutex as StateMutex, RwLock},
    time::{Duration, Instant},
};

use iced::futures::{SinkExt, channel::mpsc::Sender};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Mutex, mpsc},
};
use url::Url;

use crate::{
    desktop,
    keyring::{self, AccountKind},
    model::{
        AccountProfile, ArtistPage, FavoriteChange, LibraryPage, Lyrics, Platform, PlaylistChange,
        PlaylistPage, SearchKind, SearchResults, Track, VkArtist, VkPlaylist, WaveCategory,
        WaveSettings, checked_url, demo_playlist, demo_tracks, demo_wave_settings,
    },
    youtube,
};

const STREAM_ADDRESS_LIFETIME: Duration = Duration::from_secs(90);
const RECENT_STREAMS: usize = 32;
const MUSIC_KEY_LIFETIME: Duration = Duration::from_secs(120);
const VK_REQUEST_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone)]
pub struct Session {
    credentials: Value,
    web: bool,
    streams: Arc<StreamCache>,
    music_access: Arc<Mutex<Option<MusicAccess>>>,
}

struct MusicAccess {
    key: Arc<str>,
    expires: Instant,
}

#[derive(Default)]
struct StreamCache(StateMutex<VecDeque<RecentStream>>);

struct RecentStream {
    key: (String, String),
    expires: Instant,
    addresses: Vec<Url>,
}

impl Session {
    fn web(credentials: Value) -> Self {
        Self {
            credentials: json!({"web_session": credentials}),
            web: true,
            streams: Arc::default(),
            music_access: Arc::default(),
        }
    }
}

impl StreamCache {
    fn cached_stream(&self, track: &Track, minimum: Duration) -> Vec<Url> {
        let now = Instant::now();
        let mut streams = self.0.lock().expect("stream address lock");
        streams.retain(|entry| entry.expires > now);
        streams
            .iter()
            .find(|entry| {
                entry.key.0 == track.owner
                    && entry.key.1 == track.id
                    && entry.expires.duration_since(now) > minimum
            })
            .map(|entry| entry.addresses.clone())
            .unwrap_or_default()
    }

    fn remember_stream(&self, track: &Track, addresses: &[Url]) {
        let now = Instant::now();
        let mut streams = self.0.lock().expect("stream address lock");
        streams.retain(|entry| {
            entry.expires > now && (entry.key.0 != track.owner || entry.key.1 != track.id)
        });
        streams.push_front(RecentStream {
            key: (track.owner.clone(), track.id.clone()),
            expires: now + STREAM_ADDRESS_LIFETIME,
            addresses: addresses.to_vec(),
        });
        streams.truncate(RECENT_STREAMS);
    }

    fn prefer_stream(&self, track: &Track, address: &Url) {
        let mut streams = self.0.lock().expect("stream address lock");
        if let Some(entry) = streams
            .iter_mut()
            .find(|entry| entry.key.0 == track.owner && entry.key.1 == track.id)
            && let Some(index) = entry.addresses.iter().position(|url| url == address)
        {
            let address = entry.addresses.remove(index);
            entry.addresses.insert(0, address);
        }
    }
}

#[derive(Clone)]
pub enum Source {
    Vk(Vk),
    Demo,
}

#[derive(Clone, Default)]
pub struct Vk(Arc<VkState>);

const WAVE_SETTINGS_CACHE_TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
struct VkState {
    session: RwLock<Option<Arc<Session>>>,
    request: Mutex<()>,
    youtube_streams: StreamCache,
    youtube_direct: youtube::DirectPlayer,
    soundcloud_streams: StreamCache,
    soundcloud_token: RwLock<Option<String>>,
    wave_settings_cache: RwLock<HashMap<Platform, (Instant, WaveSettings)>>,
}

#[derive(Clone)]
pub enum AuthEvent {
    Qr { url: String, expires_in: u64 },
    Status(String),
    Challenge(String),
    Done(Result<Session, String>),
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Reply {
    Challenge {
        prompt: String,
    },
    Qr {
        url: String,
        expires_in: u64,
    },
    Status {
        message: String,
    },
    Session {
        #[serde(default)]
        token: String,
        #[serde(default)]
        agent: String,
        web_session: Option<Value>,
    },
    Tracks {
        tracks: Vec<Track>,
        web_session: Option<Value>,
    },
    MixSettings {
        mix_id: Option<String>,
        categories: Vec<WaveCategory>,
        web_session: Option<Value>,
    },
    LibraryPage {
        #[serde(flatten)]
        page: LibraryPage,
        web_session: Option<Value>,
    },
    Playlists {
        #[serde(flatten)]
        page: PlaylistPage,
        web_session: Option<Value>,
    },
    PlaylistChanged {
        web_session: Option<Value>,
    },
    Artist {
        #[serde(flatten)]
        page: ArtistPage,
        web_session: Option<Value>,
    },
    Artists {
        items: Vec<VkArtist>,
        web_session: Option<Value>,
    },
    Profile {
        #[serde(flatten)]
        profile: AccountProfile,
        web_session: Option<Value>,
    },
    MusicAccess {
        key: String,
        web_session: Option<Value>,
    },
    MusicKeyRejected,
    Lyrics {
        lyrics: Option<Lyrics>,
        web_session: Option<Value>,
    },
    Favorite {
        #[serde(flatten)]
        change: FavoriteChange,
        web_session: Option<Value>,
    },
    Dislike {
        disliked: bool,
        web_session: Option<Value>,
    },
    Stream {
        url: Option<String>,
        #[serde(default)]
        urls: Vec<String>,
        track: Option<Track>,
        web_session: Option<Value>,
    },
    Error {
        message: String,
    },
    Expired,
}

impl Source {
    pub fn vk() -> Self {
        Self::Vk(Vk::default())
    }
    pub fn is_demo(&self) -> bool {
        matches!(self, Self::Demo)
    }
    pub fn online(&self) -> bool {
        match self {
            Self::Demo => true,
            Self::Vk(vk) => vk.session().is_some(),
        }
    }
    pub fn disconnect(&self) {
        if let Self::Vk(vk) = self {
            vk.replace(None);
            self.invalidate_wave_settings(Platform::Vk);
        }
    }

    pub fn set_soundcloud_token(&self, token: Option<String>) {
        if let Self::Vk(vk) = self {
            *vk.0
                .soundcloud_token
                .write()
                .expect("soundcloud token lock") = token;
            self.invalidate_wave_settings(Platform::SoundCloud);
        }
    }

    pub fn invalidate_wave_settings(&self, platform: Platform) {
        if let Self::Vk(vk) = self {
            vk.0.wave_settings_cache
                .write()
                .expect("wave settings cache lock")
                .remove(&platform);
        }
    }

    pub fn has_soundcloud(&self) -> bool {
        match self {
            Self::Vk(vk) => vk
                .0
                .soundcloud_token
                .read()
                .expect("soundcloud token lock")
                .is_some(),
            Self::Demo => false,
        }
    }

    fn soundcloud_token(&self) -> Option<String> {
        match self {
            Self::Vk(vk) => vk
                .0
                .soundcloud_token
                .read()
                .expect("soundcloud token lock")
                .clone(),
            Self::Demo => None,
        }
    }

    pub async fn soundcloud_connect(
        &self,
        raw: Option<String>,
    ) -> Result<Option<soundcloud::Connection>, String> {
        match raw {
            Some(raw) => soundcloud::connect(raw).await.map(Some),
            None => soundcloud::browser_login().await,
        }
    }

    pub async fn soundcloud_restore(
        &self,
        session: Value,
    ) -> Result<soundcloud::Connection, String> {
        soundcloud::restore(session).await
    }

    pub async fn forget_soundcloud_profile(&self) -> Result<(), String> {
        soundcloud::forget_login_profile().await
    }

    pub async fn soundcloud_library(
        &self,
        user_id: String,
        offset: u32,
    ) -> Result<LibraryPage, String> {
        let token = self
            .soundcloud_token()
            .ok_or_else(|| soundcloud::LOGIN_REQUIRED.to_owned())?;
        soundcloud::library(token, user_id, offset).await
    }

    pub async fn soundcloud_playlists(&self, user_id: String) -> Result<PlaylistPage, String> {
        let token = self
            .soundcloud_token()
            .ok_or_else(|| soundcloud::LOGIN_REQUIRED.to_owned())?;
        soundcloud::playlists(token, user_id).await
    }

    pub async fn soundcloud_liked_ids(&self) -> Result<Vec<String>, String> {
        let token = self
            .soundcloud_token()
            .ok_or_else(|| soundcloud::LOGIN_REQUIRED.to_owned())?;
        soundcloud::liked_ids(token).await
    }

    pub async fn restore_saved_session(&self) -> Result<Option<Session>, String> {
        let Self::Vk(vk) = self else { return Ok(None) };
        let _request = vk.0.request.lock().await;
        keyring::load(AccountKind::Vk)
            .await
            .map(|stored| stored.map(Session::web))
    }

    pub async fn save_current_session(&self) -> Result<bool, String> {
        let Self::Vk(vk) = self else { return Ok(false) };
        let _request = vk.0.request.lock().await;
        let Some(session) = vk.session().filter(|session| session.web) else {
            return Ok(false);
        };
        keyring::save(AccountKind::Vk, &session.credentials["web_session"]).await?;
        Ok(true)
    }

    pub async fn forget_saved_session(&self) -> Result<(), String> {
        let Self::Vk(vk) = self else { return Ok(()) };
        let _request = vk.0.request.lock().await;
        if vk.session().is_none() {
            keyring::clear(AccountKind::Vk).await?;
        }
        Ok(())
    }

    pub fn has_vk_library(&self) -> bool {
        match self {
            Self::Demo => true,
            Self::Vk(vk) => vk.session().is_some_and(|session| session.web),
        }
    }

    pub async fn lyrics(&self, track: &Track) -> Result<Option<Lyrics>, String> {
        let Self::Vk(vk) = self else { return Ok(None) };
        if !track.valid() || !self.has_vk_library() {
            return Ok(None);
        }
        match vk
            .request(json!({
                "action": "lyrics", "id": track.vk_key(), "release_id": track.release_id,
            }))
            .await?
        {
            Reply::Lyrics { lyrics, .. } => Ok(lyrics),
            _ => Err("Неожиданный ответ на запрос текста в ВК".into()),
        }
    }

    pub fn vk_owner(&self) -> Option<String> {
        let Self::Vk(vk) = self else { return None };
        vk.session()?.credentials["web_session"]["owner"]
            .as_i64()
            .filter(|id| *id > 0)
            .map(|id| id.to_string())
    }

    pub async fn vk_profile(&self) -> Result<AccountProfile, String> {
        let Self::Vk(vk) = self else {
            return Err("Демо".into());
        };
        match vk.request(json!({"action": "profile"})).await? {
            Reply::Profile { profile, .. } => Ok(profile),
            _ => Err("ВК не вернул профиль".into()),
        }
    }

    pub async fn set_vk_favorite(
        &self,
        track: Track,
        liked: bool,
        owned_copy: Option<String>,
        account: String,
    ) -> Result<FavoriteChange, String> {
        let Self::Vk(vk) = self else {
            return Err("Для сохранения треков войди в ВК по QR.".into());
        };
        match vk
            .request(
                json!({"action":"favorite", "owner":track.owner, "id":track.id,
                "liked":liked, "owned_copy":owned_copy, "account":account}),
            )
            .await?
        {
            Reply::Favorite { change, .. } if change.liked == liked => Ok(change),
            _ => Err("ВК вернул неожиданный ответ. Обнови «Мою музыку ВК».".into()),
        }
    }

    pub async fn set_vk_dislike(
        &self,
        track: Track,
        disliked: bool,
        account: String,
    ) -> Result<bool, String> {
        let Self::Vk(vk) = self else {
            return Err("Для дизлайков в ВК войди по QR.".into());
        };
        match vk
            .request(json!({
                "action": "dislike",
                "owner": track.owner,
                "id": track.id,
                "disliked": disliked,
                "account": account,
            }))
            .await?
        {
            Reply::Dislike {
                disliked: confirmed,
                ..
            } if confirmed == disliked => Ok(confirmed),
            _ => Err("ВК не подтвердил изменение дизлайка.".into()),
        }
    }

    pub async fn vk_library(&self, offset: u32) -> Result<LibraryPage, String> {
        match self {
            Self::Demo => Ok(LibraryPage {
                tracks: if offset == 0 {
                    demo_tracks()
                } else {
                    Vec::new()
                },
                next_offset: None,
                total: Some(3),
            }),
            Self::Vk(vk) => {
                vk.track_page(json!({"action":"library", "offset":offset}), offset)
                    .await
            }
        }
    }

    pub async fn change_playlist(
        &self,
        platform: Platform,
        change: PlaylistChange,
    ) -> Result<(), String> {
        if platform.is_soundcloud() {
            let token = self
                .soundcloud_token()
                .ok_or_else(|| soundcloud::LOGIN_REQUIRED.to_owned())?;
            return soundcloud::change_playlist(token, change).await;
        }
        let Self::Vk(vk) = self else {
            return Err("Для плейлистов ВК войди по QR".into());
        };
        let request = match change {
            PlaylistChange::Create(title) => {
                json!({"action":"create_playlist", "title":title})
            }
            PlaylistChange::Add {
                playlist_id,
                track_id,
            } => json!({
                "action":"add_to_playlist", "playlist":playlist_id, "track":track_id,
            }),
            PlaylistChange::Remove {
                playlist,
                track,
            } => {
                let mut value = json!({
                    "action":"remove_from_playlist",
                    "playlist": format!("{}_{}", playlist.owner, playlist.id),
                    "track": track.vk_key(),
                    "title": playlist.title,
                });
                if let Some(description) = playlist.description {
                    value["description"] = json!(description);
                }
                value
            }
            PlaylistChange::Rename { playlist, title } => {
                let mut value = json!({
                    "action":"rename_playlist",
                    "playlist": format!("{}_{}", playlist.owner, playlist.id),
                    "title": title,
                });
                if let Some(description) = playlist.description {
                    value["description"] = json!(description);
                }
                value
            }
            PlaylistChange::Delete { playlist } => json!({
                "action":"delete_playlist",
                "playlist": format!("{}_{}", playlist.owner, playlist.id),
            }),
        };
        match vk.request(request).await? {
            Reply::PlaylistChanged { .. } => Ok(()),
            _ => Err("ВК не подтвердил изменение плейлиста".into()),
        }
    }

    pub async fn vk_playlists(&self, offset: u32) -> Result<PlaylistPage, String> {
        let Self::Vk(vk) = self else {
            let mut mix = demo_playlist("10", "Вечерние записи", false);
            mix.artwork = demo_tracks()[0].artwork.clone();
            let items = vec![mix];
            return Ok(PlaylistPage {
                total: Some(items.len() as u32),
                items,
                next_offset: None,
            });
        };
        match vk
            .request(json!({"action":"playlists","offset":offset}))
            .await?
        {
            Reply::Playlists { mut page, .. } => {
                page.next_offset = page.next_offset.filter(|next| *next > offset);
                Ok(page)
            }
            _ => Err("Неожиданный ответ списка плейлистов ВК".into()),
        }
    }

    pub async fn playlist_tracks(
        &self,
        playlist: VkPlaylist,
        offset: u32,
    ) -> Result<LibraryPage, String> {
        if playlist.is_soundcloud() {
            return soundcloud::playlist(playlist, self.soundcloud_token(), offset).await;
        }
        let Self::Vk(vk) = self else {
            let mut page = self.vk_library(offset).await?;
            if playlist.is_album() {
                page.tracks.retain(|track| track.id == playlist.id);
                page.total = playlist.count;
            }
            return Ok(page);
        };
        vk.track_page(
            json!({"action":"playlist_tracks","offset":offset,
                  "playlist":{"owner":playlist.owner,"id":playlist.id,"access_key":playlist.access_key}}),
            offset,
        ).await
    }

    pub async fn artist_page(&self, artist: VkArtist) -> Result<ArtistPage, String> {
        if artist.is_soundcloud() {
            return soundcloud::artist_page(artist).await;
        }
        let Self::Vk(vk) = self else {
            let tracks: Vec<_> = demo_tracks()
                .into_iter()
                .filter(|track| track.artist == artist.name)
                .collect();
            let releases = tracks
                .iter()
                .map(|track| {
                    let mut single = demo_playlist(&track.id, &track.title, true);
                    single.artwork = track.artwork.clone();
                    single.subtitle = Some(track.artist.clone());
                    single.count = Some(1);
                    single
                })
                .collect();
            return Ok(ArtistPage {
                artist,
                bio: None,
                tracks,
                releases,
            });
        };
        match vk
            .request(json!({"action":"artist","artist":artist}))
            .await?
        {
            Reply::Artist { mut page, .. } => {
                page.tracks.retain(Track::valid);
                Ok(page)
            }
            _ => Err("Неожиданный ответ страницы исполнителя ВК".into()),
        }
    }

    pub async fn artist_tracks(&self, artist: VkArtist, offset: u32) -> Result<LibraryPage, String> {
        if artist.is_soundcloud() {
            let id = artist.id.ok_or("SoundCloud не вернул ID исполнителя")?;
            return soundcloud::artist_tracks(id, offset).await;
        }
        let Self::Vk(vk) = self else {
            return self.vk_library(offset).await;
        };
        let id = artist.id.ok_or("ВК не вернул ID исполнителя")?;
        vk.track_page(
            json!({"action":"artist_tracks","id":id,"offset":offset}),
            offset,
        )
        .await
    }

    pub async fn search(
        &self,
        platform: Platform,
        query: String,
        kind: SearchKind,
    ) -> Result<SearchResults, String> {
        if platform == Platform::YouTube {
            if self.is_demo() {
                return Err("Поиск YouTube Music недоступен в демо".into());
            }
            return youtube::search(query, kind).await;
        }
        if platform.is_soundcloud() {
            if self.is_demo() {
                return Err("Поиск SoundCloud недоступен в демо".into());
            }
            return soundcloud::search(query, kind).await;
        }
        if kind == SearchKind::Tracks {
            return self.search_tracks(query).await.map(SearchResults::Tracks);
        }
        let Self::Vk(vk) = self else {
            let query = query.to_lowercase();
            return Ok(match kind {
                SearchKind::Artists => {
                    let mut artists: Vec<_> =
                        demo_tracks().iter().flat_map(Track::artist_links).collect();
                    artists.retain(|artist| artist.name.to_lowercase().contains(&query));
                    SearchResults::Artists(artists)
                }
                _ => {
                    let mut playlists = self.vk_playlists(0).await?.items;
                    playlists.retain(|playlist| playlist.title.to_lowercase().contains(&query));
                    SearchResults::Playlists(playlists)
                }
            });
        };
        let action = if kind == SearchKind::Artists {
            "search_artists"
        } else {
            "search_playlists"
        };
        match vk.request(json!({"action":action,"query":query})).await? {
            Reply::Artists { items, .. } => Ok(SearchResults::Artists(items)),
            Reply::Playlists { page, .. } => Ok(SearchResults::Playlists(page.items)),
            _ => Err("Неожиданный ответ поиска ВК".into()),
        }
    }

    async fn search_tracks(&self, query: String) -> Result<Vec<Track>, String> {
        match self {
            Self::Demo => {
                let query = query.to_lowercase();
                Ok(demo_tracks()
                    .into_iter()
                    .filter(|track| {
                        let name = format!("{} {}", track.title, track.artist).to_lowercase();
                        query.split_whitespace().all(|word| name.contains(word))
                    })
                    .collect())
            }
            Self::Vk(vk) => {
                let search = async || {
                    let Reply::Tracks { mut tracks, .. } =
                        vk.request(json!({"action":"search","query":query})).await?
                    else {
                        return Err("Не удалось прочитать ответ ВК".into());
                    };
                    tracks.retain(Track::valid);
                    Ok(tracks)
                };
                let tracks = search().await?;
                if !tracks.is_empty() {
                    return Ok(tracks);
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
                search().await
            }
        }
    }

    pub async fn wave_settings(
        &self,
        platform: Platform,
        youtube_headers: Option<Value>,
    ) -> Result<WaveSettings, String> {
        let settings = match platform {
            Platform::YouTube => youtube::wave_settings(youtube_headers).await?,
            Platform::SoundCloud => soundcloud::wave_settings(self.soundcloud_token()).await?,
            Platform::Vk => match self {
                Self::Demo => demo_wave_settings(),
                Self::Vk(vk) => match vk.request(json!({"action": "mix_settings"})).await? {
                    Reply::MixSettings {
                        mix_id, categories, ..
                    } => WaveSettings { mix_id, categories },
                    _ => return Err("Неожиданный ответ настроек VK Микса".into()),
                },
            },
        };
        if let Self::Vk(vk) = self {
            vk.0.wave_settings_cache
                .write()
                .expect("wave settings cache lock")
                .insert(platform, (Instant::now(), settings.clone()));
        }
        Ok(settings)
    }

    pub async fn cached_wave_settings(
        &self,
        platform: Platform,
        youtube_headers: Option<Value>,
    ) -> Result<WaveSettings, String> {
        if let Self::Vk(vk) = self {
            let cached = vk
                .0
                .wave_settings_cache
                .read()
                .expect("wave settings cache lock")
                .get(&platform)
                .and_then(|(at, settings)| {
                    (at.elapsed() < WAVE_SETTINGS_CACHE_TTL).then(|| settings.clone())
                });
            if let Some(settings) = cached {
                return Ok(settings);
            }
        }
        self.wave_settings(platform, youtube_headers).await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn wave(
        &self,
        platform: Platform,
        seed: Option<Track>,
        mix_id: Option<String>,
        options: BTreeMap<String, Vec<String>>,
        append: bool,
        youtube_headers: Option<Value>,
        soundcloud_user_id: Option<String>,
        exclude: Vec<String>,
    ) -> Result<Vec<Track>, String> {
        match platform {
            Platform::YouTube => {
                let mood_params = options.values().flatten().next().cloned();
                let seed_id = seed
                    .filter(|track| track.is_youtube())
                    .map(|track| track.id);
                youtube::wave(youtube_headers, mood_params, seed_id, exclude).await
            }
            Platform::SoundCloud => {
                let option_id = options.values().flatten().next().cloned();
                let seed_id = seed
                    .filter(|track| track.is_soundcloud())
                    .map(|track| track.id);
                soundcloud::wave(
                    self.soundcloud_token(),
                    soundcloud_user_id,
                    option_id,
                    seed_id,
                    exclude,
                )
                .await
            }
            Platform::Vk => match self {
                Self::Demo => Ok(demo_tracks()),
                Self::Vk(vk) => {
                    let seed = seed
                        .filter(|track| track.platform().is_vk())
                        .map(|track| json!({"owner": track.owner, "id": track.id}));
                    let mut payload = json!({
                        "action": "mix",
                        "seed": seed,
                        "append": append,
                    });
                    if let Some(mix_id) = mix_id {
                        payload["mix_id"] = json!(mix_id);
                    }
                    if !options.is_empty() {
                        payload["options"] = json!(options);
                    }
                    match vk.request(payload).await? {
                        Reply::Tracks { mut tracks, .. } => {
                            tracks.retain(Track::valid);
                            Ok(tracks)
                        }
                        _ => Err("Неожиданный ответ VK Микса".into()),
                    }
                }
            },
        }
    }

    #[cfg(test)]
    pub(crate) fn seed_youtube_stream(&self, track: &Track, lifetime: Duration) {
        let Self::Vk(vk) = self else {
            panic!("requires a real source")
        };
        let cache = &vk.0.youtube_streams;
        cache.remember_stream(track, &[Url::parse("https://example.org/audio").unwrap()]);
        cache.0.lock().unwrap().front_mut().unwrap().expires = Instant::now() + lifetime;
    }

    pub fn cached_stream(&self, track: &Track) -> Vec<Url> {
        self.cached_stream_for(track, Duration::ZERO)
    }

    pub fn cached_stream_for(&self, track: &Track, minimum: Duration) -> Vec<Url> {
        match self {
            Self::Vk(vk) if track.is_youtube() => {
                vk.0.youtube_streams.cached_stream(track, minimum)
            }
            Self::Vk(vk) if track.is_soundcloud() => {
                vk.0.soundcloud_streams.cached_stream(track, minimum)
            }
            Self::Vk(vk) => vk
                .session()
                .map(|session| session.streams.cached_stream(track, minimum))
                .unwrap_or_default(),
            Self::Demo => Vec::new(),
        }
    }

    pub fn prefer_stream(&self, track: &Track, address: &Url) {
        if let Self::Vk(vk) = self {
            if track.is_youtube() {
                vk.0.youtube_streams.prefer_stream(track, address);
            } else if track.is_soundcloud() {
                vk.0.soundcloud_streams.prefer_stream(track, address);
            } else if let Some(session) = vk.session() {
                session.streams.prefer_stream(track, address);
            }
        }
    }

    pub async fn direct_stream(&self, track: &Track) -> Vec<Url> {
        let Self::Vk(vk) = self else {
            return Vec::new();
        };
        if !track.is_youtube() {
            return Vec::new();
        }
        let urls = vk.0.youtube_direct.resolve(&track.id).await;
        if !urls.is_empty() {
            vk.0.youtube_streams.remember_stream(track, &urls);
        }
        urls
    }

    pub async fn resolve_for_playback(
        &self,
        track: Track,
        youtube_cookie: Option<&str>,
    ) -> Result<(Vec<Url>, Option<Track>), String> {
        let Self::Vk(vk) = self else {
            return Err("Поток ВК недоступен в демо".into());
        };
        if track.is_youtube() {
            let player = &vk.0.youtube_direct;
            if youtube_cookie.is_none() || !player.requires_login(&track.id) {
                match player.extract(&track.id).await {
                    Ok(urls) => {
                        vk.0.youtube_streams.remember_stream(&track, &urls);
                        return Ok((urls, None));
                    }
                    Err(error) if error == youtube::GUEST_LOGIN_REQUIRED => {}
                    Err(error) => return Err(error),
                }
            }
            let cookie = youtube_cookie.ok_or("Войди в YouTube Music для воспроизведения")?;
            // Account streams belong to this playback only, outside the guest cache.
            let urls = youtube::account_stream(&track.id, cookie).await?;
            return Ok((urls, None));
        }
        if track.is_soundcloud() {
            let token = vk
                .0
                .soundcloud_token
                .read()
                .expect("soundcloud token lock")
                .clone();
            let urls = soundcloud::resolve(&track.id, token).await?;
            vk.0.soundcloud_streams.remember_stream(&track, &urls);
            return Ok((urls, None));
        }
        if !track.valid() {
            return Err("Некорректный ID трека ВК".into());
        }
        let session = vk.session().ok_or("Войди в ВК")?;
        match vk
            .request(json!({"action":"resolve","owner":track.owner,"id":track.id}))
            .await?
        {
            Reply::Stream {
                urls,
                url,
                track: metadata,
                ..
            } => {
                let mut candidates = Vec::new();
                for raw in urls.iter().chain(url.iter()) {
                    if let Some(url) = checked_url(raw)
                        && !candidates.contains(&url)
                    {
                        candidates.push(url);
                        if candidates.len() == 3 {
                            break;
                        }
                    }
                }
                if candidates.is_empty() {
                    Err("ВК вернул неподдерживаемый адрес аудио".into())
                } else {
                    session.streams.remember_stream(&track, &candidates);
                    let metadata = metadata.filter(|item| {
                        item.same(&track)
                            && (item.artwork.is_some()
                                || item.subtitle.is_some()
                                || item.vk_liked.is_some()
                                || item.release_id.is_some()
                                || !item.artists.is_empty()
                                || item.album.is_some())
                    });
                    Ok((candidates, metadata))
                }
            }
            _ => Err("Не удалось прочитать ответ ВК".into()),
        }
    }

    pub fn finish_auth(&self, session: Session) {
        if let Self::Vk(vk) = self {
            vk.replace(Some(Arc::new(session)));
        }
    }

    pub async fn authenticate(
        &self,
        qr: bool,
        login: String,
        password: String,
        mut answers: mpsc::Receiver<String>,
        mut events: Sender<AuthEvent>,
    ) {
        let work = async {
            let mut bridge = Bridge::start(qr)?;
            bridge
                .send(if qr {
                    json!({"action":"authenticate_qr"})
                } else {
                    json!({"action":"authenticate","login":login,"password":password})
                })
                .await?;
            loop {
                tokio::select! {
                    reply = bridge.reply() => match reply? {
                        Reply::Qr { url, expires_in } => {
                            events.send(AuthEvent::Qr { url, expires_in }).await
                                .map_err(|_| "Вход отменён".to_owned())?;
                        }
                        Reply::Status { message } => {
                            events.send(AuthEvent::Status(message)).await
                                .map_err(|_| "Вход отменён".to_owned())?;
                        }
                        Reply::Challenge { prompt } => {
                            events.send(AuthEvent::Challenge(prompt)).await
                                .map_err(|_| "Вход отменён".to_owned())?;
                        }
                        Reply::Session { token, agent, web_session } => {
                            let session = if qr {
                                Session::web(web_session.ok_or("ВК не выдал вебсессию")?)
                            } else if !token.is_empty() && !agent.is_empty() {
                                Session {
                                    credentials: json!({"token":token,"agent":agent}),
                                    web: false,
                                    streams: Arc::default(),
                                    music_access: Arc::default(),
                                }
                            } else {
                                return Err("ВК не выдал токен сессии".into());
                            };
                            return Ok(session);
                        }
                        Reply::Error { message } => return Err(message),
                        _ => return Err("Неожиданный ответ при входе в ВК".into()),
                    },
                    answer = answers.recv() => {
                        bridge.send(json!({"answer":answer.ok_or("Вход отменён")?})).await?;
                    }
                }
            }
        };
        let result = tokio::time::timeout(Duration::from_secs(if qr { 330 } else { 180 }), work)
            .await
            .unwrap_or_else(|_| Err("Время входа в ВК истекло".into()));
        let _ = events.send(AuthEvent::Done(result)).await;
    }
}

impl Vk {
    async fn track_page(&self, request: Value, offset: u32) -> Result<LibraryPage, String> {
        match self.request(request).await? {
            Reply::LibraryPage { mut page, .. } => {
                page.tracks.retain(Track::valid);
                page.next_offset = page.next_offset.filter(|next| *next > offset);
                Ok(page)
            }
            _ => Err("Неожиданный ответ списка треков ВК".into()),
        }
    }

    fn session(&self) -> Option<Arc<Session>> {
        self.0.session.read().expect("session lock").clone()
    }
    fn replace(&self, session: Option<Arc<Session>>) {
        *self.0.session.write().expect("session lock") = session;
    }

    async fn request(&self, request: Value) -> Result<Reply, String> {
        let session = self.session().ok_or("Войди в ВК")?;
        let action = request["action"].as_str();
        if !session.web {
            match action {
                Some("library") => return Err("Для библиотеки ВК войди по QR.".into()),
                Some(
                    "playlists" | "playlist_tracks" | "artist" | "artist_tracks" | "search_artists"
                    | "search_playlists"
                    | "create_playlist"
                    | "add_to_playlist"
                    | "remove_from_playlist"
                    | "rename_playlist"
                    | "delete_playlist",
                ) => {
                    return Err("Для плейлистов и исполнителей ВК войди по QR.".into());
                }
                Some("mix") => return Err("Для VK Микса войди по QR.".into()),
                Some("favorite") => return Err("Для сохранения треков войди в ВК по QR.".into()),
                Some("dislike") => return Err("Для дизлайков в ВК войди по QR.".into()),
                _ => {}
            }
        }
        let use_music_key = session.web
            && matches!(
                action,
                Some(
                    "search"
                        | "profile"
                        | "search_artists"
                        | "search_playlists"
                        | "library"
                        | "playlists"
                        | "playlist_tracks"
                        | "artist"
                        | "artist_tracks"
                        | "mix"
                        | "mix_settings"
                        | "lyrics"
                        | "dislike"
                )
            );
        tokio::time::timeout(VK_REQUEST_TIMEOUT, async {
            if use_music_key {
                self.request_with_music_key(&session, request).await
            } else {
                self.exchange(&session, request).await
            }
        })
        .await
        .map_err(|_| "ВК не ответил за 25 секунд".to_owned())?
    }

    fn current_web_session(&self, session: &Session) -> Result<Arc<Session>, String> {
        let active = self
            .session()
            .ok_or("Вход в ВК завершён. Войди снова в настройках.")?;
        if !Arc::ptr_eq(&active.music_access, &session.music_access) {
            return Err("Ты заново вошёл в ВК. Повтори действие.".into());
        }
        Ok(active)
    }

    async fn music_key(&self, session: &Session) -> Result<Arc<str>, String> {
        let mut access = session.music_access.lock().await;
        if let Some(key) = access
            .as_ref()
            .filter(|access| access.expires > Instant::now())
        {
            return Ok(key.key.clone());
        }
        let current = self.current_web_session(session)?;
        let Reply::MusicAccess { key, .. } = self
            .exchange(&current, json!({"action":"music_key"}))
            .await?
        else {
            return Err("Неожиданный ответ при подготовке доступа к музыке ВК".into());
        };
        self.current_web_session(session)?;
        let key = Arc::<str>::from(key);
        *access = Some(MusicAccess {
            key: key.clone(),
            expires: Instant::now() + MUSIC_KEY_LIFETIME,
        });
        Ok(key)
    }

    async fn request_with_music_key(
        &self,
        session: &Session,
        mut request: Value,
    ) -> Result<Reply, String> {
        for _ in 0..2 {
            let key = self.music_key(session).await?;
            let current = self.current_web_session(session)?;
            request["music_key"] = json!(key.as_ref());
            let reply = self.exchange(&current, request.clone()).await?;
            if !matches!(reply, Reply::MusicKeyRejected) {
                return Ok(reply);
            }
            let mut access = session.music_access.lock().await;
            if access
                .as_ref()
                .is_some_and(|access| Arc::ptr_eq(&access.key, &key))
            {
                *access = None;
            }
        }
        Err("ВК отклонил ключ музыки после обновления. Попробуй ещё раз.".into())
    }

    async fn exchange(&self, session: &Arc<Session>, request: Value) -> Result<Reply, String> {
        let mut active_session = session.clone();
        for attempt in 0..2 {
            let mut payload = request.clone();
            payload.as_object_mut().expect("request object").extend(
                active_session
                    .credentials
                    .as_object()
                    .expect("credentials object")
                    .clone(),
            );
            let mut bridge = Bridge::start(active_session.web)?;
            bridge.send(payload).await?;
            let response = bridge.reply().await?;
            let updated = match &response {
                Reply::Tracks { web_session, .. }
                | Reply::MixSettings { web_session, .. }
                | Reply::LibraryPage { web_session, .. }
                | Reply::Playlists { web_session, .. }
                | Reply::PlaylistChanged { web_session }
                | Reply::Artist { web_session, .. }
                | Reply::Artists { web_session, .. }
                | Reply::Profile { web_session, .. }
                | Reply::MusicAccess { web_session, .. }
                | Reply::Lyrics { web_session, .. }
                | Reply::Favorite { web_session, .. }
                | Reply::Dislike { web_session, .. }
                | Reply::Stream { web_session, .. } => web_session,
                _ => &None,
            };
            let before = &active_session.credentials["web_session"];
            let updated = updated.as_ref().filter(|web| *web != before);
            let refreshed = if let Some(web_session) = updated {
                let mut current = self.0.session.write().expect("session lock");
                let refreshed = current.as_ref().and_then(|active| {
                    let next_web = if Arc::ptr_eq(active, &active_session) {
                        Some(web_session.clone())
                    } else if Arc::ptr_eq(&active.music_access, &active_session.music_access) {
                        merge_web_session(&active.credentials["web_session"], before, web_session)
                    } else {
                        None
                    };
                    next_web.map(|merged| {
                        Arc::new(Session {
                            credentials: json!({"web_session": merged}),
                            web: true,
                            streams: active.streams.clone(),
                            music_access: active.music_access.clone(),
                        })
                    })
                });
                if let Some(refreshed) = &refreshed {
                    *current = Some(refreshed.clone());
                }
                refreshed
            } else {
                None
            };
            if let Some(refreshed) = refreshed {
                let vk = self.clone();
                tokio::spawn(async move {
                    let _guard = vk.0.request.lock().await;
                    // A logout or a newer cookie response may have arrived in the meantime.
                    if vk
                        .session()
                        .is_some_and(|active| Arc::ptr_eq(&active, &refreshed))
                    {
                        let _ = keyring::save(
                            AccountKind::Vk,
                            &refreshed.credentials["web_session"],
                        )
                        .await;
                    }
                });
            }
            match response {
                Reply::Expired => {
                    let _guard = self.0.request.lock().await;
                    let (expired, newer) = {
                        let mut current = self.0.session.write().expect("session lock");
                        match current.as_ref() {
                            Some(active) if Arc::ptr_eq(active, &active_session) => {
                                *current = None;
                                (true, None)
                            }
                            Some(active)
                                if attempt == 0
                                    && Arc::ptr_eq(
                                        &active.music_access,
                                        &active_session.music_access,
                                    ) =>
                            {
                                (false, Some(active.clone()))
                            }
                            _ => (false, None),
                        }
                    };
                    if let Some(newer) = newer {
                        active_session = newer;
                        continue;
                    }
                    if expired && active_session.web {
                        let _ = keyring::clear(AccountKind::Vk).await;
                    }
                    return Err(if expired {
                        "Сессия ВК истекла. Войди снова."
                    } else {
                        "ВК отклонил запрос из предыдущей сессии. Попробуй ещё раз."
                    }
                    .into());
                }
                Reply::Error { message } => return Err(message),
                reply => return Ok(reply),
            }
        }
        Err("ВК отклонил запрос из предыдущей сессии. Попробуй ещё раз.".into())
    }
}

fn cookie_key(cookie: &Value) -> Option<(&str, &str, &str)> {
    Some((
        cookie.get("domain")?.as_str()?,
        cookie.get("path")?.as_str()?,
        cookie.get("name")?.as_str()?,
    ))
}

/// Applies only the cookie changes produced by one bridge call (`before` -> `after`)
/// onto a concurrently updated `active` session, so parallel requests do not overwrite
/// or drop each other's refreshed VK cookies.
fn merge_web_session(active: &Value, before: &Value, after: &Value) -> Option<Value> {
    if active.get("owner") != before.get("owner") || active.get("owner") != after.get("owner") {
        return None;
    }
    let active_cookies = active.get("cookies")?.as_array()?;
    let before_cookies = before.get("cookies")?.as_array()?;
    let after_cookies = after.get("cookies")?.as_array()?;

    let mut merged = active_cookies.clone();
    let mut changed = false;

    for cookie in after_cookies {
        let Some(key) = cookie_key(cookie) else {
            continue;
        };
        let previous = before_cookies
            .iter()
            .find(|item| cookie_key(item) == Some(key));
        if previous == Some(cookie) {
            continue;
        }
        if let Some(slot) = merged.iter_mut().find(|item| cookie_key(item) == Some(key)) {
            if *slot != *cookie {
                *slot = cookie.clone();
                changed = true;
            }
        } else {
            merged.push(cookie.clone());
            changed = true;
        }
    }

    for previous in before_cookies {
        let Some(key) = cookie_key(previous) else {
            continue;
        };
        let still_present = after_cookies
            .iter()
            .any(|item| cookie_key(item) == Some(key));
        if !still_present
            && let Some(index) = merged
                .iter()
                .position(|item| cookie_key(item) == Some(key) && item == previous)
        {
            merged.remove(index);
            changed = true;
        }
    }

    if !changed {
        return None;
    }
    let mut next = active.clone();
    next["cookies"] = Value::Array(merged);
    Some(next)
}

struct Bridge {
    _child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
}

impl Bridge {
    fn start(web: bool) -> Result<Self, String> {
        let mut child = Command::new(desktop::python("FKMUSIC_VK_PYTHON", "vk"))
            .args([
                "-I",
                "-B",
                "-u",
                "-c",
                if web {
                    include_str!("../../scripts/vk_web_bridge.py")
                } else {
                    include_str!("../../scripts/vk_bridge.py")
                },
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "Не удалось запустить ВК. Попробуй перезапустить плеер.")?;
        let input = child.stdin.take().ok_or("Не удалось отправить запрос в ВК")?;
        let output =
            BufReader::new(child.stdout.take().ok_or("Не удалось получить ответ ВК")?).lines();
        Ok(Self {
            _child: child,
            input,
            output,
        })
    }

    async fn send(&mut self, value: Value) -> Result<(), String> {
        let mut line = value.to_string();
        line.push('\n');
        self.input
            .write_all(line.as_bytes())
            .await
            .map_err(|_| "Связь с ВК прервалась. Повтори попытку.".into())
    }

    async fn reply(&mut self) -> Result<Reply, String> {
        let line = self
            .output
            .next_line()
            .await
            .map_err(|_| "Не удалось прочитать ответ ВК")?
            .ok_or("ВК не ответил. Повтори попытку.")?;
        serde_json::from_str(&line).map_err(|_| "Не удалось прочитать ответ ВК".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn demo_artist_search_opens_the_matching_single() {
        for track in demo_tracks() {
            let SearchResults::Artists(mut artists) = Source::Demo
                .search(Platform::Vk, track.artist.to_lowercase(), SearchKind::Artists)
                .await
                .unwrap()
            else {
                panic!("expected artists");
            };
            assert_eq!(artists.len(), 1);
            let page = Source::Demo.artist_page(artists.remove(0)).await.unwrap();
            assert_eq!(page.tracks.len(), 1);
            assert!(page.tracks[0].same(&track));
            assert_eq!(page.releases.len(), 1);
            let single = page.releases.into_iter().next().unwrap();
            assert_eq!(single.artwork, track.artwork);
            let listing = Source::Demo.playlist_tracks(single, 0).await.unwrap();
            assert_eq!(listing.total, Some(1));
            assert_eq!(listing.tracks.len(), 1);
            assert!(listing.tracks[0].same(&track));
        }
    }

    fn cookie(domain: &str, name: &str, value: &str) -> Value {
        json!({
            "name": name,
            "value": value,
            "domain": domain,
            "path": "/",
            "secure": true,
            "expires": null,
            "domain_specified": domain.starts_with('.'),
        })
    }

    #[test]
    fn merge_web_session_preserves_parallel_cookie_updates() {
        let before = json!({
            "owner": 42,
            "cookies": [
                cookie(".vk.ru", "remixsid", "old-sid"),
                cookie(".login.vk.ru", "p", "old-p"),
            ],
        });
        let active = json!({
            "owner": 42,
            "cookies": [
                cookie(".vk.ru", "remixsid", "new-sid"),
                cookie(".login.vk.ru", "p", "old-p"),
            ],
        });
        let after = json!({
            "owner": 42,
            "cookies": [
                cookie(".vk.ru", "remixsid", "old-sid"),
                cookie(".login.vk.ru", "p", "new-p"),
                cookie(".vk.ru", "remixnsid", "fresh"),
            ],
        });
        let merged = merge_web_session(&active, &before, &after).expect("merged session");
        assert_eq!(
            merged["cookies"],
            json!([
                cookie(".vk.ru", "remixsid", "new-sid"),
                cookie(".login.vk.ru", "p", "new-p"),
                cookie(".vk.ru", "remixnsid", "fresh"),
            ])
        );
        assert!(merge_web_session(&active, &before, &before).is_none());
    }
}

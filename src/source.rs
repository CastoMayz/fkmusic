use std::{
    collections::VecDeque,
    process::Stdio,
    sync::{Arc, Mutex as StateMutex, RwLock},
    time::{Duration, Instant},
};

use iced::futures::{SinkExt, channel::mpsc::Sender};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Mutex, mpsc},
};
use url::Url;

use crate::{
    keyring::{self, AccountKind},
    lyrics::Lyrics,
    youtube,
};

const STREAM_ADDRESS_LIFETIME: Duration = Duration::from_secs(90);
const RECENT_STREAMS: usize = 32;
const MUSIC_KEY_LIFETIME: Duration = Duration::from_secs(120);
const VK_REQUEST_TIMEOUT: Duration = Duration::from_secs(25);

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
}

impl Track {
    pub fn same(&self, other: &Self) -> bool {
        self.owner == other.owner && self.id == other.id
    }

    pub fn is_youtube(&self) -> bool {
        self.owner == youtube::OWNER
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

    fn valid(&self) -> bool {
        self.owner.parse::<i64>().is_ok() && self.id.parse::<i64>().is_ok()
    }
}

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
    fn cached_stream(&self, track: &Track) -> Vec<Url> {
        let now = Instant::now();
        let mut streams = self.0.lock().expect("stream address lock");
        streams.retain(|entry| entry.expires > now);
        streams
            .iter()
            .find(|entry| entry.key.0 == track.owner && entry.key.1 == track.id)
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

#[derive(Default)]
struct VkState {
    session: RwLock<Option<Arc<Session>>>,
    request: Mutex<()>,
    youtube_streams: StreamCache,
    youtube_direct: youtube::DirectPlayer,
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
        self.owner == youtube::OWNER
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
        }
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

    pub async fn change_vk_playlist(&self, change: crate::PlaylistChange) -> Result<(), String> {
        let Self::Vk(vk) = self else {
            return Err("Для плейлистов ВК войди по QR".into());
        };
        let request = match change {
            crate::PlaylistChange::Create(title) => {
                json!({"action":"create_playlist", "title":title})
            }
            crate::PlaylistChange::Add {
                playlist_id,
                track_id,
            } => json!({
                "action":"add_to_playlist", "playlist":playlist_id, "track":track_id,
            }),
        };
        match vk.request(request).await? {
            Reply::PlaylistChanged { .. } => Ok(()),
            _ => Err("ВК не подтвердил изменение плейлиста".into()),
        }
    }

    pub async fn vk_playlists(&self, offset: u32) -> Result<PlaylistPage, String> {
        let Self::Vk(vk) = self else {
            let items = vec![demo_playlist("1", "Вечерние записи", false)];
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
        let Self::Vk(vk) = self else {
            return self.vk_library(offset).await;
        };
        vk.track_page(
            json!({"action":"playlist_tracks","offset":offset,
                  "playlist":{"owner":playlist.owner,"id":playlist.id,"access_key":playlist.access_key}}),
            offset,
        ).await
    }

    pub async fn artist_page(&self, artist: VkArtist) -> Result<ArtistPage, String> {
        let Self::Vk(vk) = self else {
            return Ok(ArtistPage {
                artist,
                bio: None,
                tracks: demo_tracks(),
                releases: vec![demo_playlist("2", "После дождя", true)],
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

    pub async fn artist_tracks(&self, id: String, offset: u32) -> Result<LibraryPage, String> {
        let Self::Vk(vk) = self else {
            return self.vk_library(offset).await;
        };
        vk.track_page(
            json!({"action":"artist_tracks","id":id,"offset":offset}),
            offset,
        )
        .await
    }

    pub async fn search(&self, query: String, kind: SearchKind) -> Result<SearchResults, String> {
        if kind == SearchKind::Tracks {
            return self.search_tracks(query).await.map(SearchResults::Tracks);
        }
        let Self::Vk(vk) = self else {
            let query = query.to_lowercase();
            return Ok(match kind {
                SearchKind::Artists => {
                    let mut artists = demo_tracks()[0].artist_links();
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
                        return Err("Неожиданный ответ адаптера ВК".into());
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

    pub async fn mix(&self, seed: Option<Track>) -> Result<Vec<Track>, String> {
        match self {
            Self::Demo => Ok(demo_tracks()),
            Self::Vk(vk) => {
                let seed = seed.map(|track| json!({"owner": track.owner, "id": track.id}));
                match vk.request(json!({"action":"mix", "seed":seed})).await? {
                    Reply::Tracks { mut tracks, .. } => {
                        tracks.retain(Track::valid);
                        Ok(tracks)
                    }
                    _ => Err("Неожиданный ответ VK Микса".into()),
                }
            }
        }
    }

    pub fn cached_stream(&self, track: &Track) -> Vec<Url> {
        match self {
            Self::Vk(vk) if track.is_youtube() => vk.0.youtube_streams.cached_stream(track),
            Self::Vk(vk) => vk
                .session()
                .map(|session| session.streams.cached_stream(track))
                .unwrap_or_default(),
            Self::Demo => Vec::new(),
        }
    }

    pub fn prefer_stream(&self, track: &Track, address: &Url) {
        if let Self::Vk(vk) = self {
            if track.is_youtube() {
                vk.0.youtube_streams.prefer_stream(track, address);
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

    pub async fn resolve(&self, track: Track) -> Result<(Vec<Url>, Option<Track>), String> {
        let Self::Vk(vk) = self else {
            return Err("Поток ВК недоступен в демо".into());
        };
        if track.is_youtube() {
            let urls = youtube::resolve(&track.id).await?;
            vk.0.youtube_streams.remember_stream(&track, &urls);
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
            _ => Err("Неожиданный ответ адаптера ВК".into()),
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
                    | "search_playlists" | "create_playlist" | "add_to_playlist",
                ) => {
                    return Err("Для плейлистов и исполнителей ВК войди по QR.".into());
                }
                Some("mix") => return Err("Для VK Микса войди по QR.".into()),
                Some("favorite") => return Err("Для сохранения треков войди в ВК по QR.".into()),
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
                        | "lyrics"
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
        self.session()
            .filter(|active| Arc::ptr_eq(&active.music_access, &session.music_access))
            .ok_or_else(|| "Сессия ВК изменилась. Повтори запрос.".into())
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

    async fn exchange(&self, session: &Arc<Session>, mut request: Value) -> Result<Reply, String> {
        request.as_object_mut().expect("request object").extend(
            session
                .credentials
                .as_object()
                .expect("credentials object")
                .clone(),
        );
        let mut bridge = Bridge::start(session.web)?;
        bridge.send(request).await?;
        let response = bridge.reply().await?;
        let updated = match &response {
            Reply::Tracks { web_session, .. }
            | Reply::LibraryPage { web_session, .. }
            | Reply::Playlists { web_session, .. }
            | Reply::PlaylistChanged { web_session }
            | Reply::Artist { web_session, .. }
            | Reply::Artists { web_session, .. }
            | Reply::Profile { web_session, .. }
            | Reply::MusicAccess { web_session, .. }
            | Reply::Lyrics { web_session, .. }
            | Reply::Favorite { web_session, .. }
            | Reply::Stream { web_session, .. } => web_session,
            _ => &None,
        };
        let updated = updated
            .as_ref()
            .filter(|web| *web != &session.credentials["web_session"]);
        let refreshed = if let Some(web_session) = updated {
            let mut current = self.0.session.write().expect("session lock");
            if current
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, session))
            {
                let refreshed = Arc::new(Session {
                    credentials: json!({"web_session": web_session}),
                    web: true,
                    streams: session.streams.clone(),
                    music_access: session.music_access.clone(),
                });
                *current = Some(refreshed.clone());
                Some(refreshed)
            } else {
                None
            }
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
                    let _ =
                        keyring::save(AccountKind::Vk, &refreshed.credentials["web_session"]).await;
                }
            });
        }
        match response {
            Reply::Expired => {
                let _guard = self.0.request.lock().await;
                let expired = {
                    let mut current = self.0.session.write().expect("session lock");
                    let expired = current
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, session));
                    if expired {
                        *current = None;
                    }
                    expired
                };
                if expired && session.web {
                    let _ = keyring::clear(AccountKind::Vk).await;
                }
                Err(if expired {
                    "Сессия ВК истекла. Войди снова."
                } else {
                    "ВК отклонил запрос из предыдущей сессии. Попробуй ещё раз."
                }
                .into())
            }
            Reply::Error { message } => Err(message),
            reply => Ok(reply),
        }
    }
}

struct Bridge {
    _child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
}

impl Bridge {
    fn start(web: bool) -> Result<Self, String> {
        let mut child = Command::new(crate::desktop::python("FKMUSIC_VK_PYTHON", "vk"))
            .args([
                "-I",
                "-B",
                "-u",
                "-c",
                if web {
                    include_str!("../scripts/vk_web_bridge.py")
                } else {
                    include_str!("../scripts/vk_bridge.py")
                },
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("Не удалось запустить адаптер ВК: {error}"))?;
        let input = child.stdin.take().ok_or("Адаптер ВК не открыл stdin")?;
        let output =
            BufReader::new(child.stdout.take().ok_or("Адаптер ВК не открыл stdout")?).lines();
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
            .map_err(|_| "Связь с адаптером ВК потеряна".into())
    }

    async fn reply(&mut self) -> Result<Reply, String> {
        let line = self
            .output
            .next_line()
            .await
            .map_err(|_| "Не удалось прочитать ответ адаптера ВК")?
            .ok_or("Адаптер ВК завершился без ответа")?;
        serde_json::from_str(&line).map_err(|_| "Адаптер ВК вернул повреждённый ответ".into())
    }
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
        ],
    )
}

fn checked_url(raw: &str) -> Option<Url> {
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
            }],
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

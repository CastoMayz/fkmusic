use std::{
    path::PathBuf,
    process::Stdio,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::{io::AsyncWriteExt, process::Command};
use url::Url;

use crate::{
    desktop,
    model::{
        AccountProfile, ArtistPage, LibraryPage, PlaylistChange, PlaylistPage, SearchKind,
        SearchResults, Track, VkArtist, VkPlaylist, WaveSettings,
    },
};

pub const BROWSER_LOGIN_AVAILABLE: bool = cfg!(target_os = "linux");
pub const LOGIN_REQUIRED: &str =
    "SoundCloud больше не принимает сохранённый вход. Войди ещё раз.";

const CLIENT_ID_TTL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Deserialize)]
pub struct Connection {
    pub session: Value,
    pub user_id: String,
    pub profile: AccountProfile,
}

impl Connection {
    pub fn token(&self) -> Option<&str> {
        self.session["oauth_token"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
    }
}

#[derive(Deserialize)]
struct Reply<T> {
    data: Option<T>,
    error: Option<String>,
    client_id: Option<String>,
}

#[derive(Deserialize)]
struct ProfileReply {
    user_id: String,
    profile: AccountProfile,
}

fn client_id_cache() -> &'static Mutex<Option<(String, Instant)>> {
    static CACHE: OnceLock<Mutex<Option<(String, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn cached_client_id() -> Option<String> {
    let guard = client_id_cache().lock().expect("soundcloud client_id lock");
    guard
        .as_ref()
        .filter(|(_, saved_at)| saved_at.elapsed() < CLIENT_ID_TTL)
        .map(|(cid, _)| cid.clone())
}

fn store_client_id(cid: Option<String>) {
    if let Some(cid) = cid.filter(|value| !value.is_empty()) {
        *client_id_cache().lock().expect("soundcloud client_id lock") = Some((cid, Instant::now()));
    }
}

async fn request<T: DeserializeOwned>(mut payload: Value) -> Result<T, String> {
    if let Some(cid) = cached_client_id()
        && let Some(map) = payload.as_object_mut()
    {
        map.entry("client_id").or_insert_with(|| json!(cid));
    }
    tokio::time::timeout(Duration::from_secs(35), async {
        let mut child = Command::new(desktop::python("FKMUSIC_VK_PYTHON", "vk"))
            .args([
                "-I",
                "-B",
                "-c",
                include_str!("../../scripts/soundcloud_bridge.py"),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| {
                "Не удалось запустить адаптер SoundCloud. Проверь Python-зависимости в README."
            })?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or("Адаптер SoundCloud не открыл stdin")?;
        let mut encoded = serde_json::to_vec(&payload)
            .map_err(|_| "Не удалось подготовить запрос к SoundCloud")?;
        encoded.push(b'\n');
        stdin
            .write_all(&encoded)
            .await
            .map_err(|_| "Не удалось передать запрос адаптеру SoundCloud")?;
        drop(stdin);
        let output = child
            .wait_with_output()
            .await
            .map_err(|_| "Адаптер SoundCloud не ответил")?;
        if !output.status.success() {
            return Err("Адаптер SoundCloud завершился с ошибкой".into());
        }
        let reply: Reply<T> = serde_json::from_slice(&output.stdout)
            .map_err(|_| "Неожиданный ответ адаптера SoundCloud")?;
        store_client_id(reply.client_id);
        reply.data.ok_or_else(|| {
            reply
                .error
                .unwrap_or_else(|| "Пустой ответ SoundCloud".into())
        })
    })
    .await
    .map_err(|_| "SoundCloud не ответил за 35 секунд".to_owned())?
}

fn login_profile() -> Result<PathBuf, String> {
    desktop::data_dir().map(|directory| directory.join("soundcloud-login"))
}

#[cfg(target_os = "linux")]
#[derive(Deserialize)]
struct LoginReply {
    session: Option<Value>,
    error: Option<String>,
}

#[cfg(target_os = "linux")]
pub(super) async fn browser_login() -> Result<Option<Connection>, String> {
    let output = Command::new("/usr/bin/python3")
        .args([
            "-I",
            "-B",
            "-c",
            include_str!("../../scripts/soundcloud_login.py"),
        ])
        .arg(login_profile()?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| "Не удалось запустить системный Python для окна входа")?;
    if !output.status.success() || output.stdout.len() > 256 * 1024 {
        return Err("Окно входа SoundCloud завершилось с ошибкой".into());
    }
    let reply: LoginReply = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Не удалось прочитать ответ окна входа SoundCloud")?;
    if let Some(error) = reply.error {
        return Err(error);
    }
    match reply.session {
        Some(session) => restore(session).await.map(Some),
        None => Ok(None),
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn browser_login() -> Result<Option<Connection>, String> {
    Err("Для подключения SoundCloud вставь oauth_token из браузера".into())
}

pub(super) async fn connect(raw: String) -> Result<Connection, String> {
    if raw.trim().is_empty() || raw.len() > 256 * 1024 {
        return Err("Скопируй cookie oauth_token или заголовок Authorization из SoundCloud".into());
    }
    request(json!({"action": "connect", "raw": raw})).await
}

pub(super) async fn restore(session: Value) -> Result<Connection, String> {
    let token = session["oauth_token"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| LOGIN_REQUIRED.to_owned())?;
    let info: ProfileReply = request(json!({"action": "profile", "token": token})).await?;
    Ok(Connection {
        session,
        user_id: info.user_id,
        profile: info.profile,
    })
}

pub(super) async fn forget_login_profile() -> Result<(), String> {
    let profile = login_profile()?;
    tokio::task::spawn_blocking(move || match std::fs::remove_dir_all(profile) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Не удалось удалить локальный профиль SoundCloud".into()),
    })
    .await
    .map_err(|_| "Не удалось очистить профиль SoundCloud")?
}

pub(super) async fn search(query: String, kind: SearchKind) -> Result<SearchResults, String> {
    match kind {
        SearchKind::Tracks => {
            request(json!({"action": "search", "kind": "tracks", "query": query}))
                .await
                .map(SearchResults::Tracks)
        }
        SearchKind::Artists => {
            request(json!({"action": "search", "kind": "artists", "query": query}))
                .await
                .map(SearchResults::Artists)
        }
        SearchKind::Playlists => {
            request(json!({"action": "search", "kind": "playlists", "query": query}))
                .await
                .map(SearchResults::Playlists)
        }
    }
}

pub(super) async fn artist_page(artist: VkArtist) -> Result<ArtistPage, String> {
    let id = artist
        .id
        .ok_or("SoundCloud не вернул ID исполнителя")?;
    request(json!({"action": "artist", "id": id})).await
}

pub(super) async fn artist_tracks(id: String, offset: u32) -> Result<LibraryPage, String> {
    request(json!({"action": "artist_tracks", "id": id, "offset": offset})).await
}

pub(super) async fn playlist(
    playlist: VkPlaylist,
    token: Option<String>,
    offset: u32,
) -> Result<LibraryPage, String> {
    request(json!({
        "action": "playlist",
        "id": playlist.id,
        "secret_token": playlist.access_key,
        "token": token,
        "offset": offset,
    }))
    .await
}

pub(super) async fn library(
    token: String,
    user_id: String,
    offset: u32,
) -> Result<LibraryPage, String> {
    request(json!({
        "action": "library",
        "token": token,
        "user_id": user_id,
        "offset": offset,
    }))
    .await
}

pub(super) async fn playlists(token: String, user_id: String) -> Result<PlaylistPage, String> {
    request(json!({
        "action": "playlists",
        "token": token,
        "user_id": user_id,
    }))
    .await
}

pub(super) async fn liked_ids(token: String) -> Result<Vec<String>, String> {
    request(json!({
        "action": "liked_ids",
        "token": token,
    }))
    .await
}

pub(super) async fn change_playlist(token: String, change: PlaylistChange) -> Result<(), String> {
    let payload = match change {
        PlaylistChange::Create(title) => json!({
            "action": "create_playlist",
            "token": token,
            "title": title,
        }),
        PlaylistChange::Add {
            playlist_id,
            track_id,
        } => json!({
            "action": "add_to_playlist",
            "token": token,
            "playlist": playlist_id,
            "id": track_id,
        }),
        PlaylistChange::Remove { playlist, track } => json!({
            "action": "remove_from_playlist",
            "token": token,
            "playlist": playlist.id,
            "id": track.id,
        }),
        PlaylistChange::Rename { playlist, title } => json!({
            "action": "rename_playlist",
            "token": token,
            "playlist": playlist.id,
            "title": title,
        }),
        PlaylistChange::Delete { playlist } => json!({
            "action": "delete_playlist",
            "token": token,
            "playlist": playlist.id,
        }),
    };
    if request::<bool>(payload).await? {
        Ok(())
    } else {
        Err("SoundCloud не подтвердил изменение плейлиста".into())
    }
}

pub(super) async fn resolve(id: &str, token: Option<String>) -> Result<Vec<Url>, String> {
    let addresses: Vec<String> = request(json!({
        "action": "resolve",
        "id": id,
        "token": token,
    }))
    .await?;
    let urls = stream_addresses(addresses);
    if urls.is_empty() {
        return Err("SoundCloud не вернул доступный аудиопоток".into());
    }
    Ok(urls)
}

pub(super) async fn wave_settings(token: Option<String>) -> Result<WaveSettings, String> {
    request(json!({
        "action": "wave_settings",
        "token": token,
    }))
    .await
}

pub(super) async fn wave(
    token: Option<String>,
    user_id: Option<String>,
    option_id: Option<String>,
    seed: Option<String>,
    exclude: Vec<String>,
) -> Result<Vec<Track>, String> {
    request(json!({
        "action": "wave",
        "token": token,
        "user_id": user_id,
        "option_id": option_id,
        "seed": seed,
        "exclude": exclude,
    }))
    .await
}

fn stream_addresses(addresses: Vec<String>) -> Vec<Url> {
    addresses
        .into_iter()
        .filter_map(|raw| {
            let url = Url::parse(&raw).ok()?;
            let host = url.host_str()?.to_ascii_lowercase();
            (url.scheme() == "https"
                && (host.ends_with(".sndcdn.com") || host.ends_with(".soundcloud.cloud"))
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none())
            .then_some(url)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_addresses_only_accept_https_soundcloud_hosts() {
        let urls = stream_addresses(vec![
            "https://playback.media-streaming.soundcloud.cloud/abc/playlist.m3u8".into(),
            "https://cf-media.sndcdn.com/track.mp3".into(),
            "http://cf-media.sndcdn.com/insecure.mp3".into(),
            "https://evil.example/track.mp3".into(),
            "https://cf-media.sndcdn.com:8443/port.mp3".into(),
            "https://user:pass@cf-media.sndcdn.com/creds.mp3".into(),
        ]);
        assert_eq!(urls.len(), 2);
        assert_eq!(
            urls[0].host_str(),
            Some("playback.media-streaming.soundcloud.cloud")
        );
        assert_eq!(urls[1].host_str(), Some("cf-media.sndcdn.com"));
    }
}

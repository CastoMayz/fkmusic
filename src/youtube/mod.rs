mod login;

use std::{
    path::PathBuf,
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
};
use url::Url;

use crate::{
    desktop,
    model::{
        AccountProfile, LibraryPage, Lyrics, PlaylistChange, PlaylistPage, SearchKind,
        SearchResults, Track, VkPlaylist, WaveSettings,
    },
};

#[cfg(target_os = "macos")]
pub use login::{run_clear_helper, run_helper};

pub const BROWSER_LOGIN_AVAILABLE: bool = cfg!(any(target_os = "linux", target_os = "macos"));
pub const LOGIN_REQUIRED: &str =
    "YouTube Music больше не принимает сохранённый вход. Войди через Google ещё раз.";

#[derive(Clone, Deserialize)]
pub struct Connection {
    pub headers: Value,
    pub profile: AccountProfile,
}

#[derive(Deserialize)]
struct Reply<T> {
    data: Option<T>,
    error: Option<String>,
}

fn bridge_command() -> Command {
    let mut command = Command::new(desktop::python("FKMUSIC_YOUTUBE_PYTHON", "youtube"));
    #[cfg(target_os = "macos")]
    {
        let mut paths: Vec<_> = desktop::bundled_bin()
            .into_iter()
            .chain([PathBuf::from(desktop::HOMEBREW_BIN)])
            .collect();
        if let Some(path) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&path));
        }
        if let Ok(path) = std::env::join_paths(paths) {
            command.env("PATH", path);
        }
    }
    command
        .args([
            "-I",
            "-B",
            "-c",
            include_str!("../../scripts/youtube_bridge.py"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

async fn request<T: DeserializeOwned>(request: Value) -> Result<T, String> {
    bridge_request(request, None).await
}

// Keep one idle guest process. Concurrent preloads never block playback.
// A cancelled request drops its child, so no later caller reads a stale reply.
type IdleWorker = Mutex<Option<Child>>;

async fn bridge_request<T: DeserializeOwned>(
    request: Value,
    worker: Option<&IdleWorker>,
) -> Result<T, String> {
    tokio::time::timeout(Duration::from_secs(30), async {
        let mut idle = worker.and_then(|slot| slot.lock().unwrap().take());
        let mut child = match idle.take_if(|child| matches!(child.try_wait(), Ok(None))) {
            Some(child) => child,
            _ => {
                let mut command = bridge_command();
                if worker.is_some() {
                    command.arg("--streams");
                }
                command.spawn().map_err(|_| "Не удалось запустить YouTube Music. Попробуй перезапустить плеер.")?
            }
        };
        let mut encoded = serde_json::to_vec(&request)
            .map_err(|_| "Не удалось подготовить запрос к YouTube Music")?;
        encoded.push(b'\n');
        child.stdin.as_mut().ok_or("Не удалось подключиться к YouTube Music")?
            .write_all(&encoded)
            .await
            .map_err(|_| "Не удалось отправить запрос в YouTube Music")?;
        let reply: Reply<T> = if let Some(slot) = worker {
            let mut line = Vec::new();
            let stdout = child.stdout.as_mut().ok_or("YouTube Music не ответил")?;
            BufReader::new(stdout)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| "Не удалось получить ответ YouTube Music")?;
            let reply = serde_json::from_slice(&line)
                .map_err(|_| "Не удалось прочитать ответ YouTube Music")?;
            *slot.lock().unwrap() = Some(child);
            reply
        } else {
            let output = child.wait_with_output().await
                .map_err(|_| "YouTube Music не ответил")?;
            if !output.status.success() {
                return Err("Не удалось завершить запрос к YouTube Music".into());
            }
            serde_json::from_slice(&output.stdout)
                .map_err(|_| "Не удалось прочитать ответ YouTube Music")?
        };
        reply.data.ok_or_else(|| {
            reply
                .error
                .unwrap_or_else(|| "Пустой ответ YouTube Music".into())
        })
    })
    .await
    .map_err(|_| "YouTube Music не ответил за 30 секунд".to_owned())?
}

fn login_profile() -> Result<PathBuf, String> {
    desktop::data_dir().map(|directory| directory.join("youtube-login"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Deserialize)]
struct LoginReply {
    session: Option<Value>,
    error: Option<String>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn finish_browser_login(output: std::process::Output) -> Result<Option<Connection>, String> {
    if !output.status.success() || output.stdout.len() > 256 * 1024 {
        return Err("Окно входа YouTube Music завершилось с ошибкой".into());
    }
    let reply: LoginReply = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Не удалось прочитать ответ окна входа YouTube Music")?;
    if let Some(error) = reply.error {
        return Err(error);
    }
    match reply.session {
        Some(headers) => restore(headers).await.map(Some),
        None => Ok(None),
    }
}

#[cfg(target_os = "linux")]
pub async fn browser_login() -> Result<Option<Connection>, String> {
    let output = Command::new("/usr/bin/python3")
        .args([
            "-I",
            "-B",
            "-c",
            include_str!("../../scripts/youtube_login.py"),
        ])
        .arg(login_profile()?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| "Не удалось открыть окно входа")?;
    finish_browser_login(output).await
}

#[cfg(target_os = "macos")]
pub async fn browser_login() -> Result<Option<Connection>, String> {
    let executable = std::env::current_exe().map_err(|_| "Не удалось определить путь к fkmusic")?;
    let output = Command::new(executable)
        .arg("--youtube-login")
        .arg(login_profile()?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|_| "Не удалось открыть окно входа YouTube Music")?;
    finish_browser_login(output).await
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub async fn browser_login() -> Result<Option<Connection>, String> {
    Err("Для подключения аккаунта импортируй сессию из браузера".into())
}

#[cfg(target_os = "macos")]
pub async fn connect(raw: String) -> Result<Connection, String> {
    if raw.trim().is_empty() || raw.len() > 256 * 1024 {
        return Err("Скопируй заголовки запроса из YouTube Music".into());
    }
    request(json!({"action": "connect", "raw": raw})).await
}

pub async fn forget_login_profile() -> Result<(), String> {
    let profile = login_profile()?;
    #[cfg(target_os = "macos")]
    {
        let store_profile = profile.clone();
        let store_id = tokio::task::spawn_blocking(move || login::read_store_id(&store_profile))
            .await
            .map_err(|_| "Не удалось очистить профиль YouTube Music")?;
        if let Some(store_id) = store_id {
            let executable =
                std::env::current_exe().map_err(|_| "Не удалось определить путь к fkmusic")?;
            let status = tokio::time::timeout(
                Duration::from_secs(6),
                Command::new(executable)
                    .arg("--youtube-login-clear")
                    .arg(store_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .kill_on_drop(true)
                    .status(),
            )
            .await
            .map_err(|_| "Не удалось вовремя очистить профиль входа YouTube Music")?
            .map_err(|_| "Не удалось запустить очистку профиля входа YouTube Music")?;
            if !status.success() {
                return Err("Не удалось очистить профиль входа YouTube Music".into());
            }
        }
    }
    tokio::task::spawn_blocking(move || match std::fs::remove_dir_all(profile) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Не удалось удалить локальный профиль YouTube Music".into()),
    })
    .await
    .map_err(|_| "Не удалось очистить профиль YouTube Music")?
}

pub async fn restore(headers: Value) -> Result<Connection, String> {
    let profile = request(json!({"action": "profile", "headers": headers})).await?;
    Ok(Connection { headers, profile })
}

pub async fn search(query: String, kind: SearchKind) -> Result<SearchResults, String> {
    match kind {
        SearchKind::Tracks => {
            request(json!({"action": "search", "kind": "tracks", "query": query}))
                .await
                .map(SearchResults::Tracks)
        }
        SearchKind::Playlists => {
            request(json!({"action": "search", "kind": "playlists", "query": query}))
                .await
                .map(SearchResults::Playlists)
        }
        SearchKind::Artists => Err("Выбери треки или плейлисты YouTube Music".into()),
    }
}

pub async fn library(headers: Value, offset: u32) -> Result<LibraryPage, String> {
    request(json!({"action": "library", "headers": headers, "offset": offset})).await
}

pub async fn lyrics(id: &str) -> Result<Option<Lyrics>, String> {
    let response: Lyrics = request(json!({"action": "lyrics", "id": id})).await?;
    Ok((!response.lines.is_empty()).then_some(response))
}

pub async fn playlists(headers: Value) -> Result<PlaylistPage, String> {
    request(json!({"action": "playlists", "headers": headers})).await
}

pub async fn set_song_like(headers: Value, id: String, liked: bool) -> Result<bool, String> {
    request(json!({"action":"song_like", "headers":headers, "id":id, "liked":liked})).await
}

pub async fn set_song_dislike(headers: Value, id: String, disliked: bool) -> Result<bool, String> {
    request(json!({"action":"song_dislike", "headers":headers, "id":id, "disliked":disliked})).await
}

pub async fn liked_ids(headers: Value) -> Result<Vec<String>, String> {
    request(json!({"action":"liked_ids", "headers":headers})).await
}

pub async fn change_playlist(headers: Value, change: PlaylistChange) -> Result<(), String> {
    let payload = match change {
        PlaylistChange::Create(title) => json!({
            "action":"create_playlist", "headers":headers, "title":title,
        }),
        PlaylistChange::Add {
            playlist_id,
            track_id,
        } => json!({
            "action":"add_to_playlist", "headers":headers, "playlist":playlist_id, "id":track_id,
        }),
        PlaylistChange::Remove { playlist, track } => json!({
            "action":"remove_from_playlist",
            "headers":headers,
            "playlist":playlist.id,
            "id":track.id,
            "item_id":track.playlist_item_id,
        }),
        PlaylistChange::Rename { playlist, title } => json!({
            "action":"rename_playlist", "headers":headers, "playlist":playlist.id, "title":title,
        }),
        PlaylistChange::Delete { playlist } => json!({
            "action":"delete_playlist", "headers":headers, "playlist":playlist.id,
        }),
    };
    if request::<bool>(payload).await? {
        Ok(())
    } else {
        Err("YouTube Music не подтвердил изменение плейлиста".into())
    }
}

pub async fn playlist(
    playlist: VkPlaylist,
    headers: Option<Value>,
    offset: u32,
) -> Result<LibraryPage, String> {
    let headers = if playlist.access_key.as_deref() == Some("personal") {
        Some(headers.ok_or("Подключи YouTube Music в настройках")?)
    } else {
        None
    };
    request(json!({
        "action": "playlist",
        "headers": headers,
        "id": playlist.id,
        "album": playlist.is_album(),
        "offset": offset,
    }))
    .await
}

pub async fn wave_settings(headers: Option<Value>) -> Result<WaveSettings, String> {
    request(json!({
        "action": "wave_settings",
        "headers": headers,
    }))
    .await
}

pub async fn wave(
    headers: Option<Value>,
    mood_params: Option<String>,
    seed: Option<String>,
    exclude: Vec<String>,
) -> Result<Vec<Track>, String> {
    request(json!({
        "action": "wave",
        "headers": headers,
        "mood_params": mood_params,
        "seed": seed,
        "exclude": exclude,
    }))
    .await
}

#[derive(Default)]
pub struct DirectPlayer {
    worker: IdleWorker,
    visitor: Mutex<Option<(String, Instant)>>,
    rejected: Mutex<Option<(String, Instant)>>,
}

#[derive(Deserialize)]
struct DirectReply {
    urls: Vec<String>,
    visitor: Option<String>,
    #[serde(default)]
    needs_login: bool,
}

impl DirectPlayer {
    pub async fn resolve(&self, id: &str) -> Vec<Url> {
        let visitor = self
            .visitor
            .lock()
            .expect("YouTube guest session lock")
            .as_ref()
            .filter(|(_, started)| started.elapsed() < Duration::from_secs(30 * 60))
            .map(|(value, _)| value.clone());
        let reply = tokio::time::timeout(
            Duration::from_secs(3),
            bridge_request::<DirectReply>(
                json!({"action": "resolve_direct", "id": id, "visitor": visitor}),
                Some(&self.worker),
            ),
        )
        .await;
        let Ok(Ok(reply)) = reply else {
            return Vec::new();
        };
        if let Some(visitor) = reply.visitor.filter(|value| !value.is_empty()) {
            *self.visitor.lock().expect("YouTube guest session lock") =
                Some((visitor, Instant::now()));
        }
        if reply.needs_login {
            *self.rejected.lock().expect("YouTube guest rejection lock") =
                Some((id.to_owned(), Instant::now()));
        }
        stream_addresses(reply.urls)
    }

    pub fn requires_login(&self, id: &str) -> bool {
        self.rejected.lock().expect("YouTube guest rejection lock")
            .as_ref()
            .is_some_and(|(rejected, at)| rejected == id && at.elapsed() < Duration::from_secs(30))
    }

    pub async fn extract(&self, id: &str) -> Result<Vec<Url>, String> {
        let addresses: Vec<String> =
            bridge_request(json!({"action": "resolve", "id": id}), Some(&self.worker)).await?;
        available_streams(addresses)
    }
}

pub const GUEST_LOGIN_REQUIRED: &str = "YOUTUBE_GUEST_LOGIN_REQUIRED";

pub async fn account_stream(id: &str, cookie: &str) -> Result<Vec<Url>, String> {
    // A one-shot process keeps account data out of the reusable guest worker.
    let addresses: Vec<String> = request(json!({
        "action": "resolve_account", "id": id, "cookie": cookie,
    }))
    .await?;
    available_streams(addresses)
}

fn available_streams(addresses: Vec<String>) -> Result<Vec<Url>, String> {
    let urls = stream_addresses(addresses);
    if urls.is_empty() {
        return Err("YouTube не вернул доступный аудиопоток".into());
    }
    Ok(urls)
}

fn stream_addresses(addresses: Vec<String>) -> Vec<Url> {
    addresses
        .into_iter()
        .filter_map(|raw| {
            let url = Url::parse(&raw).ok()?;
            (url.scheme() == "https"
                && url.host_str()?.ends_with(".googlevideo.com")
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

    #[tokio::test]
    async fn stream_worker_reuses_process_and_rejects_account_requests() {
        let player = DirectPlayer::default();
        let pid = || {
            player
                .worker
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .id()
                .unwrap()
        };
        let error = bridge_request::<Value>(json!({"action": "profile"}), Some(&player.worker))
            .await
            .unwrap_err();
        assert!(error.contains("недоступен"));
        let error = bridge_request::<Value>(
            json!({"action": "resolve_account", "id": "test"}),
            Some(&player.worker),
        ).await.unwrap_err();
        assert!(error.contains("недоступен"));
        let first = pid();
        assert!(player.resolve("bad").await.is_empty());
        assert_eq!(pid(), first);
        let mut child = player.worker.lock().unwrap().take().unwrap();
        child.kill().await.unwrap();
        *player.worker.lock().unwrap() = Some(child);
        assert!(player.resolve("bad").await.is_empty());
        assert_ne!(pid(), first);
    }
}

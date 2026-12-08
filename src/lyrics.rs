use std::{process::Stdio, sync::Arc, time::Duration};

use iced::{Task, task::Handle};
use serde::Deserialize;
use serde_json::json;
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};
use url::Url;

use crate::{Message, Source, Track, youtube};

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
    fn prepared(mut self) -> Option<Self> {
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

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Lookup {
    pub lyrics: Option<Lyrics>,
    pub url: Option<String>,
    pub error: bool,
}

#[derive(Default)]
pub struct State {
    track: Option<Track>,
    request: Option<Handle>,
    pub generation: u64,
    pub result: Option<Arc<Lookup>>,
    pub follow: bool,
}

impl State {
    pub fn matches(&self, track: &Track) -> bool {
        self.track
            .as_ref()
            .is_some_and(|current| current.same(track))
    }

    pub fn refresh(&mut self, source: &Source, track: Track) -> Task<Message> {
        self.track = Some(track.clone());
        self.request = None;
        self.result = None;
        self.follow = true;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let source = source.clone();
        let (task, handle) =
            Task::perform(async move { lookup(source, track).await }, move |result| {
                Message::LyricsLoaded(generation, Arc::new(result))
            })
            .abortable();
        self.request = Some(handle.abort_on_drop());
        task
    }

    pub fn complete(&mut self, generation: u64, result: Arc<Lookup>) {
        if generation == self.generation {
            self.request = None;
            self.result = Some(result);
        }
    }
}

async fn lookup(source: Source, track: Track) -> Lookup {
    if source.is_demo() {
        return Lookup {
            lyrics: demo(&track),
            ..Lookup::default()
        };
    }
    let native = timeout(Duration::from_secs(10), async {
        if track.is_youtube() {
            youtube::lyrics(&track.id).await
        } else {
            source.lyrics(&track).await
        }
    })
    .await;
    let native = native
        .ok()
        .and_then(Result::ok)
        .flatten()
        .and_then(Lyrics::prepared);
    if native.as_ref().is_some_and(Lyrics::timed) {
        return Lookup {
            lyrics: native,
            ..Lookup::default()
        };
    }
    let mut result = timeout(Duration::from_secs(14), external(&track, native.is_some()))
        .await
        .ok()
        .flatten()
        .unwrap_or(Lookup {
            error: true,
            ..Lookup::default()
        });
    result.lyrics = result.lyrics.take().and_then(Lyrics::prepared);
    if native.is_some() && !result.lyrics.as_ref().is_some_and(Lyrics::timed) {
        result.lyrics = native;
        result.error = false;
    }
    result
}

async fn external(track: &Track, timed_only: bool) -> Option<Lookup> {
    let mut child = Command::new(if cfg!(target_os = "macos") {
        crate::desktop::python("FKMUSIC_VK_PYTHON", "vk")
    } else {
        "python3".into()
    })
    .args([
        "-I",
        "-B",
        "-c",
        include_str!("../scripts/lyrics_bridge.py"),
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true)
    .spawn()
    .ok()?;
    let request = json!({"artist": track.artist, "title": track.title, "seconds": track.seconds, "timed_only": timed_only});
    let mut input = child.stdin.take()?;
    input.write_all(request.to_string().as_bytes()).await.ok()?;
    drop(input);
    let output = child.wait_with_output().await.ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

pub fn genius_url(track: &Track, lookup: Option<&Lookup>) -> Url {
    let page = lookup
        .and_then(|lookup| {
            lookup
                .lyrics
                .as_ref()
                .and_then(|lyrics| lyrics.url.as_ref())
                .or(lookup.url.as_ref())
        })
        .and_then(|raw| Url::parse(raw).ok())
        .filter(|url| {
            url.scheme() == "https"
                && url.host_str() == Some("genius.com")
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && url.path().ends_with("-lyrics")
        });
    page.unwrap_or_else(|| {
        let mut url = Url::parse("https://genius.com/search").expect("Genius search URL");
        url.query_pairs_mut()
            .append_pair("q", &format!("{} {}", track.artist, track.title));
        url
    })
}

fn demo(track: &Track) -> Option<Lyrics> {
    if track.id == "2" {
        return None;
    }
    let timed = track.id == "0";
    let lines = if timed {
        &[
            "Город гасит окна.",
            "Синий час ложится на дворы.",
            "За стеклом последний отблеск солнца.",
            "Между крышами зажглись огни.",
            "Стихли шаги на лестнице.",
            "Скоро набережную скроет тень.",
            "Слышно, как вода касается причала.",
            "И на этом кончился наш день.",
        ][..]
    } else {
        &[
            "Тёплый круг настольной лампы.",
            "На столе раскрытая тетрадь.",
            "",
            "Медленный свет остаётся до утра.",
            "За окном пустеет переулок.",
            "Завтра снова будет много дел.",
        ][..]
    };
    let lines = lines
        .iter()
        .enumerate()
        .map(|(index, text)| Line {
            text: (*text).into(),
            start_ms: timed.then_some(index as u64 * 2700),
            end_ms: None,
        })
        .collect();
    Some(Lyrics {
        source: "Демо".into(),
        lines,
        url: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_lines_use_milliseconds_and_respect_gaps() {
        let lyrics: Lyrics = serde_json::from_str(
            r#"{"lines":[
                {"text":"Вторая строка","start_ms":3000},
                {"text":"Первая строка","start_ms":1000,"end_ms":2900},
                {"text":"","start_ms":4000}
            ]}"#,
        )
        .unwrap();
        let lyrics = lyrics.prepared().unwrap();
        for (ms, line) in [
            (999, None),
            (1000, Some(0)),
            (2900, None),
            (3000, Some(1)),
            (4000, None),
        ] {
            assert_eq!(lyrics.line_at(Duration::from_millis(ms)), line, "{ms}");
        }
    }

    #[test]
    fn previous_tracks_cannot_replace_the_current_lyrics() {
        let mut state = State::default();
        let mut tracks = crate::source::demo_tracks().into_iter();
        let _first = state.refresh(&Source::Demo, tracks.next().unwrap());
        let obsolete = state.generation;
        let _second = state.refresh(&Source::Demo, tracks.next().unwrap());
        state.complete(obsolete, Arc::new(Lookup::default()));
        assert!(state.result.is_none());
        assert!(state.request.is_some());
        state.complete(state.generation, Arc::new(Lookup::default()));
        assert!(state.result.is_some());
    }
}

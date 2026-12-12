use std::{process::Stdio, sync::Arc, time::Duration};

use iced::{Task, task::Handle};
use serde::Deserialize;
use serde_json::json;
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};
use url::Url;

use crate::{
    desktop,
    model::{Line, Lyrics, Track},
    source::Source,
    youtube,
};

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
    generation: u64,
    result: Option<Arc<Lookup>>,
    follow: bool,
}

impl State {
    pub fn matches(&self, track: &Track) -> bool {
        self.track
            .as_ref()
            .is_some_and(|current| current.same(track))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn following(&self) -> bool {
        self.follow
    }

    pub fn toggle_follow(&mut self) {
        self.follow = !self.follow;
    }

    pub fn pause_follow(&mut self) {
        self.follow = false;
    }

    pub fn is_loaded(&self) -> bool {
        self.result.is_some()
    }

    pub fn has_error(&self) -> bool {
        self.result.as_deref().is_some_and(|result| result.error)
    }

    pub fn lyrics(&self) -> Option<&Lyrics> {
        self.result
            .as_deref()
            .and_then(|result| result.lyrics.as_ref())
    }

    pub fn source_label(&self) -> Option<&str> {
        self.lyrics()
            .map(|lyrics| lyrics.source.as_str())
            .filter(|source| !source.is_empty())
    }

    pub fn genius_url(&self, track: &Track) -> Url {
        genius_url(track, self.result.as_deref())
    }

    pub fn refresh(&mut self, source: &Source, track: Track) -> Task<(u64, Arc<Lookup>)> {
        self.track = Some(track.clone());
        self.request = None;
        self.result = None;
        self.follow = true;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let source = source.clone();
        let (task, handle) =
            Task::perform(async move { lookup(source, track).await }, move |result| {
                (generation, Arc::new(result))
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
        match track.platform() {
            crate::model::Platform::YouTube => youtube::lyrics(&track.id).await,
            crate::model::Platform::SoundCloud => Ok(None),
            crate::model::Platform::Vk => source.lyrics(&track).await,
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
    let mut child = Command::new(desktop::python("FKMUSIC_VK_PYTHON", "vk"))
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
        let mut tracks = crate::model::demo_tracks().into_iter();
        let _first = state.refresh(&Source::Demo, tracks.next().unwrap());
        let obsolete = state.generation();
        let _second = state.refresh(&Source::Demo, tracks.next().unwrap());
        state.complete(obsolete, Arc::new(Lookup::default()));
        assert!(!state.is_loaded());
        assert!(state.request.is_some());
        state.complete(state.generation(), Arc::new(Lookup::default()));
        assert!(state.is_loaded());
    }
}

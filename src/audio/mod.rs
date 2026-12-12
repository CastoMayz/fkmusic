use std::{
    collections::{HashSet, VecDeque},
    process::Stdio,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use rodio::{
    DeviceSinkBuilder, MixerDeviceSink, Player, Source,
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    },
    source::SineWave,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::mpsc,
    time::{Instant, timeout, timeout_at},
};
use url::Url;

mod meter;

pub use meter::{AudioMeter, BANDS};

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
const CHUNK_BYTES: usize = 8192;
const QUEUE_CHUNKS: usize = 48;
const START_TIMEOUT: Duration = Duration::from_secs(10);
const SWITCH_TIMEOUT: Duration = Duration::from_secs(6);
const STALL_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_RECOVERIES: usize = 2;

#[derive(Default)]
pub struct StreamState {
    samples: AtomicU64,
    format: RwLock<Option<StreamFormat>>,
    waiting_for_audio: AtomicBool,
    trying_fallback: AtomicBool,
    recovering: AtomicBool,
    lookup_ms: AtomicU64,
    ready_ms: AtomicU64,
}

#[derive(Clone, Copy)]
pub struct StreamFormat {
    codec: &'static str,
    sample_rate: Option<u32>,
    sample_bits: Option<u8>,
    kbps: Option<u32>,
}

impl StreamFormat {
    pub fn label(self) -> String {
        let mut label = self.codec.to_owned();
        if let Some(rate) = self.sample_rate {
            let whole = rate / 1_000;
            let fraction = format!("{:03}", rate % 1_000);
            let fraction = fraction.trim_end_matches('0');
            if fraction.is_empty() {
                label.push_str(&format!(" · {whole} кГц"));
            } else {
                label.push_str(&format!(" · {whole},{fraction} кГц"));
            }
        }
        if let Some(bits) = self.sample_bits {
            label.push_str(&format!(" · {bits} бит"));
        }
        if let Some(kbps) = self.kbps {
            label.push_str(&format!(" · {kbps} кбит/с"));
        }
        label
    }
}

impl StreamState {
    pub fn format(&self) -> Option<StreamFormat> {
        *self.format.read().expect("audio format lock")
    }

    pub fn started(&self) -> bool {
        self.samples.load(Ordering::Relaxed) > 0
    }

    pub fn recovering(&self) -> bool {
        self.recovering.load(Ordering::Relaxed)
    }

    pub fn buffering(&self) -> bool {
        self.ready_ms.load(Ordering::Relaxed) == 0 || self.recovering()
    }

    pub fn starting_label(&self) -> &'static str {
        if self.waiting_for_audio.load(Ordering::Relaxed) {
            if self.trying_fallback.load(Ordering::Relaxed) {
                "Пробуем запасной аудиопоток…"
            } else {
                "Ждём начало аудиопотока…"
            }
        } else {
            "Получаем адрес трека…"
        }
    }

    pub fn slow_start_label(&self) -> Option<String> {
        let total = self.ready_ms.load(Ordering::Relaxed);
        if total < 2_000 {
            return None;
        }
        let lookup = self.lookup_ms.load(Ordering::Relaxed);
        let seconds = |ms| format!("{:.1}", ms as f64 / 1000.0).replace('.', ",");
        Some(format!(
            "Запуск: адрес {} с · ожидание аудио {} с",
            seconds(lookup),
            seconds(total.saturating_sub(lookup))
        ))
    }
}

pub struct Audio {
    player: Player,
    output: MixerDeviceSink,
    duration: Duration,
    offset: Duration,
    stream: Option<Arc<StreamState>>,
    meter: Arc<AudioMeter>,
}

pub fn output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for device in devices {
        if device.default_output_config().is_err() {
            continue;
        }
        let Ok(description) = device.description() else {
            continue;
        };
        let name = description.name().trim().to_owned();
        if name.is_empty() || name.eq_ignore_ascii_case("null") || !seen.insert(name.clone()) {
            continue;
        }
        names.push(name);
    }
    names
}

fn open_output(device_name: Option<&str>) -> Result<MixerDeviceSink, String> {
    if let Some(target) = device_name
        && let Ok(devices) = cpal::default_host().output_devices()
    {
        for device in devices {
            if let Ok(description) = device.description()
                && description.name() == target
                && let Ok(builder) = DeviceSinkBuilder::from_device(device)
                && let Ok(mut output) = builder.open_sink_or_fallback()
            {
                output.log_on_drop(false);
                return Ok(output);
            }
        }
    }
    let mut output = DeviceSinkBuilder::open_default_sink()
        .map_err(|error| format!("Нет доступного аудиовыхода: {error}"))?;
    output.log_on_drop(false);
    Ok(output)
}

impl Audio {
    pub fn demo(
        index: usize,
        offset: Duration,
        volume: f32,
        output: Option<MixerDeviceSink>,
        device_name: Option<&str>,
    ) -> Result<Self, String> {
        let duration = Duration::from_secs(24);
        let offset = offset.min(duration.saturating_sub(Duration::from_millis(100)));
        let hz = [220., 261.63, 329.63][index % 3];
        let signal = SineWave::new(hz)
            .amplify(0.055)
            .mix(SineWave::new(hz * 1.5).amplify(0.018))
            .take_duration(duration)
            .fade_in(Duration::from_secs(1))
            .skip_duration(offset);
        Self::new(signal, duration, volume, offset, None, output, device_name)
    }

    pub fn streaming(
        duration: Duration,
        offset: Duration,
        volume: f32,
        output: Option<MixerDeviceSink>,
        device_name: Option<&str>,
    ) -> Result<(Self, StreamInput), String> {
        let (sender, receiver) = mpsc::channel(QUEUE_CHUNKS);
        let state = Arc::new(StreamState::default());
        let receiver = BufferedPcm {
            receiver,
            samples: Vec::new().into_iter(),
            state: state.clone(),
            side: 0,
        };
        let audio = Self::new(
            receiver,
            duration,
            volume,
            offset,
            Some(state.clone()),
            output,
            device_name,
        )?;
        Ok((audio, StreamInput { sender, state }))
    }

    fn new(
        source: impl Source + Send + 'static,
        duration: Duration,
        volume: f32,
        offset: Duration,
        stream: Option<Arc<StreamState>>,
        output: Option<MixerDeviceSink>,
        device_name: Option<&str>,
    ) -> Result<Self, String> {
        let output = match output {
            Some(output) => output,
            None => open_output(device_name)?,
        };
        let player = Player::connect_new(output.mixer());
        let meter = Arc::new(AudioMeter::default());
        player.set_volume(volume);
        player.append(meter::MeteredSource::new(source, meter.clone()));
        Ok(Self {
            player,
            output,
            duration,
            offset,
            stream,
            meter,
        })
    }

    pub fn position(&self) -> Duration {
        self.stream.as_ref().map_or_else(
            || self.offset + self.player.get_pos(),
            |state| self.offset + sample_time(state.samples.load(Ordering::Relaxed)),
        )
    }

    pub fn remaining(&self) -> Duration {
        self.duration.saturating_sub(self.position())
    }

    pub fn buffering(&self) -> bool {
        self.stream.as_ref().is_some_and(|stream| stream.buffering())
    }

    pub fn stream_started(&self) -> bool {
        self.stream.as_ref().is_some_and(|stream| stream.started())
    }

    pub fn status_label(&self) -> String {
        match &self.stream {
            Some(stream) if stream.recovering() => "Восстанавливаем аудиопоток…".into(),
            Some(stream) if !stream.buffering() => stream
                .format()
                .map_or_else(|| "Поток".into(), |format| format.label()),
            Some(stream) => stream.starting_label().into(),
            None => "Тестовый сигнал".into(),
        }
    }

    pub fn slow_start_label(&self) -> Option<String> {
        self.stream
            .as_ref()
            .and_then(|stream| stream.slow_start_label())
    }
    pub fn paused(&self) -> bool {
        self.player.is_paused()
    }
    pub fn finished(&self) -> bool {
        self.player.empty()
    }

    pub fn into_output(self) -> MixerDeviceSink {
        drop(self.player);
        self.meter.reset();
        self.output
    }
    pub fn meter(&self) -> Arc<AudioMeter> {
        self.meter.clone()
    }
    pub fn volume(&self, volume: f32) {
        self.player.set_volume(volume);
    }
    pub fn play(&self) {
        if self.paused() {
            self.player.play();
        }
    }

    pub fn pause(&self) {
        if !self.paused() {
            self.player.pause();
            self.meter.reset();
        }
    }

    pub fn toggle(&self) {
        if self.paused() {
            self.play();
        } else {
            self.pause();
        }
    }
}

struct BufferedPcm {
    receiver: mpsc::Receiver<Vec<f32>>,
    samples: std::vec::IntoIter<f32>,
    state: Arc<StreamState>,
    side: u16,
}

impl Iterator for BufferedPcm {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        // Start new chunks on a stereo frame boundary, including after an underrun.
        if self.samples.len() == 0 && self.side == 0 {
            match self.receiver.try_recv() {
                Ok(samples) => self.samples = samples.into_iter(),
                Err(mpsc::error::TryRecvError::Disconnected) => return None,
                Err(mpsc::error::TryRecvError::Empty) => {}
            }
        }
        self.side = (self.side + 1) % CHANNELS;
        let sample = self.samples.next();
        if sample.is_some() {
            self.state.samples.fetch_add(1, Ordering::Relaxed);
        }
        Some(sample.unwrap_or(0.))
    }
}

impl Source for BufferedPcm {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        std::num::NonZeroU16::new(CHANNELS).expect("nonzero constant")
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        std::num::NonZeroU32::new(RATE).expect("nonzero constant")
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

pub struct StreamInput {
    sender: mpsc::Sender<Vec<f32>>,
    state: Arc<StreamState>,
}

fn sample_time(samples: u64) -> Duration {
    Duration::from_secs_f64(samples as f64 / f64::from(RATE * u32::from(CHANNELS)))
}

struct Progress {
    requested: Instant,
    offset: Duration,
    sent: u64,
}

impl Progress {
    fn position(&self) -> Duration {
        self.offset + sample_time(self.sent)
    }
}

impl StreamInput {
    pub async fn run<F: Future<Output = Result<Vec<Url>, String>>>(
        self,
        initial: impl Future<Output = Vec<Url>>,
        mut resolve: impl FnMut() -> F,
        offset: Duration,
        duration: Duration,
        on_ready: impl Fn(&Url),
    ) -> Result<(), String> {
        let mut progress = Progress {
            requested: Instant::now(),
            offset,
            sent: 0,
        };
        let mut addresses = VecDeque::from(initial.await);
        self.state.lookup_ms.store(
            progress.requested.elapsed().as_millis() as u64,
            Ordering::Relaxed,
        );
        let mut tried = HashSet::new();
        let mut lookups = 0;
        let mut recoveries = 0;
        let mut last_error = "Источник не предоставил адрес потока".to_owned();
        loop {
            let Some(url) = addresses.pop_front() else {
                if lookups >= if progress.sent == 0 { 1 } else { 2 } {
                    return Err(last_error);
                }
                lookups += 1;
                self.state.waiting_for_audio.store(false, Ordering::Relaxed);
                let lookup = Instant::now();
                let fresh = resolve().await?;
                if progress.sent == 0 {
                    self.state
                        .lookup_ms
                        .fetch_add(lookup.elapsed().as_millis() as u64, Ordering::Relaxed);
                }
                addresses.extend(fresh.iter().filter(|url| !tried.contains(*url)).cloned());
                if addresses.is_empty() {
                    // Allow the renewed lookup to retry the only viable address.
                    tried.clear();
                    addresses.extend(fresh.into_iter().take(1));
                }
                continue;
            };
            if !tried.insert(url.clone()) {
                continue;
            }
            self.state.waiting_for_audio.store(true, Ordering::Relaxed);
            if progress.sent == 0 {
                self.state
                    .trying_fallback
                    .store(tried.len() > 1, Ordering::Relaxed);
                *self.state.format.write().expect("audio format lock") = None;
            }
            let before = progress.sent;
            let start_timeout = if addresses.is_empty() && lookups > 0 {
                START_TIMEOUT
            } else {
                SWITCH_TIMEOUT
            };
            let result = self
                .run_candidate(&url, &mut progress, start_timeout, || on_ready(&url))
                .await;
            let remaining = duration.saturating_sub(progress.position());
            last_error = match result {
                Ok(()) if remaining <= Duration::from_secs(8).max(duration / 25) => return Ok(()),
                Ok(()) => "Поток завершился раньше конца трека.".into(),
                Err(_)
                    if progress.sent > before
                        && !duration.is_zero()
                        && remaining <= Duration::from_millis(350) =>
                {
                    return Ok(());
                }
                Err(error) => error,
            };
            if progress.sent > before {
                recoveries += 1;
                if recoveries > MAX_RECOVERIES {
                    return Err(last_error);
                }
                // Preserve both the decoded samples already in the buffer and
                // the playback clock. The next decoder opens at their end.
                self.state.recovering.store(true, Ordering::Relaxed);
            }
        }
    }

    async fn run_candidate(
        &self,
        url: &Url,
        progress: &mut Progress,
        start_timeout: Duration,
        on_ready: impl Fn(),
    ) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        let mut command = {
            let binary = crate::desktop::bundled_bin()
                .into_iter()
                .chain([crate::desktop::HOMEBREW_BIN.into()])
                .map(|path| path.join("ffmpeg"))
                .find(|path| path.is_file())
                .unwrap_or_else(|| "ffmpeg".into());
            Command::new(binary)
        };
        #[cfg(not(target_os = "macos"))]
        let mut command = Command::new("ffmpeg");
        command.args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "info",
            "-nostats",
            "-xerror",
            "-protocol_whitelist",
            "http,https,tcp,tls,crypto",
            "-rw_timeout",
            "15000000",
            "-probesize",
            "262144",
            "-analyzeduration",
            "1500000",
        ]);
        let offset = progress.position();
        if !offset.is_zero() {
            command
                .arg("-ss")
                .arg(format!("{:.3}", offset.as_secs_f64()));
        }
        let mut child = command
            .arg("-i")
            .arg(url.as_str())
            .args([
                "-map", "0:a:0", "-vn", "-sn", "-dn", "-ar", "48000", "-ac", "2", "-f", "f32le",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("Не удалось запустить FFmpeg: {error}"))?;
        let pcm = child.stdout.take().ok_or("FFmpeg не открыл выход аудио")?;
        let messages = child.stderr.take().ok_or("FFmpeg не открыл диагностику")?;
        let (success, ()) = tokio::try_join!(
            async {
                self.copy_samples(pcm, progress, start_timeout, on_ready)
                    .await?;
                timeout(START_TIMEOUT, child.wait())
                    .await
                    .map_err(|_| "Декодер перестал отвечать")?
                    .map(|status| status.success())
                    .map_err(|_| "Не удалось завершить воспроизведение".to_owned())
            },
            async {
                self.read_format(messages).await;
                Ok::<(), String>(())
            }
        )?;
        if success {
            Ok(())
        } else {
            Err("Поток оборвался во время воспроизведения.".into())
        }
    }

    async fn copy_samples(
        &self,
        mut pcm: tokio::process::ChildStdout,
        progress: &mut Progress,
        start_timeout: Duration,
        on_ready: impl Fn(),
    ) -> Result<(), String> {
        let mut buffer = [0; CHUNK_BYTES + 7];
        let mut pending = 0;
        let before = progress.sent;
        let mut deadline = Instant::now() + start_timeout;
        loop {
            let count = timeout_at(deadline, pcm.read(&mut buffer[pending..]))
                .await
                .map_err(|_| {
                    if progress.sent == before {
                        "Сервер не начал отдавать аудио вовремя"
                    } else {
                        "Поток перестал отдавать аудио"
                    }
                })?
                .map_err(|_| "Поток аудио оборвался")?;
            if count == 0 {
                break;
            }
            let total = pending + count;
            let complete = total - total % 8;
            if complete > 0 {
                let (samples, _) = buffer[..complete].as_chunks::<4>();
                let samples = samples.iter().copied().map(f32::from_le_bytes).collect();
                if self.sender.send(samples).await.is_err() {
                    return Ok(());
                }
                if progress.sent == before {
                    on_ready();
                    self.state.recovering.store(false, Ordering::Relaxed);
                    if before == 0 {
                        self.state.ready_ms.store(
                            (progress.requested.elapsed().as_millis() as u64).max(1),
                            Ordering::Relaxed,
                        );
                    }
                }
                progress.sent += (complete / std::mem::size_of::<f32>()) as u64;
                deadline = Instant::now() + STALL_TIMEOUT;
            }
            buffer.copy_within(complete..total, 0);
            pending = total - complete;
        }
        if progress.sent == before {
            return Err("Поток не содержит доступного аудио".into());
        }
        if pending != 0 {
            return Err("Поток завершился на неполном аудиокадре".into());
        }
        Ok(())
    }

    async fn read_format(&self, messages: tokio::process::ChildStderr) {
        let mut lines = BufReader::new(messages).lines();
        let mut looking = true;
        while let Ok(Some(line)) = lines.next_line().await {
            if line.starts_with("Output #") {
                looking = false;
            }
            if looking && let Some(format) = input_format(&line) {
                *self.state.format.write().expect("audio format lock") = Some(format);
                looking = false;
            }
        }
    }
}

fn input_format(line: &str) -> Option<StreamFormat> {
    if !line.trim_start().starts_with("Stream #0:") {
        return None;
    }
    let (_, info) = line.split_once("Audio: ")?;
    let codec = match info.split([' ', ',', '(']).next()? {
        "flac" => "FLAC",
        "aac" | "aac_latm" => "AAC",
        "mp3" | "mp3float" => "MP3",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        "alac" => "ALAC",
        pcm if pcm.starts_with("pcm_") => "PCM",
        _ => "Другой кодек",
    };
    let mut format = StreamFormat {
        codec,
        sample_rate: None,
        sample_bits: None,
        kbps: None,
    };
    for field in info.split(',').map(str::trim) {
        if let Some(hz) = field.strip_suffix(" Hz") {
            format.sample_rate = hz.parse().ok();
        }
        if let Some((kbps, _)) = field.split_once(" kb/s") {
            format.kbps = kbps.parse().ok().filter(|value| *value > 0);
        }
        if matches!(codec, "FLAC" | "ALAC" | "PCM") {
            if let Some(bits) = field
                .split_once(" (")
                .and_then(|(_, bits)| bits.strip_suffix(" bit)"))
            {
                format.sample_bits = bits.parse().ok();
            } else if field == "s16" || field == "s16p" {
                format.sample_bits = Some(16);
            }
        }
    }
    Some(format)
}

#[cfg(test)]
mod tests;

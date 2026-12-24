use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use rodio::Source;
use tokio::sync::Notify;

use super::{CHANNELS, CHUNK_BYTES, RATE};

const CHUNK_SAMPLES: usize = CHUNK_BYTES / size_of::<f32>();
const CACHE_SAMPLES: usize = 64 * 1024 * 1024 / size_of::<f32>();
const HISTORY_SAMPLES: u64 = 30 * RATE as u64 * CHANNELS as u64;

#[derive(Default)]
struct Window {
    samples: VecDeque<f32>,
    start: u64,
    closed: bool,
    ended: bool,
}

pub(super) struct PcmBuffer {
    window: Mutex<Window>,
    position: AtomicU64,
    played: AtomicBool,
    advanced: Notify,
    capacity: usize,
    history: u64,
}

impl Default for PcmBuffer {
    fn default() -> Self {
        Self::new(CACHE_SAMPLES, HISTORY_SAMPLES)
    }
}

impl PcmBuffer {
    pub(super) fn new(capacity: usize, history: u64) -> Self {
        Self {
            window: Mutex::new(Window {
                samples: VecDeque::with_capacity(capacity),
                ..Window::default()
            }),
            position: AtomicU64::new(0),
            played: AtomicBool::new(false),
            advanced: Notify::new(),
            capacity,
            history,
        }
    }

    pub(super) fn position(&self) -> u64 {
        self.position.load(Ordering::Relaxed)
    }

    pub(super) fn started(&self) -> bool {
        self.played.load(Ordering::Relaxed)
    }

    pub(super) fn has_audio(&self) -> bool {
        let window = self.window.lock().unwrap();
        self.position() < window.start + window.samples.len() as u64
    }

    pub(super) fn seek(&self, position: u64) -> bool {
        let window = self.window.lock().unwrap();
        if window.ended
            || !(window.start..window.start + window.samples.len() as u64).contains(&position)
        {
            return false;
        }
        self.position.store(position, Ordering::Relaxed);
        drop(window);
        self.advanced.notify_one();
        true
    }

    pub(super) async fn write(&self, samples: &[f32]) {
        debug_assert!(samples.len() <= self.capacity);
        while !self.append(samples) {
            self.advanced.notified().await;
        }
    }

    fn append(&self, samples: &[f32]) -> bool {
        let mut window = self.window.lock().unwrap();
        let overflow = (window.samples.len() + samples.len()).saturating_sub(self.capacity);
        // Keep played samples until space is needed and the listener has moved past them.
        let discardable = self.position().saturating_sub(self.history + window.start);
        if overflow as u64 > discardable {
            return false;
        }
        window.samples.drain(..overflow);
        window.start += overflow as u64;
        window.samples.extend(samples);
        true
    }

    pub(super) fn close(&self) {
        self.window.lock().unwrap().closed = true;
    }

    // A seek can change the cursor while the callback prepares a frame.
    fn claim_frame(&self, position: u64, first: bool) -> bool {
        if self
            .position
            .compare_exchange(
                position,
                position + u64::from(CHANNELS),
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .is_err()
        {
            return false;
        }
        if first {
            self.played.store(true, Ordering::Relaxed);
        }
        true
    }

    fn read(&self, position: u64, output: &mut [f32]) -> Option<usize> {
        let mut window = self.window.lock().unwrap();
        if self.position() != position {
            return Some(0);
        }
        let offset = (position - window.start) as usize;
        let count = (window.samples.len() - offset).min(output.len());
        if count == 0 && window.closed {
            window.ended = true;
            return None;
        }
        let (first, second) = window.samples.as_slices();
        let skip = offset.min(first.len());
        let first = &first[skip..];
        let second = &second[offset - skip..];
        for (out, sample) in output[..count].iter_mut().zip(first.iter().chain(second)) {
            *out = *sample;
        }
        drop(window);
        if count > 0 {
            self.advanced.notify_one();
        }
        Some(count)
    }
}

pub(super) struct BufferedPcm {
    buffer: Arc<PcmBuffer>,
    samples: [f32; CHUNK_SAMPLES],
    from: u64,
    to: u64,
    right: Option<f32>,
    started: bool,
}

impl BufferedPcm {
    pub(super) fn new(buffer: Arc<PcmBuffer>) -> Self {
        Self {
            buffer,
            samples: [0.; CHUNK_SAMPLES],
            from: 0,
            to: 0,
            right: None,
            started: false,
        }
    }
}

impl Iterator for BufferedPcm {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        loop {
            let position = self.buffer.position();
            if !(self.from..self.to).contains(&position) {
                let count = self.buffer.read(position, &mut self.samples)?;
                self.from = position;
                self.to = position + count as u64;
                if count == 0 {
                    if self.buffer.position() != position {
                        continue;
                    }
                    self.right = Some(0.);
                    return Some(0.);
                }
            }
            if !self.buffer.claim_frame(position, !self.started) {
                continue;
            }
            let index = (position - self.from) as usize;
            self.right = Some(self.samples[index + 1]);
            self.started = true;
            return Some(self.samples[index]);
        }
    }
}

impl Source for BufferedPcm {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        CHANNELS.try_into().expect("nonzero channel count")
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        RATE.try_into().expect("nonzero sample rate")
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

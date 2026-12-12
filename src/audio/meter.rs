use std::{
    f32::consts::TAU,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use rodio::Source;

pub const BANDS: usize = 4;

const CUTOFFS_HZ: [f32; 3] = [180., 750., 2_800.];
const BAND_WEIGHTS: [f32; BANDS] = [1.0, 1.65, 2.25, 3.2];
const AGC_FLOOR: f32 = 0.12;
const AGC_ATTACK: f32 = 0.14;
const AGC_RELEASE: f32 = 0.006;
const NOISE_GATE: f32 = 0.025;
const CURVE_EXPONENT: f32 = 0.68;
const AUDIO_ATTACK: f32 = 0.72;
const AUDIO_RELEASE: f32 = 0.26;

#[derive(Default)]
pub struct AudioMeter {
    bands: [AtomicU32; BANDS],
}

impl AudioMeter {
    pub fn levels(&self) -> [f32; BANDS] {
        std::array::from_fn(|i| f32::from_bits(self.bands[i].load(Ordering::Relaxed)))
    }

    pub fn bass(&self) -> f32 {
        let levels = self.levels();
        (levels[0] * 0.72 + levels[1] * 0.28).clamp(0., 1.)
    }

    pub fn set(&self, levels: [f32; BANDS]) {
        for (slot, level) in self.bands.iter().zip(levels) {
            let clamped = if level.is_finite() {
                level.clamp(0., 1.)
            } else {
                0.
            };
            slot.store(clamped.to_bits(), Ordering::Relaxed);
        }
    }

    pub fn reset(&self) {
        self.set([0.; BANDS]);
    }
}

pub(super) struct MeteredSource<S> {
    inner: S,
    meter: Arc<AudioMeter>,
    channels: usize,
    channel_index: usize,
    frame_sum: f32,
    analyzer: BandAnalyzer,
}

impl<S: Source> MeteredSource<S> {
    pub(super) fn new(inner: S, meter: Arc<AudioMeter>) -> Self {
        let channels = usize::from(inner.channels().get()).max(1);
        let sample_rate = inner.sample_rate().get();
        Self {
            inner,
            meter,
            channels,
            channel_index: 0,
            frame_sum: 0.,
            analyzer: BandAnalyzer::new(sample_rate),
        }
    }
}

impl<S: Source> Iterator for MeteredSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let Some(sample) = self.inner.next() else {
            self.meter.reset();
            return None;
        };
        self.frame_sum += sample;
        self.channel_index += 1;
        if self.channel_index >= self.channels {
            let mono = self.frame_sum / self.channels as f32;
            self.frame_sum = 0.;
            self.channel_index = 0;
            if let Some(levels) = self.analyzer.push(mono) {
                self.meter.set(levels);
            }
        }
        Some(sample)
    }
}

impl<S: Source> Source for MeteredSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
}

pub(super) struct BandAnalyzer {
    alphas: [f32; 3],
    // Cascaded 1-pole low-pass and high-pass states for 4 complementary bands.
    lp1a: f32,
    lp1b: f32,
    hp1_lp: f32,
    lp2a: f32,
    lp2b: f32,
    hp2_lp: f32,
    lp3a: f32,
    lp3b: f32,
    hp3_lp: f32,
    sum_sq: [f32; BANDS],
    frames: usize,
    hop_frames: usize,
    agc_peak: f32,
    smoothed: [f32; BANDS],
}

impl BandAnalyzer {
    pub(super) fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let alphas = CUTOFFS_HZ.map(|hz| one_pole_alpha(hz, sr));
        let hop_frames = (sample_rate as usize / 60).clamp(128, 2_048);
        Self {
            alphas,
            lp1a: 0.,
            lp1b: 0.,
            hp1_lp: 0.,
            lp2a: 0.,
            lp2b: 0.,
            hp2_lp: 0.,
            lp3a: 0.,
            lp3b: 0.,
            hp3_lp: 0.,
            sum_sq: [0.; BANDS],
            frames: 0,
            hop_frames,
            agc_peak: AGC_FLOOR,
            smoothed: [0.; BANDS],
        }
    }

    pub(super) fn push(&mut self, mono: f32) -> Option<[f32; BANDS]> {
        let [a1, a2, a3] = self.alphas;

        // Band 0: < 180 Hz (2-pole low-pass)
        self.lp1a += a1 * (mono - self.lp1a);
        self.lp1b += a1 * (self.lp1a - self.lp1b);
        let b0 = self.lp1b;

        // 2-pole high-pass at 180 Hz
        let hp1a = mono - self.lp1a;
        self.hp1_lp += a1 * (hp1a - self.hp1_lp);
        let hp1b = hp1a - self.hp1_lp;

        // Band 1: 180..750 Hz
        self.lp2a += a2 * (hp1b - self.lp2a);
        self.lp2b += a2 * (self.lp2a - self.lp2b);
        let b1 = self.lp2b;

        // 2-pole high-pass at 750 Hz
        let hp2a = hp1b - self.lp2a;
        self.hp2_lp += a2 * (hp2a - self.hp2_lp);
        let hp2b = hp2a - self.hp2_lp;

        // Band 2: 750..2800 Hz
        self.lp3a += a3 * (hp2b - self.lp3a);
        self.lp3b += a3 * (self.lp3a - self.lp3b);
        let b2 = self.lp3b;

        // Band 3: > 2800 Hz
        let hp3a = hp2b - self.lp3a;
        self.hp3_lp += a3 * (hp3a - self.hp3_lp);
        let b3 = hp3a - self.hp3_lp;

        self.sum_sq[0] += b0 * b0;
        self.sum_sq[1] += b1 * b1;
        self.sum_sq[2] += b2 * b2;
        self.sum_sq[3] += b3 * b3;
        self.frames += 1;

        if self.frames < self.hop_frames {
            return None;
        }

        let inv = 1. / self.frames as f32;
        self.frames = 0;

        let mut weighted = [0.; BANDS];
        let mut block_max = 0.0_f32;
        for i in 0..BANDS {
            let rms = (self.sum_sq[i] * inv).sqrt();
            self.sum_sq[i] = 0.;
            weighted[i] = rms * BAND_WEIGHTS[i];
            block_max = block_max.max(weighted[i]);
        }

        let agc_rate = if block_max > self.agc_peak {
            AGC_ATTACK
        } else {
            AGC_RELEASE
        };
        self.agc_peak = (self.agc_peak + agc_rate * (block_max - self.agc_peak)).max(AGC_FLOOR);

        for i in 0..BANDS {
            let norm = (weighted[i] / self.agc_peak).clamp(0., 1.);
            let gated = ((norm - NOISE_GATE) / (1. - NOISE_GATE)).clamp(0., 1.);
            let shaped = if gated > 0. {
                gated.powf(CURVE_EXPONENT)
            } else {
                0.
            };
            let rate = if shaped > self.smoothed[i] {
                AUDIO_ATTACK
            } else {
                AUDIO_RELEASE
            };
            let next = self.smoothed[i] + rate * (shaped - self.smoothed[i]);
            self.smoothed[i] = if next < 0.002 && shaped == 0. {
                0.
            } else {
                next.clamp(0., 1.)
            };
        }

        self.flush_denormals();
        Some(self.smoothed)
    }

    fn flush_denormals(&mut self) {
        for state in [
            &mut self.lp1a,
            &mut self.lp1b,
            &mut self.hp1_lp,
            &mut self.lp2a,
            &mut self.lp2b,
            &mut self.hp2_lp,
            &mut self.lp3a,
            &mut self.lp3b,
            &mut self.hp3_lp,
        ] {
            if state.abs() < 1e-15 {
                *state = 0.;
            }
        }
    }
}

fn one_pole_alpha(cutoff_hz: f32, sample_rate: f32) -> f32 {
    (1. - (-TAU * cutoff_hz / sample_rate).exp()).clamp(0.0001, 0.9999)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analyze_tone(hz: f32, amplitude: f32, seconds: f32) -> [f32; BANDS] {
        let sample_rate = 48_000_u32;
        let mut analyzer = BandAnalyzer::new(sample_rate);
        let frames = (sample_rate as f32 * seconds) as usize;
        let mut last = [0.; BANDS];
        for i in 0..frames {
            let sample = amplitude * (TAU * hz * i as f32 / sample_rate as f32).sin();
            if let Some(levels) = analyzer.push(sample) {
                last = levels;
            }
        }
        last
    }

    #[test]
    fn silence_stays_at_zero() {
        let levels = analyze_tone(440., 0., 0.25);
        assert_eq!(levels, [0.; BANDS]);
    }

    #[test]
    fn separates_bass_mid_and_treble_into_their_bands() {
        let bass = analyze_tone(80., 0.35, 0.35);
        assert!(bass[0] > 0.7, "expected strong bass band: {bass:?}");
        assert!(bass[0] > bass[1] * 1.5 && bass[0] > bass[2] * 3.0 && bass[3] < 0.05);

        let low_mid = analyze_tone(380., 0.35, 0.35);
        assert!(
            low_mid[1] > 0.7,
            "expected strong low-mid band: {low_mid:?}"
        );
        assert!(low_mid[1] > low_mid[0] * 1.5 && low_mid[1] > low_mid[2] * 1.5);

        let high_mid = analyze_tone(1_500., 0.35, 0.35);
        assert!(
            high_mid[2] > 0.7,
            "expected strong high-mid band: {high_mid:?}"
        );
        assert!(high_mid[2] > high_mid[0] * 3.0 && high_mid[2] > high_mid[1] * 1.5);

        let treble = analyze_tone(6_000., 0.25, 0.35);
        assert!(treble[3] > 0.7, "expected strong treble band: {treble:?}");
        assert!(treble[3] > treble[2] * 1.5 && treble[0] < 0.05);
    }

    #[test]
    fn decays_cleanly_to_zero_when_signal_stops() {
        let sample_rate = 48_000_u32;
        let mut analyzer = BandAnalyzer::new(sample_rate);
        let mut peak = [0.; BANDS];
        for i in 0..sample_rate / 4 {
            let sample = 0.4 * (TAU * 90. * i as f32 / sample_rate as f32).sin();
            if let Some(levels) = analyzer.push(sample) {
                peak = levels;
            }
        }
        assert!(peak[0] > 0.7);

        let mut settled = peak;
        for _ in 0..sample_rate {
            if let Some(levels) = analyzer.push(0.) {
                settled = levels;
            }
        }
        assert_eq!(settled, [0.; BANDS]);
    }
}

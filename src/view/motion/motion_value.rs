use super::animate::eased_progress;
use std::time::{Duration, Instant};
#[derive(Default)]
pub(super) struct Motion {
    pub(super) value: f32,
    target: f32,
    pub(super) transition: Option<(Instant, f32, Duration)>,
}

impl Motion {
    pub(super) fn fixed(on: bool) -> Self {
        let value = u8::from(on) as f32;
        Self {
            value,
            target: value,
            transition: None,
        }
    }

    pub(super) fn update(&mut self, on: bool, animated: bool, now: Instant, enter: u64, exit: u64) {
        if !animated {
            *self = Self::fixed(on);
            return;
        }
        if let Some((start, from, duration)) = self.transition {
            let elapsed = now.saturating_duration_since(start);
            if elapsed >= duration {
                self.value = self.target;
                self.transition = None;
            } else {
                self.value = from + (self.target - from) * eased_progress(elapsed, duration);
            }
        }
        let target = u8::from(on) as f32;
        if self.target != target {
            self.target = target;
            let distance = (target - self.value).abs();
            let duration =
                Duration::from_millis(if on { enter } else { exit }).mul_f32(distance.sqrt());
            self.transition = (distance > 0.).then_some((now, self.value, duration));
        }
    }
}

impl Motion {
    pub(super) fn press(
        &mut self,
        held: bool,
        animated: bool,
        now: Instant,
        enter: u64,
        exit: u64,
    ) {
        if !animated {
            *self = Motion::default();
            return;
        }
        // A quick tap completes the inward stroke before easing back out.
        // Use the actual turnaround time even when a frame arrives late.
        if self.target == 1.
            && let Some((start, _, duration)) = self.transition
        {
            let end = start + duration;
            self.update(true, true, now, enter, exit);
            if now < end {
                return;
            }
            if !held {
                self.update(false, true, end, enter, exit);
            }
        }
        self.update(held, true, now, enter, exit);
    }
}

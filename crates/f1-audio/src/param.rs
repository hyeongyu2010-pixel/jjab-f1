//! `AudioParam` with `setTargetAtTime`, the only automation `audio.js` uses on
//! long-lived nodes.

use crate::{QUANTUM, SAMPLE_RATE};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Param {
    value: f32,
    target: f32,
    /// Per-sample approach factor, `1 - exp(-1 / (rate * tau))`.
    k: f32,
}

impl Param {
    pub fn new(value: f64) -> Self {
        Self {
            value: value as f32,
            target: value as f32,
            k: 0.0,
        }
    }

    /// `setTargetAtTime(target, currentTime, tau)`.
    pub fn set(&mut self, target: f64, tau: f64) {
        // A non-finite value throws in WebAudio and leaves the param alone.
        if !target.is_finite() {
            return;
        }
        self.target = target as f32;
        self.k = (1.0 - (-1.0 / (f64::from(SAMPLE_RATE) * tau)).exp()) as f32;
    }

    /// Writes one render quantum of values. Returns true if they are all equal.
    pub fn fill(&mut self, out: &mut [f32; QUANTUM]) -> bool {
        if self.value == self.target {
            out.fill(self.value);
            return true;
        }
        for v in out.iter_mut() {
            *v = self.value;
            self.value += (self.target - self.value) * self.k;
        }
        if (self.target - self.value).abs() <= 1e-6 * self.target.abs() + 1e-9 {
            self.value = self.target;
        }
        false
    }
}

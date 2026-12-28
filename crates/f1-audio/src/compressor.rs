//! Chromium's `DynamicsCompressorNode` kernel (soft knee, make-up gain,
//! adaptive release, 6 ms look-ahead).

use crate::{QUANTUM, SAMPLE_RATE};
use std::f32::consts::FRAC_PI_2;

const DELAY_MASK: usize = 1023;
/// Look-ahead, 6 ms at 48 kHz.
pub(crate) const PRE_DELAY: usize = 288;
const DIVISION: usize = 32;

fn to_linear(db: f32) -> f32 {
    10f32.powf(0.05 * db)
}

fn to_db(linear: f32) -> f32 {
    20.0 * linear.log10()
}

#[derive(Clone, Copy)]
struct Curve {
    linear_threshold: f32,
    slope: f32,
    k: f32,
    knee_threshold: f32,
    knee_threshold_db: f32,
    knee_output_db: f32,
}

impl Curve {
    fn new(threshold_db: f32, knee_db: f32, ratio: f32) -> Self {
        let mut c = Self {
            linear_threshold: to_linear(threshold_db),
            slope: 1.0 / ratio,
            k: 5.0,
            knee_threshold: to_linear(threshold_db + knee_db),
            knee_threshold_db: threshold_db + knee_db,
            knee_output_db: 0.0,
        };
        // Bisect for the knee sharpness whose end slope matches the ratio.
        let x = c.knee_threshold;
        let (mut low, mut high) = (0.1f32, 10_000.0f32);
        for _ in 0..15 {
            let x2 = x * 1.001;
            let slope = (to_db(c.knee(x2)) - to_db(c.knee(x))) / (to_db(x2) - to_db(x));
            if slope < c.slope {
                high = c.k;
            } else {
                low = c.k;
            }
            c.k = (low * high).sqrt();
        }
        c.knee_output_db = to_db(c.knee(c.knee_threshold));
        c
    }

    fn knee(&self, x: f32) -> f32 {
        if x < self.linear_threshold {
            x
        } else {
            self.linear_threshold + (1.0 - (-self.k * (x - self.linear_threshold)).exp()) / self.k
        }
    }

    fn saturate(&self, x: f32) -> f32 {
        if x < self.knee_threshold {
            self.knee(x)
        } else {
            to_linear(self.knee_output_db + self.slope * (to_db(x) - self.knee_threshold_db))
        }
    }
}

pub(crate) struct Compressor {
    curve: Curve,
    makeup: f32,
    attack_frames: f32,
    sat_release_frames: f32,
    release: [f32; 5],
    detector: f32,
    gain: f32,
    max_attack_diff_db: f32,
    delay: [[f32; DELAY_MASK + 1]; 2],
    read: usize,
    write: usize,
}

impl Compressor {
    /// Attack 3 ms, release 250 ms and knee 30 dB are the node defaults.
    pub fn new(threshold_db: f32, ratio: f32) -> Self {
        let curve = Curve::new(threshold_db, 30.0, ratio);
        let rate = SAMPLE_RATE as f32;
        let release_frames = rate * 0.25;
        let [y1, y2, y3, y4] = [0.09, 0.16, 0.42, 0.98].map(|z: f32| release_frames * z);
        // Fourth-order fit through the four release zones.
        let release = [
            y1,
            -1.578_832 * y1 + 2.330_583_8 * y2 - 0.914_119_4 * y3 + 0.162_367_75 * y4,
            0.533_414_3 * y1 - 1.272_736_8 * y2 + 0.925_885_6 * y3 - 0.186_563_1 * y4,
            0.087_834_63 * y1 - 0.169_416_3 * y2 + 0.085_880_58 * y3 - 0.004_298_914 * y4,
            -0.042_416_88 * y1 + 0.111_569_38 * y2 - 0.097_646_76 * y3 + 0.028_494_263 * y4,
        ];
        Self {
            curve,
            makeup: (1.0 / curve.saturate(1.0)).powf(0.6),
            attack_frames: 0.003 * rate,
            sat_release_frames: 0.0025 * rate,
            release,
            detector: 0.0,
            gain: 1.0,
            max_attack_diff_db: -1.0,
            delay: [[0.0; DELAY_MASK + 1]; 2],
            read: 0,
            write: PRE_DELAY,
        }
    }

    /// Compresses one render quantum in place.
    pub fn process(&mut self, left: &mut [f32; QUANTUM], right: &mut [f32; QUANTUM]) {
        for start in (0..QUANTUM).step_by(DIVISION) {
            if !self.detector.is_finite() {
                self.detector = 1.0;
            }
            // Pre-warp so the sine warp below lands on the desired gain.
            let desired = self.detector.asin() / FRAC_PI_2;
            let releasing = desired > self.gain;
            let mut diff_db = to_db(self.gain / desired);
            let envelope = if releasing {
                self.max_attack_diff_db = -1.0;
                if !diff_db.is_finite() {
                    diff_db = -1.0;
                }
                let x = 0.25 * (diff_db.clamp(-12.0, 0.0) + 12.0);
                let [a, b, c, d, e] = self.release;
                let frames = a + b * x + c * x * x + d * x * x * x + e * x * x * x * x;
                to_linear(5.0 / frames)
            } else {
                if !diff_db.is_finite() {
                    diff_db = 1.0;
                }
                if self.max_attack_diff_db == -1.0 || self.max_attack_diff_db < diff_db {
                    self.max_attack_diff_db = diff_db;
                }
                let x = 0.25 / self.max_attack_diff_db.max(0.5);
                1.0 - x.powf(1.0 / self.attack_frames)
            };

            for i in start..start + DIVISION {
                self.delay[0][self.write] = left[i];
                self.delay[1][self.write] = right[i];
                let input = left[i].abs().max(right[i].abs());
                let attenuation = if input <= 0.0001 {
                    1.0
                } else {
                    self.curve.saturate(input) / input
                };
                let rate = if attenuation > self.detector {
                    let db = (-to_db(attenuation)).max(2.0);
                    to_linear(db / self.sat_release_frames) - 1.0
                } else {
                    1.0
                };
                self.detector += (attenuation - self.detector) * rate;
                self.detector = self.detector.min(1.0);
                if !self.detector.is_finite() {
                    self.detector = 1.0;
                }
                if envelope < 1.0 {
                    self.gain += (desired - self.gain) * envelope;
                } else {
                    self.gain = (self.gain * envelope).min(1.0);
                }
                let total = self.makeup * (FRAC_PI_2 * self.gain).sin();
                left[i] = self.delay[0][self.read] * total;
                right[i] = self.delay[1][self.read] * total;
                self.read = (self.read + 1) & DELAY_MASK;
                self.write = (self.write + 1) & DELAY_MASK;
            }
        }
    }
}

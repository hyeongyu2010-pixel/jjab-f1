//! `BiquadFilterNode` with the Web Audio coefficient formulas.

use crate::SAMPLE_RATE;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Filter {
    Lowpass,
    Bandpass,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Biquad {
    kind: Filter,
    q: f32,
    frequency: f32,
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    pub fn new(kind: Filter, q: f64) -> Self {
        Self {
            kind,
            q: q as f32,
            frequency: f32::NAN,
            b: [0.0; 3],
            a: [0.0; 2],
            x: [0.0; 2],
            y: [0.0; 2],
        }
    }

    pub fn tune(&mut self, frequency: f32) {
        if frequency == self.frequency {
            return;
        }
        self.frequency = frequency;
        let cutoff = (f64::from(frequency) / f64::from(SAMPLE_RATE / 2)).clamp(0.0, 1.0);
        let (b, a0, a1, a2) = if cutoff <= 0.0 || cutoff >= 1.0 {
            let pass = match self.kind {
                Filter::Lowpass if cutoff >= 1.0 => 1.0,
                _ => 0.0,
            };
            ([pass, 0.0, 0.0], 1.0, 0.0, 0.0)
        } else {
            let (sin, cos) = (PI * cutoff).sin_cos();
            match self.kind {
                Filter::Lowpass => {
                    // Lowpass Q is in decibels.
                    let alpha = sin / (2.0 * 10f64.powf(f64::from(self.q) / 20.0));
                    let beta = (1.0 - cos) / 2.0;
                    (
                        [beta, 2.0 * beta, beta],
                        1.0 + alpha,
                        -2.0 * cos,
                        1.0 - alpha,
                    )
                }
                Filter::Bandpass => {
                    let alpha = sin / (2.0 * f64::from(self.q));
                    ([alpha, 0.0, -alpha], 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
                }
            }
        };
        self.b = [b[0] / a0, b[1] / a0, b[2] / a0];
        self.a = [a1 / a0, a2 / a0];
    }

    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        let input = f64::from(input);
        let mut y = self.b[0] * input + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        // Keep the recursion out of subnormals after the input goes silent.
        if y.abs() < 1e-30 {
            y = 0.0;
        }
        self.x = [input, self.x[0]];
        self.y = [y, self.y[0]];
        y as f32
    }
}

//! `PeriodicWave` as Chromium builds it: three band-limited tables per octave,
//! normalised by the peak of the full-band table.

use crate::SAMPLE_RATE;
use std::f64::consts::PI;

const SIZE: usize = 4096;
const RANGES: usize = 36;
const CENTS_PER_RANGE: f32 = 400.0;
const LOWEST_FUNDAMENTAL: f32 = (SAMPLE_RATE / 2) as f32 / (SIZE / 2) as f32;

pub(crate) struct Wave {
    tables: Vec<[f32; SIZE]>,
}

impl Wave {
    /// `createPeriodicWave(cos, sin)`; `partial(k)` returns `(real[k], imag[k])`.
    pub fn new(count: usize, partial: impl Fn(usize) -> (f64, f64)) -> Self {
        let count = count.min(SIZE / 2);
        // The arrays handed to createPeriodicWave are Float32Array.
        let coeffs: Vec<(f64, f64)> = (0..count)
            .map(|k| {
                if k == 0 {
                    (0.0, 0.0)
                } else {
                    let (a, b) = partial(k);
                    (f64::from(a as f32), f64::from(b as f32))
                }
            })
            .collect();
        let mut tables = Vec::with_capacity(RANGES);
        let mut scale = 1.0;
        let mut re = vec![0.0; SIZE];
        let mut im = vec![0.0; SIZE];
        for range in 0..RANGES {
            let cull = 2f64.powf(-(range as f64 * f64::from(CENTS_PER_RANGE)) / 1200.0);
            let partials = (cull * (SIZE / 2) as f64) as usize;
            re.fill(0.0);
            im.fill(0.0);
            // a cos + b sin is the real part of (a - ib) e^{i w}.
            for (k, &(a, b)) in coeffs.iter().enumerate().take(partials + 1).skip(1) {
                re[k] = a;
                im[k] = -b;
            }
            inverse_fft(&mut re, &mut im);
            if range == 0 {
                let peak = re.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                if peak > 0.0 {
                    scale = 1.0 / peak;
                }
            }
            let mut table = [0.0; SIZE];
            for (out, v) in table.iter_mut().zip(&re) {
                *out = (v * scale) as f32;
            }
            tables.push(table);
        }
        Self { tables }
    }

    pub fn sine() -> Self {
        Self::new(2, |_| (0.0, 1.0))
    }

    pub fn square() -> Self {
        Self::new(SIZE / 2, |k| (0.0, (k % 2) as f64 * 4.0 / (k as f64 * PI)))
    }

    pub fn sawtooth() -> Self {
        Self::new(SIZE / 2, |k| {
            let sign = if k % 2 == 1 { 1.0 } else { -1.0 };
            (0.0, sign * 2.0 / (k as f64 * PI))
        })
    }

    pub fn triangle() -> Self {
        Self::new(SIZE / 2, |k| {
            let s = (k as f64 * PI / 2.0).sin();
            (0.0, 8.0 * s / (PI * k as f64).powi(2))
        })
    }

    /// Table pair and blend for a fundamental frequency.
    #[inline]
    pub fn select(&self, frequency: f32) -> Select<'_> {
        let f = frequency.abs();
        let ratio = if f > 0.0 { f / LOWEST_FUNDAMENTAL } else { 0.5 };
        let pitch = (1.0 + ratio.log2() * 1200.0 / CENTS_PER_RANGE).clamp(0.0, (RANGES - 1) as f32);
        let higher = pitch as usize;
        let lower = (higher + 1).min(RANGES - 1);
        Select {
            higher: &self.tables[higher],
            lower: &self.tables[lower],
            blend: pitch - higher as f32,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Select<'a> {
    higher: &'a [f32; SIZE],
    lower: &'a [f32; SIZE],
    blend: f32,
}

impl Select<'_> {
    /// Reads at `phase` (in cycles, `[0, 1)`) and advances it by `frequency`.
    #[inline]
    pub fn next(&self, phase: &mut f64, frequency: f32) -> f32 {
        let pos = *phase * SIZE as f64;
        let i = pos as usize & (SIZE - 1);
        let j = (i + 1) & (SIZE - 1);
        let t = (pos - pos.floor()) as f32;
        let high = self.higher[i] + t * (self.higher[j] - self.higher[i]);
        let low = self.lower[i] + t * (self.lower[j] - self.lower[i]);
        *phase += f64::from(frequency) / f64::from(SAMPLE_RATE);
        *phase -= phase.floor();
        high + self.blend * (low - high)
    }
}

/// Unscaled in-place radix-2 inverse DFT.
fn inverse_fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let step = 2.0 * PI / len as f64;
        for k in 0..len / 2 {
            let (wi, wr) = (step * k as f64).sin_cos();
            for start in (0..n).step_by(len) {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len *= 2;
    }
}

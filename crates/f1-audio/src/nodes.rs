//! The node chains `audio.js` builds: looping noise layers, engine voices and
//! one-shot voices.

use crate::biquad::{Biquad, Filter};
use crate::param::Param;
use crate::rng::Rng;
use crate::wave::Wave;
use crate::{Waveform, QUANTUM, SAMPLE_RATE};
use std::f32::consts::FRAC_PI_2;

pub(crate) type Block = [f32; QUANTUM];

/// Reads the noise buffer at a fractional position with linear interpolation.
#[inline]
fn sample(noise: &[f32], position: f64) -> f32 {
    let i = position as usize;
    let j = if i + 1 == noise.len() { 0 } else { i + 1 };
    let t = (position - i as f64) as f32;
    noise[i] + t * (noise[j] - noise[i])
}

/// `start(when, offset)`: the offset rounds to a whole frame.
fn offset_frames(noise: &[f32], rng: &mut Rng) -> f64 {
    let frames = (rng.random() * f64::from(SAMPLE_RATE)).round();
    frames % noise.len() as f64
}

/// Looping noise source, biquad, gain.
pub(crate) struct Layer {
    position: f64,
    rate: f64,
    filter: Biquad,
    pub frequency: Param,
    pub gain: Param,
}

impl Layer {
    pub fn new(noise: &[f32], rng: &mut Rng, kind: Filter, frequency: f64, q: f64) -> Self {
        let rate = f64::from((0.8 + rng.random() * 0.4) as f32);
        Self {
            position: offset_frames(noise, rng),
            rate,
            filter: Biquad::new(kind, q),
            frequency: Param::new(frequency),
            gain: Param::new(0.0),
        }
    }

    pub fn render(&mut self, noise: &[f32], out: &mut Block) {
        let (mut frequency, mut gain) = ([0.0; QUANTUM], [0.0; QUANTUM]);
        self.frequency.fill(&mut frequency);
        self.gain.fill(&mut gain);
        let length = noise.len() as f64;
        for i in 0..QUANTUM {
            self.filter.tune(frequency[i]);
            let x = sample(noise, self.position);
            self.position += self.rate;
            if self.position >= length {
                self.position -= length;
            }
            out[i] += self.filter.process(x) * gain[i];
        }
    }
}

pub(crate) const CURVE_LEN: usize = 1024;

/// The waveshaper curve: `tanh(2.6x) * .8 + .12 sin(9x)`.
pub(crate) fn curve() -> [f32; CURVE_LEN] {
    std::array::from_fn(|i| {
        let x = i as f64 / 511.5 - 1.0;
        ((x * 2.6).tanh() * 0.8 + 0.12 * (x * 9.0).sin()) as f32
    })
}

#[inline]
fn shape(curve: &[f32; CURVE_LEN], input: f32) -> f32 {
    let v = 0.5 * (input + 1.0) * (CURVE_LEN - 1) as f32;
    if v <= 0.0 {
        curve[0]
    } else if v >= (CURVE_LEN - 1) as f32 {
        curve[CURVE_LEN - 1]
    } else {
        let i = v as usize;
        curve[i] + (v - i as f32) * (curve[i + 1] - curve[i])
    }
}

/// Oscillators, pre-gain, waveshaper, lowpass, gain, stereo panner.
pub(crate) struct Engine {
    phases: [f64; 3],
    detune: [f32; 3],
    voices: usize,
    pre: f32,
    filter: Biquad,
    pub frequency: Param,
    pub cutoff: Param,
    pub gain: Param,
    pub pan: Param,
}

impl Engine {
    pub fn new(player: bool) -> Self {
        Self {
            phases: [0.0; 3],
            detune: [0.0, 7.0, -9.0].map(|cents: f32| 2f32.powf(cents / 1200.0)),
            voices: if player { 3 } else { 1 },
            pre: if player { 0.3 } else { 0.5 },
            filter: Biquad::new(Filter::Lowpass, 0.8),
            frequency: Param::new(440.0),
            cutoff: Param::new(900.0),
            gain: Param::new(0.0),
            pan: Param::new(0.0),
        }
    }

    pub fn render(
        &mut self,
        wave: &Wave,
        curve: &[f32; CURVE_LEN],
        left: &mut Block,
        right: &mut Block,
    ) {
        let (mut frequency, mut cutoff) = ([0.0; QUANTUM], [0.0; QUANTUM]);
        let (mut gain, mut pan) = ([0.0; QUANTUM], [0.0; QUANTUM]);
        let steady = self.frequency.fill(&mut frequency);
        self.cutoff.fill(&mut cutoff);
        self.gain.fill(&mut gain);
        let centred = self.pan.fill(&mut pan);

        let mut mix = [0.0; QUANTUM];
        for (phase, ratio) in self.phases.iter_mut().zip(self.detune).take(self.voices) {
            let mut select = wave.select(frequency[0] * ratio);
            for i in 0..QUANTUM {
                let f = frequency[i] * ratio;
                if !steady {
                    select = wave.select(f);
                }
                mix[i] += select.next(phase, f);
            }
        }

        let sides = |p: f32| {
            let x = (p.clamp(-1.0, 1.0) + 1.0) * 0.5 * FRAC_PI_2;
            let (r, l) = x.sin_cos();
            (l, r)
        };
        let (mut l, mut r) = sides(pan[0]);
        for i in 0..QUANTUM {
            self.filter.tune(cutoff[i]);
            let y = self.filter.process(shape(curve, mix[i] * self.pre)) * gain[i];
            if !centred {
                (l, r) = sides(pan[i]);
            }
            left[i] += y * l;
            right[i] += y * r;
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Idle,
    /// Unlooped read of the noise buffer through a biquad.
    Noise {
        position: f64,
        filter: Biquad,
    },
    Tone {
        phase: f64,
        frequency: f32,
        wave: Waveform,
    },
}

/// A burst or a beep: gain held, then ramped exponentially down to .0008.
#[derive(Clone, Copy)]
pub(crate) struct OneShot {
    pub source: Source,
    pub age: u32,
    gain: f32,
    /// First sample of the ramp.
    hold: u32,
    /// Sample at which the ramp reaches its end value.
    end: u32,
    /// Sample at which the source stops.
    stop: u32,
}

const FLOOR: f32 = 0.0008;

impl OneShot {
    pub const IDLE: Self = Self {
        source: Source::Idle,
        age: 0,
        gain: 0.0,
        hold: 0,
        end: 0,
        stop: 0,
    };

    pub fn new(source: Source, gain: f64, hold: f64, duration: f64) -> Self {
        let frames = |seconds: f64| (seconds * f64::from(SAMPLE_RATE)).round().max(0.0) as u32;
        Self {
            source,
            age: 0,
            gain: gain as f32,
            hold: frames(duration * hold),
            end: frames(duration),
            stop: frames(duration + 0.02),
        }
    }

    pub fn noise(noise: &[f32], rng: &mut Rng, kind: Filter, frequency: f64) -> Source {
        let mut filter = Biquad::new(kind, 1.0);
        filter.tune(frequency as f32);
        Source::Noise {
            position: offset_frames(noise, rng),
            filter,
        }
    }

    pub fn render(&mut self, noise: &[f32], waves: &[Wave], out: &mut Block) {
        if matches!(self.source, Source::Idle) {
            return;
        }
        // Per-sample factor of the exponential ramp.
        let span = self.end.saturating_sub(self.hold).max(1);
        let ratio = if self.gain > 0.0 {
            (FLOOR / self.gain).powf(1.0 / span as f32)
        } else {
            0.0
        };
        let gain_at = |age: u32| {
            if age < self.hold {
                self.gain
            } else if age < self.end && self.gain > 0.0 {
                self.gain * ratio.powi((age - self.hold) as i32)
            } else if self.gain > 0.0 {
                FLOOR
            } else {
                0.0
            }
        };
        let mut gain = gain_at(self.age);
        for o in out.iter_mut() {
            if self.age >= self.stop {
                self.source = Source::Idle;
                return;
            }
            let x = match &mut self.source {
                Source::Idle => return,
                Source::Noise { position, filter } => {
                    // The buffer is not looped: past its end the source is silent.
                    let x = if *position < noise.len() as f64 {
                        sample(noise, *position)
                    } else {
                        0.0
                    };
                    *position += 1.0;
                    filter.process(x)
                }
                Source::Tone {
                    phase,
                    frequency,
                    wave,
                } => waves[*wave as usize]
                    .select(*frequency)
                    .next(phase, *frequency),
            };
            *o += x * gain;
            self.age += 1;
            gain = if self.age > self.hold && self.age < self.end {
                gain * ratio
            } else {
                gain_at(self.age)
            };
        }
    }
}

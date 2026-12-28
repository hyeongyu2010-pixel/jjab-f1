//! The game's synthesised sound, ported from `f1/js/audio.js`.
//!
//! [`Synth`] renders 48 kHz interleaved stereo. Once per game frame pass the
//! state to [`Synth::update`], send one-shots through [`Synth::event`], then
//! let a [`Producer`] fill the output ring. Nothing allocates after
//! [`Synth::new`].

mod biquad;
mod compressor;
mod events;
mod nodes;
mod param;
mod producer;
mod rng;
mod wave;
mod weather;

pub use biquad::Filter;
pub use events::Event;
pub use producer::{Producer, Sink, DEFAULT_TARGET_FRAMES};

use compressor::Compressor;
use nodes::{Block, Engine, Layer, OneShot, Source, CURVE_LEN};
use param::Param;
use rng::Rng;
use wave::Wave;
pub use weather::Weather;
use weather::WeatherSound;

pub const SAMPLE_RATE: u32 = 48_000;
/// Web Audio render quantum. Parameter changes take effect on these boundaries.
pub const QUANTUM: usize = 128;

const ONE_SHOTS: usize = 32;
const OTHER_ENGINES: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Waveform {
    Square,
    Sawtooth,
    Triangle,
    Sine,
}

// Indices into `Synth::waves`, after the four `Waveform`s.
const F1_WAVE: usize = 4;
const ROAD_WAVE: usize = 5;

#[derive(Clone, Copy, Debug, Default)]
pub struct Wheel {
    /// Load in newtons; wheels under 100 N make no sound.
    pub fz: f64,
    pub slip: f64,
    /// Surface code, 0 to 7.
    pub surface: u8,
}

/// The car being driven.
#[derive(Clone, Copy, Debug, Default)]
pub struct Car {
    /// `c.type === 'f1'`: selects the waveform, whine and turbo.
    pub f1: bool,
    pub cheat: bool,
    pub rpm: f64,
    /// `c.d.red`.
    pub redline: f64,
    pub throttle: f64,
    pub gear: i32,
    pub shift_time: f64,
    /// m/s.
    pub speed: f64,
    /// `c.pMgu`, watts.
    pub mgu_power: f64,
    pub scrape: f64,
    pub airborne: bool,
    pub wheels: [Wheel; 4],
}

/// Any car other than [`Frame::car`].
#[derive(Clone, Copy, Debug, Default)]
pub struct OtherCar {
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub speed: f64,
    pub has_driver: bool,
    pub rpm: f64,
    pub throttle: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Listener {
    /// Camera position.
    pub position: [f64; 3],
    /// Velocity of the player, for Doppler.
    pub velocity: [f64; 3],
    /// Camera right vector.
    pub right: [f64; 3],
    /// Nearness of a grandstand, 0 to 1.
    pub crowd: f64,
    /// Cockpit view.
    pub inside: bool,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            velocity: [0.0; 3],
            right: [1.0, 0.0, 0.0],
            crowd: 0.0,
            inside: false,
        }
    }
}

/// What `audio.js` `update` reads each game frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame<'a> {
    /// `None` unless the player is driving.
    pub car: Option<Car>,
    pub others: &'a [OtherCar],
    pub listener: Listener,
}

pub struct Synth {
    rng: Rng,
    noise: Vec<f32>,
    waves: Vec<Wave>,
    curve: [f32; CURVE_LEN],

    player: Engine,
    player_f1: bool,
    whine_phase: f64,
    whine_frequency: Param,
    whine_gain: Param,
    turbo: Layer,
    others: [Engine; OTHER_ENGINES],
    tyre: Layer,
    tyre2: Layer,
    wind: Layer,
    rumble: Layer,
    gravel: Layer,
    crowd: Layer,
    weather: Option<Box<WeatherSound>>,
    one_shots: [OneShot; ONE_SHOTS],

    master: Param,
    volume: f64,
    compressor: Box<Compressor>,
    gear: Option<i32>,

    block: [f32; QUANTUM * 2],
    /// Frames of `block` already handed out.
    used: usize,
}

impl Synth {
    /// `volume` is the saved setting (0 when sound is off), `seed` the noise seed.
    pub fn new(volume: f64, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let noise: Vec<f32> = (0..SAMPLE_RATE * 2)
            .map(|_| (rng.random() * 2.0 - 1.0) as f32)
            .collect();
        let engine_wave = |weight: fn(usize) -> f64| {
            Wave::new(48, move |k| {
                let phase = (k * k) as f64 * 1.7;
                let w = weight(k);
                (w * phase.cos(), w * phase.sin())
            })
        };
        // Order: the four `Waveform`s, then the two engine waves.
        let waves = vec![
            Wave::square(),
            Wave::sawtooth(),
            Wave::triangle(),
            Wave::sine(),
            engine_wave(|k| {
                let n = k as f64;
                if k % 6 == 0 {
                    1.0 / (n / 6.0).powf(0.82)
                } else if k % 3 == 0 {
                    0.34 / (n / 3.0).powf(0.7)
                } else {
                    0.075 / n.powf(0.35)
                }
            }),
            engine_wave(|k| {
                if k % 4 == 0 {
                    1.0 / (k as f64 / 4.0)
                } else {
                    0.3 / k as f64
                }
            }),
        ];
        // Node creation order fixes the order of the random draws.
        let mut layer = |kind, f, q| Layer::new(&noise, &mut rng, kind, f, q);
        let turbo = layer(Filter::Bandpass, 5200.0, 5.0);
        let tyre = layer(Filter::Bandpass, 1150.0, 7.0);
        let tyre2 = layer(Filter::Bandpass, 1750.0, 9.0);
        let wind = layer(Filter::Bandpass, 620.0, 0.5);
        let rumble = layer(Filter::Lowpass, 170.0, 1.0);
        let gravel = layer(Filter::Bandpass, 2600.0, 0.6);
        let crowd = layer(Filter::Bandpass, 700.0, 0.5);
        Self {
            rng,
            noise,
            waves,
            curve: nodes::curve(),
            player: Engine::new(true),
            player_f1: true,
            whine_phase: 0.0,
            whine_frequency: Param::new(440.0),
            whine_gain: Param::new(0.0),
            turbo,
            others: std::array::from_fn(|_| Engine::new(false)),
            tyre,
            tyre2,
            wind,
            rumble,
            gravel,
            crowd,
            weather: None,
            one_shots: [OneShot::IDLE; ONE_SHOTS],
            master: Param::new(volume),
            volume,
            compressor: Box::new(Compressor::new(-16.0, 5.0)),
            gear: None,
            block: [0.0; QUANTUM * 2],
            used: QUANTUM,
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.volume = volume;
        self.master.set(volume, 0.03);
    }

    /// Used for pause and menu transitions.
    pub fn set_muted(&mut self, muted: bool) {
        self.master.set(if muted { 0.0 } else { self.volume }, 0.05);
    }

    /// The weather heard this frame; `None` in clear weather.
    pub fn set_weather(&mut self, weather: Option<Weather>) {
        match weather {
            Some(w) => {
                let (noise, rng) = (&self.noise, &mut self.rng);
                self.weather
                    .get_or_insert_with(|| Box::new(WeatherSound::new(noise, rng)))
                    .now = w;
            }
            None => self.weather = None,
        }
    }

    pub fn update(&mut self, frame: &Frame<'_>) {
        let ear = &frame.listener;
        let car = frame.car;
        if let Some(c) = car {
            let r = c.rpm.max(900.0);
            let th = c.throttle;
            let rev = r / c.redline;
            self.player_f1 = c.f1;
            let f = r / 120.0 * if c.cheat { 1.18 } else { 1.0 };
            self.player.frequency.set(f, 0.012);
            let cut = if c.shift_time > 0.0 { 0.3 } else { 1.0 };
            let level = if ear.inside { 0.34 } else { 0.27 };
            self.player.gain.set(
                level * (0.3 + 0.7 * th) * (0.35 + 0.65 * r / c.redline) * cut,
                0.018,
            );
            let (base, open) = if c.f1 {
                (700.0, 5200.0)
            } else {
                (420.0, 2600.0)
            };
            self.player
                .cutoff
                .set(base + th * open * r / c.redline + r * 0.12, 0.03);
            self.whine_frequency
                .set(if c.f1 { 340.0 + c.speed * 31.0 } else { 60.0 }, 0.03);
            let whine = if c.f1 {
                0.016 * (c.mgu_power.abs() / 2e5).min(1.0)
            } else {
                0.0
            };
            self.whine_gain.set(whine, 0.06);
            self.turbo.frequency.set(3000.0 + r * 0.42, 0.03);
            self.turbo
                .gain
                .set(if c.f1 { 0.05 * th * rev } else { 0.0 }, 0.08);
            if self.gear != Some(c.gear) {
                if self.gear.is_some() && c.gear > 0 {
                    let f = if c.throttle > 0.3 { 150.0 } else { 260.0 };
                    self.burst(f, 0.07, 0.32, Filter::Lowpass);
                }
                self.gear = Some(c.gear);
            }
        } else {
            self.player.gain.set(0.0, 0.08);
            self.whine_gain.set(0.0, 0.03);
            self.turbo.gain.set(0.0, 0.03);
        }

        self.update_others(frame);

        let v = car.map_or(0.0, |c| c.speed);
        let (mut slip, mut kerb, mut loose) = (0.0f64, false, 0.0f64);
        for w in car.iter().flat_map(|c| &c.wheels) {
            if w.fz < 100.0 {
                continue;
            }
            let s = w.surface;
            if s < 2 || s == 4 {
                slip = slip.max(w.slip - 0.93);
            }
            kerb |= s == 1;
            if s > 1 && s != 4 {
                const GRAIN: [f64; 8] = [0.0, 0.0, 0.55, 1.0, 0.0, 0.5, 0.42, 0.8];
                loose = loose.max(GRAIN.get(usize::from(s)).copied().unwrap_or(0.0));
            }
        }
        let slip = slip.clamp(0.0, 1.2) * (v / 8.0).min(1.0);
        self.tyre.gain.set(slip * 0.2, 0.04);
        self.tyre2.gain.set(slip * 0.1, 0.04);
        self.tyre
            .frequency
            .set(1000.0 + v * 5.0 - slip * 160.0, 0.03);
        let air = if car.is_some_and(|c| c.airborne) {
            0.12
        } else {
            0.0
        };
        let shell = if ear.inside { 1.2 } else { 0.8 };
        self.wind
            .gain
            .set(((v * v * 0.000_045).min(0.34) + air) * shell, 0.1);
        self.wind.frequency.set(380.0 + v * 9.0, 0.1);
        let kerb = if kerb { (v * 0.02).min(0.75) } else { 0.0 };
        let scrape = car.map_or(0.0, |c| c.scrape * 0.5);
        self.rumble
            .gain
            .set((v * 0.0022).min(0.5) + kerb + scrape, 0.03);
        self.gravel.gain.set(loose * (v * 0.016).min(0.4), 0.05);
        self.crowd.gain.set(ear.crowd * 0.1, 0.4);
    }

    /// The four nearest occupied or moving cars.
    fn update_others(&mut self, frame: &Frame<'_>) {
        let ear = &frame.listener;
        let mut near: [Option<(f64, &OtherCar)>; OTHER_ENGINES] = [None; OTHER_ENGINES];
        for car in frame.others {
            if !(car.has_driver || car.speed > 1.0) {
                continue;
            }
            let d: [f64; 3] = std::array::from_fn(|i| car.position[i] - ear.position[i]);
            let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            // Stable insertion: equal distances keep their list order.
            let mut entry = Some((distance, car));
            for slot in &mut near {
                let closer = match (entry, *slot) {
                    (Some(a), Some(b)) => a.0 < b.0,
                    (Some(_), None) => true,
                    (None, _) => false,
                };
                if closer {
                    std::mem::swap(slot, &mut entry);
                }
            }
        }
        for (engine, near) in self.others.iter_mut().zip(near) {
            let Some((distance, x)) = near.filter(|n| n.0 <= 420.0) else {
                engine.gain.set(0.0, 0.1);
                continue;
            };
            let dx = x.position[0] - ear.position[0];
            let dz = x.position[2] - ear.position[2];
            let closing = ((x.velocity[0] - ear.velocity[0]) * dx
                + (x.velocity[2] - ear.velocity[2]) * dz)
                / distance.max(1.0);
            let doppler = (340.0 / (340.0 + closing)).clamp(0.6, 1.7);
            engine
                .frequency
                .set(x.rpm.max(900.0) / 120.0 * doppler, 0.03);
            engine.gain.set(
                0.3 * (0.4 + 0.6 * x.throttle) / (1.0 + distance * 0.075),
                0.05,
            );
            engine
                .cutoff
                .set(500.0 + 4800.0 * x.throttle / (1.0 + distance * 0.012), 0.05);
            let side = (dx * ear.right[0] + dz * ear.right[2]) / distance.max(3.0) * 0.8;
            engine.pan.set(side.clamp(-1.0, 1.0), 0.05);
        }
    }

    /// A filtered noise hit decaying over `duration` seconds.
    pub fn burst(&mut self, frequency: f64, duration: f64, gain: f64, filter: Filter) {
        let source = OneShot::noise(&self.noise, &mut self.rng, filter, frequency);
        self.start(OneShot::new(source, gain, 0.0, duration));
    }

    /// A tone held for 70 % of `duration`, then decaying.
    pub fn beep(&mut self, frequency: f64, duration: f64, gain: f64, wave: Waveform) {
        let source = Source::Tone {
            phase: 0.0,
            frequency: frequency as f32,
            wave,
        };
        self.start(OneShot::new(source, gain, 0.7, duration));
    }

    /// Collision of strength `v`.
    pub fn hit(&mut self, v: f64) {
        self.burst(180.0, 0.28, (v * 0.06).clamp(0.1, 0.9), Filter::Lowpass);
        self.burst(2300.0, 0.16, (v * 0.025).clamp(0.04, 0.4), Filter::Bandpass);
    }

    /// Footstep or landing.
    pub fn step(&mut self, kind: u8, surface: u8) {
        let frequency = match surface {
            3 => 1900.0,
            2 => 900.0,
            _ => 420.0,
        };
        let (duration, gain) = match kind {
            2 => (0.16, 0.34),
            0 => (0.07, 0.11),
            _ => (0.07, 0.2),
        };
        let filter = if (2..4).contains(&surface) {
            Filter::Bandpass
        } else {
            Filter::Lowpass
        };
        self.burst(frequency, duration, gain, filter);
    }

    /// Takes a free voice, or else the oldest.
    fn start(&mut self, shot: OneShot) {
        let slot = self
            .one_shots
            .iter()
            .position(|s| matches!(s.source, Source::Idle))
            .or_else(|| (0..ONE_SHOTS).max_by_key(|&i| self.one_shots[i].age));
        if let Some(i) = slot {
            self.one_shots[i] = shot;
        }
    }

    /// Fills `out` with interleaved stereo frames. A trailing odd sample is zeroed.
    pub fn render(&mut self, out: &mut [f32]) {
        let (frames, rest) = out.as_chunks_mut::<2>();
        for frame in frames {
            if self.used == QUANTUM {
                self.quantum();
                self.used = 0;
            }
            frame.copy_from_slice(&self.block[self.used * 2..self.used * 2 + 2]);
            self.used += 1;
        }
        rest.fill(0.0);
    }

    fn quantum(&mut self) {
        let mut left: Block = [0.0; QUANTUM];
        let mut right: Block = [0.0; QUANTUM];
        let mut mono: Block = [0.0; QUANTUM];

        let player_wave = &self.waves[if self.player_f1 { F1_WAVE } else { ROAD_WAVE }];
        self.player
            .render(player_wave, &self.curve, &mut left, &mut right);
        for engine in &mut self.others {
            engine.render(&self.waves[F1_WAVE], &self.curve, &mut left, &mut right);
        }

        let (mut frequency, mut gain) = ([0.0; QUANTUM], [0.0; QUANTUM]);
        self.whine_frequency.fill(&mut frequency);
        self.whine_gain.fill(&mut gain);
        let triangle = &self.waves[Waveform::Triangle as usize];
        for i in 0..QUANTUM {
            mono[i] += triangle
                .select(frequency[i])
                .next(&mut self.whine_phase, frequency[i])
                * gain[i];
        }

        for layer in [
            &mut self.turbo,
            &mut self.tyre,
            &mut self.tyre2,
            &mut self.wind,
            &mut self.rumble,
            &mut self.gravel,
            &mut self.crowd,
        ] {
            layer.render(&self.noise, &mut mono);
        }
        if let Some(weather) = &mut self.weather {
            weather.render(&self.noise, &mut mono);
        }
        for shot in &mut self.one_shots {
            shot.render(&self.noise, &self.waves, &mut mono);
        }

        let mut master = [0.0; QUANTUM];
        self.master.fill(&mut master);
        for i in 0..QUANTUM {
            left[i] = (left[i] + mono[i]) * master[i];
            right[i] = (right[i] + mono[i]) * master[i];
        }
        if let Some(weather) = &mut self.weather {
            weather.muffle(&mut left, &mut right);
        }
        self.compressor.process(&mut left, &mut right);
        for i in 0..QUANTUM {
            self.block[i * 2] = left[i];
            self.block[i * 2 + 1] = right[i];
        }
    }
}

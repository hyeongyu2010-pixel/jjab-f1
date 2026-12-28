//! Weather: rain, gusting wind, tyres on snow, slush and ice, and the hush of
//! falling snow. Not part of `audio.js`; silent and free until a weather is set.

use crate::biquad::Filter;
use crate::nodes::{Block, Layer};
use crate::rng::Rng;
use crate::{QUANTUM, SAMPLE_RATE};

/// The weather as heard: intensities 0..1, wind and speed in m/s.
#[derive(Clone, Copy, Debug, Default)]
pub struct Weather {
    pub rain: f64,
    /// Falling snow.
    pub snow: f64,
    pub wind: f64,
    /// Under the player's wheels.
    pub ground_snow: f64,
    pub ground_wet: f64,
    pub ground_ice: f64,
    /// The player's car.
    pub speed: f64,
    /// Under a roof.
    pub inside: bool,
}

pub(crate) struct WeatherSound {
    rain: Layer,
    drum: Layer,
    wind: Layer,
    howl: Layer,
    crunch: Layer,
    slush: Layer,
    ice: Layer,
    pub now: Weather,
    time: f64,
    /// State of the muffling lowpass, left and right.
    muffle: [f32; 2],
}

impl WeatherSound {
    pub fn new(noise: &[f32], rng: &mut Rng) -> Self {
        let mut layer = |kind, f, q| Layer::new(noise, rng, kind, f, q);
        Self {
            rain: layer(Filter::Bandpass, 3200.0, 0.4),
            drum: layer(Filter::Lowpass, 420.0, 1.0),
            wind: layer(Filter::Bandpass, 380.0, 0.9),
            howl: layer(Filter::Bandpass, 720.0, 6.0),
            crunch: layer(Filter::Bandpass, 1300.0, 0.9),
            slush: layer(Filter::Lowpass, 700.0, 1.4),
            ice: layer(Filter::Bandpass, 5200.0, 2.0),
            now: Weather::default(),
            time: 0.0,
            muffle: [0.0; 2],
        }
    }

    /// Adds the weather's own noises to `out`.
    pub fn render(&mut self, noise: &[f32], out: &mut Block) {
        let w = self.now;
        self.time += QUANTUM as f64 / f64::from(SAMPLE_RATE);
        let t = self.time;
        // Two slow beats that never line up: the gusts.
        let gust = 0.5 + 0.3 * (t * 0.71).sin() + 0.2 * (t * 1.93 + 1.7).sin();
        let blow = (w.wind / 18.0).clamp(0.0, 1.0);
        let shelter = if w.inside { 0.45 } else { 1.0 };
        let roll = (w.speed / 30.0).clamp(0.0, 1.0);
        let snow = w.ground_snow.clamp(0.0, 1.0);
        // Snow on a wet road is slush; deep snow is dry and crunches.
        let water = w.ground_wet * (1.0 - snow);
        let slush = (w.ground_wet * snow * (1.0 - snow) * 4.0).clamp(0.0, 1.0);

        let mut play = |layer: &mut Layer, frequency: f64, gain: f64| {
            layer.frequency.set(frequency, 0.08);
            layer.gain.set(gain, 0.08);
            layer.render(noise, out);
        };
        let rain_tone = if w.inside { 1500.0 } else { 3200.0 };
        play(&mut self.rain, rain_tone, w.rain * 0.085 * shelter);
        let drum = if w.inside { w.rain * 0.07 } else { 0.0 };
        play(&mut self.drum, 420.0, drum);
        play(
            &mut self.wind,
            260.0 + 320.0 * gust,
            blow * (0.05 + 0.22 * gust) * shelter,
        );
        play(
            &mut self.howl,
            560.0 + 360.0 * gust,
            (blow - 0.45).max(0.0) * gust * gust * 0.22 * shelter,
        );
        play(
            &mut self.crunch,
            900.0 + 700.0 * roll,
            snow * roll * 0.16 * (0.85 + 0.15 * (t * 37.0).sin()),
        );
        play(
            &mut self.slush,
            500.0 + 900.0 * roll,
            (slush * 0.14 + water * 0.06) * roll,
        );
        play(&mut self.ice, 5200.0, w.ground_ice * roll * 0.09);
    }

    /// Snow in the air and on the ground swallows the high end of everything.
    pub fn muffle(&mut self, left: &mut Block, right: &mut Block) {
        let hush = (self.now.snow * 0.7 + self.now.ground_snow * 0.3).clamp(0.0, 1.0);
        if hush <= 0.0 {
            return;
        }
        let cutoff = 16000.0 * (1.0 - hush) + 4500.0 * hush;
        let a = 1.0 - (-std::f64::consts::TAU * cutoff / f64::from(SAMPLE_RATE)).exp() as f32;
        for (state, channel) in self.muffle.iter_mut().zip([left, right]) {
            for x in channel.iter_mut() {
                *state += a * (*x - *state);
                *x = *state;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Synth, Weather};

    fn peak(synth: &mut Synth) -> f32 {
        let mut out = vec![0.0; 2 * 24_000];
        synth.render(&mut out);
        out[24_000..].iter().fold(0.0, |p, x| p.max(x.abs()))
    }

    #[test]
    fn a_storm_is_heard_and_clear_weather_is_not() {
        let mut synth = Synth::new(1.0, 1);
        assert_eq!(peak(&mut synth), 0.0);
        synth.set_weather(Some(Weather {
            rain: 1.0,
            snow: 1.0,
            wind: 18.0,
            ..Default::default()
        }));
        assert!(peak(&mut synth) > 0.01);
        synth.set_weather(None);
        peak(&mut synth);
        assert!(peak(&mut synth) < 1e-4);
    }
}

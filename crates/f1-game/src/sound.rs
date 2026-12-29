//! `f1-audio` on the engine mixer's music ring, fed from the world and its
//! events (`audio.js` and the sounds of `main.js` `events`).

use engine::audio::AudioControl;
use f1_audio as fa;
use f1_core::physics::Car;
use f1_core::vehicles::VehicleId;
use f1_core::weather::WeatherState;
use f1_core::world::{Event, EventKind, FlyStage, FsdNotice, PlayerMode, RopeNotice, World};
use f1_render::glam::DVec3;
use f1_render::Camera;
use f1_ui::settings::Settings;

struct Ring<'a>(&'a mut AudioControl);

impl fa::Sink for Ring<'_> {
    fn write(&mut self, pcm: &[f32]) -> usize {
        self.0.write_music(pcm)
    }
    fn played_frames(&self) -> u64 {
        self.0.playback().map_or(0, |p| p.next_sample)
    }
}

/// The sky and the ground under `car`, for the weather sounds.
fn weather(w: &World, car: Option<&Car>, inside: bool) -> Option<fa::Weather> {
    let state = w.weather()?;
    let mut sound = fa::Weather {
        rain: state.sky.rain,
        snow: state.sky.snow,
        wind: state.sky.wind[0].hypot(state.sky.wind[1]),
        inside,
        ..Default::default()
    };
    if let Some(c) = car {
        sound.speed = c.speed.abs();
        for wheel in &c.wh {
            let g = state.ground(state.row_of(wheel.o.i), WeatherState::bin_of(wheel.o.d));
            sound.ground_snow += g.snow * (1. - 0.5 * g.pack) / 4.;
            sound.ground_wet += g.wet / 4.;
            sound.ground_ice += g.ice / 4.;
        }
    }
    Some(sound)
}

fn volume(s: &Settings) -> f64 {
    if s.snd {
        s.vol
    } else {
        0.
    }
}

pub struct Sound {
    synth: fa::Synth,
    producer: fa::Producer,
    /// Every other car by distance, kept to avoid an allocation per frame.
    others: Vec<(f64, fa::OtherCar)>,
    nearest: Vec<fa::OtherCar>,
}

impl Sound {
    pub fn new(s: &Settings) -> Self {
        let mut synth = fa::Synth::new(volume(s), 0x5eed_f1a1);
        synth.set_muted(true);
        Self {
            synth,
            producer: fa::Producer::default(),
            others: Vec::new(),
            nearest: Vec::new(),
        }
    }

    pub fn settings(&mut self, s: &Settings) {
        self.synth.set_volume(volume(s));
    }

    /// A race starts.
    pub fn begin(&mut self) {
        self.synth.set_muted(false);
    }

    /// Back to the menu.
    pub fn silence(&mut self) {
        self.synth.set_muted(true);
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.synth.set_muted(muted);
    }

    /// Keep the output ring filled. Call once per engine tick.
    pub fn pump(&mut self, audio: &mut AudioControl) {
        self.producer.pump(&mut self.synth, &mut Ring(audio));
    }

    /// The state of the world as heard from `camera`.
    pub fn update(&mut self, w: &World, camera: &Camera, inside: bool, crowd: f64) {
        let player = &w.players[0];
        let car = player
            .car
            .filter(|_| player.mode == PlayerMode::Drive)
            .and_then(|id| w.car(id));
        let ear = camera.position;
        self.others.clear();
        self.others.extend(
            w.cars
                .iter()
                .filter(|c| car.is_none_or(|m| m.id != c.id))
                .filter(|c| c.driver != f1_core::physics::DriverKind::None || c.speed > 1.)
                .map(|c| {
                    (
                        DVec3::from_array(c.p).distance_squared(ear),
                        fa::OtherCar {
                            position: c.p,
                            velocity: c.v,
                            speed: c.speed,
                            has_driver: c.driver != f1_core::physics::DriverKind::None,
                            rpm: c.rpm,
                            throttle: c.thr,
                        },
                    )
                }),
        );
        self.others.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.nearest.clear();
        self.nearest.extend(self.others.iter().take(4).map(|o| o.1));
        let velocity =
            car.map_or_else(|| player.ped.as_ref().map_or([0.; 3], |p| p.ped.v), |c| c.v);
        let right = camera
            .view()
            .transpose()
            .x_axis
            .truncate()
            .as_dvec3()
            .to_array();
        self.synth.set_weather(weather(w, car, inside));
        self.synth.update(&fa::Frame {
            car: car.map(|c| fa::Car {
                f1: c.kind == VehicleId::F1,
                cheat: player
                    .car
                    .and_then(|id| w.index_of(id))
                    .is_some_and(|i| w.entries[i].is_cheat),
                rpm: c.rpm,
                redline: c.d.red,
                throttle: c.thr,
                gear: c.gear,
                shift_time: c.shift_t,
                speed: c.speed,
                mgu_power: c.p_mgu,
                scrape: c.scrape,
                airborne: c.air != 0,
                wheels: std::array::from_fn(|i| fa::Wheel {
                    fz: c.wh[i].fz,
                    slip: c.wh[i].slip,
                    surface: c.wh[i].surf,
                }),
            }),
            others: &self.nearest,
            listener: fa::Listener {
                position: ear.to_array(),
                velocity,
                right,
                crowd: crowd.clamp(0., 1.),
                inside,
            },
        });
    }

    /// `best_drift` is the record before these events.
    pub fn events(&mut self, w: &World, events: &[Event], best_drift: f64, ear: DVec3) {
        use fa::Event as S;
        for e in events {
            let sound = match &e.kind {
                EventKind::Light { .. } => S::StartLight,
                EventKind::Go => S::Go,
                EventKind::Fsd { notice, .. } => S::Autopilot {
                    on: *notice == FsdNotice::On,
                },
                EventKind::Rope { notice, .. } => match notice {
                    RopeNotice::Fire => S::RopeFire,
                    RopeNotice::Hit => S::RopeHit,
                    RopeNotice::Off => S::RopeOff,
                    RopeNotice::Fix => S::RopeFix,
                    RopeNotice::Caught => S::RopeCaught,
                    RopeNotice::Miss | RopeNotice::Slip => continue,
                },
                EventKind::Repair { .. } => S::RopeFix,
                EventKind::Fly { stage } => match stage {
                    FlyStage::Takeoff => S::FlyTakeOff,
                    FlyStage::Approach => S::FlyAutoLand,
                    FlyStage::Touchdown => S::FlyTouchDown,
                },
                EventKind::DriftLevel { level } => S::DriftLevel(*level as u8),
                EventKind::Nitro { level } => S::Nitro(*level as u8),
                EventKind::Drift { points } if *points > 0. => S::DriftEnd {
                    new_best: *points > best_drift,
                },
                EventKind::Hit { v } => S::Hit(*v),
                EventKind::Bump { v } => S::Bump(*v),
                EventKind::Jump => S::Jump,
                EventKind::Step { k, ped } => S::Step {
                    kind: *k,
                    surface: match ped {
                        Some(n) => w.npcs.get(*n).map_or(0, |p| p.ped.go.surf),
                        None => w.players[0].ped.as_ref().map_or(0, |p| p.ped.go.surf),
                    },
                },
                EventKind::Pit { .. } => S::Pit,
                EventKind::Tow { .. } => S::Tow,
                EventKind::Beep { p } => S::TruckBeep {
                    distance: DVec3::from_array(*p).distance(ear),
                },
                EventKind::Alarm { p } => S::Alarm {
                    distance: DVec3::from_array(*p).distance(ear),
                },
                EventKind::Glass { a, .. } => S::Glass {
                    distance: DVec3::from_array(*a).distance(ear),
                },
                EventKind::Siren { p } => S::Siren {
                    distance: DVec3::from_array(*p).distance(ear),
                    high: w.tk / 75 % 2 == 0,
                },
                EventKind::Lift | EventKind::Called { .. } => S::Autopilot { on: true },
                EventKind::Robbery | EventKind::Refused { .. } => S::Robbed,
                EventKind::Secured { .. } | EventKind::Bought { .. } | EventKind::Painted => {
                    S::RopeFix
                }
                EventKind::Wanted { .. } => S::Robbed,
                EventKind::Steal { .. } => S::Steal,
                EventKind::Robbed { .. } => S::Robbed,
                EventKind::Trade { .. } => S::Trade,
                EventKind::Cheat { .. } => S::Cheat,
                EventKind::Shift { d }
                    if *d < 0
                        && w.players[0]
                            .car
                            .and_then(|id| w.car(id))
                            .is_some_and(|c| c.thr < 0.3) =>
                {
                    S::Downshift
                }
                _ => continue,
            };
            self.synth.event(sound);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_synth_reaches_the_engine_mixer() {
        let (mut control, mut render) =
            engine::audio::Mixer::new(engine::audio::Profile::Basic).split();
        let s = Settings::default();
        let mut sound = Sound::new(&s);
        sound.begin();
        sound.synth.event(fa::Event::Go);
        let mut pcm = [0.0f32; 800 * 2];
        let mut peak = 0.0f32;
        for i in 0..30u64 {
            sound.pump(&mut control);
            render.mix(&mut pcm, i * 16_666_667);
            peak = pcm.iter().fold(peak, |p, v| p.max(v.abs()));
        }
        assert!(peak > 0.01, "peak {peak}");
    }
}

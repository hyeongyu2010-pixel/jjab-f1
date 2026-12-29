//! The one-shot sounds `main.js` plays for game events.

use crate::{Filter, Synth, Waveform};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// One red start light came on.
    StartLight,
    Go,
    Autopilot {
        on: bool,
    },
    RopeFire,
    RopeHit,
    RopeOff,
    RopeFix,
    RopeCaught,
    FlyTakeOff,
    FlyAutoLand,
    FlyTouchDown,
    /// Level 1 to 3.
    DriftLevel(u8),
    Nitro(u8),
    /// A drift scored points.
    DriftEnd {
        new_best: bool,
    },
    Hit(f64),
    Bump(f64),
    Jump,
    /// `kind` as in `e.k`, `surface` of the pedestrian's ground.
    Step {
        kind: u8,
        surface: u8,
    },
    Pit,
    Tow,
    /// Reversing beeper of the tow truck, by distance to the camera.
    TruckBeep {
        distance: f64,
    },
    /// Bell of the showroom.
    Alarm {
        distance: f64,
    },
    Glass {
        distance: f64,
    },
    Siren {
        distance: f64,
        high: bool,
    },
    Steal,
    Robbed,
    Trade,
    /// Send only for a downshift with throttle below .3.
    Downshift,
    /// Someone else's chat message arrived.
    Chat,
    Cheat,
}

impl Synth {
    pub fn event(&mut self, event: Event) {
        use Filter::{Bandpass as Bp, Lowpass as Lp};
        use Waveform::{Sawtooth, Sine, Square, Triangle};
        match event {
            Event::StartLight => self.beep(430.0, 0.2, 0.12, Square),
            Event::Go => self.beep(860.0, 0.5, 0.14, Square),
            Event::Autopilot { on } => self.beep(if on { 990.0 } else { 560.0 }, 0.14, 0.08, Sine),
            Event::RopeFire => {
                self.burst(1500.0, 0.16, 0.5, Bp);
                self.burst(300.0, 0.2, 0.4, Lp);
            }
            Event::RopeHit => {
                self.burst(3200.0, 0.1, 0.4, Bp);
                self.hit(3.0);
            }
            Event::RopeOff => self.burst(2200.0, 0.08, 0.3, Bp),
            Event::RopeFix => self.beep(880.0, 0.2, 0.1, Triangle),
            Event::RopeCaught => self.hit(4.0),
            Event::FlyTakeOff => {
                self.burst(520.0, 1.1, 0.6, Bp);
                self.burst(120.0, 0.9, 0.6, Lp);
                self.beep(520.0, 0.16, 0.08, Sine);
            }
            Event::FlyAutoLand => self.beep(700.0, 0.14, 0.08, Sine),
            Event::FlyTouchDown => self.burst(150.0, 0.4, 0.55, Lp),
            Event::DriftLevel(level) => {
                if let Some(&f) = [520.0, 660.0, 880.0].get(usize::from(level).wrapping_sub(1)) {
                    self.beep(f, 0.1, 0.09, Triangle);
                }
            }
            Event::Nitro(level) => {
                let l = f64::from(level);
                self.burst(700.0 + l * 260.0, 0.45 + l * 0.25, 0.5, Bp);
                self.burst(170.0, 0.5 + l * 0.2, 0.5, Lp);
            }
            Event::DriftEnd { new_best } => {
                self.beep(if new_best { 1040.0 } else { 780.0 }, 0.12, 0.07, Triangle);
            }
            Event::Hit(v) => self.hit(v),
            Event::Bump(v) => self.hit(v * 0.7),
            Event::Jump => self.step(0, 0),
            Event::Step { kind, surface } => self.step(kind, surface),
            Event::Pit => self.beep(660.0, 0.18, 0.1, Square),
            Event::Tow => self.beep(700.0, 0.12, 0.1, Square),
            Event::TruckBeep { distance } => {
                if distance < 70.0 {
                    self.beep(1150.0, 0.34, 0.07 * (1.0 - distance / 70.0), Square);
                }
            }
            Event::Alarm { distance } => {
                if distance < 260.0 {
                    let k = (1.0 - distance / 260.0).powi(2);
                    self.beep(1480.0, 0.2, 0.08 * k, Square);
                    self.beep(1110.0, 0.42, 0.05 * k, Square);
                }
            }
            Event::Glass { distance } => {
                let k = (1.0 - distance / 200.0).max(0.0);
                self.burst(5200.0, 0.55, 0.7 * k, Bp);
                self.burst(2800.0, 0.3, 0.6 * k, Bp);
                self.burst(420.0, 0.16, 0.6 * k, Lp);
            }
            Event::Siren { distance, high } => {
                if distance < 320.0 {
                    let k = (1.0 - distance / 320.0).powi(2);
                    let f = if high { 960.0 } else { 720.0 };
                    self.beep(f, 0.62, 0.07 * k, Triangle);
                }
            }
            Event::Steal => self.burst(240.0, 0.22, 0.5, Lp),
            Event::Robbed => self.hit(5.0),
            Event::Trade => self.hit(4.0),
            Event::Downshift => self.burst(520.0, 0.06, 0.1, Bp),
            Event::Chat => self.beep(740.0, 0.07, 0.06, Sine),
            Event::Cheat => self.beep(880.0, 0.3, 0.12, Sawtooth),
        }
    }
}

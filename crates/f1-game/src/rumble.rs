//! Vibration of the pads, from what each player's car is doing.

use engine::host::set_rumble;
use f1_core::track::{loose, surf};
use f1_core::world::{Event, EventKind, PlayerMode, World};
use f1_ui::controls::player_pad;
use f1_ui::Ui;

/// A short shake on top of what the road gives.
#[derive(Clone, Copy, Default)]
struct Kick {
    low: f64,
    high: f64,
    left: f64,
}

#[derive(Default)]
pub struct Rumble {
    kicks: [Kick; 2],
    gears: [i32; 2],
    /// Seconds left of the test on the settings page.
    test: f64,
}

impl Rumble {
    pub fn test(&mut self) {
        self.test = 0.6;
    }

    fn kick(&mut self, n: usize, low: f64, high: f64, seconds: f64) {
        let k = &mut self.kicks[n];
        if k.left <= 0. || low + high >= k.low + k.high {
            *k = Kick {
                low,
                high,
                left: seconds,
            };
        }
    }

    pub fn events(&mut self, events: &[Event]) {
        for e in events {
            let n = usize::from(e.who.min(1));
            match e.kind {
                EventKind::Hit { v } => {
                    let v = (v / 20.).clamp(0.25, 1.);
                    self.kick(n, v, v * 0.6, 0.25);
                }
                EventKind::Bump { .. } => self.kick(n, 0.5, 0.3, 0.15),
                _ => {}
            }
        }
    }

    /// `driving` is the world while it is running, not paused.
    pub fn update(&mut self, ui: &Ui, driving: Option<&World>, dt: f64) {
        let strength = ui.settings.pad.rumble;
        self.test = (self.test - dt).max(0.);
        let mut level = [[0.0f64; 2]; 2];
        for (n, out) in level.iter_mut().enumerate() {
            let k = &mut self.kicks[n];
            if k.left > 0. {
                k.left -= dt;
                *out = [k.low, k.high];
            }
            let car = driving.and_then(|w| {
                w.players
                    .get(n)
                    .filter(|p| p.mode != PlayerMode::Foot)
                    .and_then(|p| p.car)
                    .and_then(|id| w.car(id))
            });
            let Some(c) = car else {
                self.kicks[n] = Kick::default();
                *out = [0.; 2];
                continue;
            };
            if c.gear != self.gears[n] {
                self.gears[n] = c.gear;
                if c.speed.abs() > 3. {
                    self.kick(n, 0., 0.35, 0.07);
                }
            }
            if c.air != 0 {
                continue;
            }
            let moving = (c.speed.abs() / 30.).min(1.);
            let (mut slip, mut kerb, mut rough) = (0.0f64, 0, 0);
            for w in &c.wh {
                slip = slip.max(w.slip - 0.93);
                kerb += u32::from(w.surf == surf::KERB);
                rough += u32::from(loose(w.surf));
            }
            // a locked or spinning tyre, or ABS working, buzzes
            out[1] = out[1].max(slip.clamp(0., 1.) * 0.5 * moving);
            if kerb > 0 {
                out[1] = out[1].max(0.3 * moving);
                out[0] = out[0].max(0.12 * moving);
            }
            if rough > 0 {
                let r = f64::from(rough) / 4. * moving;
                out[0] = out[0].max(0.45 * r);
                out[1] = out[1].max(0.2 * r);
            }
        }
        if self.test > 0. {
            level = [[0.8, 0.8]; 2];
        }
        let players = driving.map_or(1, |w| w.players.len());
        let used: [Option<u32>; 2] = std::array::from_fn(|n| {
            (n < players)
                .then(|| player_pad(&ui.devices, &ui.settings, n))
                .flatten()
        });
        for &device in ui.devices.pads.keys() {
            let [low, high] = used
                .iter()
                .position(|&d| d == Some(device))
                .map_or([0.; 2], |n| level[n]);
            set_rumble(device, (low * strength) as f32, (high * strength) as f32);
        }
    }
}

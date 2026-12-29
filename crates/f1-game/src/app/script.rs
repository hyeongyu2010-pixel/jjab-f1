//! Carries out an `--auto` run's `--script`.

use super::{App, State};
use crate::script::Command;
use engine::actions::{Control, DeviceId, PhysicalInput};
use f1_render::Vec2;

impl App {
    /// The commands due this tick. Call once per tick.
    pub(super) fn run_script(&mut self) {
        let Some(auto) = &mut self.auto else { return };
        if auto.script.is_empty() || matches!(self.state, State::Loading(_)) {
            return;
        }
        let now = auto.clock;
        auto.clock += 1;
        let due: Vec<Command> = auto
            .script
            .iter()
            .filter(|s| s.0 == now)
            .map(|s| s.1.clone())
            .collect();
        for command in due {
            match command {
                Command::Key(key, down) => {
                    self.ui.devices.physical(PhysicalInput::Value {
                        device: DeviceId(0),
                        control: Control::Keyboard(key),
                        value: i16::from(down),
                    });
                }
                Command::Click(x, y) => {
                    let pointer = &mut self.ui.devices.pointer;
                    pointer.pos = Vec2::new(x, y);
                    pointer.down = true;
                    pointer.pressed = true;
                    pointer.moved = true;
                    pointer.inside = true;
                    self.lock_pointer();
                }
                Command::Release => {
                    self.ui.devices.pointer.down = false;
                    self.ui.devices.pointer.released = true;
                }
                Command::Pad(button, down) => {
                    self.ui.devices.physical(PhysicalInput::Value {
                        device: DeviceId(2),
                        control: Control::GamepadButton(button),
                        value: i16::from(down),
                    });
                }
                Command::Blur => self.focus_lost(),
                Command::Record(car, seconds) => {
                    let settings = &self.ui.settings;
                    let track = settings.track.clone();
                    let grip = settings.grip.clone();
                    self.ui
                        .records
                        .add_lap(settings, &track, &car, &grip, seconds, false);
                    self.update_board();
                }
                Command::Fsd(level) => {
                    if let State::Race(race) = &mut self.state {
                        race.world.fsd_cmd(level);
                    }
                }
                Command::Damage(amount) => {
                    if let State::Race(race) = &mut self.state {
                        let w = &mut race.world;
                        let car = w.players[0].car.and_then(|id| w.index_of(id));
                        if let Some(i) = car {
                            let c = &mut w.cars[i];
                            c.damage = amount.clamp(0., 1.);
                            c.dm.f = c.damage;
                            c.dm.l = c.damage * 0.7;
                        }
                    }
                }
                Command::At([u, v, a]) => {
                    if let State::Race(race) = &mut self.state {
                        race.world.place_at(u, v, a);
                    }
                }
                Command::Log => self.log_state(now),
            }
        }
    }

    fn log_state(&self, tick: u32) {
        let at = f64::from(tick) / 60.;
        let paused = self.ui.paused();
        let State::Race(race) = &self.state else {
            println!("log {at:.2} menu paused={paused}");
            return;
        };
        let w = &race.world;
        let p = &w.players[0];
        let car = p.car.and_then(|id| w.car(id));
        println!(
            "log {at:.2} {:?} {:?} paused={paused} captured={} kmh={:.0} damage={:.2} nitro={:.2} time={:.1}",
            w.phase,
            p.mode,
            self.capture,
            car.map_or(0., |c| c.speed * 3.6),
            car.map_or(0., |c| c.damage),
            car.map_or(0., |c| c.nitro),
            w.time,
        );
    }
}

impl App {
    /// The window lost focus: pause the race.
    pub(super) fn focus_lost(&mut self) {
        if let State::Race(race) = &self.state {
            let online = race.world.net.is_some();
            self.ui.pause(online, online && self.lan.host());
        }
    }
}

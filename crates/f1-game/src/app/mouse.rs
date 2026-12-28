//! The mouse on the walking camera: wheel zoom, and mouse look with the
//! pointer locked after a click (`main.js` `bind`).

use super::{App, State};
use f1_core::world::PlayerMode;

impl App {
    /// The first player is on foot with nothing open over the race.
    fn walking(&self) -> bool {
        let State::Race(race) = &self.state else {
            return false;
        };
        let player = &race.world.players[0];
        player.mode == PlayerMode::Foot && !self.ui.overlay_open()
    }

    /// A click on the scene locks the pointer while walking.
    pub(super) fn lock_pointer(&mut self) {
        if self.ui.devices.pointer.pressed && !self.hand && self.walking() {
            self.capture = true;
        }
    }

    /// Turn and zoom the camera. Call before the UI ends the frame's input.
    pub(super) fn walk_mouse(&mut self) {
        self.capture &= self.walking();
        let look = self.ui.devices.look;
        let wheel = self.ui.devices.wheel;
        let open = self.ui.overlay_open();
        let State::Race(race) = &mut self.state else {
            return;
        };
        let orbit = &mut race.rigs[0].orbit;
        if self.capture && look.length_squared() > 0. {
            orbit.drag(f64::from(look.x), f64::from(look.y));
        }
        if wheel != 0. && !open {
            orbit.wheel(f64::from(wheel));
        }
    }
}

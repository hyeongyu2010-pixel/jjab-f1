//! The scene behind the menu: the car, its driver and the tab's camera.

use super::App;
use crate::camera::{MenuScene, MenuShot};
use f1_core::people::Face;
use f1_render::{Split, Vec2};
use f1_ui::menu::Tab;
use f1_view::people::DriverLook;
use f1_view::scenery::SceneryFrame;
use f1_view::world::stage_place;

impl App {
    /// The player as the settings describe them.
    fn driver_look(&self) -> DriverLook {
        let s = &self.ui.settings;
        let f = &s.me.face;
        DriverLook {
            name: s.me.name.clone(),
            no: s.me.no,
            team_name: s.me.team_name.clone(),
            colors: s.col.clone(),
            face: Face {
                skin: f.skin,
                hair: f.hair,
                hc: f.hc,
                eye: f.eye,
                jaw: f.jaw,
                nose: f.nose,
                cheek: f.cheek,
                brow: f.brow,
                beard: f.beard,
            },
            helmet: s.helmet.clone(),
            cheat: false,
            fine: true,
        }
    }

    pub(super) fn draw_menu(&mut self, dt: f64, drag: Option<Vec2>) {
        let size = self.ui.devices.size;
        let look = self.driver_look();
        let mut r = self.renderer.borrow_mut();
        r.split = Split::None;
        let (Some(scenery), Some(circuit)) = (&mut self.scenery, &self.circuit) else {
            r.scene = false;
            return;
        };
        let Some(car) = &self.showcase else { return };
        if let Some(d) = drag {
            self.menu_orbit.drag(f64::from(d.x), f64::from(d.y));
        }
        let shot = match self.ui.menu.tab {
            Tab::Driver => MenuShot::Driver,
            Tab::Track => MenuShot::Track,
            _ => MenuShot::Car,
        };
        let driver = stage_place(car, &circuit.track, &circuit.terrain);
        let scene = MenuScene {
            car,
            track: &circuit.track,
            driver: &driver,
            size: [f64::from(size.x), f64::from(size.y)],
        };
        let view = self.menu_rig.update(shot, &scene, &self.menu_orbit, dt);
        let camera = view.camera.position;
        r.scene = true;
        r.views.clear();
        r.views.push(view);
        let frame = SceneryFrame {
            dt: dt as f32,
            cameras: &[r.views[0].camera],
            ..Default::default()
        };
        scenery.update(&mut r, &circuit.track, &frame);
        let helmet = self.ui.settings.helmet.clone();
        self.cars.showcase(&mut r, car, &look, &helmet, camera, dt);
        self.cars
            .stage_driver(&mut r, &look, car, &circuit.track, &circuit.terrain, dt);
    }
}

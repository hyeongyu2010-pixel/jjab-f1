//! Adapter over `f1-view`: the world's cars and the players' own figures.

use f1_core::physics::Car;
use f1_core::world::{PlayerMode, World};
use f1_gen::carview::DashInfo;
use f1_render::glam::DVec3;
use f1_render::Renderer;
use f1_view::cars::{CarLook, CarView, Frame, Garage};
use f1_view::people::{DriverLook, HumanView, People};
use std::collections::HashMap;

/// One camera this frame.
#[derive(Clone, Copy)]
pub struct Eye {
    pub position: DVec3,
    /// The camera is this player's cockpit view.
    pub inside: bool,
}

/// The garage lives as long as the renderer; the views as long as a race.
pub struct Cars {
    garage: Garage,
    people: People,
    views: HashMap<usize, CarView>,
    figures: Vec<Option<HumanView>>,
}

impl Cars {
    pub fn new(r: &mut Renderer) -> Self {
        Self {
            garage: Garage::new(r),
            people: People::new(r),
            views: HashMap::new(),
            figures: Vec::new(),
        }
    }

    pub fn clear(&mut self, r: &mut Renderer) {
        for (_, v) in self.views.drain() {
            v.remove(r);
        }
        for f in self.figures.drain(..).flatten() {
            f.remove(r);
        }
        self.garage.clear_debris(r);
    }

    fn view(&mut self, r: &mut Renderer, world: &World, i: usize, colors: &[String; 3]) {
        let car = &world.cars[i];
        if self.views.contains_key(&car.id) {
            return;
        }
        let entry = &world.entries[i];
        let mut look = CarLook::entry(car, entry);
        look.livery = entry.livery.clone();
        look.cheat = entry.is_cheat;
        if world.players.first().is_some_and(|p| p.me == car.id) {
            look.mine = Some(colors.clone());
        }
        let v = CarView::new(&mut self.garage, r, car, &look);
        self.views.insert(car.id, v);
    }

    /// The driver's eye of a car, for the cockpit and hood cameras.
    pub fn eye(&self, id: usize) -> [f64; 3] {
        self.views.get(&id).map_or([0., 0.9, 0.], |v| v.model().eye)
    }

    fn figure(&mut self, r: &mut Renderer, world: &World, n: usize) {
        if self.figures.len() <= n {
            self.figures.resize_with(n + 1, || None);
        }
        if self.figures[n].is_some() {
            return;
        }
        let player = &world.players[n];
        let pilot = world
            .index_of(player.me)
            .and_then(|i| world.entries[i].home.as_ref());
        if let Some(pilot) = pilot {
            let look = DriverLook::pilot(pilot);
            self.figures[n] = Some(HumanView::new(&mut self.people, &self.garage, r, &look));
        }
    }

    fn dash(world: &World, i: usize) -> DashInfo {
        let c: &Car = &world.cars[i];
        let f1 = c.kind == f1_core::vehicles::VehicleId::F1;
        DashInfo {
            gear: match c.gear {
                g if g > 0 => g.to_string(),
                g if g < 0 => "R".into(),
                _ => "N".into(),
            },
            rev: if c.kind.key() == "volt" {
                0.55 + c.thr * 0.4
            } else {
                c.rpm / c.d.red
            },
            lap: (world.entries[i].laps + 1).min(99).to_string(),
            battery: if f1 { c.soc / c.spec.battery } else { 1. },
            speed_kmh: c.speed * 3.6,
        }
    }

    /// Queue every car, and the players' figures. `eyes[n]` is player `n`'s
    /// camera; view bits follow the same order.
    pub fn draw(
        &mut self,
        r: &mut Renderer,
        world: &World,
        eyes: &[Eye],
        colors: &[String; 3],
        dt: f64,
    ) {
        for i in 0..world.cars.len() {
            self.view(r, world, i, colors);
        }
        self.views.retain(|id, _| world.index_of(*id).is_some());
        for (i, car) in world.cars.iter().enumerate() {
            let owner = world.players.iter().position(|p| p.car == Some(car.id));
            let p = DVec3::from_array(car.p);
            let nearest = eyes
                .iter()
                .map(|e| e.position)
                .min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
                .unwrap_or_default();
            // Views in which this car is seen from its own seat.
            let inside: u8 = owner
                .filter(|&n| eyes.get(n).is_some_and(|e| e.inside))
                .map_or(0, |n| 1 << n);
            let dash = (inside != 0).then(|| Self::dash(world, i));
            let Some(v) = self.views.get_mut(&car.id) else {
                continue;
            };
            if let Some(info) = &dash {
                v.dash(r, info);
            }
            v.update(
                &mut self.garage,
                r,
                car,
                Frame {
                    dt,
                    alpha: 1.,
                    camera: nearest,
                    mine: owner.is_some(),
                    inside: inside != 0,
                    views: !0,
                },
            );
        }
        for (n, player) in world.players.iter().enumerate() {
            let walking = player.mode == PlayerMode::Foot || player.tr.is_some();
            let inside = eyes.get(n).is_some_and(|e| e.inside) && !walking;
            if !walking && !inside {
                continue;
            }
            self.figure(r, world, n);
            let Some(figure) = self.figures.get_mut(n).and_then(Option::as_mut) else {
                continue;
            };
            if walking {
                let Some(person) = &player.ped else { continue };
                figure.helmet_on = person.ped.helmet;
                figure.walk(&mut self.people, &person.ped, [0., 0.], dt);
                figure.draw(&self.people, r, !0);
            } else if let Some(car) = player.car.and_then(|id| world.car(id)) {
                if let Some(v) = self.views.get(&car.id) {
                    figure.helmet_on = true;
                    figure.sit(v, car);
                    figure.head_visible = false;
                    figure.draw(&self.people, r, 1 << n);
                }
            }
        }
        let terrain = world.terrain.clone();
        let track = world.track.clone();
        let mut hint = f1_core::track::Loc::default();
        self.garage.update_debris(r, dt, |at| {
            terrain.ground(&track, at.x, at.z, at.y, &mut hint)
        });
    }
}

impl Cars {
    /// The single car on the menu's circuit.
    pub fn showcase(
        &mut self,
        r: &mut Renderer,
        car: &Car,
        colors: &[String; 3],
        camera: DVec3,
        dt: f64,
    ) {
        let v = self.views.entry(car.id).or_insert_with(|| {
            let mut look = CarLook::new(car.kind);
            look.mine = Some(colors.clone());
            CarView::new(&mut self.garage, r, car, &look)
        });
        v.update(
            &mut self.garage,
            r,
            car,
            Frame {
                dt,
                camera,
                mine: true,
                ..Default::default()
            },
        );
    }
}

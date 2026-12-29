//! Keeps the car, driver and rope views in step with a `World`.

use crate::cars::{CarLook, CarView, Frame, Garage};
use crate::crew::Crew;
use crate::crowd::CrowdView;
use crate::people::{DriverLook, HumanView, People};
use crate::ropes::{RopeAssets, RopeView};
use crate::signals::Signals;
use crate::street::Street;
use crate::weather::WeatherView;
use f1_core::paint::Paint;
use f1_core::ped::Ped;
use f1_core::physics::Car;
use f1_core::terrain::Terrain;
use f1_core::track::Loc;
use f1_core::track::Track;
use f1_core::vehicles::VehicleId;
use f1_core::world::{Badge, GameMode, Pilot, PlayerMode, World};
use f1_gen::carview::DashInfo;
use f1_render::glam::DVec3;
use f1_render::{Camera, Renderer, PROBE_VIEW};
use std::collections::HashMap;

/// Walking figures further than this are not drawn.
const PEOPLE_FAR: f64 = 260.0;

/// One player's camera this frame; `eyes[n]` draws in view bit `n`.
#[derive(Clone, Copy)]
pub struct Eye {
    pub camera: Camera,
    /// The camera is this player's cockpit view.
    pub inside: bool,
}

/// Per frame input of [`WorldView::draw`].
pub struct Draw<'a> {
    pub eyes: &'a [Eye],
    /// The paint the first player chose.
    pub colors: &'a [String; 3],
    pub dt: f64,
    /// Blend from the state at the last [`WorldView::capture`] to the current.
    pub alpha: f64,
}

/// Where the player's figure stands beside the menu's car (`placeH`).
pub fn stage_place(car: &Car, track: &Track, terrain: &Terrain) -> Ped {
    let mut ped = Ped::new();
    let (x, z) = (-car.d.hw - 0.75, -0.5);
    let m = &car.r;
    ped.p = [
        car.p[0] + m[0] * x + m[2] * z,
        0.0,
        car.p[2] + m[6] * x + m[8] * z,
    ];
    let mut hint = Loc {
        i: car.loc.i,
        ..Default::default()
    };
    ped.p[1] = terrain.ground(track, ped.p[0], ped.p[2], 1e3, &mut hint);
    ped.yaw = m[2].atan2(m[8]) + 0.7;
    ped
}

/// Lives as long as the renderer; [`WorldView::clear`] between races.
pub struct WorldView {
    garage: Garage,
    people: People,
    ropes_assets: RopeAssets,
    cars: HashMap<usize, CarView>,
    /// The players' own figures.
    figures: Vec<Option<HumanView>>,
    /// Drivers on foot (`World::npcs`), by name and number.
    walkers: HashMap<(String, u32), HumanView>,
    ropes: HashMap<usize, RopeView>,
    aim_time: [f64; 2],
    crew: Crew,
    /// The player standing beside the car in the menu (`stageDriver`).
    staged: Option<(DriverLook, HumanView)>,
    stage_time: f64,
    weather: WeatherView,
    signals: Signals,
    street: Street,
    crowd: CrowdView,
}

impl WorldView {
    pub fn new(r: &mut Renderer) -> WorldView {
        WorldView {
            garage: Garage::new(r),
            people: People::new(r),
            ropes_assets: RopeAssets::new(r),
            cars: HashMap::new(),
            figures: Vec::new(),
            walkers: HashMap::new(),
            ropes: HashMap::new(),
            aim_time: [0.0; 2],
            crew: Crew::default(),
            staged: None,
            stage_time: 0.0,
            weather: WeatherView::default(),
            signals: Signals::default(),
            street: Street::default(),
            crowd: CrowdView::default(),
        }
    }

    pub fn clear(&mut self, r: &mut Renderer) {
        for (_, v) in self.cars.drain() {
            v.remove(r);
        }
        for f in self.figures.drain(..).flatten() {
            f.remove(r);
        }
        for (_, f) in self.walkers.drain() {
            f.remove(r);
        }
        for (_, v) in self.ropes.drain() {
            v.remove(r);
        }
        self.garage.clear_debris(r);
        self.crew.clear(r);
        if let Some((_, v)) = self.staged.take() {
            v.remove(r);
        }
        self.aim_time = [0.0; 2];
        r.probe = None;
        self.weather.clear(r);
        self.street.clear();
        self.garage.trim(r);
    }

    /// The driver's eye of a car, for the cockpit and hood cameras.
    pub fn eye(&self, id: usize) -> [f64; 3] {
        self.cars.get(&id).map_or([0., 0.9, 0.], |v| v.model().eye)
    }

    /// Call before each simulation step that `alpha` interpolates over.
    pub fn capture(&mut self, world: &World) {
        for car in &world.cars {
            if let Some(v) = self.cars.get_mut(&car.id) {
                v.capture(car);
            }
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

    /// Drops the view of car `id` if it was built for another vehicle.
    fn forget_other_vehicle(&mut self, r: &mut Renderer, id: usize, kind: VehicleId) {
        if self.cars.get(&id).is_some_and(|v| v.kind() != kind) {
            if let Some(v) = self.cars.remove(&id) {
                v.remove(r);
            }
        }
    }

    /// The menu's car was set up anew (`stageCar`): build its view again, so
    /// that paint, number and names show too.
    pub fn restage(&mut self, r: &mut Renderer) {
        for (_, v) in self.cars.drain() {
            v.remove(r);
        }
        self.garage.trim(r);
    }

    fn spawn(&mut self, r: &mut Renderer, world: &World, i: usize, colors: &[String; 3]) {
        let car = &world.cars[i];
        self.forget_other_vehicle(r, car.id, car.kind);
        let entry = &world.entries[i];
        // a car painted since (the paint shop) is built again
        if self
            .cars
            .get(&car.id)
            .is_some_and(|v| !v.painted(entry.paint))
        {
            if let Some(v) = self.cars.remove(&car.id) {
                v.remove(r);
            }
        }
        if self.cars.contains_key(&car.id) {
            return;
        }
        let mut look = CarLook::entry(car, entry);
        look.livery = entry.livery.clone();
        look.cheat = entry.is_cheat;
        look.civil = entry.badge != Badge::None;
        let mine = world.players.first().is_some_and(|p| p.me == car.id);
        if mine {
            look.mine = Some(colors.clone());
        }
        let v = CarView::new(&mut self.garage, r, car, &look);
        self.cars.insert(car.id, v);
    }

    fn figure(&mut self, r: &mut Renderer, pilot: &Pilot) -> HumanView {
        HumanView::new(&mut self.people, &self.garage, r, &DriverLook::pilot(pilot))
    }

    /// Spawns and removes views to match `world` and queues everything.
    pub fn draw(&mut self, r: &mut Renderer, world: &World, d: &Draw) {
        for i in 0..world.cars.len() {
            self.spawn(r, world, i, d.colors);
        }
        let gone: Vec<usize> = self
            .cars
            .keys()
            .copied()
            .filter(|&id| world.index_of(id).is_none())
            .collect();
        for id in gone {
            if let Some(v) = self.cars.remove(&id) {
                v.remove(r);
            }
        }

        // The reflection cube follows the first player's car.
        let mirrored = world.players.first().and_then(|p| p.car);
        r.probe = mirrored
            .and_then(|id| world.car(id))
            .map(|c| DVec3::from_array(c.p) + DVec3::new(0., 0.45, 0.));

        for (i, car) in world.cars.iter().enumerate() {
            let owner = world.players.iter().position(|p| p.car == Some(car.id));
            let p = DVec3::from_array(car.p);
            let nearest = d
                .eyes
                .iter()
                .map(|e| e.camera.position)
                .min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
                .unwrap_or_default();
            // Views in which this car is seen from its own seat.
            let inside: u8 = owner
                .filter(|&n| d.eyes.get(n).is_some_and(|e| e.inside))
                .map_or(0, |n| 1 << n);
            let dash = (inside != 0).then(|| Self::dash(world, i));
            // a car waiting below the city to be used
            if car.p[1] < -400.0 {
                continue;
            }
            let Some(v) = self.cars.get_mut(&car.id) else {
                continue;
            };
            v.set_reflect(r, mirrored == Some(car.id));
            if let Some(info) = &dash {
                v.dash(r, info);
            }
            v.update(
                &mut self.garage,
                r,
                car,
                Frame {
                    dt: d.dt,
                    alpha: d.alpha,
                    camera: nearest,
                    mine: owner.is_some(),
                    inside: inside != 0,
                    views: !0,
                },
            );
        }

        self.draw_players(r, world, d);
        self.draw_walkers(r, world, d);
        self.draw_ropes(r, world, d);
        let cars = &self.cars;
        self.weather
            .draw(r, world, d, |id| cars.get(&id).map(CarView::root));
        crate::night::beams(r, world, d, |id| cars.get(&id).map(CarView::root));
        let at: Vec<DVec3> = d.eyes.iter().map(|e| e.camera.position).collect();
        self.signals.draw(r, world, &at);
        self.street.draw(&mut self.garage, r, world, &at);
        self.crowd.draw(r, world, &at);
        if world.options.mode != GameMode::Time && !world.track.roam {
            let count = r.quality().npc;
            let eyes: Vec<DVec3> = d.eyes.iter().map(|e| e.camera.position).collect();
            self.crew.draw(
                r,
                &mut self.people,
                &self.garage,
                &world.track,
                count,
                &eyes,
                d.dt,
            );
        }

        let terrain = world.terrain.clone();
        let track = world.track.clone();
        let mut hint = Loc::default();
        self.garage.update_debris(r, d.dt, |at| {
            terrain.ground(&track, at.x, at.z, at.y, &mut hint)
        });
    }

    fn draw_players(&mut self, r: &mut Renderer, world: &World, d: &Draw) {
        self.figures.resize_with(world.players.len(), || None);
        for (n, player) in world.players.iter().enumerate() {
            let walking = player.mode == PlayerMode::Foot || player.tr.is_some();
            let inside = d.eyes.get(n).is_some_and(|e| e.inside) && !walking;
            if !walking && !inside {
                continue;
            }
            if self.figures[n].is_none() {
                let pilot = world
                    .index_of(player.me)
                    .and_then(|i| world.entries[i].home.as_ref());
                self.figures[n] = pilot.map(|p| self.figure(r, p));
            }
            let Some(figure) = self.figures[n].as_mut() else {
                continue;
            };
            // the first player's figure stays out of the reflection
            let mask = if n == 0 { !PROBE_VIEW } else { !0 };
            if walking {
                let Some(person) = &player.ped else { continue };
                figure.helmet_on = person.ped.helmet;
                figure.head_visible = true;
                figure.walk(&mut self.people, &person.ped, [0., 0.], d.dt);
                if world.purse.as_ref().is_some_and(|p| p.filling == Some(n)) {
                    figure.grab(world.time);
                }
                figure.draw(&self.people, r, mask);
            } else if let Some(car) = player.car.and_then(|id| world.car(id)) {
                if let Some(v) = self.cars.get(&car.id) {
                    figure.helmet_on = true;
                    figure.sit(v, car);
                    figure.head_visible = false;
                    figure.draw(&self.people, r, (1 << n) & mask);
                }
            }
        }
    }

    fn draw_walkers(&mut self, r: &mut Renderer, world: &World, d: &Draw) {
        // AI drivers on foot and, online, the other players on foot.
        let walking: Vec<((String, u32), &Pilot, &Ped)> = world
            .npcs
            .iter()
            .map(|n| ((n.id.name.clone(), n.id.no), &n.id, &n.ped))
            .chain(world.net.iter().flat_map(|net| {
                net.peds.iter().filter(|p| p.on).map(|p| {
                    // Two players may share a name and number.
                    let key = (p.id.name.clone(), 1000 + p.peer);
                    (key, &p.id, &p.ped)
                })
            }))
            .collect();
        let gone: Vec<(String, u32)> = self
            .walkers
            .keys()
            .filter(|k| !walking.iter().any(|w| w.0 == **k))
            .cloned()
            .collect();
        for k in gone {
            if let Some(v) = self.walkers.remove(&k) {
                v.remove(r);
            }
        }
        for (k, pilot, ped) in walking {
            let at = DVec3::from_array(ped.p);
            let near = d.eyes.iter().any(|e| {
                let off = at - e.camera.position;
                off.x.hypot(off.z) < PEOPLE_FAR
            });
            if !near {
                continue;
            }
            if !self.walkers.contains_key(&k) {
                let v = self.figure(r, pilot);
                self.walkers.insert(k.clone(), v);
            }
            if let Some(v) = self.walkers.get_mut(&k) {
                v.helmet_on = ped.helmet;
                v.walk(&mut self.people, ped, [0., 0.], d.dt);
                v.draw(&self.people, r, !0);
            }
        }
    }

    fn draw_ropes(&mut self, r: &mut Renderer, world: &World, d: &Draw) {
        let gone: Vec<usize> = self
            .ropes
            .keys()
            .copied()
            .filter(|&id| !world.ropes.iter().any(|s| s.rope.id == id))
            .collect();
        for id in gone {
            if let Some(v) = self.ropes.remove(&id) {
                v.remove(r);
            }
        }
        for slot in &world.ropes {
            self.ropes.entry(slot.rope.id).or_default().update(
                r,
                &self.ropes_assets,
                &slot.rope,
                d.dt,
            );
        }
        if let Some(cable) = world.tow.as_ref().and_then(|t| t.cable) {
            self.ropes_assets.cable(r, cable);
        }
        // Each player's marker is seen in every view, as in the original.
        for (n, time) in self.aim_time.iter_mut().enumerate() {
            let target = world.players.get(n).and_then(|p| p.aim);
            let car = target.and_then(|id| world.car(id));
            if let (Some(car), Some(eye)) = (car, d.eyes.get(n)) {
                *time += d.dt;
                self.ropes_assets
                    .aim(r, car, &eye.camera, *time, !PROBE_VIEW);
            }
        }
    }

    /// The player's figure standing beside the menu's car (`placeH`,
    /// `menuFrame`). Call after [`WorldView::showcase`].
    pub fn stage_driver(
        &mut self,
        r: &mut Renderer,
        look: &DriverLook,
        car: &Car,
        track: &Track,
        terrain: &Terrain,
        dt: f64,
    ) {
        if self.staged.as_ref().is_some_and(|(l, _)| l != look) {
            if let Some((_, v)) = self.staged.take() {
                v.remove(r);
            }
        }
        let (_, view) = self.staged.get_or_insert_with(|| {
            let v = HumanView::new(&mut self.people, &self.garage, r, look);
            (look.clone(), v)
        });
        let ped = stage_place(car, track, terrain);
        self.stage_time += dt;
        let head = (self.stage_time * 0.4).sin() * 0.2;
        view.walk(&mut self.people, &ped, [head, 0.0], dt);
        view.draw(&self.people, r, !0);
    }

    /// The single car on the menu's circuit.
    #[allow(clippy::too_many_arguments)]
    pub fn showcase(
        &mut self,
        r: &mut Renderer,
        car: &Car,
        me: &DriverLook,
        helmet: &str,
        paint: Option<Paint>,
        camera: DVec3,
        dt: f64,
    ) {
        // Every menu car has the same id.
        self.forget_other_vehicle(r, car.id, car.kind);
        if self.cars.get(&car.id).is_some_and(|v| !v.painted(paint)) {
            if let Some(v) = self.cars.remove(&car.id) {
                v.remove(r);
            }
        }
        if !self.cars.contains_key(&car.id) {
            let mut look = CarLook::new(car.kind);
            look.mine = Some(me.colors.clone());
            look.name = me.name.clone();
            look.no = me.no;
            look.team_name = me.team_name.clone();
            look.helmet = Some(helmet.to_string());
            look.paint = paint;
            let v = CarView::new(&mut self.garage, r, car, &look);
            self.cars.insert(car.id, v);
        }
        r.probe = Some(DVec3::from_array(car.p) + DVec3::new(0., 0.45, 0.));
        if let Some(v) = self.cars.get_mut(&car.id) {
            v.set_reflect(r, true);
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
}

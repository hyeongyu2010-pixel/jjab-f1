//! Saved settings to core options, and circuit building (the slow part, run on
//! a worker thread).

use f1_core::circuits::circuit;
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::RawTrack;
use f1_core::vehicles::{build_spec, Assist, TyreId, VehicleId};
use f1_core::weather::WeatherKind;
use f1_core::world::{
    Density, GameMode, Klass, Pilot, PitChoice, SecondPlayer, World, WorldOptions,
};
use f1_core::{physics::PhysicsContext, world::Rng};
use f1_scenery as sc;
use f1_ui::settings::Settings;
use std::sync::{mpsc, Arc};

pub fn vehicle(key: &str) -> VehicleId {
    VehicleId::from_key(key).unwrap_or(VehicleId::F1)
}

pub fn context(s: &Settings) -> PhysicsContext {
    let mut ctx = PhysicsContext::default();
    ctx.set_grip(&s.grip);
    for (key, name) in &s.names {
        if let Some(id) = VehicleId::from_key(key) {
            ctx.names[id as usize] = Some(name.clone());
        }
    }
    ctx
}

pub fn spec(s: &Settings, car: VehicleId) -> f1_core::vehicles::SpecPatch {
    let mods = s.mods.get(car.key());
    build_spec(
        car,
        mods.into_iter().flatten().map(|(k, &v)| (k.as_str(), v)),
    )
}

/// `start()`: the options of a single player race.
pub fn options(s: &Settings, cheat: bool) -> WorldOptions {
    let car = if cheat {
        VehicleId::F1
    } else {
        vehicle(&s.car)
    };
    let tyre = TyreId::from_key(&s.tyre).unwrap_or(TyreId::Soft);
    let a = s.assist;
    let mut me = Pilot::new(s.me.name.clone(), s.me.no);
    me.helmet = Some(s.helmet.clone());
    me.paint = s.paint.get(car.key()).copied();
    me.face = Some(f1_core::people::Face {
        skin: s.me.face.skin,
        hair: s.me.face.hair,
        hc: s.me.face.hc,
        eye: s.me.face.eye,
        jaw: s.me.face.jaw,
        nose: s.me.face.nose,
        cheek: s.me.face.cheek,
        brow: s.me.face.brow,
        beard: s.me.face.beard,
    });
    // `main.js`: the second player is DRIVERS[7] with the typed name.
    let p2 = s.two.on.then(|| {
        let kind = vehicle(&s.two.car);
        let mut pilot = Pilot::new(s.two.name.clone(), 2);
        pilot.team = 3;
        pilot.paint = s.two.paint.get(kind.key()).copied();
        pilot.face = Some(f1_core::people::DRIVERS[7].face);
        SecondPlayer {
            car: kind,
            spec: if s.two.car == s.car {
                spec(s, kind)
            } else {
                f1_core::vehicles::SpecPatch::EMPTY
            },
            tyre,
            me: pilot,
            livery: (s.two.car == "f1" || s.two.car == s.car)
                .then(|| ["#1c55d6", "#f3f5f7", "#ffd21f"].map(String::from)),
        }
    });
    WorldOptions {
        mode: match s.mode.as_str() {
            "time" => GameMode::Time,
            "free" => GameMode::Free,
            _ => GameMode::Race,
        },
        n_ai: s.n_ai,
        skill: s.skill,
        laps: s.laps,
        grid: s.grid,
        klass: match s.klass.as_str() {
            "f1" => Klass::F1,
            "hk" => Klass::Hk,
            "off" => Klass::Off,
            "super" => Klass::Super,
            "all" => Klass::All,
            _ => Klass::Same,
        },
        same: s.same,
        car,
        spec: if cheat {
            f1_core::vehicles::SpecPatch::EMPTY
        } else {
            spec(s, car)
        },
        tyre,
        me,
        assist: Assist {
            tc: a.tc,
            abs: a.abs,
            steer: a.steer,
            brake: a.brake,
            gear: a.gear,
            line: a.line,
        },
        auto_tow: s.auto_tow,
        drift_a: f64::from(s.drift_a),
        dboost: s.dboost,
        god: s.god,
        pit_t: match s.pit_t.as_str() {
            "keep" => PitChoice::Keep,
            key => TyreId::from_key(key).map_or(PitChoice::Same, PitChoice::Tyre),
        },
        cheat,
        p2,
        tyre_sim: s.tyre_sim,
        warmup_lap: s.warmup_lap,
        weather: WeatherKind::from_key(&s.weather).unwrap_or_default(),
        traffic: Density::from_key(&s.traffic),
        crowd: Density::from_key(&s.crowd),
        police: s.police,
        money: s.money,
        garage: s
            .garage
            .iter()
            .filter_map(|k| Some((VehicleId::from_key(k)?, s.paint.get(k).copied())))
            .collect(),
    }
}

/// The settings of a new player: the warm-up lap is an extra, so it is off and
/// the race starts as the original's does.
pub fn default_settings() -> Settings {
    Settings {
        warmup_lap: false,
        ..Settings::default()
    }
}

pub fn world(circuit: &Circuit, s: &Settings, cheat: bool, seed: u32) -> World {
    World::new(
        circuit.track.clone(),
        circuit.terrain.clone(),
        options(s, cheat),
        context(s),
        Rng::new(seed),
    )
}

/// The simulation side of a built circuit.
#[derive(Clone)]
pub struct Circuit {
    pub track: Arc<Track>,
    pub terrain: Arc<Terrain>,
}

pub struct Built {
    pub circuit: Circuit,
    pub scene: sc::Scene,
}

/// Progress from the loading thread.
pub enum Progress {
    Step(String, f32),
    Done(Box<Built>),
}

/// Build the circuit `id` on a new thread.
pub fn load(
    raw: Arc<Vec<RawTrack>>,
    id: String,
    detail: sc::Detail,
) -> Result<mpsc::Receiver<Progress>, String> {
    let index = raw
        .iter()
        .position(|r| r.id == id)
        .ok_or_else(|| format!("unknown track {id}"))?;
    let meta = circuit(&id).ok_or_else(|| format!("unknown circuit {id}"))?;
    let (send, receive) = mpsc::channel();
    let build = move || {
        // A closed channel means the game no longer wants the circuit.
        let building = format!("{} 짓는 중", meta.name);
        let _ = send.send(Progress::Step(building, 0.06));
        let track = Arc::new(Track::new(&raw[index], meta));
        let _ = send.send(Progress::Step("지형 계산".into(), 0.16));
        let terrain = Arc::new(Terrain::new(&track));
        let _ = send.send(Progress::Step("노면 만들기".into(), 0.26));
        let scene = sc::build(&track, &terrain, detail);
        let _ = send.send(Progress::Done(Box::new(Built {
            circuit: Circuit { track, terrain },
            scene,
        })));
    };
    #[cfg(not(target_family = "wasm"))]
    std::thread::Builder::new()
        .name("circuit".into())
        .spawn(build)
        .map_err(|e| format!("loading thread: {e}"))?;
    // A browser has no threads: build after the loading screen has been shown.
    #[cfg(target_family = "wasm")]
    PENDING.set(Some((2, Box::new(build))));
    Ok(receive)
}

#[cfg(target_family = "wasm")]
type Job = (u8, Box<dyn FnOnce()>);

#[cfg(target_family = "wasm")]
std::thread_local! {
    static PENDING: std::cell::RefCell<Option<Job>> = const { std::cell::RefCell::new(None) };
}

/// Called once a frame while loading.
#[cfg(target_family = "wasm")]
pub fn run_pending() {
    match PENDING.take() {
        Some((0, build)) => build(),
        Some((frames, build)) => PENDING.set(Some((frames - 1, build))),
        None => {}
    }
}

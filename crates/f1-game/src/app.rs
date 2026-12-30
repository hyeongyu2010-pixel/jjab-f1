//! The game: the states of `main.js` (menu, loading, countdown and race,
//! pause, results, restart) on the engine's 60 Hz loop.
//!
//! The simulation advances in the rendering hook, after the input of the frame
//! has been read, as the original's `frame()` does. `tick` only counts the
//! 1/60 s steps that are due.

mod leaderboard;
mod loading;
mod menu;
mod mouse;
mod script;

use crate::auto::Auto;
use crate::camera::{MenuRig, Orbit, Rig};
use crate::effects::Effects;
use crate::gpu::SharedGpuRenderer;
use crate::gpu::{FrameInfo, Hook};
use crate::rumble::Rumble;
use crate::setup::{self, Built, Circuit, Progress};
use crate::sound::Sound;
use crate::store::Store;
use engine::{
    actions::PhysicalInput,
    audio::{AudioControl, Mixer, Profile},
    host::{Cursor, Flow, UiInput},
    runtime::{Game, Runtime, Tick},
    world::World as EngineWorld,
};
use f1_core::physics::{Car, STEP};
use f1_core::track::Track;
use f1_core::track_data::{game_raw, RawTrack};
use f1_core::weather::WeatherKind;
use f1_core::world::{Deal, EventKind, FlyStage, Phase, PlayerMode, RopeNotice, World};
use f1_render as fr;
use f1_render::glam::DVec3;
use f1_render::{Quality, Renderer, Split, Vec2};
use f1_ui::bindings::Act;
use f1_ui::menu::MenuAction;
use f1_ui::settings::Settings;
use f1_ui::{Command, FrameInfo as UiFrame, Output, Screen, Ui};
use f1_view::plots::Plots;
use f1_view::scenery::{self, SceneryFrame, SceneryLoader, SceneryView};
use f1_view::world::{Draw, Eye, WorldView};
use std::{cell::RefCell, rc::Rc, sync::mpsc, sync::Arc};
use web_time::Instant;

#[path = "lan.rs"]
pub(crate) mod lan;
#[cfg_attr(target_family = "wasm", path = "app/update_web.rs")]
pub(crate) mod update;

/// The original never simulates more than 50 ms in one frame.
const MAX_STEPS: u32 = 3;
const DT: f64 = 1. / 60.;

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Menu,
    Race {
        cheat: bool,
    },
    /// A LAN race.
    Net,
}

struct Loading {
    from: mpsc::Receiver<Progress>,
    text: String,
    progress: f32,
    purpose: Purpose,
    /// The built circuit on its way into the renderer.
    install: Option<(Box<Built>, SceneryLoader)>,
}

struct Race {
    world: World,
    /// One camera per player.
    rigs: [Rig; 2],
    /// `hit > 6` last frame.
    hitting: bool,
    damage: f64,
    /// Who is in the paint shop.
    spray: usize,
}

enum State {
    Menu,
    Loading(Box<Loading>),
    Race(Box<Race>),
}

/// CPU time of the parts of a frame, milliseconds.
#[derive(Default)]
pub struct Timings {
    pub sim: Vec<f32>,
    pub build: Vec<f32>,
}

pub struct App {
    pub renderer: Rc<RefCell<Renderer>>,
    pub info: Rc<RefCell<FrameInfo>>,
    hook: SharedGpuRenderer,
    pub ui: Ui,
    raw: Arc<Vec<RawTrack>>,
    state: State,
    /// The circuit on screen.
    circuit: Option<Circuit>,
    scenery: Option<SceneryView>,
    /// The circuit around the city that is near enough to be shown.
    plots: Plots,
    /// The speed profile the racing line is coloured for.
    line_profile: Option<Arc<[f32]>>,
    effects: Option<Effects>,
    cars: WorldView,
    /// The car standing on the menu's circuit.
    showcase: Option<Box<Car>>,
    menu_rig: MenuRig,
    menu_orbit: Orbit,
    sound: Sound,
    rumble: Rumble,
    pub(crate) auto: Option<Auto>,
    pub timings: Timings,
    /// Simulation steps due since the last frame.
    steps: u32,
    last_frame: Option<Instant>,
    pointer: Option<Vec2>,
    hand: bool,
    /// The pointer is locked for mouse look.
    capture: bool,
    quit: bool,
    /// Where settings and records are kept; automated runs keep nothing.
    pub store: Option<Store>,
    /// Tick at which changed settings are written.
    save_at: Option<u32>,
    /// Camera position of the last race frame.
    ear: DVec3,
    quality: Quality,
    lan: lan::Link,
    pub(crate) updater: update::Updater,
    random: u64,
    pub ticks: u32,
    pub error: Option<String>,
}

/// The car player `n` is driving.
fn car_of(w: &World, n: usize) -> Option<&Car> {
    w.players.get(n)?.car.and_then(|id| w.car(id))
}

/// Sky, sun and fog of a circuit (`gfx.setLook`).
pub fn look(track: &Track) -> fr::Look {
    let l = &track.meta.look;
    fr::Look {
        sun: l.sun.map(|v| v as f32),
        broken: matches!(l.sky, f1_core::circuits::Sky::Broken),
        haze: l.haze as f32,
        fog: l.fog.map(|v| v as f32),
        grass: l.grass.map(|v| v as f32),
        cumulus: false,
        night: 0.,
    }
}

/// The city's look at a time of day (`f1_ui::settings::HOURS`).
fn at_hour(mut l: fr::Look, hour: &str) -> fr::Look {
    match hour {
        // the sun goes down over the sea, to the south west
        "dusk" => {
            l.sun = [7.5, 248.];
            l.haze = l.haze.max(1.25);
            l.night = 0.42;
        }
        // from here on it is the moon
        "night" => {
            l.sun = [34., 205.];
            l.night = 1.;
        }
        _ => {}
    }
    l
}

fn guess_quality(settings: &Settings) -> String {
    settings.preset.clone().unwrap_or_else(|| "mid".into())
}

impl App {
    pub fn new(settings: Settings, auto: Option<Auto>) -> Result<Self, String> {
        let preset = guess_quality(&settings);
        let quality = settings
            .gfx
            .as_ref()
            .map_or_else(|| Quality::by_key(&preset), |g| Some(g.quality(&preset)))
            .unwrap_or(Quality::MID);
        let mut r = Renderer::new(quality);
        r.resolution = settings.resolution;
        let raw = Arc::new(game_raw());
        let sound = Sound::new(&settings);
        let mut ui = Ui::new(&mut r.canvas, settings, &raw)?;
        ui.weather_ready = true;
        let script = auto.as_ref().and_then(|a| a.lan.clone());
        let lan = lan::Link::new(&mut ui, script);
        let cars = WorldView::new(&mut r);
        let renderer = Rc::new(RefCell::new(r));
        let info = Rc::new(RefCell::new(FrameInfo {
            size: [1280, 720],
            ..Default::default()
        }));
        let hook: SharedGpuRenderer = Rc::new(RefCell::new(Hook::new(
            renderer.clone(),
            info.clone(),
            // Offscreen runs are deterministic.
            auto.as_ref().filter(|a| !a.windowed).map(|_| DT as f32),
            auto.as_ref().is_some_and(|a| a.stats.is_some()),
        )));
        let mut app = Self {
            renderer,
            info,
            hook,
            ui,
            raw,
            state: State::Menu,
            circuit: None,
            scenery: None,
            plots: Plots::default(),
            line_profile: None,
            effects: None,
            cars,
            showcase: None,
            menu_rig: MenuRig::default(),
            menu_orbit: Orbit::default(),
            sound,
            rumble: Rumble::default(),
            auto,
            timings: Timings::default(),
            steps: 0,
            last_frame: None,
            pointer: None,
            hand: false,
            capture: false,
            quit: false,
            store: None,
            save_at: None,
            ear: DVec3::ZERO,
            quality,
            lan,
            updater: Default::default(),
            random: 0x2545_f491_4f6c_dd1d,
            ticks: 0,
            error: None,
        };
        let race = app.auto.as_ref().is_some_and(|a| !a.menu);
        app.load(if race {
            Purpose::Race { cheat: false }
        } else {
            Purpose::Menu
        });
        Ok(app)
    }

    fn preset(&self) -> String {
        guess_quality(&self.ui.settings)
    }

    /// Show the circuit of the settings, building it first if needed.
    fn load(&mut self, purpose: Purpose) {
        self.load_track(self.ui.settings.track.clone(), purpose);
    }

    fn load_track(&mut self, id: String, purpose: Purpose) {
        if self.circuit.as_ref().is_some_and(|c| c.track.id == id) {
            self.enter(purpose);
            return;
        }
        let detail = scenery::detail(&self.quality);
        match setup::load(self.raw.clone(), id, detail) {
            Ok(from) => {
                self.state = State::Loading(Box::new(Loading {
                    from,
                    text: "불러오는 중".into(),
                    progress: 0.04,
                    purpose,
                    install: None,
                }));
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn poll_loading(&mut self) {
        #[cfg(target_family = "wasm")]
        setup::run_pending();
        let State::Loading(l) = &mut self.state else {
            return;
        };
        // Offscreen runs must not depend on how fast the thread is.
        let block = self.auto.as_ref().is_some_and(|a| !a.windowed) && !self.lan.scripted();
        while l.install.is_none() {
            let message = if block {
                l.from.recv().map_err(|_| mpsc::TryRecvError::Disconnected)
            } else {
                l.from.try_recv()
            };
            match message {
                Ok(Progress::Step(text, progress)) => {
                    l.text = text;
                    l.progress = progress;
                }
                Ok(Progress::Done(built)) => {
                    let mut r = self.renderer.borrow_mut();
                    if let Some(old) = self.scenery.take() {
                        old.unload(&mut r);
                    }
                    self.plots.clear(&mut r);
                    let loader = SceneryLoader::new(&built.scene, &self.quality);
                    l.text = loading::stage(0.0).into();
                    l.install = Some((built, loader));
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("circuit loading failed".into());
                    return;
                }
            }
        }
        let Some((built, loader)) = &mut l.install else {
            return;
        };
        let start = Instant::now();
        loop {
            let done = loader.step(
                &mut self.renderer.borrow_mut(),
                &built.scene,
                &built.circuit.track,
            );
            if done {
                break;
            }
            // Keep the loading screen moving.
            if !block && start.elapsed().as_millis() >= 8 {
                let done = loader.progress(&built.scene);
                l.text = loading::stage(done).into();
                l.progress = 0.3 + 0.7 * done;
                return;
            }
        }
        let purpose = l.purpose;
        if let Some((built, loader)) = l.install.take() {
            let mut r = self.renderer.borrow_mut();
            r.look = look(&built.circuit.track);
            r.set_lamps(built.scene.lights.as_ref().map(|l| fr::LampMap {
                size: l.size,
                rect: l.rect,
                heights: l.heights,
                texels: l.texels.clone(),
            }));
            self.scenery = Some(loader.finish());
            self.line_profile = None;
            self.circuit = Some(built.circuit);
            self.showcase = None;
        }
        self.update_board();
        self.enter(purpose);
    }

    fn enter(&mut self, purpose: Purpose) {
        match purpose {
            Purpose::Menu => self.open_menu(),
            Purpose::Race { cheat } => self.start(cheat),
            Purpose::Net => self.lan_enter(),
        }
    }

    fn start(&mut self, cheat: bool) {
        let Some(circuit) = &self.circuit else { return };
        let seed = self.auto.as_ref().map_or_else(
            || {
                web_time::SystemTime::now()
                    .duration_since(web_time::UNIX_EPOCH)
                    .map_or(1, |t| t.subsec_nanos())
            },
            |_| 1,
        );
        let world = setup::world(circuit, &self.ui.settings, cheat, seed);
        self.begin(world);
    }

    /// Put a new world on screen.
    fn begin(&mut self, world: World) {
        self.cars.clear(&mut self.renderer.borrow_mut());
        self.ui.begin_race(&world);
        self.ui.weather_now = world.weather().map(|w| w.kind.key());
        let look = look(&world.track);
        self.renderer.borrow_mut().look = if world.track.roam {
            at_hour(look, &self.ui.settings.hour)
        } else {
            look
        };
        // Clouds brighten the shade between the towers.
        self.renderer.borrow_mut().look.cumulus = world.track.city.is_some()
            || world
                .weather()
                .is_some_and(|w| w.kind != WeatherKind::Clear);
        {
            let mut r = self.renderer.borrow_mut();
            let dirt = world.track.dirt > 0.;
            match &mut self.effects {
                Some(e) if e.dirt == dirt => e.begin(),
                e => *e = Some(Effects::new(&mut r, &world)),
            }
        }
        let mut rigs = [Rig::default(), Rig::default()];
        for (rig, player) in rigs.iter_mut().zip(&world.players) {
            if player.mode == PlayerMode::Foot {
                if let Some(p) = &player.ped {
                    rig.orbit.yaw = p.ped.yaw;
                }
            }
        }
        if let Some(a) = &self.auto {
            rigs[0].mode = a.camera;
        }
        self.sound.begin();
        self.state = State::Race(Box::new(Race {
            world,
            rigs,
            hitting: false,
            spray: 0,
            damage: 0.,
        }));
    }

    /// Tell the updater where the player is, and close for an update.
    fn update_frame(&mut self) {
        let idle = matches!(self.state, State::Menu) && !self.lan.live();
        if idle && self.circuit.is_some() && self.ticks > 30 {
            self.updater.menu_shown();
        }
        let shown = self.ui.menu.update_open();
        self.updater.frame(idle, shown, &mut self.ui.menu.update);
        self.quit |= idle && self.updater.restart_due();
    }

    /// Write the settings and records now.
    pub fn save(&mut self) {
        self.save_at = None;
        if let Some(store) = &mut self.store {
            if let Err(e) = self.ui.settings.save(store) {
                eprintln!("settings not saved: {e}");
            }
        }
        self.save_records();
    }

    /// Read the remembered presentation once, and save what is newly learnt.
    fn sync_presentation(&mut self) {
        let mut info = self.info.borrow_mut();
        let Some(store) = &mut self.store else {
            return;
        };
        if info.halved.is_none() {
            info.halved = Some(store.presentation());
        }
        if std::mem::take(&mut info.halved_unsaved) {
            if let Some(Err(e)) = info.halved.as_ref().map(|h| store.save_presentation(h)) {
                eprintln!("presentation not saved: {e}");
            }
        }
    }

    fn open_menu(&mut self) {
        self.ui.end_race();
        self.cars.clear(&mut self.renderer.borrow_mut());
        self.sound.silence();
        self.lan.tags.clear();
        self.menu_rig.reset();
        self.showcase = None;
        {
            let mut r = self.renderer.borrow_mut();
            r.look.cumulus = false;
            if r.look.night > 0. {
                if let Some(c) = &self.circuit {
                    r.look = look(&c.track);
                }
                r.beams.clear();
            }
        }
        self.state = State::Menu;
    }

    /// The car standing before the start line (`stageCar`).
    fn stage_car(&mut self) {
        let Some(c) = &self.circuit else { return };
        let s = &self.ui.settings;
        let kind = self.menu_vehicle();
        let tyre =
            f1_core::vehicles::TyreId::from_key(&s.tyre).unwrap_or(f1_core::vehicles::TyreId::Soft);
        let mut car = Car::new(setup::spec(s, kind), tyre, kind);
        let i = c.track.n - f1_core::jsmath::round(26. / c.track.ds) as usize;
        car.place(&*c.track, i as f64, 0., 0.);
        car.hold = true;
        let grip = setup::context(s).grip;
        for _ in 0..160 {
            car.step(&*c.track, &grip, STEP);
        }
        self.showcase = Some(Box::new(car));
        self.cars.restage(&mut self.renderer.borrow_mut());
    }

    fn input(&mut self, physical: &[PhysicalInput], events: &[UiInput]) {
        for &p in physical {
            self.ui.devices.physical(p);
        }
        for &e in events {
            // The runtime sends this when the window loses focus.
            if e == UiInput::Cancel && self.auto.is_none() {
                self.focus_lost();
            }
            self.ui.devices.ui(e);
            self.lock_pointer();
        }
    }

    fn act(&mut self, action: &MenuAction) {
        match action {
            MenuAction::Start => self.load(Purpose::Race { cheat: false }),
            MenuAction::StartCheat => self.load(Purpose::Race { cheat: true }),
            MenuAction::Restart => match &mut self.state {
                // Online the race goes on; only my car is new.
                State::Race(race) if race.world.net.is_some() => race.world.respawn(),
                _ => self.load(Purpose::Race { cheat: false }),
            },
            MenuAction::Quit => {
                self.lan_leave_race();
                self.open_menu();
            }
            MenuAction::TrackChanged => self.load(Purpose::Menu),
            // At once, so that no frame goes without the new car. The number,
            // names and colours on it come with the driver's changes.
            MenuAction::CarChanged | MenuAction::DriverChanged => {
                if matches!(self.state, State::Menu) {
                    self.stage_car();
                } else {
                    self.showcase = None;
                }
            }
            MenuAction::GraphicsChanged => {
                let preset = self.preset();
                let s = &self.ui.settings;
                let quality = s
                    .gfx
                    .as_ref()
                    .map(|g| g.quality(&preset))
                    .or_else(|| Quality::by_key(&preset));
                let mut r = self.renderer.borrow_mut();
                r.resolution = s.resolution;
                if let Some(q) = quality {
                    r.set_quality(q);
                    self.quality = q;
                }
            }
            MenuAction::SoundChanged => self.sound.settings(&self.ui.settings),
            MenuAction::RumbleTest => self.rumble.test(),
            MenuAction::PaintTry(paint) => {
                if let State::Race(race) = &mut self.state {
                    let w = &mut race.world;
                    if let Some(i) = w.players[race.spray].car.and_then(|id| w.index_of(id)) {
                        w.repaint(i, *paint);
                    }
                }
            }
            MenuAction::Update(a) => self.updater.act(*a, self.store.as_mut()),
            MenuAction::CallCar(kind) => {
                if let State::Race(race) = &mut self.state {
                    race.world.call_own(race.spray, *kind);
                }
            }
            MenuAction::PaintBuy(before, paint) => {
                let State::Race(race) = &mut self.state else {
                    return;
                };
                let w = &mut race.world;
                if let Some(i) = w.players[race.spray].car.and_then(|id| w.index_of(id)) {
                    w.repaint(i, *before);
                }
                if let Some(kind) = w.spray(race.spray, *paint) {
                    let s = &mut self.ui.settings;
                    let kept = if race.spray == 1 {
                        &mut s.two.paint
                    } else {
                        &mut s.paint
                    };
                    match paint {
                        Some(p) => {
                            kept.insert(kind.key().into(), *p);
                        }
                        None => {
                            kept.remove(kind.key());
                        }
                    }
                }
            }
            MenuAction::Resume
            | MenuAction::TabChanged(_)
            | MenuAction::ToggleGod
            | MenuAction::ToggleGuide => {
                if let State::Race(race) = &mut self.state {
                    if *action == MenuAction::ToggleGod {
                        race.world.set_god(self.ui.settings.god);
                    }
                }
            }
        }
    }

    fn command(&mut self, command: &Command) -> bool {
        let State::Race(race) = &mut self.state else {
            return false;
        };
        let w = &mut race.world;
        match *command {
            Command::Press(n, act) => {
                let car = w.players.get(n).and_then(|p| p.car);
                let drive = w
                    .players
                    .get(n)
                    .is_some_and(|p| p.mode == PlayerMode::Drive);
                match act {
                    Act::cam => race.rigs[n.min(1)].next(w.players.len() > 1),
                    Act::tyre => {
                        let choice = w.cycle_tyre();
                        self.ui.tyre_message(n, choice);
                    }
                    Act::tow => {
                        w.call_tow();
                    }
                    Act::repair => {
                        w.repair_here(n);
                    }
                    Act::again if w.broken() != f1_core::world::Broken::No => {
                        if w.net.is_some() {
                            w.respawn();
                        } else {
                            return true;
                        }
                    }
                    Act::again if w.purse.is_some() => match w.deal(n) {
                        Some(Deal::Call) => {
                            race.spray = n;
                            let cars = w.purse.iter().flat_map(|p| p.garage.iter().map(|g| g.0));
                            self.ui.menu.open_garage(cars.collect());
                        }
                        Some(_) => {
                            race.spray = n;
                            let look = car.and_then(|id| w.index_of(id));
                            if let Some(i) = look {
                                let (kind, paint) = (w.cars[i].kind, w.entries[i].paint);
                                let livery = w.entries[i].livery.clone();
                                let factory = livery.map(|l| {
                                    f1_core::paint::Paint::new([0, 1, 2].map(|k| l[k].as_str()))
                                });
                                let factory = factory.unwrap_or_else(|| self.factory_paint(kind));
                                self.ui.menu.open_spray(kind, factory, paint);
                            }
                        }
                        None => {}
                    },
                    Act::enter if w.players[n].tr.is_none() => {
                        if drive {
                            w.exit(false);
                        } else {
                            w.enter(None);
                        }
                    }
                    Act::skill => w.skill(),
                    Act::up | Act::down => {
                        if let Some(i) = car.and_then(|id| w.index_of(id)) {
                            let c = &mut w.cars[i];
                            if act == Act::up && c.gear > 0 {
                                c.shift(1);
                            } else if act == Act::down && c.gear > 1 {
                                c.shift(-1);
                            }
                        }
                    }
                    Act::reset if w.phase != Phase::Grid => {
                        if let Some(id) = car {
                            w.reset(id);
                            race.rigs[n.min(1)].cut();
                        }
                    }
                    Act::jump => w.players[n].input.jump = true,
                    Act::helmet => {
                        if let Some(p) = &mut w.players[n].ped {
                            p.ped.helmet = !p.ped.helmet;
                        }
                    }
                    Act::god => w.set_god(self.ui.settings.god),
                    _ => {}
                }
            }
            Command::SkipWarmup => w.skip_warmup(),
            Command::Fsd(level) => {
                w.fsd_cmd(level);
            }
            Command::FsdGo(x, z) => {
                w.fsd_go(x, z);
            }
            Command::Cheat => {
                w.cheat();
                self.cars.clear(&mut self.renderer.borrow_mut());
            }
        }
        false
    }

    /// One rendered frame: UI and input, simulation, camera, scene.
    fn frame(&mut self) {
        let start = Instant::now();
        let steps = std::mem::take(&mut self.steps).min(MAX_STEPS);
        // `main.js` advances the world by the real frame time, 0.05 s at most;
        // the world runs its own fixed steps inside. Offscreen runs keep the
        // host's 60 Hz steps; online races follow the shared clock (`lan.rs`).
        let wall = self
            .last_frame
            .replace(start)
            .map_or(DT, |last| (start - last).as_secs_f64().min(0.05));
        let fixed = self.auto.as_ref().is_some_and(|a| !a.windowed);
        let dt = if fixed { f64::from(steps) * DT } else { wall };
        let size = self.info.borrow().size;
        let scale = (size[1] as f32 / 800.).max(1.);
        let css = Vec2::new(size[0] as f32 / scale, size[1] as f32 / scale);
        self.ui.devices.resize(css);
        self.load_records();
        self.sync_presentation();
        self.walk_mouse();
        self.poll_loading();
        self.lan_frame();
        self.update_frame();
        if matches!(self.state, State::Menu) && self.showcase.is_none() {
            self.stage_car();
        }

        // Orbit drag, before the UI consumes the frame's edges.
        let pointer = self.ui.devices.pointer;
        let drag = match self.pointer {
            Some(last) if pointer.down && !self.hand => Some(pointer.pos - last),
            _ => None,
        };
        self.pointer = pointer.down.then_some(pointer.pos);

        let renderer = self.renderer.clone();
        let mut r = renderer.borrow_mut();
        r.canvas.set_scale(scale);
        r.clear_frame();
        let fps = self.info.borrow().fps();
        let gpu_info = format!("창 {}×{} · {:.0} FPS", size[0], size[1], fps);
        let max_texture = r.stats().max_texture;
        let frame = UiFrame {
            dt: dt as f32,
            gpu_info: &gpu_info,
            fps,
            screen: size,
            max_texture,
        };
        let output: Output = match &self.state {
            State::Menu => self.ui.frame(
                &mut r.canvas,
                Screen::Menu {
                    track: self.circuit.as_ref().map(|c| &*c.track),
                },
                frame,
            ),
            State::Loading(l) => self.ui.frame(
                &mut r.canvas,
                Screen::Loading {
                    text: &l.text,
                    progress: l.progress,
                    lite: l.purpose == Purpose::Menu && self.circuit.is_some(),
                },
                frame,
            ),
            State::Race(race) => self.ui.frame(
                &mut r.canvas,
                Screen::Race {
                    world: &race.world,
                    names: &self.lan.tags,
                    feed: &self.lan.feed,
                    yaw: race.rigs.each_ref().map(|r| r.orbit.yaw),
                },
                frame,
            ),
        };
        drop(r);
        self.hand = output.hand;
        if output.settings_changed {
            self.update_board();
            self.lan_profile();
            // A dragged slider changes the settings every frame.
            self.save_at.get_or_insert(self.ticks.wrapping_add(60));
        }
        let mut again = false;
        for c in &output.commands {
            again |= self.command(c);
        }
        for a in &output.actions {
            self.act(a);
        }
        if again {
            self.load(Purpose::Race { cheat: false });
        }

        let simulation = Instant::now();
        self.simulate(&output, dt);
        let simulated = simulation.elapsed();
        let paused = self.ui.paused();
        let driving = match &self.state {
            State::Race(race) if !paused => Some(&race.world),
            _ => None,
        };
        self.rumble.update(&self.ui, driving, dt);

        match &self.state {
            State::Race(_) => self.draw_race(&output, dt, drag),
            _ => self.draw_menu(dt, drag),
        }
        self.lan_tags(css);
        if matches!(self.state, State::Race(_)) && self.timings.build.len() < 100_000 {
            self.timings.sim.push(simulated.as_secs_f32() * 1000.);
            self.timings
                .build
                .push((start.elapsed() - simulated).as_secs_f32() * 1000.);
        }
    }

    fn simulate(&mut self, output: &Output, dt: f64) {
        let paused = self.ui.paused();
        let State::Race(race) = &mut self.state else {
            return;
        };
        let w = &mut race.world;
        self.sound.set_muted(paused);
        // An online race goes on behind the menu.
        let online = w.net.is_some();
        if paused && !online || dt <= 0. && !online {
            return;
        }
        for (n, p) in w.players.iter_mut().enumerate().take(2) {
            let jump = p.input.jump;
            p.input = output.controls[n].input;
            p.input.jump |= jump;
        }
        if online {
            self.lan.step(w);
        } else {
            if let Some(a) = &mut self.auto {
                a.drive(w);
            }
            w.update(dt);
        }
        let events = w.take_events();
        let best_drift = self.ui.settings.drift_best as f64;
        self.ui.world_events(w, &events);
        for e in &events {
            match &e.kind {
                EventKind::Cut => race.rigs.iter_mut().for_each(Rig::cut),
                EventKind::Fly { stage } => match stage {
                    FlyStage::Takeoff => race.rigs[0].shake = race.rigs[0].shake.max(0.3),
                    FlyStage::Touchdown => race.rigs[0].shake = race.rigs[0].shake.max(0.22),
                    FlyStage::Approach => {}
                },
                EventKind::Rope {
                    notice: RopeNotice::Fire,
                    ..
                } => race.rigs[0].shake = race.rigs[0].shake.max(0.08),
                EventKind::Nitro { level } => {
                    race.rigs[0].shake = race.rigs[0].shake.max(0.12 + *level as f64 * 0.06);
                }
                EventKind::Bump { .. } => race.damage = (race.damage + 0.4).min(0.8),
                EventKind::Robbed { .. } => race.rigs[0].shake = 0.5,
                EventKind::Enter { .. } => race.rigs.iter_mut().for_each(Rig::cut),
                EventKind::Exit | EventKind::Bail => {
                    let car = w.last.and_then(|id| w.car(id));
                    if let Some(c) = car {
                        race.rigs[0].orbit.yaw = f1_core::jsmath::atan2(c.r[2], c.r[8]);
                        race.rigs[0].orbit.pitch = 0.16;
                    }
                    race.rigs[0].cut();
                }
                _ => {}
            }
        }
        self.sound.events(w, &events, best_drift, self.ear);
        self.rumble.events(&events);
        race.damage = (race.damage - dt * 0.5).max(0.);
    }

    fn draw_race(&mut self, output: &Output, dt: f64, drag: Option<Vec2>) {
        let paused = self.ui.paused();
        let State::Race(race) = &mut self.state else {
            return;
        };
        let w = &race.world;
        let dt = if paused { 0. } else { dt };
        let count = w.players.len().min(2);
        let seed = &mut self.random;
        let mut random = || {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            (*seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        let mut views = Vec::with_capacity(count);
        let mut eyes = Vec::with_capacity(count);
        let mut inside = false;
        for n in 0..count {
            let rig = &mut race.rigs[n];
            // The pointer turns the first player's camera only.
            let drag = drag.filter(|_| n == 0);
            if let Some(d) = drag.filter(|d| d.length_squared() > 0.) {
                rig.orbit.drag(f64::from(d.x), f64::from(d.y));
            }
            let [lx, ly] = output.controls[n].look;
            let driving = w.players[n].mode == PlayerMode::Drive;
            rig.orbit.stick(lx, ly, dt, driving);
            let car = w.players[n].car.and_then(|id| w.car(id));
            let mut warp = 0.;
            if let Some(c) = car {
                let t = ((c.speed - 60.) / 200.).clamp(0., 1.);
                warp = t * t * (3. - 2. * t) * 0.12 + 0.16 * (c.nitro / 0.35).min(1.);
                if n == 0 {
                    if c.hit > 6. && !race.hitting {
                        race.damage = (c.hit * 0.02).min(0.5);
                        rig.shake = (c.hit * 0.06).min(1.);
                    }
                    race.hitting = c.hit > 6.;
                }
            }
            let eye = car.map_or([0., 0.9, 0.], |c| self.cars.eye(c.id));
            let mut view = rig.update(
                w,
                crate::camera::Input {
                    dt,
                    player: n,
                    look_back: output.controls[n].look_back,
                    dragging: drag.is_some(),
                    eye,
                    random: &mut random,
                },
            );
            if n == 0 {
                view.damage = race.damage as f32;
            }
            view.warp = warp as f32;
            // only the view of the player being towed fades
            let second = w.players.get(1).and_then(|p| p.car);
            let second = second.and_then(|id| w.index_of(id));
            let tow = w.tow.as_ref();
            let tow = tow.filter(|t| (Some(t.c) == second) == (n == 1));
            view.fade = 1. - tow.map_or(0., |t| t.fade) as f32;
            eyes.push(Eye {
                camera: view.camera,
                inside: rig.inside(w, n),
            });
            inside |= n == 0 && (eyes[0].inside || rig.mode == 2);
            views.push(view);
        }
        self.ear = eyes[0].camera.position;
        let crowd = stands(w, self.ear) * f64::from(self.quality.crowd);
        self.sound.update(w, &views[0].camera, inside, crowd);
        let positions: Vec<DVec3> = eyes.iter().map(|e| e.camera.position).collect();
        let mut r = self.renderer.borrow_mut();
        r.scene = true;
        r.split = match count {
            2 if self.ui.settings.two.split == "tb" => Split::TopBottom,
            2 => Split::LeftRight,
            _ => Split::None,
        };
        r.views = views;
        let cameras: Vec<_> = r.views.iter().map(|v| v.camera).collect();
        if let Some(view) = &mut self.scenery {
            let mut lines = [None; 2];
            if self.ui.settings.assist.line {
                for (line, player) in lines.iter_mut().zip(&w.players) {
                    let car = player.car.and_then(|id| w.car(id));
                    *line =
                        car.map(|c| [c.v_f.max(0.) as f32, (c.loc.i as f64 * w.track.ds) as f32]);
                }
            }
            if let Some(p) = w.players.first() {
                let same = self
                    .line_profile
                    .as_ref()
                    .is_some_and(|old| Arc::ptr_eq(old, &p.prof));
                if !same {
                    view.set_line_speeds(&mut r, &p.prof);
                    self.line_profile = Some(p.prof.clone());
                }
            }
            // The big map's destination, until the car arrives.
            let beacon = car_of(w, 0)
                .and_then(|c| w.entry(c.id))
                .and_then(|e| e.ap.as_ref())
                .filter(|a| !a.arr)
                .and_then(|a| a.dest)
                .map(|d| DVec3::new(d.x, d.y, d.z));
            let frame = SceneryFrame {
                dt: dt as f32,
                cameras: &cameras,
                lines,
                lights: w.lights,
                beacon,
                loose: &w.loose,
                aim: None,
            };
            view.update(&mut r, &w.track, &frame);
            if let Some(city) = w.track.city.as_ref().filter(|_| w.track.roam) {
                let block = self.auto.as_ref().is_some_and(|a| !a.windowed);
                self.plots
                    .update(&mut r, city, &self.quality, &frame, block);
                view.shown = self.plots.shown();
            }
        }
        let colors = self.ui.settings.col.clone();
        let draw = Draw {
            eyes: &eyes,
            colors: &colors,
            dt,
            alpha: 1.,
        };
        self.cars.draw(&mut r, w, &draw);
        if let Some(effects) = &mut self.effects {
            effects.step(w, &positions, dt as f32, self.quality.particles);
            effects.draw(&mut r);
        }
    }
}

impl Game for App {
    fn tick(&mut self, _: &mut EngineWorld, t: Tick<'_>, audio: &mut AudioControl) -> Flow {
        self.input(t.physical, t.ui);
        self.run_script();
        let ctrl = self.ui.devices.key("ControlLeft") || self.ui.devices.key("ControlRight");
        self.quit |= ctrl && self.ui.devices.key("KeyQ");
        self.sound.pump(audio);
        self.steps += 1;
        self.ticks = self.ticks.wrapping_add(1);
        self.lan.tick();
        self.lan_pace();
        if self.save_at.is_some_and(|at| self.ticks >= at) {
            self.save();
        }
        if self.error.is_some() {
            Flow::Error
        } else if self.quit {
            Flow::Stop
        } else {
            Flow::Present
        }
    }

    /// In a LAN room or race the others go on whatever this window does.
    fn keeps_running(&self) -> bool {
        self.lan.live()
    }

    fn pointer_captured(&self) -> bool {
        self.capture
    }

    fn physical_input(&self) -> bool {
        true
    }

    #[cfg(not(target_family = "wasm"))]
    fn gpu_renderer(&mut self) -> Option<SharedGpuRenderer> {
        Some(self.hook.clone())
    }

    fn prepare_render(&mut self, _: &EngineWorld, _: f32) {
        self.frame();
    }

    fn cursor(&self) -> Cursor {
        if self.hand {
            Cursor::Hand
        } else {
            Cursor::Arrow
        }
    }
}

/// Nearness of a grandstand, 0 to 1.
fn stands(w: &World, at: DVec3) -> f64 {
    w.terrain.stands.iter().fold(0., |best, s| {
        let i = w.track.idx((s.i0 + (s.m >> 1)) as i64);
        let dx = f64::from(w.track.px[i]) - at.x;
        let dz = f64::from(w.track.pz[i]) - at.z;
        f64::max(best, 1. - dx.hypot(dz) / 130.)
    })
}

#[cfg(target_family = "wasm")]
impl App {
    /// What the page draws each frame with.
    pub(crate) fn hook(&self) -> SharedGpuRenderer {
        self.hook.clone()
    }
}

/// The game on the engine's runtime.
pub fn create(app: App) -> (Runtime<App>, engine::audio::AudioRenderer) {
    let (mut runtime, audio) = Runtime::new(
        app,
        EngineWorld::default(),
        Mixer::new(Profile::Basic),
        None,
    );
    runtime.set_rendering(true);
    runtime.enable_ui(1);
    (runtime, audio)
}

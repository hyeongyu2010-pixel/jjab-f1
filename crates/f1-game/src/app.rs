//! The game: the states of `main.js` (menu, loading, countdown and race,
//! pause, results, restart) on the engine's 60 Hz loop.
//!
//! The simulation advances in the rendering hook, after the input of the frame
//! has been read, as the original's `frame()` does. `tick` only counts the
//! 1/60 s steps that are due.

use crate::auto::Auto;
use crate::camera::{MenuRig, Orbit, Rig};
use crate::cars::{Cars, Eye};
use crate::gpu::{FrameInfo, Hook};
use crate::setup::{self, Built, Circuit, Progress};
use crate::sound::Sound;
use crate::stage::{self, Stage};
use engine::{
    actions::PhysicalInput,
    audio::{AudioControl, Mixer, Profile},
    gpu::SharedGpuRenderer,
    host::{Cursor, Flow, UiInput},
    runtime::{Game, Runtime, Tick},
    world::World as EngineWorld,
};
use f1_core::physics::{Car, STEP};
use f1_core::track_data::{all_raw, RawTrack};
use f1_core::world::{EventKind, FlyStage, Phase, PlayerMode, World};
use f1_render::glam::DVec3;
use f1_render::{Quality, Renderer, Split, Vec2};
use f1_ui::bindings::Act;
use f1_ui::menu::MenuAction;
use f1_ui::settings::Settings;
use f1_ui::{Command, FrameInfo as UiFrame, Output, Screen, Ui};
use std::{cell::RefCell, rc::Rc, sync::mpsc, sync::Arc, time::Instant};

/// The original never simulates more than 50 ms in one frame.
const MAX_STEPS: u32 = 3;
const DT: f64 = 1. / 60.;

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Menu,
    Race { cheat: bool },
}

struct Loading {
    from: mpsc::Receiver<Progress>,
    text: &'static str,
    progress: f32,
    purpose: Purpose,
}

struct Race {
    world: World,
    rig: Rig,
    /// `hit > 6` last frame.
    hitting: bool,
    damage: f64,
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
    stage: Option<Stage>,
    cars: Cars,
    /// The car standing on the menu's circuit.
    showcase: Option<Box<Car>>,
    menu_rig: MenuRig,
    menu_orbit: Orbit,
    sound: Sound,
    auto: Option<Auto>,
    pub timings: Timings,
    /// Simulation steps due since the last frame.
    steps: u32,
    pointer: Option<Vec2>,
    hand: bool,
    quit: bool,
    /// Camera position of the last race frame.
    ear: DVec3,
    /// `q.crowd`: how loud a full grandstand is.
    quality_crowd: f64,
    random: u64,
    pub ticks: u32,
    pub error: Option<String>,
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
        r.auto_resolution = match &settings.gfx {
            Some(g) => g.auto,
            None => quality.name != Quality::ULTRA.name && quality.name != Quality::EXTREME.name,
        } && auto.as_ref().is_none_or(|a| a.windowed);
        let raw = Arc::new(all_raw());
        let sound = Sound::new(&settings);
        let ui = Ui::new(&mut r.canvas, settings, &raw)?;
        let cars = Cars::new(&mut r);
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
            stage: None,
            cars,
            showcase: None,
            menu_rig: MenuRig::default(),
            menu_orbit: Orbit::default(),
            sound,
            auto,
            timings: Timings::default(),
            steps: 0,
            pointer: None,
            hand: false,
            quit: false,
            ear: DVec3::ZERO,
            quality_crowd: f64::from(quality.crowd),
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
        let id = self.ui.settings.track.clone();
        if self.circuit.as_ref().is_some_and(|c| c.track.id == id) {
            self.enter(purpose);
            return;
        }
        let detail = setup::detail(&self.preset());
        match setup::load(self.raw.clone(), id, detail) {
            Ok(from) => {
                self.state = State::Loading(Box::new(Loading {
                    from,
                    text: "불러오는 중",
                    progress: 0.04,
                    purpose,
                }));
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn poll_loading(&mut self) {
        let State::Loading(l) = &mut self.state else {
            return;
        };
        // Offscreen runs must not depend on how fast the thread is.
        let block = self.auto.as_ref().is_some_and(|a| !a.windowed);
        loop {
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
                    let purpose = l.purpose;
                    self.install(*built);
                    self.enter(purpose);
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("circuit loading failed".into());
                    return;
                }
            }
        }
    }

    fn install(&mut self, built: Built) {
        let mut r = self.renderer.borrow_mut();
        if let Some(old) = self.stage.take() {
            old.remove(&mut r);
        }
        r.look = stage::look(&built.circuit.track);
        self.stage = Some(Stage::new(&mut r, built.scene, built.detail));
        self.circuit = Some(built.circuit);
        self.showcase = None;
    }

    fn enter(&mut self, purpose: Purpose) {
        match purpose {
            Purpose::Menu => self.open_menu(),
            Purpose::Race { cheat } => self.start(cheat),
        }
    }

    fn start(&mut self, cheat: bool) {
        let Some(circuit) = &self.circuit else { return };
        let seed = self.auto.as_ref().map_or_else(
            || {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |t| t.subsec_nanos())
            },
            |_| 1,
        );
        let world = setup::world(circuit, &self.ui.settings, cheat, seed);
        self.cars.clear(&mut self.renderer.borrow_mut());
        self.ui.begin_race(&world);
        let mut rig = Rig::default();
        if world.players[0].mode == PlayerMode::Foot {
            if let Some(p) = &world.players[0].ped {
                rig.orbit.yaw = p.ped.yaw;
            }
        }
        if let Some(a) = &self.auto {
            rig.mode = a.camera;
        }
        self.sound.begin();
        self.state = State::Race(Box::new(Race {
            world,
            rig,
            hitting: false,
            damage: 0.,
        }));
    }

    fn open_menu(&mut self) {
        self.ui.end_race();
        self.cars.clear(&mut self.renderer.borrow_mut());
        self.sound.silence();
        if let Some(s) = &mut self.stage {
            s.set_lights(&mut self.renderer.borrow_mut(), 0);
        }
        self.menu_rig.reset();
        self.showcase = None;
        self.state = State::Menu;
    }

    /// The car standing before the start line (`stageCar`).
    fn stage_car(&mut self) {
        let Some(c) = &self.circuit else { return };
        let s = &self.ui.settings;
        let kind = setup::vehicle(&s.car);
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
    }

    fn input(&mut self, physical: &[PhysicalInput], events: &[UiInput]) {
        for &p in physical {
            self.ui.devices.physical(p);
        }
        for &e in events {
            // The runtime sends this when the window loses focus.
            if e == UiInput::Cancel {
                let auto = self.auto.is_some();
                if matches!(self.state, State::Race(_)) && !auto {
                    self.ui.pause(false, false);
                }
            }
            self.ui.devices.ui(e);
        }
    }

    fn act(&mut self, action: &MenuAction) {
        match action {
            MenuAction::Start => self.load(Purpose::Race { cheat: false }),
            MenuAction::StartCheat => self.load(Purpose::Race { cheat: true }),
            MenuAction::Restart => self.load(Purpose::Race { cheat: false }),
            MenuAction::Quit => self.open_menu(),
            MenuAction::TrackChanged => self.load(Purpose::Menu),
            MenuAction::CarChanged => self.showcase = None,
            MenuAction::GraphicsChanged => {
                let preset = self.preset();
                let s = &self.ui.settings;
                let quality = s
                    .gfx
                    .as_ref()
                    .map(|g| g.quality(&preset))
                    .or_else(|| Quality::by_key(&preset));
                if let Some(q) = quality {
                    let mut r = self.renderer.borrow_mut();
                    r.set_quality(q);
                    self.quality_crowd = f64::from(q.crowd);
                    r.auto_resolution = s.gfx.as_ref().is_none_or(|g| g.auto);
                }
            }
            MenuAction::SoundChanged => self.sound.settings(&self.ui.settings),
            MenuAction::Resume
            | MenuAction::DriverChanged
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
                    Act::cam => race.rig.next(w.players.len() > 1),
                    Act::tyre => {
                        let choice = w.cycle_tyre();
                        self.ui.tyre_message(n, choice);
                    }
                    Act::tow => {
                        w.call_tow();
                    }
                    // N during the warm-up lap goes straight to the grid.
                    Act::again if w.phase == Phase::Warmup => w.skip_warmup(),
                    Act::again if w.broken() != f1_core::world::Broken::No => return true,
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
                            race.rig.cut();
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
        let dt = f64::from(steps) * DT;
        let size = self.info.borrow().size;
        let scale = (size[1] as f32 / 800.).max(1.);
        let css = Vec2::new(size[0] as f32 / scale, size[1] as f32 / scale);
        self.ui.devices.resize(css);
        self.poll_loading();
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
        let gpu_info = format!("{}×{} · {:.0} FPS", size[0], size[1], fps);
        let frame = UiFrame {
            dt: dt as f32,
            gpu_info: &gpu_info,
            fps,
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
                    text: l.text,
                    progress: l.progress,
                    lite: l.purpose == Purpose::Menu && self.circuit.is_some(),
                },
                frame,
            ),
            State::Race(race) => self.ui.frame(
                &mut r.canvas,
                Screen::Race {
                    world: &race.world,
                    names: &[],
                    feed: &[],
                    yaw: [race.rig.orbit.yaw; 2],
                },
                frame,
            ),
        };
        drop(r);
        self.hand = output.hand;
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
        self.simulate(&output, steps, dt);
        let simulated = simulation.elapsed();

        match &self.state {
            State::Race(_) => self.draw_race(&output, dt, drag),
            _ => self.draw_menu(dt, drag),
        }
        if matches!(self.state, State::Race(_)) && self.timings.build.len() < 100_000 {
            self.timings.sim.push(simulated.as_secs_f32() * 1000.);
            self.timings
                .build
                .push((start.elapsed() - simulated).as_secs_f32() * 1000.);
        }
    }

    fn simulate(&mut self, output: &Output, steps: u32, dt: f64) {
        let paused = self.ui.paused();
        let State::Race(race) = &mut self.state else {
            return;
        };
        let w = &mut race.world;
        self.sound.set_muted(paused);
        if paused || steps == 0 {
            return;
        }
        for (n, p) in w.players.iter_mut().enumerate().take(2) {
            let jump = p.input.jump;
            p.input = output.controls[n].input;
            p.input.jump |= jump;
        }
        if let Some(a) = &mut self.auto {
            a.drive(w);
        }
        for _ in 0..steps {
            w.update(DT);
        }
        let events = w.take_events();
        let best_drift = self.ui.settings.drift_best as f64;
        self.ui.world_events(w, &events);
        for e in &events {
            match &e.kind {
                EventKind::Cut => race.rig.cut(),
                EventKind::Fly { stage } => match stage {
                    FlyStage::Takeoff => race.rig.shake = race.rig.shake.max(0.3),
                    FlyStage::Touchdown => race.rig.shake = race.rig.shake.max(0.22),
                    FlyStage::Approach => {}
                },
                EventKind::Nitro { level } => {
                    race.rig.shake = race.rig.shake.max(0.12 + *level as f64 * 0.06);
                }
                EventKind::Bump { .. } => race.damage = (race.damage + 0.4).min(0.8),
                EventKind::Robbed { .. } => race.rig.shake = 0.5,
                EventKind::Enter { .. } => race.rig.cut(),
                EventKind::Exit | EventKind::Bail => {
                    let car = w.last.and_then(|id| w.car(id));
                    if let Some(c) = car {
                        race.rig.orbit.yaw = f1_core::jsmath::atan2(c.r[2], c.r[8]);
                        race.rig.orbit.pitch = 0.16;
                    }
                    race.rig.cut();
                }
                _ => {}
            }
        }
        self.sound.events(w, &events, best_drift, self.ear);
        race.damage = (race.damage - dt * 0.5).max(0.);
    }

    fn draw_race(&mut self, output: &Output, dt: f64, drag: Option<Vec2>) {
        let paused = self.ui.paused();
        let State::Race(race) = &mut self.state else {
            return;
        };
        let w = &race.world;
        let rig = &mut race.rig;
        let dt = if paused { 0. } else { dt };
        let driving = w.players[0].mode == PlayerMode::Drive;
        if let Some(d) = drag.filter(|d| d.length_squared() > 0.) {
            rig.orbit.drag(f64::from(d.x), f64::from(d.y));
        }
        let [lx, ly] = output.controls[0].look;
        rig.orbit.stick(lx, ly, dt, driving);
        let car = w.players[0].car.and_then(|id| w.car(id));
        let mut warp = 0.;
        if let Some(c) = car {
            let t = ((c.speed - 60.) / 200.).clamp(0., 1.);
            warp = t * t * (3. - 2. * t) * 0.12 + 0.16 * (c.nitro / 0.35).min(1.);
            if c.hit > 6. && !race.hitting {
                race.damage = (c.hit * 0.02).min(0.5);
                rig.shake = (c.hit * 0.06).min(1.);
            }
            race.hitting = c.hit > 6.;
        }
        let eye = car.map_or([0., 0.9, 0.], |c| self.cars.eye(c.id));
        let seed = &mut self.random;
        let mut random = || {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            (*seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        let mut view = rig.update(
            w,
            crate::camera::Input {
                dt,
                player: 0,
                look_back: output.controls[0].look_back,
                dragging: drag.is_some(),
                eye,
                random: &mut random,
            },
        );
        view.damage = race.damage as f32;
        view.warp = warp as f32;
        view.fade = 1. - w.tow.as_ref().map_or(0., |t| t.fade) as f32;
        let eyes = [Eye {
            position: view.camera.position,
            inside: rig.inside(w, 0),
        }];
        self.ear = view.camera.position;
        let crowd = stands(w, view.camera.position) * self.quality_crowd;
        self.sound
            .update(w, &view.camera, eyes[0].inside || rig.mode == 2, crowd);
        let mut r = self.renderer.borrow_mut();
        r.scene = true;
        r.split = Split::None;
        r.views.clear();
        r.views.push(view);
        if let Some(stage) = &mut self.stage {
            stage.lights(&mut r, w);
            stage.draw(&mut r, &w.track, &[eyes[0].position], dt);
        }
        let colors = self.ui.settings.col.clone();
        self.cars.draw(&mut r, w, &eyes, &colors, dt);
    }

    fn draw_menu(&mut self, dt: f64, drag: Option<Vec2>) {
        let width = self.ui.devices.size.x;
        let mut r = self.renderer.borrow_mut();
        r.split = Split::None;
        let (Some(stage), Some(circuit)) = (&mut self.stage, &self.circuit) else {
            r.scene = false;
            return;
        };
        let Some(car) = &self.showcase else { return };
        if let Some(d) = drag {
            self.menu_orbit.drag(f64::from(d.x), f64::from(d.y));
        }
        let view = self
            .menu_rig
            .update(car, &self.menu_orbit, f64::from(width), dt);
        let camera: DVec3 = view.camera.position;
        r.scene = true;
        r.views.clear();
        r.views.push(view);
        stage.draw(&mut r, &circuit.track, &[camera], dt);
        let colors = self.ui.settings.col.clone();
        self.cars.showcase(&mut r, car, &colors, camera, dt);
    }
}

impl Game for App {
    fn tick(&mut self, _: &mut EngineWorld, t: Tick<'_>, audio: &mut AudioControl) -> Flow {
        self.input(t.physical, t.ui);
        let ctrl = self.ui.devices.key("ControlLeft") || self.ui.devices.key("ControlRight");
        self.quit |= ctrl && self.ui.devices.key("KeyQ");
        self.sound.pump(audio);
        self.steps += 1;
        self.ticks = self.ticks.wrapping_add(1);
        if self.error.is_some() {
            Flow::Error
        } else if self.quit {
            Flow::Stop
        } else {
            Flow::Present
        }
    }

    fn physical_input(&self) -> bool {
        true
    }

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

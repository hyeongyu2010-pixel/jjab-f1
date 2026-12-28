//! LAN play: `f1_net::Net` behind the menus, the race it starts, name tags,
//! chat and the scripted `--auto --lan` runs.

use super::{App, Loading, Purpose, State};
use crate::setup;
use f1_core::physics::DriverKind;
use f1_core::snapshot::NetProfile;
use f1_core::vehicles::VehicleId;
use f1_core::world::{Phase, Rng, World};
use f1_net::{Config, Net, NetEvent, RaceStart, ResultRow, HOST};
use f1_render::glam::DVec3;
use f1_render::Vec2;
use f1_ui::hud::NameTag;
use f1_ui::lan::{LanBackend, Lobby, Room};
use f1_ui::settings::{NetCfg, Settings};
use f1_ui::Ui;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Time between my snapshots (ms).
const SEND_MS: f64 = 40.0;
/// How long a chat line stays, and how many at once (`feed`).
const FEED: Duration = Duration::from_secs(9);
const FEED_LINES: usize = 6;

/// `--auto ... --lan host|join`: a player that needs no person.
#[derive(Clone, Debug, Default)]
pub struct Script {
    /// The host's address to join; `None` hosts.
    pub join: Option<String>,
    pub port: u16,
    /// The host starts once this many are in the room.
    pub players: usize,
    pub laps: u32,
    pub warmup: bool,
    /// Where to write what this instance saw.
    pub log: Option<String>,
}

impl Script {
    /// Take the `--lan...` arguments out of `args`.
    pub fn parse(args: &[String]) -> Result<(Vec<String>, Option<Script>), String> {
        let mut rest = Vec::new();
        let mut script = Script {
            port: 42470,
            players: 2,
            laps: 1,
            ..Script::default()
        };
        let mut on = false;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if !a.starts_with("--lan") {
                rest.push(a.clone());
                continue;
            }
            if a == "--lan-warmup" {
                script.warmup = true;
                continue;
            }
            let v = it.next().ok_or(format!("{a} needs a value"))?;
            let number = || v.parse::<u32>().map_err(|_| format!("bad number {v}"));
            match a.as_str() {
                "--lan" => {
                    on = true;
                    script.join = match v.as_str() {
                        "host" => None,
                        _ => Some(
                            v.strip_prefix("join=")
                                .ok_or("--lan is host or join=ADDRESS")?
                                .to_string(),
                        ),
                    };
                }
                "--lan-port" => script.port = number()? as u16,
                "--lan-players" => script.players = number()? as usize,
                "--lan-laps" => script.laps = number()?,
                "--lan-log" => script.log = Some(v.clone()),
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok((rest, on.then_some(script)))
    }
}

/// The menus' side of the shared [`Net`].
struct Backend(Rc<RefCell<Net>>);

impl LanBackend for Backend {
    fn rooms(&mut self) -> Vec<Room> {
        self.0.borrow_mut().rooms()
    }
    fn lobby(&self) -> Option<Lobby> {
        self.0.borrow().lobby()
    }
    fn host(&mut self, nick: &str, room: &str) {
        self.0.borrow_mut().host(nick, room);
    }
    fn join(&mut self, nick: &str, id: &str) {
        self.0.borrow_mut().join(nick, id);
    }
    fn connect(&mut self, nick: &str, address: &str) {
        self.0.borrow_mut().connect(nick, address);
    }
    fn leave(&mut self) {
        self.0.borrow_mut().leave();
    }
    fn set_config(&mut self, track: &str, cfg: &NetCfg) {
        self.0.borrow_mut().set_config(track, cfg);
    }
    fn set_car(&mut self, car: &str) {
        self.0.borrow_mut().set_car(car);
    }
    fn set_ready(&mut self, ready: bool) {
        self.0.borrow_mut().set_ready(ready);
    }
    fn start(&mut self) {
        self.0.borrow_mut().start();
    }
    fn say(&mut self, text: &str) {
        self.0.borrow_mut().say(text);
    }
    fn notice(&mut self) -> Option<String> {
        self.0.borrow_mut().notice()
    }
}

struct Line {
    at: Instant,
    name: String,
    text: String,
    mine: bool,
}

pub(super) struct Link {
    net: Rc<RefCell<Net>>,
    clock: Instant,
    events: Vec<NetEvent>,
    /// A race waiting for its circuit.
    pending: Option<Box<RaceStart>>,
    sent: f64,
    /// Real time the world has been advanced to (s).
    simulated: f64,
    reported: bool,
    lines: Vec<Line>,
    /// Who was in the room last frame.
    names: Vec<String>,
    pub tags: Vec<NameTag>,
    pub feed: Vec<(String, String, bool)>,
    script: Option<Script>,
    /// Time the script has spent in the warm-up lap (s).
    warmed: f64,
    /// When the script last tried to join.
    tried: Option<Instant>,
    log: String,
    results: String,
}

/// What others see of this player.
fn profile(s: &Settings) -> NetProfile {
    let o = setup::options(s, false);
    let mut pilot = o.me;
    if !s.lan.nick.trim().is_empty() {
        pilot.name = s.lan.nick.clone();
    }
    NetProfile {
        pilot,
        car: o.car,
        spec: o.spec,
        tyre: o.tyre,
        cheat: false,
        col: Some(s.col.clone()),
    }
}

impl Link {
    pub fn new(ui: &mut Ui, script: Option<Script>) -> Self {
        let mut config = Config::default();
        if let Some(s) = &script {
            // Scripted runs stay on this machine.
            config.bind = SocketAddrV4::new(Ipv4Addr::LOCALHOST, s.port);
            config.discovery = engine::net::Discovery::local();
            config.discovery.port = s.port.wrapping_add(1);
        }
        let net = Rc::new(RefCell::new(Net::new(config, profile(&ui.settings))));
        ui.lan = Box::new(Backend(net.clone()));
        Self {
            net,
            clock: Instant::now(),
            events: Vec::new(),
            pending: None,
            sent: 0.,
            simulated: 0.,
            reported: false,
            lines: Vec::new(),
            names: Vec::new(),
            tags: Vec::new(),
            feed: Vec::new(),
            script,
            warmed: 0.,
            tried: None,
            log: String::new(),
            results: String::new(),
        }
    }

    /// Receive and send; on every tick, so that menus and loading answer too.
    pub fn tick(&mut self) {
        let now = self.clock.elapsed().as_millis() as u64;
        self.events.extend(self.net.borrow_mut().poll(now));
    }

    pub fn scripted(&self) -> bool {
        self.script.is_some()
    }

    pub fn host(&self) -> bool {
        self.net.borrow().me() == Some(HOST)
    }

    fn line(&mut self, name: &str, text: &str, mine: bool) {
        self.lines.push(Line {
            at: Instant::now(),
            name: name.into(),
            text: text.into(),
            mine,
        });
    }

    /// Advance an online world to the present and send my snapshot.
    ///
    /// The time is the real time since the last call, not the frame's capped
    /// `dt`: everyone's car has to run at the speed of the shared clock, so a
    /// stall is caught up with.
    pub fn step(&mut self, world: &mut World) {
        let now = self.clock.elapsed().as_secs_f64();
        let dt = now - self.simulated;
        self.simulated = now;
        if self.script.is_some() {
            // Stay a moment in the warm-up lap, then skip it.
            if world.phase == Phase::Warmup {
                self.warmed += dt;
                if self.warmed > 6. {
                    world.skip_warmup();
                }
            }
            if world.phase == Phase::Race && !world.players[0].fsd_started(world) {
                world.fsd_cmd(1);
            }
        }
        let mut net = self.net.borrow_mut();
        net.advance(world, dt);
        if net.me() == Some(HOST) {
            if world.net_warmup_done() || world.phase == Phase::Grid {
                net.warmup_done();
            }
            if !self.reported && everyone_home(world) {
                self.reported = true;
                net.report_results(results(world));
            }
        }
        let now = net.shared_now();
        if now - self.sent >= SEND_MS || now < self.sent {
            self.sent = now;
            net.send_snapshot(&world.snap());
        }
        if self.script.as_ref().is_some_and(|s| s.log.is_some()) {
            record(&mut self.log, now, world);
        }
    }

    /// Write the scripted run's log and leave the room.
    fn close(&mut self) {
        if let Some(path) = self.script.as_ref().and_then(|s| s.log.as_ref()) {
            let text = format!("{}{}", self.log, self.results);
            if let Err(e) = std::fs::write(path, text) {
                eprintln!("{path}: {e}");
            }
        }
        self.net.borrow_mut().leave();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.close();
    }
}

trait Driving {
    fn fsd_started(&self, world: &World) -> bool;
}

impl Driving for f1_core::world::Player {
    /// The autopilot is on, or there is no car to give it.
    fn fsd_started(&self, world: &World) -> bool {
        self.car
            .and_then(|id| world.car(id))
            .is_none_or(|c| c.fsd != 0)
    }
}

/// Every car driven by a person has finished.
fn everyone_home(w: &World) -> bool {
    let mut any = false;
    for (c, e) in w.cars.iter().zip(&w.entries) {
        if c.driver == DriverKind::Human && e.racer {
            if e.fin_t.is_none_or(|t| t <= 0.) {
                return false;
            }
            any = true;
        }
    }
    any
}

fn results(w: &World) -> Vec<ResultRow> {
    let mut rows: Vec<ResultRow> = w
        .entries
        .iter()
        .filter(|e| e.racer)
        .filter_map(|e| {
            let time = e.fin_t.filter(|&t| t > 0.)?;
            let pilot = e.pilot_now.as_ref().or(e.home.as_ref());
            Some(ResultRow {
                name: pilot.map_or_else(|| "AI".into(), |p| p.name.clone()),
                time,
            })
        })
        .collect();
    rows.sort_by(|a, b| a.time.total_cmp(&b.time));
    rows
}

/// One line per person's car: `p time number mine x z`.
fn record(log: &mut String, now: f64, w: &World) {
    let Some(net) = &w.net else { return };
    if w.phase != Phase::Race || log.len() > 8 << 20 {
        return;
    }
    // The finishing order this world has, whenever it changes.
    let mut order: Vec<(u32, u8)> = w
        .cars
        .iter()
        .zip(&w.entries)
        .filter(|(_, e)| e.racer && e.finished > 0)
        .filter_map(|(c, e)| Some((e.finished, net.cars.get(&c.id)?.nid)))
        .collect();
    order.sort_unstable();
    let order: Vec<String> = order.iter().map(|o| format!("{}:{}", o.0, o.1)).collect();
    let order = format!("o {}\n", order.join(" "));
    if order.len() > 3 && !log.contains(&order) {
        log.push_str(&order);
    }
    for c in &w.cars {
        if let Some(n) = net.cars.get(&c.id).filter(|n| n.human) {
            let mine = u8::from(w.players[0].car == Some(c.id));
            let _ = writeln!(
                log,
                "p {now:.0} {} {mine} {:.2} {:.2}",
                n.nid, c.p[0], c.p[2]
            );
        }
    }
}

/// Where a world point is on a `size` view, if in front of the camera.
fn project(camera: &f1_render::Camera, size: Vec2, at: DVec3) -> Option<Vec2> {
    let clip = camera.projection(size.x / size.y)
        * camera.view()
        * (at - camera.position).as_vec3().extend(1.);
    if clip.w <= 0. {
        return None;
    }
    let (x, y) = (clip.x / clip.w, clip.y / clip.w);
    (x.abs() <= 1.1 && y.abs() <= 1.1)
        .then(|| Vec2::new((x + 1.) / 2. * size.x, (1. - y) / 2. * size.y))
}

/// Names over the other people's cars and figures.
fn tags(w: &World, camera: &f1_render::Camera, size: Vec2) -> Vec<NameTag> {
    let Some(net) = &w.net else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut put = |name: &str, at: DVec3, color: &str, lost: bool| {
        let d = at.distance(camera.position);
        if d > 600. {
            return;
        }
        let Some(pos) = project(camera, size, at) else {
            return;
        };
        let extra = if lost {
            "끊김".into()
        } else if d > 25. {
            format!("{}m", ((d / 5.).round() * 5.) as i64)
        } else {
            String::new()
        };
        out.push(NameTag {
            pos,
            color: color.into(),
            name: name.into(),
            extra,
        });
    };
    for (c, e) in w.cars.iter().zip(&w.entries) {
        let known = net.cars.get(&c.id).is_some_and(|n| n.sn);
        if !(c.far && c.driver == DriverKind::Human && known) {
            continue;
        }
        let height = match c.kind {
            VehicleId::F1 => 1.15,
            VehicleId::Suv => 2.,
            _ => 1.45,
        };
        let name = e.pilot_now.as_ref().or(e.home.as_ref());
        let color = e.livery.as_ref().map_or("#cf2318", |l| l[0].as_str());
        put(
            name.map_or("", |p| p.name.as_str()),
            DVec3::from_array(c.p) + DVec3::new(0., height, 0.),
            color,
            c.ghost,
        );
    }
    for p in net.peds.iter().filter(|p| p.on) {
        let color = net
            .profiles
            .get(&p.peer)
            .and_then(|x| x.col.as_ref())
            .map_or("#d8291c", |c| c[0].as_str());
        put(
            &p.id.name,
            DVec3::from_array(p.ped.p) + DVec3::new(0., 2.05, 0.),
            color,
            false,
        );
    }
    out
}

fn clock(seconds: f64) -> String {
    format!("{}:{:06.3}", (seconds / 60.) as u32, seconds % 60.)
}

impl App {
    /// Once a frame: what the network said, and the scripted player.
    pub(super) fn lan_frame(&mut self) {
        for event in std::mem::take(&mut self.lan.events) {
            match event {
                NetEvent::Start(start) => {
                    self.lan.pending = Some(start);
                }
                NetEvent::RaceEnded | NetEvent::HostLeft => {
                    self.lan.pending = None;
                    if self.online_race() {
                        self.open_menu();
                    }
                }
                NetEvent::Results(rows) => {
                    for (k, row) in rows.iter().enumerate() {
                        let text = format!("{}위 {} {}", k + 1, row.name, clock(row.time));
                        let _ =
                            writeln!(self.lan.results, "r {} {} {:.3}", k + 1, row.name, row.time);
                        self.lan.line("", &text, false);
                    }
                }
                NetEvent::Chat(chat) => {
                    let mine = self
                        .lan
                        .net
                        .borrow()
                        .lobby()
                        .is_some_and(|l| l.members.iter().any(|m| m.me && m.name == chat.name));
                    self.lan.line(&chat.name, &chat.text, mine);
                }
            }
        }
        // Comings and goings.
        let lobby = self.lan.net.borrow().lobby();
        let names: Vec<String> = lobby
            .iter()
            .flat_map(|l| l.members.iter().map(|m| m.name.clone()))
            .collect();
        if !self.lan.names.is_empty() && !names.is_empty() {
            let old = std::mem::take(&mut self.lan.names);
            for n in names.iter().filter(|n| !old.contains(n)) {
                self.lan.line("", &format!("{n} 님이 들어왔어요"), false);
            }
            for n in old.iter().filter(|n| !names.contains(n)) {
                self.lan.line("", &format!("{n} 님이 나갔어요"), false);
            }
        }
        self.lan.names = names;
        self.lan.lines.retain(|l| l.at.elapsed() < FEED);
        let skip = self.lan.lines.len().saturating_sub(FEED_LINES);
        self.lan.feed = self.lan.lines[skip..]
            .iter()
            .map(|l| (l.name.clone(), l.text.clone(), l.mine))
            .collect();
        self.lan_script(lobby);
        if self.lan.pending.is_some() && !matches!(self.state, State::Loading(_)) {
            self.lan_enter();
        }
    }

    fn lan_script(&mut self, lobby: Option<Lobby>) {
        let Some(script) = self.lan.script.clone() else {
            return;
        };
        if matches!(self.state, State::Loading(_)) {
            return;
        }
        let mut net = self.lan.net.borrow_mut();
        match lobby {
            None => match &script.join {
                // Only once.
                None if self.lan.log.is_empty() => {
                    net.host("host", "auto");
                    self.lan.log.push_str("# host\n");
                }
                // The host may not be up yet.
                Some(address)
                    if self
                        .lan
                        .tried
                        .is_none_or(|t| t.elapsed() > Duration::from_secs(8)) =>
                {
                    net.connect("guest", address);
                    self.lan.tried = Some(Instant::now());
                }
                _ => {}
            },
            Some(l) if l.am_host => {
                let mut cfg = l.cfg.clone();
                cfg.ai = self.ui.settings.n_ai;
                cfg.l = script.laps;
                cfg.warmup = script.warmup;
                cfg.kl = "same".into();
                if cfg != l.cfg || l.track != self.ui.settings.track {
                    net.set_config(&self.ui.settings.track, &cfg);
                } else if !l.racing
                    && l.members.len() == script.players
                    && l.members.iter().all(|m| m.ready)
                {
                    net.start();
                }
            }
            Some(l) => {
                if !l.am_ready && !l.racing {
                    net.set_ready(true);
                }
            }
        }
    }

    /// Build the circuit of the waiting race, then its world.
    pub(super) fn lan_enter(&mut self) {
        let Some(start) = self.lan.pending.take() else {
            return;
        };
        let track = &start.cfg.track;
        if self.circuit.as_ref().is_none_or(|c| c.track.id != *track) {
            let track = track.clone();
            self.lan.pending = Some(start);
            self.load_track(track, Purpose::Net);
            return;
        }
        // The room may have moved on while the circuit was being built.
        let setup = self.lan.net.borrow_mut().setup();
        let (Some(setup), Some(circuit)) = (setup, &self.circuit) else {
            self.open_menu();
            return;
        };
        let cfg = start.cfg;
        let mut options = setup::options(&self.ui.settings, false);
        options.laps = cfg.laps;
        options.god = cfg.god;
        options.p2 = None;
        if !cfg.tun {
            options.spec = f1_core::vehicles::SpecPatch::EMPTY;
        }
        let mut context = setup::context(&self.ui.settings);
        context.set_grip(&cfg.grip);
        let seed = setup.me;
        let world = World::new_net(
            circuit.track.clone(),
            circuit.terrain.clone(),
            options,
            context,
            Rng::new(seed),
            setup,
        );
        self.begin(world);
        self.lan.simulated = self.lan.clock.elapsed().as_secs_f64();
        self.lan.reported = false;
        self.lan.warmed = 0.;
        self.lan.net.borrow_mut().loaded();
    }

    pub(super) fn online_race(&self) -> bool {
        matches!(&self.state, State::Race(r) if r.world.net.is_some())
            || matches!(&self.state, State::Loading(l) if matches!(**l, Loading { purpose: Purpose::Net, .. }))
    }

    /// Back to the lobby; from the host this ends the race for all.
    pub(super) fn lan_leave_race(&mut self) {
        if self.online_race() {
            self.lan.net.borrow_mut().leave_race();
        }
    }

    /// My name, car or paint may have changed.
    pub(super) fn lan_profile(&mut self) {
        let p = profile(&self.ui.settings);
        self.lan.net.borrow_mut().set_profile(p);
    }

    /// Name tags for the next frame's HUD, from this frame's camera.
    pub(super) fn lan_tags(&mut self, size: Vec2) {
        let State::Race(race) = &self.state else {
            return;
        };
        if race.world.net.is_none() {
            self.lan.tags.clear();
            return;
        }
        let camera = self.renderer.borrow().views.first().map(|v| v.camera);
        self.lan.tags = camera.map_or_else(Vec::new, |c| tags(&race.world, &c, size));
    }

    /// Scripted runs talk to another process, so they keep real time.
    pub(super) fn lan_pace(&self) {
        if self.lan.scripted() {
            let due = Duration::from_secs_f64(f64::from(self.ticks) / 60.);
            if let Some(wait) = due.checked_sub(self.lan.clock.elapsed()) {
                std::thread::sleep(wait);
            }
        }
    }
}

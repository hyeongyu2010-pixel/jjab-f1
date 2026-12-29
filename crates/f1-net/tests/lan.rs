//! Real sockets on the loopback interface, driven by a virtual clock.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use engine::net::{Browser, Channel, Discovery, Protocol, Session};
use f1_core::circuits::circuit;
use f1_core::physics::PhysicsContext;
use f1_core::snapshot::{NetProfile, Snapshot};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_core::world::{Phase, Pilot, Rng, World, WorldOptions};
use f1_net::wire::{self, Assembler, Fast, Msg};
use f1_net::{Config, Net, NetEvent, ResultRow, HOST};
use f1_ui::lan::LanBackend;

const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;

fn profile(name: &str) -> NetProfile {
    NetProfile {
        pilot: Pilot::new(name.to_string(), 7),
        car: VehicleId::F1,
        spec: SpecPatch::EMPTY,
        tyre: TyreId::Soft,
        cheat: false,
        col: None,
    }
}

/// The tests use real sockets and a virtual clock: one at a time, so that a
/// small machine can deliver the datagrams in time.
fn alone() -> MutexGuard<'static, ()> {
    static SOCKETS: Mutex<()> = Mutex::new(());
    SOCKETS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A port nobody is using, for a test's discovery.
fn free_port() -> u16 {
    let socket = UdpSocket::bind((LOCAL, 0)).unwrap();
    socket.local_addr().unwrap().port()
}

fn net(name: &str, port: u16) -> Net {
    let mut discovery = Discovery::local();
    discovery.port = port;
    let config = Config {
        bind: SocketAddrV4::new(LOCAL, 0),
        discovery,
    };
    Net::new(config, profile(name))
}

/// Forwards one client's datagrams, losing and reordering some of them.
struct Lossy {
    socket: UdpSocket,
    server: SocketAddr,
    client: Option<SocketAddr>,
    n: u32,
    held: Option<(Vec<u8>, SocketAddr)>,
    /// One datagram in this many is lost.
    lose: u32,
    reorder: bool,
}

impl Lossy {
    fn new(server: &str) -> Self {
        let socket = UdpSocket::bind((LOCAL, 0)).unwrap();
        socket.set_nonblocking(true).unwrap();
        Self {
            socket,
            server: server.parse().unwrap(),
            client: None,
            n: 0,
            held: None,
            lose: 7,
            reorder: true,
        }
    }

    fn address(&self) -> String {
        self.socket.local_addr().unwrap().to_string()
    }

    fn pump(&mut self) {
        let mut buf = [0; 2048];
        while let Ok((len, from)) = self.socket.recv_from(&mut buf) {
            let to = if from == self.server {
                match self.client {
                    Some(c) => c,
                    None => continue,
                }
            } else {
                self.client = Some(from);
                self.server
            };
            self.n += 1;
            let data = buf[..len].to_vec();
            if self.n % self.lose == 3 {
                continue; // lost
            }
            if self.reorder && self.n % 5 == 2 && self.held.is_none() {
                self.held = Some((data, to)); // overtaken by the next one
                continue;
            }
            let _ = self.socket.send_to(&data, to);
            if let Some((d, to)) = self.held.take() {
                let _ = self.socket.send_to(&d, to);
            }
        }
    }
}

struct Rig {
    nets: Vec<Net>,
    events: Vec<Vec<NetEvent>>,
    proxies: Vec<Lossy>,
    now: u64,
}

impl Rig {
    fn new(nets: Vec<Net>) -> Self {
        let events = nets.iter().map(|_| Vec::new()).collect();
        let mut rig = Self {
            nets,
            events,
            proxies: Vec::new(),
            now: 1000,
        };
        rig.step();
        rig
    }

    fn step(&mut self) {
        self.now += 16;
        for p in &mut self.proxies {
            p.pump();
        }
        for (n, e) in self.nets.iter_mut().zip(&mut self.events) {
            e.extend(n.poll(self.now));
        }
        // Give the datagrams real time to arrive.
        std::thread::sleep(Duration::from_millis(1));
    }

    #[track_caller]
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        let mut steps = 0;
        // Generous: at least this many steps and this long.
        while steps < 4000 || start.elapsed() < Duration::from_secs(20) {
            if done(self) {
                return;
            }
            self.step();
            steps += 1;
        }
        // All in the panic message: CI shows that.
        let states: Vec<String> = self
            .nets
            .iter_mut()
            .map(|net| {
                let lobby = net.lobby().map(|l| (l.members.len(), l.racing));
                let notice = net.notice();
                format!("{} lobby {lobby:?} notice {notice:?}", net.diagnostics())
            })
            .collect();
        panic!(
            "never happened: {what} ({steps} steps, {:?}) {}",
            start.elapsed(),
            states.join(" | ")
        );
    }

    fn members(&self, i: usize) -> usize {
        self.nets[i].lobby().map_or(0, |l| l.members.len())
    }

    fn address(&self) -> String {
        self.nets[0].lobby().unwrap().address
    }

    /// The host opens a room and the others connect by address.
    fn gather(port: u16, n: usize, lossy: bool) -> Self {
        let nets = (0..n).map(|i| net(&format!("P{i}"), port)).collect();
        let mut rig = Rig::new(nets);
        rig.nets[0].host("P0", "test room");
        let address = rig.address();
        for i in 1..n {
            let mut to = address.clone();
            if lossy {
                let p = Lossy::new(&address);
                to = p.address();
                rig.proxies.push(p);
            }
            rig.nets[i].connect(&format!("P{i}"), &to);
        }
        rig.until("everyone in the lobby", |r| {
            (0..n).all(|i| r.members(i) == n)
        });
        rig
    }

    fn started(&self, i: usize) -> bool {
        self.events[i]
            .iter()
            .any(|e| matches!(e, NetEvent::Start(_)))
    }

    fn has_go(&mut self, i: usize) -> bool {
        self.nets[i].frame().and_then(|f| f.race?.go).is_some()
    }
}

fn world(net: &mut Net, track: &Arc<Track>, terrain: &Arc<Terrain>) -> World {
    let setup = net.setup().expect("in a race");
    let me = setup.me;
    let options = WorldOptions {
        me: Pilot::new(format!("P{me}"), me),
        ..WorldOptions::default()
    };
    World::new_net(
        track.clone(),
        terrain.clone(),
        options,
        PhysicsContext::default(),
        Rng::new(me),
        setup,
    )
}

fn monza() -> (Arc<Track>, Arc<Terrain>) {
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == "monza").unwrap();
    let track = Arc::new(Track::new(raw, circuit("monza").unwrap()));
    let terrain = Arc::new(Terrain::new(&track));
    (track, terrain)
}

/// Whether the engine's own advertisements arrive on this machine at all.
fn multicast_works() -> Result<(), String> {
    let mut discovery = Discovery::local();
    discovery.port = free_port();
    let protocol = Protocol::new("multicast-probe", 1).map_err(|e| format!("{e:?}"))?;
    let mut host = Session::host(SocketAddrV4::new(LOCAL, 0), protocol, 1)
        .map_err(|e| format!("host: {e:?}"))?;
    let room = engine::net::Room::new(1, "probe").map_err(|e| format!("{e:?}"))?;
    host.advertise(discovery, room)
        .map_err(|e| format!("advertise: {e:?}"))?;
    let mut browser = Browser::listen(protocol, discovery).map_err(|e| format!("listen: {e:?}"))?;
    let mut events = Vec::new();
    for step in 1..3000_u64 {
        host.poll(step * 16, &mut events)
            .map_err(|e| format!("announce: {e:?}"))?;
        let found = browser.poll(step * 16);
        if !found.map_err(|e| format!("browse: {e:?}"))?.is_empty() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Err("no advertisement arrived".into())
}

#[test]
fn a_room_is_found_and_joined_from_the_list() {
    let _alone = alone();
    if let Err(why) = multicast_works() {
        eprintln!("skipped: no multicast on this machine ({why})");
        return;
    }
    let port = free_port();
    let mut rig = Rig::new(vec![net("host", port), net("guest", port)]);
    rig.nets[0].host("Ann", "Ann's room");
    rig.until("room listed", |r| !r.nets[1].rooms().is_empty());
    let room = rig.nets[1].rooms()[0].clone();
    assert_eq!((room.name.as_str(), room.players), ("Ann's room", 1));
    assert_eq!(room.track, "spa");
    rig.nets[1].join("Bob", &room.id);
    rig.until("joined", |r| r.members(0) == 2 && r.members(1) == 2);
}

#[test]
fn two_players_race_to_the_same_result() {
    let _alone = alone();
    let port = free_port();
    let mut rig = Rig::new(vec![net("host", port), net("guest", port)]);
    rig.nets[0].host("Ann", "Ann's room");
    let address = rig.address();
    rig.nets[1].connect("Bob", &address);
    rig.until("joined", |r| r.members(0) == 2 && r.members(1) == 2);

    let mut cfg = rig.nets[0].lobby().unwrap().cfg;
    cfg.ai = 0; // an AI crossing the line after the made-up finishes would count
    cfg.l = 5;
    rig.nets[0].set_config("monza", &cfg);
    rig.nets[1].set_car("gt");
    rig.nets[1].set_ready(true);
    rig.nets[1].say("hi there");
    rig.until("lobby shared", |r| {
        let a = r.nets[0].lobby().unwrap();
        let b = r.nets[1].lobby().unwrap();
        a.members[1].ready
            && a.members[1].car == "gt"
            && a.chat.len() == 1
            && b.chat.len() == 1
            && b.track == "monza"
            && b.cfg.l == 5
    });

    rig.nets[0].start();
    rig.until("both started", |r| r.started(0) && r.started(1));
    let (track, terrain) = monza();
    let mut host = world(&mut rig.nets[0], &track, &terrain);
    let mut guest = world(&mut rig.nets[1], &track, &terrain);
    assert_eq!(host.cars.len(), guest.cars.len());
    assert!(!rig.has_go(0), "waits for the scenes");
    rig.nets[0].loaded();
    rig.nets[1].loaded();
    rig.until("go", |r| r.has_go(0) && r.has_go(1));
    let go = |r: &mut Rig, i: usize| r.nets[i].frame().unwrap().race.unwrap().go;
    assert_eq!(go(&mut rig, 0), go(&mut rig, 1));

    for f in 0..600 {
        rig.step();
        for (i, w) in [&mut host, &mut guest].into_iter().enumerate() {
            w.players[0].input.thr = 1.0;
            let frame = rig.nets[i].frame().unwrap();
            w.net_update(1.0 / 60.0, frame);
            w.take_events();
            if f % 2 == 0 {
                rig.nets[i].send_snapshot(&w.snap());
            }
        }
        // The guest finishes first, the host a little later.
        if f == 400 {
            let i = mine(&guest);
            guest.entries[i].fin_t = Some(50.0);
            let i = mine(&host);
            host.entries[i].fin_t = Some(51.0);
        }
    }
    assert_eq!(rig.nets[0].frame().unwrap().packets.len(), 1);
    assert_eq!(rig.nets[1].frame().unwrap().packets.len(), 1);
    let order = |w: &World| {
        let mut v: Vec<(u32, u32)> = w
            .entries
            .iter()
            .filter(|e| e.finished > 0)
            .map(|e| (e.finished, e.fin_t.unwrap() as u32))
            .collect();
        v.sort();
        v
    };
    assert_eq!(order(&host), vec![(1, 50), (2, 51)]);
    assert_eq!(order(&guest), order(&host));

    let rows = vec![ResultRow {
        name: "Bob".into(),
        time: 50.0,
    }];
    rig.nets[0].report_results(rows.clone());
    rig.until("results", |r| {
        r.events[1]
            .iter()
            .any(|e| matches!(e, NetEvent::Results(x) if *x == rows))
    });
    rig.nets[0].leave_race();
    rig.until("back in the lobby", |r| {
        r.events[1].iter().any(|e| matches!(e, NetEvent::RaceEnded))
    });
    assert!(!rig.nets[1].lobby().unwrap().racing);
}

fn mine(w: &World) -> usize {
    let id = w.players[0].me;
    w.cars.iter().position(|c| c.id == id).unwrap()
}

#[test]
fn eight_players_with_loss_and_reordering() {
    let _alone = alone();
    let port = free_port();
    let mut rig = Rig::gather(port, 8, true);
    // A ninth is turned away.
    let mut ninth = net("P8", port);
    ninth.connect("P8", &rig.address());
    rig.nets.push(ninth);
    rig.events.push(Vec::new());
    let mut why = None;
    rig.until("refused", |r| {
        why = why.take().or_else(|| r.nets[8].notice());
        why.is_some()
    });
    assert!(rig.nets[8].lobby().is_none());
    rig.nets.pop();
    rig.events.pop();

    let mut cfg = rig.nets[0].lobby().unwrap().cfg;
    cfg.ai = 12;
    rig.nets[0].set_config("monza", &cfg);
    rig.nets[0].start();
    rig.until("all started", |r| (0..8).all(|i| r.started(i)));
    for n in &mut rig.nets {
        n.loaded();
    }
    rig.until("all have go", |r| (0..8).all(|i| r.has_go(i)));
    let grid = |r: &mut Rig, i: usize| {
        let race = r.nets[i].setup().unwrap().race;
        let mut g: Vec<(u32, u8, u32)> = race
            .players
            .iter()
            .map(|p| (p.peer, p.slot, p.grid))
            .collect();
        g.sort();
        g
    };
    let first = grid(&mut rig, 0);
    assert!((1..8).all(|i| grid(&mut rig, i) == first));

    let (track, terrain) = monza();
    let mut host = world(&mut rig.nets[0], &track, &terrain);
    let mut guests: Vec<World> = (1..8)
        .map(|i| world(&mut rig.nets[i], &track, &terrain))
        .collect();
    let mut tick = 0;
    rig.until("everyone hears everyone", |r| {
        tick += 1;
        if tick % 3 == 0 {
            let f = r.nets[0].frame().unwrap();
            host.net_update(3.0 / 60.0, f);
            r.nets[0].send_snapshot(&host.snap());
            for (k, w) in guests.iter_mut().enumerate() {
                let f = r.nets[k + 1].frame().unwrap();
                w.net_update(3.0 / 60.0, f);
                r.nets[k + 1].send_snapshot(&w.snap());
            }
        }
        (0..8).all(|i| r.nets[i].frame().unwrap().packets.len() == 7)
    });
}

#[test]
fn a_late_player_joins_and_a_lost_one_is_dropped() {
    let _alone = alone();
    let port = free_port();
    let mut rig = Rig::gather(port, 2, false);
    rig.nets[0].start();
    rig.until("started", |r| r.started(1));
    rig.nets.push(net("late", port));
    rig.events.push(Vec::new());
    let address = rig.address();
    rig.nets[2].connect("late", &address);
    rig.until("late joiner gets the race", |r| r.started(2));
    let me = rig.nets[2].me().unwrap();
    let race = rig.nets[2].setup().unwrap().race;
    assert_eq!(race.players.iter().find(|p| p.peer == me).unwrap().grid, 0);

    // It stops without a word.
    let gone = rig.nets.pop().unwrap();
    rig.events.pop();
    drop(gone);
    rig.until("timed out", |r| r.members(0) == 2 && r.members(1) == 2);
}

#[test]
fn the_host_leaving_ends_the_room() {
    let _alone = alone();
    let mut rig = Rig::gather(free_port(), 3, false);
    // A client leaving only removes itself.
    rig.nets[2].leave();
    rig.until("one left", |r| r.members(0) == 2 && r.members(1) == 2);
    rig.nets[0].leave();
    rig.until("told", |r| {
        r.events[1].iter().any(|e| matches!(e, NetEvent::HostLeft))
    });
    assert!(rig.nets[1].lobby().is_none());
    assert!(rig.nets[1].notice().is_some());

    // And a host that simply vanishes is noticed too.
    let mut rig = Rig::gather(free_port(), 2, false);
    let host = rig.nets.remove(0);
    rig.events.remove(0);
    drop(host);
    rig.until("timed out", |r| r.nets[0].lobby().is_none());
    assert!(matches!(rig.events[0].last(), Some(NetEvent::HostLeft)));
}

#[test]
fn a_hostile_client_is_thrown_out() {
    let _alone = alone();
    let mut rig = Rig::gather(free_port(), 2, false);
    let address: SocketAddrV4 = rig.address().parse().unwrap();
    let protocol = Protocol::new("f1-circuit-racer", f1_net::VERSION).unwrap();
    let attacks: [(Channel, Vec<u8>); 5] = [
        (Channel::Ordered, vec![9; 40]),
        (Channel::Ordered, vec![1, 0, 1, b'{']),
        (Channel::Ordered, vec![1, 3, 200, 0]),
        (Channel::Ordered, wire::chunks(&Msg::Ready(true)).remove(0)),
        (Channel::Latest, vec![4, 1, 2]),
    ];
    for (channel, data) in attacks {
        let mut bad = Session::connect(address, protocol, 99, rig.now).unwrap();
        let (mut events, mut server, mut sent) = (Vec::new(), None, false);
        for _ in 0..600 {
            rig.step();
            bad.poll(rig.now, &mut events).unwrap();
            server = server.or_else(|| bad.connected().next());
            if let (Some(s), false) = (server, sent) {
                sent = bad.send(s, channel, &data).is_ok();
            }
            if sent && bad.connected().next().is_none() {
                break;
            }
        }
        // `Latest` junk from someone who never said hello is only ignored.
        if channel == Channel::Ordered {
            assert!(sent && bad.connected().next().is_none(), "{data:?}");
        }
    }
    assert_eq!(rig.members(0), 2);
    assert!(rig.nets[1].me().is_some_and(|m| m != HOST));
}

#[test]
fn garbage_never_panics_and_bad_numbers_are_refused() {
    let good = Snapshot {
        race: 1,
        t: 5.0,
        cars: vec![0; 65 * 18],
        dents: vec![[1.0; 11]; 3],
        ped: Some([2.0; 16]),
        rope: None,
    };
    assert_eq!(wire::snap_parts(&good).len(), 2, "a full snapshot is split");
    let body: Vec<u8> = wire::snap_parts(&good).concat();
    assert_eq!(wire::snap_decode(&body).unwrap(), good);
    for cut in 0..body.len() {
        assert!(wire::snap_decode(&body[..cut]).is_err());
    }
    let mut x = 0x1234_5678_u32;
    for round in 0..3000 {
        let mut b = if round % 2 == 0 {
            body.clone()
        } else {
            vec![0; round % 200]
        };
        for _ in 0..8 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            if !b.is_empty() {
                let i = x as usize % b.len();
                b[i] = (x >> 24) as u8;
            }
        }
        let _ = wire::snap_decode(&b);
        let _ = Fast::decode(&b);
        let _ = Assembler::default().push(&b);
    }
    let nan = Snapshot {
        t: f64::NAN,
        ..good.clone()
    };
    assert!(wire::snap_decode(&wire::snap_parts(&nan).concat()).is_err());
    let nan = Snapshot {
        ped: Some([f64::INFINITY; 16]),
        ..good
    };
    assert!(wire::snap_decode(&wire::snap_parts(&nan).concat()).is_err());
}

/// Two players in a one lap race, the guest behind a proxy losing 2%.
struct Duel {
    rig: Rig,
    worlds: [World; 2],
    f: u64,
}

const AI: u32 = 2;

impl Duel {
    fn new(port: u16, warmup: bool, car: VehicleId) -> Self {
        let mut rig = Rig::new(vec![net("host", port), net("guest", port)]);
        let mut guest = profile("guest");
        guest.car = car;
        rig.nets[1].set_profile(guest);
        rig.nets[0].host("host", "duel");
        let mut proxy = Lossy::new(&rig.address());
        proxy.lose = 50;
        proxy.reorder = false;
        let address = proxy.address();
        rig.proxies.push(proxy);
        rig.nets[1].connect("guest", &address);
        rig.until("joined", |r| r.members(0) == 2 && r.members(1) == 2);
        let mut cfg = rig.nets[0].lobby().unwrap().cfg;
        assert!(!cfg.warmup && cfg.tyre_sim, "single player defaults");
        cfg.ai = AI;
        cfg.l = 1;
        cfg.kl = "same".into();
        cfg.god = true;
        cfg.warmup = warmup;
        rig.nets[0].set_config("monza", &cfg);
        rig.until("shown to the guest", |r| {
            r.nets[1].lobby().unwrap().cfg.warmup == warmup
        });
        rig.nets[0].start();
        rig.until("started", |r| r.started(0) && r.started(1));
        let (track, terrain) = monza();
        let worlds = [
            world(&mut rig.nets[0], &track, &terrain),
            world(&mut rig.nets[1], &track, &terrain),
        ];
        rig.nets[0].loaded();
        rig.nets[1].loaded();
        Self { rig, worlds, f: 0 }
    }

    fn step(&mut self) {
        self.f += 1;
        self.rig.step();
        for (i, w) in self.worlds.iter_mut().enumerate() {
            let Some(frame) = self.rig.nets[i].frame() else {
                continue;
            };
            w.net_update(1.0 / 60.0, frame);
            w.take_events();
            if i == 0 && (w.net_warmup_done() || w.phase == Phase::Grid) {
                self.rig.nets[0].warmup_done();
            }
            if self.f % 2 == 0 {
                self.rig.nets[i].send_snapshot(&w.snap());
            }
        }
    }

    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            self.step();
        }
    }

    fn race(&mut self) {
        for _ in 0..1500 {
            self.step();
            if self.worlds.iter().all(|w| w.phase == Phase::Race) {
                return;
            }
        }
        panic!("no green light");
    }
}

/// The host draws 60 frames a second and the guest 60 or 30, then stalling once
/// for half a second. How far off the guest sees the host, and how far apart the
/// race clocks end.
fn frame_rates(slow: bool) -> (f64, f64, f64) {
    let (mut last, mut jerk) = (None, 0.0_f64);
    let mut d = Duel::new(free_port(), false, VehicleId::F1);
    d.race();
    for w in &mut d.worlds {
        assert!(w.fsd_cmd(1));
    }
    let (mut owed, mut samples, mut error, mut worst) = (0.0, 0, 0.0, 0.0_f64);
    for f in 0..3000_u32 {
        d.f += 1;
        d.rig.step();
        owed += 0.016;
        let stalled = slow && (1000..1030).contains(&f);
        for i in 0..2 {
            let dt = match i {
                0 => 0.016,
                _ if slow && (stalled || f % 2 == 0) => continue,
                _ => std::mem::take(&mut owed),
            };
            d.rig.nets[i].advance(&mut d.worlds[i], dt);
            d.worlds[i].take_events();
            if f % 2 == 1 || i == 0 && f % 2 == 0 {
                let snap = d.worlds[i].snap();
                d.rig.nets[i].send_snapshot(&snap);
            }
        }
        // Where the guest sees the host against where the host is, away from
        // the start and the stall.
        if f > 300 && f % 2 == 1 && !(990..1200).contains(&f) {
            let (host, guest) = (&d.worlds[0], &d.worlds[1]);
            let mine = driven(host).unwrap();
            let seen = by_nid(guest, nid_of(host, mine)).unwrap();
            let (a, b) = (guest.cars[seen].p, host.cars[mine].p);
            let e = (a[0] - b[0]).hypot(a[2] - b[2]);
            error += e;
            samples += 1;
            worst = worst.max(e);
            // How much the error changes between frames is what shows as jitter.
            let off = [a[0] - b[0], a[2] - b[2]];
            if let Some([x, z]) = last.replace(off) {
                jerk = jerk.max((off[0] - x).hypot(off[1] - z));
            }
        }
    }
    let (host, guest) = (&d.worlds[0], &d.worlds[1]);
    let mean = error / f64::from(samples);
    let clocks = (host.race_t - guest.race_t).abs();
    println!(
        "frames: slow {slow} mean {mean:.2} m, worst {worst:.2} m, jerk {jerk:.2} m, clocks {clocks:.3} s apart"
    );
    (mean, jerk, clocks)
}

#[test]
fn different_frame_rates_keep_to_one_clock() {
    let _alone = alone();
    for slow in [false, true] {
        let (mean, jerk, clocks) = frame_rates(slow);
        assert!(jerk < 1.0, "remote car jitters: {jerk}");
        assert!(clocks < 0.1, "race clocks {clocks}");
        assert!(mean < 0.5, "remote car drifts: {mean}");
    }
}

#[test]
fn the_hosts_weather_reaches_the_guest_on_off_road_tracks_only() {
    let _alone = alone();
    let port = free_port();
    let mut rig = Rig::new(vec![net("host", port), net("guest", port)]);
    rig.nets[0].host("host", "weather");
    let address = rig.address();
    rig.nets[1].connect("guest", &address);
    rig.until("joined", |r| r.members(0) == 2 && r.members(1) == 2);
    let mut cfg = rig.nets[0].lobby().unwrap().cfg;
    assert_eq!(cfg.weather, "clear");
    cfg.weather = "snow".into();
    rig.nets[0].set_config("monza", &cfg);
    assert_eq!(rig.nets[0].lobby().unwrap().cfg.weather, "clear");
    rig.nets[0].set_config("canyon", &cfg);
    rig.until("shown to the guest", |r| {
        r.nets[1].lobby().unwrap().cfg.weather == "snow"
    });
    rig.nets[0].start();
    rig.until("started", |r| r.started(0) && r.started(1));
    let race = rig.nets[1].frame().unwrap().race.unwrap();
    assert_eq!(race.cfg.weather, f1_core::weather::WeatherKind::Snow);
}

/// The car of `w` that everyone calls `nid`.
fn by_nid(w: &World, nid: u8) -> Option<usize> {
    w.index_of(*w.net.as_ref()?.by_nid.get(&nid)?)
}

fn nid_of(w: &World, i: usize) -> u8 {
    w.net.as_ref().unwrap().cars[&w.cars[i].id].nid
}

fn driven(w: &World) -> Option<usize> {
    w.players[0].car.and_then(|id| w.index_of(id))
}

#[test]
fn a_lap_under_loss_is_smooth_and_both_see_the_same_order() {
    let _alone = alone();
    let mut d = Duel::new(free_port(), false, VehicleId::F1);
    d.race();
    for w in &mut d.worlds {
        assert!(w.fsd_cmd(1));
    }
    let mut shown: [Option<[f64; 3]>; 2] = [None, None];
    let (mut error, mut samples, mut worst, mut jump) = (0.0, 0, 0.0_f64, 0.0_f64);
    // AI drivers who wreck their car retire, as offline.
    let done = |w: &World| {
        w.entries
            .iter()
            .all(|e| !e.racer || e.finished > 0 || e.out)
    };
    for f in 0..15_000 {
        d.step();
        for me in 0..2 {
            let other = 1 - me;
            let (a, b) = (&d.worlds[me], &d.worlds[other]);
            let mine = driven(b).unwrap();
            let Some(i) = by_nid(a, nid_of(b, mine)) else {
                continue;
            };
            let (seen, truth) = (a.cars[i].p, b.cars[mine].p);
            let dist = |x: [f64; 3], y: [f64; 3]| (x[0] - y[0]).hypot(x[2] - y[2]);
            // After the first seconds the clocks and positions have settled.
            if f > 300 {
                let e = dist(seen, truth);
                error += e;
                samples += 1;
                worst = worst.max(e);
                if let Some(last) = shown[me] {
                    jump = jump.max(dist(seen, last) - b.cars[mine].speed / 60.0);
                }
            }
            shown[me] = Some(seen);
        }
        if d.worlds.iter().all(done) {
            break;
        }
    }
    let order = |w: &World| {
        let mut v: Vec<(u32, u8)> = (0..w.cars.len())
            .filter(|&i| w.entries[i].racer)
            .map(|i| (w.entries[i].finished, nid_of(w, i)))
            .collect();
        v.sort();
        v
    };
    let mean = error / f64::from(samples);
    println!(
        "frames {} mean {mean:.2} m, worst {worst:.2} m, jump {jump:.2} m, order {:?}",
        d.f,
        order(&d.worlds[0])
    );
    assert_eq!(order(&d.worlds[0]), order(&d.worlds[1]));
    assert!(d.worlds.iter().all(done), "everyone still running finished");
    assert!(order(&d.worlds[0]).iter().filter(|o| o.0 > 0).count() >= 2);
    assert!(mean < 2.0 && jump < 2.0, "mean {mean} jump {jump}");
}

#[test]
fn warm_up_rope_steal_pit_and_quitting() {
    let _alone = alone();
    let mut d = Duel::new(free_port(), true, VehicleId::Hook);
    d.run(120);
    assert!(d.worlds.iter().all(|w| w.phase == Phase::Warmup));
    d.worlds[1].skip_warmup();
    d.run(30);
    assert!(d.worlds.iter().all(|w| w.phase == Phase::Warmup));
    d.worlds[0].skip_warmup();
    d.race();
    d.run(200);

    // Tow rope: the guest's hook car stands behind the host's car.
    let [host, guest] = &mut d.worlds;
    let h = driven(host).unwrap();
    let host_nid = nid_of(host, h);
    let track = host.track.clone();
    let at = 300.0;
    host.cars[h].place(&*track, at, 0.0, 0.0);
    let g = driven(guest).unwrap();
    guest.cars[g].place(&*track, at - 9.0 / track.ds, 0.0, 0.0);
    d.run(90);
    d.worlds[1].skill();
    d.run(90);
    assert!(
        d.worlds.iter().all(|w| w.ropes.len() == 1),
        "rope seen by both"
    );
    d.worlds[1].skill();
    d.run(90);
    assert!(d.worlds.iter().all(|w| w.ropes.is_empty()), "rope gone");

    // Steal: the guest gets out, walks over and takes the host's car.
    let guest = &mut d.worlds[1];
    assert!(guest.exit(false));
    d.run(120);
    let guest = &mut d.worlds[1];
    let i = by_nid(guest, host_nid).unwrap();
    let (p, id) = (guest.cars[i].p, guest.cars[i].id);
    let ped = guest.players[0].ped.as_mut().expect("on foot");
    ped.ped.p = [p[0] + 1.5, p[1], p[2]];
    assert!(guest.enter(Some(id)), "stolen");
    d.run(240);
    let guest_has = driven(&d.worlds[1]).map(|i| nid_of(&d.worlds[1], i));
    assert_eq!(guest_has, Some(host_nid));
    assert!(
        driven(&d.worlds[0]).is_none_or(|i| nid_of(&d.worlds[0], i) != host_nid),
        "the host lost it"
    );

    // Pit stop: stand in the lane with worn tyres.
    let w = &mut d.worlds[1];
    let i = driven(w).unwrap();
    let t = w.track.clone();
    let k = t.idx(((t.pit.a + t.pit.b) / 2.0 / t.ds) as i64);
    let wide = if t.pit.side > 0.0 { t.wl[k] } else { t.wr[k] };
    let lane = t.pit.side * (f64::from(wide) + t.pit.off1 - 2.0);
    w.cars[i].place(&*t, k as f64, lane, 0.0);
    for wheel in &mut w.cars[i].wh {
        wheel.wear = 0.6;
    }
    let mut pitted = false;
    for _ in 0..600 {
        d.step();
        pitted |= d.worlds[1].cars[i].wh.iter().all(|w| w.wear < 0.05);
    }
    assert!(pitted, "new tyres");

    // The guest quits mid race; then the host does.
    let cars = d.worlds[0].cars.len();
    d.rig.nets[1].leave();
    d.run(240);
    assert_eq!(d.rig.members(0), 1);
    assert!(d.worlds[0].cars.len() <= cars);
    let address = d.rig.address();
    d.rig.nets[1].connect("guest", &address);
    d.rig.until("back as a late joiner", |r| r.members(1) == 2);
    d.rig.nets[0].leave();
    d.rig.until("host gone", |r| r.nets[1].lobby().is_none());
    assert!(d.rig.events[1]
        .iter()
        .any(|e| matches!(e, NetEvent::HostLeft)));
}

#[test]
fn hostile_snapshots_do_not_crash_the_host() {
    let _alone = alone();
    let mut d = Duel::new(free_port(), false, VehicleId::F1);
    d.race();
    let good = d.worlds[1].snap();
    let mut x = 0x9e37_79b9_u32;
    let mut random = move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    };
    let host = &mut d.worlds[0];
    for round in 0..4000 {
        let mut s = good.clone();
        s.cars = (0..65 * (1 + random() as usize % 18))
            .map(|_| random() as u8)
            .collect();
        if round % 2 == 0 {
            // Mostly believable records with some bytes changed.
            s.cars = good.cars.clone();
            for _ in 0..6 {
                let k = random() as usize % s.cars.len();
                s.cars[k] = random() as u8;
            }
        }
        let odd = |r: u32| [0.0, -1.0, 1e6, -1e6, 255.0, 0.5][r as usize % 6];
        s.dents = vec![std::array::from_fn(|_| odd(random())); 2];
        s.ped = Some(std::array::from_fn(|_| odd(random())));
        s.rope = (round % 3 == 0).then(|| f1_core::snapshot::RopeRec {
            v: random() as u8,
            c: random() as u8,
            len: odd(random()),
            va: random() as u8,
            cb: random() as u8,
        });
        // Through the same checks as a received one.
        let Ok(mut s) = wire::snap_decode(&wire::snap_parts(&s).concat()) else {
            continue;
        };
        let mut frame = d.rig.nets[0].frame().unwrap();
        s.t = frame.now + f64::from(round) * 0.01;
        frame.packets = vec![(2, s)];
        host.net_update(1.0 / 60.0, frame);
        host.take_events();
        assert!(host.cars.len() <= 40 && host.ropes.len() <= 16);
    }
}

#[test]
fn a_repair_on_the_spot_reaches_the_other_peer() {
    let _alone = alone();
    let mut d = Duel::new(free_port(), false, VehicleId::F1);
    d.race();
    let mine = driven(&d.worlds[1]).unwrap();
    let nid = nid_of(&d.worlds[1], mine);
    let c = &mut d.worlds[1].cars[mine];
    c.damage = 0.8;
    c.dm.f = 0.8;
    c.lost[0] = true;
    for _ in 0..90 {
        d.step();
    }
    let seen = by_nid(&d.worlds[0], nid).unwrap();
    assert!(d.worlds[0].cars[seen].lost[0]);
    assert!(d.worlds[1].repair_here(0));
    for _ in 0..90 {
        d.step();
    }
    let c = &d.worlds[0].cars[seen];
    assert!(c.damage == 0.0 && !c.lost.contains(&true), "{}", c.damage);
}

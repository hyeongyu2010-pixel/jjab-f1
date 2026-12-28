//! Real sockets on the loopback interface, driven by a virtual clock.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Arc;

use engine::net::{Channel, Discovery, Protocol, Session};
use f1_core::circuits::circuit;
use f1_core::physics::PhysicsContext;
use f1_core::snapshot::{NetProfile, Snapshot};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_core::world::{Pilot, Rng, World, WorldOptions};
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

/// Each test has its own discovery port so that they do not see each other.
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
            if self.n % 7 == 3 {
                continue; // lost
            }
            if self.n % 5 == 2 && self.held.is_none() {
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
        std::thread::yield_now();
    }

    #[track_caller]
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        for _ in 0..3000 {
            if done(self) {
                return;
            }
            self.step();
        }
        panic!("never happened: {what}");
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

#[test]
fn two_players_find_each_other_and_race_to_the_same_result() {
    let mut rig = Rig::new(vec![net("host", 43110), net("guest", 43110)]);
    rig.nets[0].host("Ann", "Ann's room");
    rig.until("room listed", |r| !r.nets[1].rooms().is_empty());
    let room = rig.nets[1].rooms()[0].clone();
    assert_eq!((room.name.as_str(), room.players), ("Ann's room", 1));
    assert_eq!(room.track, "spa");
    rig.nets[1].join("Bob", &room.id);
    rig.until("joined", |r| r.members(0) == 2 && r.members(1) == 2);

    let mut cfg = rig.nets[0].lobby().unwrap().cfg;
    cfg.ai = 2;
    cfg.l = 1;
    rig.nets[0].set_config("monza", &cfg);
    rig.nets[0].set_rules(true, false);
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
            && b.cfg.ai == 2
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
    let mut rig = Rig::gather(43111, 8, true);
    // A ninth is turned away.
    let mut ninth = net("P8", 43111);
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
    rig.nets[0].set_rules(false, false);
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
    let mut rig = Rig::gather(43112, 2, false);
    rig.nets[0].start();
    rig.until("started", |r| r.started(1));
    rig.nets.push(net("late", 43112));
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
    std::mem::forget(gone);
    rig.until("timed out", |r| r.members(0) == 2 && r.members(1) == 2);
}

#[test]
fn the_host_leaving_ends_the_room() {
    let mut rig = Rig::gather(43113, 3, false);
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
    let mut rig = Rig::gather(43113, 2, false);
    let host = rig.nets.remove(0);
    rig.events.remove(0);
    std::mem::forget(host);
    rig.until("timed out", |r| r.nets[0].lobby().is_none());
    assert!(matches!(rig.events[0].last(), Some(NetEvent::HostLeft)));
}

#[test]
fn a_hostile_client_is_thrown_out() {
    let mut rig = Rig::gather(43114, 2, false);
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

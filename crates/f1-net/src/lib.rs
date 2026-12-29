//! LAN multiplayer over `engine::net`: rooms found by multicast, a star with
//! the host in the middle, and the race protocol of `net.js`. No Internet, no
//! WebRTC, no play with the web version. See `README.md` for how to use it.

pub mod wire;

use std::collections::{HashMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

use engine::net::{
    Browser, Channel, Disconnect, Discovery, Event, PeerId, Protocol, Room as Ad, RoomKey, Session,
    DEFAULT_PORT,
};
use f1_core::snapshot::{NetFrame, NetPlayer, NetProfile, NetRace, NetSetup, Snapshot};
use f1_core::vehicles::VehicleId;
use f1_core::world::World;
use f1_ui::lan::{Chat, LanBackend, Lobby, Member, Room};
use f1_ui::settings::NetCfg;

use wire::{chunks, Assembler, Fast, Msg, WireMember, WireProfile, WireRace};
pub use wire::{ResultRow, RoomCfg, MAX_PLAYERS, VERSION};

/// The host's player number. Clients are numbered from 2.
pub const HOST: u32 = 1;
/// How long joining may take (ms).
const JOIN_MS: u64 = 6000;
/// How long the host waits for scenes to load before starting anyway (ms).
const LOAD_MS: u64 = 45_000;
/// And for a warm-up lap (ms).
const WARMUP_MS: u64 = 600_000;
const PING_MS: u64 = 500;
const LOBBY_MS: u64 = 1000;
/// Ordered chunks waiting for one peer before it is given up on.
const OUTBOX: usize = 512;
const CHAT_KEPT: usize = 50;
const MESSAGES_PER_SECOND: u32 = 40;
const CHATS_PER_SECOND: u32 = 4;
/// The most time [`Net::advance`] makes up after a stall (s).
const CATCH_UP: f64 = 1.0;
/// Time between a client's profile messages (ms).
const PROFILE_MS: u64 = 250;
/// Errors the socket may report for one tick before it counts as failed.
const ERRORS_PER_TICK: u32 = 512;
/// Failed ticks in a row before the room is given up (about 3 s).
const FAILED_TICKS: u32 = 200;

/// What went wrong on the socket.
#[derive(Default)]
struct Health {
    failed: u32,
    errors: u64,
    last: Option<engine::net::Error>,
}

impl Health {
    /// Receive and send. False once the socket is beyond use.
    ///
    /// Windows reports a datagram that reached a closed port (a friend's game
    /// that was closed or crashed) as an error of a later receive, and `poll`
    /// stops there. That says nothing about this socket, so go on.
    fn poll(&mut self, session: &mut Session, now: u64, events: &mut Vec<Event>) -> bool {
        for attempt in 0..ERRORS_PER_TICK {
            match session.poll(now, events) {
                Ok(()) => {
                    self.failed = 0;
                    return true;
                }
                Err(e) => {
                    self.errors += 1;
                    self.last = Some(e);
                    // Announcing may be what fails (no route for multicast).
                    if attempt == ERRORS_PER_TICK / 2 {
                        session.stop_advertising();
                    }
                }
            }
        }
        self.failed += 1;
        self.failed < FAILED_TICKS
    }
}

/// Where to listen. [`Config::default`] is for play; tests use
/// [`Discovery::local`] on a port of their own.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// The host's address; if the port is taken another one is used.
    pub bind: SocketAddrV4,
    pub discovery: Discovery,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DEFAULT_PORT),
            discovery: Discovery::default(),
        }
    }
}

/// A race the game should build.
#[derive(Clone, Debug)]
pub struct RaceStart {
    /// For [`f1_core::world::World::new_net`].
    pub setup: NetSetup,
    /// Track, laps, grip, invulnerability and the rest of the room settings.
    pub cfg: RoomCfg,
}

#[derive(Clone, Debug)]
pub enum NetEvent {
    Start(Box<RaceStart>),
    /// The host ended the race; go back to the lobby.
    RaceEnded,
    /// The room is gone; go back to the menu.
    HostLeft,
    /// The host's finishing order.
    Results(Vec<ResultRow>),
    /// A new chat line.
    Chat(Chat),
}

/// Ordered messages waiting for one peer, and the chunks received from it.
#[derive(Default)]
struct Link {
    out: VecDeque<Vec<u8>>,
    inbox: Assembler,
}

impl Link {
    fn queue(&mut self, msg: &Msg) {
        self.out.extend(chunks(msg));
    }

    /// Send what the engine accepts; the rest waits. False if hopeless.
    fn flush(&mut self, session: &mut Session, peer: PeerId) -> bool {
        while let Some(packet) = self.out.front() {
            if session.send(peer, Channel::Ordered, packet).is_err() {
                break;
            }
            self.out.pop_front();
        }
        self.out.len() <= OUTBOX
    }
}

struct Guest {
    peer: PeerId,
    link: Link,
    since: u64,
    /// Start of the second being counted, and what arrived in it.
    window: u64,
    messages: u32,
    said: u32,
}

struct Hosting {
    session: Session,
    name: String,
    address: String,
    guests: Vec<Guest>,
    next_race: u32,
    race_began: u64,
    warmed: bool,
    lobby_sent: u64,
    dirty: bool,
    health: Health,
    /// The room's advertised id, and when to try advertising again.
    ad: u64,
    advertise_at: u64,
}

struct Joined {
    session: Session,
    server: Option<PeerId>,
    link: Link,
    me: u32,
    welcomed: bool,
    since: u64,
    name: String,
    /// Shared clock minus ours (ms).
    offset: f64,
    /// `(round trip, offset)` of recent pings.
    samples: VecDeque<(f64, f64)>,
    pinged: u64,
    /// A loaded scene to report once the clock is known.
    loaded: Option<u32>,
    /// A race left here that the host may not have heard of yet.
    left: Option<u32>,
    health: Health,
    /// A changed profile waiting for its turn.
    profile_due: Option<WireProfile>,
    profile_sent: u64,
}

enum Role {
    Idle,
    Host(Box<Hosting>),
    Client(Box<Joined>),
}

#[derive(Default)]
struct Parts {
    seq: u32,
    got: Vec<Option<Vec<u8>>>,
}

/// What both ends know about the room.
#[derive(Default)]
struct State {
    members: Vec<WireMember>,
    cfg: RoomCfg,
    race: Option<WireRace>,
    chat: VecDeque<Chat>,
    snaps: HashMap<u32, Snapshot>,
    parts: HashMap<u32, Parts>,
}

impl State {
    fn member(&mut self, peer: u32) -> Option<&mut WireMember> {
        self.members.iter_mut().find(|m| m.peer == peer)
    }

    fn say(&mut self, name: String, text: String) {
        self.chat.push_back(Chat { name, text });
        while self.chat.len() > CHAT_KEPT {
            self.chat.pop_front();
        }
    }

    fn net_race(&self) -> Option<NetRace> {
        let r = self.race.as_ref()?;
        Some(NetRace {
            id: r.id,
            players: r
                .players
                .iter()
                .map(|&(peer, slot, grid)| NetPlayer { peer, slot, grid })
                .collect(),
            sd: r.sd,
            go: r.go,
            cfg: r
                .cfg
                .net(VehicleId::from_key(&r.host_car).unwrap_or(VehicleId::F1)),
        })
    }

    fn profiles(&self) -> Vec<(u32, NetProfile)> {
        self.members
            .iter()
            .map(|m| (m.peer, m.profile.profile(m.peer)))
            .collect()
    }

    fn connected(&self) -> Vec<u32> {
        self.members.iter().map(|m| m.peer).collect()
    }

    fn present(&self) -> Vec<u32> {
        let id = self.race.as_ref().map(|r| r.id);
        self.members
            .iter()
            .filter(|m| Some(m.race) == id)
            .map(|m| m.peer)
            .collect()
    }

    /// Collect a snapshot part; the whole, checked snapshot when complete.
    fn part(
        &mut self,
        from: u32,
        seq: u32,
        index: u8,
        count: u8,
        bytes: &[u8],
    ) -> Option<Snapshot> {
        let p = self.parts.entry(from).or_default();
        if seq != p.seq || p.got.len() != usize::from(count) {
            if seq < p.seq {
                return None;
            }
            p.seq = seq;
            p.got = vec![None; count.into()];
        }
        *p.got.get_mut(usize::from(index))? = Some(bytes.to_vec());
        if p.got.iter().any(Option::is_none) {
            return None;
        }
        let body: Vec<u8> = p.got.drain(..).flatten().flatten().collect();
        let s = wire::snap_decode(&body).ok()?;
        (self.race.as_ref().map(|r| r.id) == Some(s.race)).then_some(s)
    }

    fn store(&mut self, from: u32, s: Snapshot) -> bool {
        let newer = self.snaps.get(&from).is_none_or(|old| s.t > old.t);
        if newer {
            self.snaps.insert(from, s);
        }
        newer
    }

    fn clear_race(&mut self) {
        self.race = None;
        self.snaps.clear();
        self.parts.clear();
        for m in &mut self.members {
            m.race = 0;
            m.loaded = false;
        }
    }
}

fn send_snap(session: &mut Session, peer: PeerId, from: u32, seq: u32, s: &Snapshot) {
    let parts = wire::snap_parts(s);
    let count = parts.len() as u8;
    for (index, bytes) in parts.iter().enumerate() {
        let packet = Fast::Snap {
            from,
            seq,
            index: index as u8,
            count,
            bytes,
        }
        .encode();
        // A lost or refused part is replaced by the next snapshot.
        let _ = session.send(peer, Channel::Latest, &packet);
    }
}

fn protocol() -> Protocol {
    protocol_of(VERSION)
}

fn protocol_of(version: u16) -> Protocol {
    Protocol::new("f1-circuit-racer", version).expect("fixed, valid name")
}

/// The other protocol versions whose rooms are listed, only to say that they
/// are different.
fn other_versions() -> impl Iterator<Item = u16> {
    (1..=VERSION + 3).filter(|&v| v != VERSION)
}

/// A number that differs between runs, for connection attempts and seeds.
fn entropy() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
        | 1
}

/// The address others on the network can reach, without sending anything.
fn lan_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 168, 0, 1), 9)).ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn bytes_of(s: &str, max: usize) -> String {
    let mut s = s.to_string();
    while s.len() > max {
        s.pop();
    }
    s
}

pub struct Net {
    config: Config,
    now: u64,
    role: Role,
    browser: Option<Browser>,
    /// Listeners for rooms of other versions.
    others: Vec<(u16, Browser)>,
    state: State,
    profile: NetProfile,
    notice: Option<String>,
    events: Vec<NetEvent>,
    seq: u32,
}

impl Net {
    pub fn new(config: Config, profile: NetProfile) -> Self {
        Self {
            config,
            now: 0,
            role: Role::Idle,
            browser: None,
            others: Vec::new(),
            state: State::default(),
            profile,
            notice: None,
            events: Vec::new(),
            seq: 0,
        }
    }

    /// Call when the player's name, car, look or settings change.
    pub fn set_profile(&mut self, profile: NetProfile) {
        self.profile = profile;
        self.publish_profile();
    }

    /// Hosting, joining or in a room.
    pub fn active(&self) -> bool {
        !matches!(self.role, Role::Idle)
    }

    /// This player's number, once in a room.
    pub fn me(&self) -> Option<u32> {
        match &self.role {
            Role::Host(_) => Some(HOST),
            Role::Client(c) if c.welcomed => Some(c.me),
            _ => None,
        }
    }

    /// The host's clock in ms, as used by snapshots and the start.
    pub fn shared_now(&self) -> f64 {
        self.now as f64
            + match &self.role {
                Role::Client(c) => c.offset,
                _ => 0.,
            }
    }

    /// The race this player is in.
    pub fn racing(&mut self) -> Option<u32> {
        let id = self.state.race.as_ref()?.id;
        let me = self.me()?;
        (self.state.member(me)?.race == id).then_some(id)
    }

    /// The set-up of the current race.
    pub fn setup(&mut self) -> Option<NetSetup> {
        self.racing()?;
        Some(NetSetup {
            me: self.me()?,
            host: HOST,
            race: self.state.net_race()?,
            now: self.shared_now(),
            profiles: self.state.profiles().into_iter().collect(),
            connected: self.state.connected(),
            present: self.state.present(),
        })
    }

    /// The input of [`f1_core::world::World::net_update`] for this frame.
    pub fn frame(&mut self) -> Option<NetFrame> {
        self.racing()?;
        let mut packets: Vec<(u32, Snapshot)> = self
            .state
            .snaps
            .iter()
            .map(|(&p, s)| (p, s.clone()))
            .collect();
        packets.sort_by_key(|p| p.0);
        Some(NetFrame {
            now: self.shared_now(),
            host: HOST,
            race: self.state.net_race(),
            profiles: self.state.profiles(),
            connected: self.state.connected(),
            present: self.state.present(),
            packets,
        })
    }

    /// Advance an online world by `dt` seconds of real time, in pieces no
    /// longer than a frame of the original, so that a slow or stalled player
    /// keeps to the shared clock.
    pub fn advance(&mut self, world: &mut World, dt: f64) {
        let mut left = dt.clamp(0., CATCH_UP);
        while left > 1e-9 {
            let Some(frame) = self.frame() else { break };
            let step = left.min(0.05);
            world.net_update(step, frame);
            left -= step;
        }
    }

    /// Send my `World::snap()`; about every 40 ms while racing.
    pub fn send_snapshot(&mut self, snap: &Snapshot) {
        if self.racing().is_none() {
            return;
        }
        self.seq += 1;
        match &mut self.role {
            Role::Host(h) => {
                let present = self.state.present();
                for g in &h.guests {
                    if present.contains(&(g.peer + 1)) {
                        send_snap(&mut h.session, g.peer, HOST, self.seq, snap);
                    }
                }
            }
            Role::Client(c) => {
                if let Some(server) = c.server {
                    send_snap(&mut c.session, server, c.me, self.seq, snap);
                }
            }
            Role::Idle => {}
        }
    }

    /// The scene of the race is built.
    pub fn loaded(&mut self) {
        let Some(id) = self.racing() else { return };
        match &mut self.role {
            Role::Host(_) => {
                if let Some(m) = self.state.member(HOST) {
                    m.loaded = true;
                }
            }
            Role::Client(c) => c.loaded = Some(id),
            Role::Idle => {}
        }
    }

    /// The host's world says `net_warmup_done()`, or the warm-up was skipped.
    pub fn warmup_done(&mut self) {
        if let Role::Host(h) = &mut self.role {
            h.warmed = true;
        }
    }

    /// Back to the lobby. For the host this ends the race for everyone.
    pub fn leave_race(&mut self) {
        let Some(id) = self.racing() else { return };
        match &mut self.role {
            Role::Host(h) => {
                self.state.clear_race();
                for g in &mut h.guests {
                    g.link.queue(&Msg::Left(id));
                }
                h.dirty = true;
            }
            Role::Client(c) => {
                c.link.queue(&Msg::Left(id));
                c.loaded = None;
                c.left = Some(id);
                let me = c.me;
                if let Some(m) = self.state.member(me) {
                    m.race = 0;
                }
            }
            Role::Idle => {}
        }
    }

    /// The host announces the finishing order.
    pub fn report_results(&mut self, rows: Vec<ResultRow>) {
        let Some(race) = self.racing() else { return };
        if let Role::Host(h) = &mut self.role {
            let rows: Vec<_> = rows.into_iter().take(32).collect();
            for g in &mut h.guests {
                g.link.queue(&Msg::Results {
                    race,
                    rows: rows.clone(),
                });
            }
            self.events.push(NetEvent::Results(rows));
        }
    }

    /// The state of the connection in one line, for logs.
    pub fn diagnostics(&self) -> String {
        let (role, session, health, extra) = match &self.role {
            Role::Idle => return format!("idle, now {}", self.now),
            Role::Host(h) => ("host", &h.session, &h.health, h.guests.len().to_string()),
            Role::Client(c) => (
                "client",
                &c.session,
                &c.health,
                format!(
                    "server {:?} welcomed {} since {}",
                    c.server, c.welcomed, c.since
                ),
            ),
        };
        format!(
            "{role} {extra} now {} peers {:?} errors {} ({:?}) {:?}",
            self.now,
            session.connected().collect::<Vec<_>>(),
            health.errors,
            health.last,
            session.stats(),
        )
    }

    /// Receive and send. `now_ms` is a clock that never goes back.
    pub fn poll(&mut self, now_ms: u64) -> Vec<NetEvent> {
        self.now = self.now.max(now_ms);
        match self.role {
            Role::Idle => {
                if let Some(b) = &mut self.browser {
                    let _ = b.poll(self.now);
                }
                for (_, b) in &mut self.others {
                    let _ = b.poll(self.now);
                }
            }
            Role::Host(_) => self.poll_host(),
            Role::Client(_) => self.poll_client(),
        }
        std::mem::take(&mut self.events)
    }

    fn drop_room(&mut self, notice: Option<&str>) {
        self.role = Role::Idle;
        self.state = State::default();
        if let Some(n) = notice {
            self.notice = Some(n.into());
        }
    }

    fn publish_profile(&mut self) {
        let profile = WireProfile::new(&self.profile).clean();
        let me = self.me();
        if self
            .state
            .members
            .iter()
            .any(|m| Some(m.peer) == me && m.profile == profile)
        {
            return;
        }
        match &mut self.role {
            Role::Host(h) => {
                if let Some(m) = self.state.member(HOST) {
                    m.profile = profile;
                    h.dirty = true;
                }
            }
            Role::Client(c) if c.welcomed => c.profile_due = Some(profile),
            _ => {}
        }
    }

    fn start_event(&mut self) {
        let cfg = self.state.race.as_ref().map(|r| r.cfg.clone());
        if let (Some(setup), Some(cfg)) = (self.setup(), cfg) {
            self.events
                .push(NetEvent::Start(Box::new(RaceStart { setup, cfg })));
        }
    }

    fn poll_host(&mut self) {
        let Role::Host(h) = &mut self.role else {
            return;
        };
        let now = self.now;
        let mut events = Vec::new();
        if !h.health.poll(&mut h.session, now, &mut events) {
            self.drop_room(Some("네트워크 오류로 방을 닫았어요"));
            return;
        }
        if h.session.room_mut().is_none() && now >= h.advertise_at {
            h.advertise_at = now + 5000;
            if let Ok(ad) = Ad::new(h.ad, &h.name) {
                let _ = h.session.advertise(self.config.discovery, ad);
                h.dirty = true;
            }
        }
        let mut kick = Vec::new();
        for event in events {
            match event {
                Event::Connected { peer, .. } => h.guests.push(Guest {
                    peer,
                    link: Link::default(),
                    since: now,
                    window: now,
                    messages: 0,
                    said: 0,
                }),
                Event::Disconnected { peer, .. } => {
                    h.guests.retain(|g| g.peer != peer);
                    self.state.members.retain(|m| m.peer != peer + 1);
                    self.state.snaps.remove(&(peer + 1));
                    self.state.parts.remove(&(peer + 1));
                    h.dirty = true;
                }
                Event::Message {
                    peer,
                    channel: Channel::Latest,
                    data,
                } => {
                    let id = peer + 1;
                    if self.state.member(id).is_none() {
                        continue;
                    }
                    match Fast::decode(&data) {
                        Ok(Fast::Ping { at, rtt }) => {
                            let pong = Fast::Pong {
                                at,
                                host: now as f64,
                            };
                            let _ = h.session.send(peer, Channel::Latest, &pong.encode());
                            if let Some(m) = self.state.member(id) {
                                m.ping = (rtt > 0).then_some(rtt.min(9999));
                            }
                        }
                        // The sender named in the packet is not trusted.
                        Ok(Fast::Snap {
                            seq,
                            index,
                            count,
                            bytes,
                            ..
                        }) => {
                            let Some(s) = self.state.part(id, seq, index, count, bytes) else {
                                continue;
                            };
                            if s.t > now as f64 + 4000. {
                                continue;
                            }
                            let present = self.state.present();
                            if present.contains(&id) && self.state.store(id, s) {
                                let s = &self.state.snaps[&id];
                                for g in &h.guests {
                                    if g.peer != peer && present.contains(&(g.peer + 1)) {
                                        send_snap(&mut h.session, g.peer, id, seq, s);
                                    }
                                }
                            }
                        }
                        _ => kick.push(peer),
                    }
                }
                Event::Message { peer, data, .. } => {
                    let Some(g) = h.guests.iter_mut().find(|g| g.peer == peer) else {
                        continue;
                    };
                    let msg = match g.link.inbox.push(&data) {
                        Ok(Some(msg)) => msg,
                        Ok(None) => continue,
                        Err(_) => {
                            kick.push(peer);
                            continue;
                        }
                    };
                    let id = peer + 1;
                    let joined = self.state.members.iter().any(|m| m.peer == id);
                    // A flood of messages is an attack or a broken peer.
                    if now >= g.window + 1000 {
                        g.window = now;
                        g.messages = 0;
                        g.said = 0;
                    }
                    g.messages += 1;
                    if g.messages > MESSAGES_PER_SECOND {
                        kick.push(peer);
                        continue;
                    }
                    match msg {
                        Msg::Hello { version, profile } if !joined => {
                            if version != VERSION {
                                g.link.queue(&Msg::Refused(
                                    "게임 버전이 달라서 들어갈 수 없어요".into(),
                                ));
                                continue;
                            }
                            let used: Vec<u8> = self.state.members.iter().map(|m| m.slot).collect();
                            let Some(slot) = (0..MAX_PLAYERS as u8).find(|s| !used.contains(s))
                            else {
                                g.link.queue(&Msg::Refused("방이 꽉 찼어요".into()));
                                continue;
                            };
                            self.state.members.push(WireMember {
                                peer: id,
                                slot,
                                profile: profile.clean(),
                                ready: false,
                                race: 0,
                                loaded: false,
                                ping: None,
                            });
                            g.link.queue(&Msg::Welcome {
                                you: id,
                                room: h.name.clone(),
                            });
                            h.dirty = true;
                            // Join a race that is under way, without a grid slot.
                            if let Some(race) = &mut self.state.race {
                                race.players.retain(|p| p.1 != slot && p.0 != id);
                                race.players.push((id, slot, 0));
                                let race = race.clone();
                                if let Some(m) = self.state.member(id) {
                                    m.race = race.id;
                                }
                                for other in &mut h.guests {
                                    if other.peer == peer {
                                        continue;
                                    }
                                    other.link.queue(&Msg::Start(race.clone()));
                                }
                                // The newcomer needs the members first.
                                if let Some(g) = h.guests.iter_mut().find(|g| g.peer == peer) {
                                    g.link.queue(&Msg::Lobby {
                                        members: self.state.members.clone(),
                                        cfg: self.state.cfg.clone(),
                                    });
                                    g.link.queue(&Msg::Start(race));
                                }
                            }
                        }
                        Msg::Profile(p) if joined => {
                            if let Some(m) = self.state.member(id) {
                                m.profile = p.clean();
                                h.dirty = true;
                            }
                        }
                        Msg::Ready(on) if joined => {
                            if let Some(m) = self.state.member(id) {
                                m.ready = on;
                                h.dirty = true;
                            }
                        }
                        Msg::Loaded(race) if joined => {
                            if let Some(m) = self.state.member(id).filter(|m| m.race == race) {
                                m.loaded = true;
                                if let Some(go) = self.state.race.as_ref().and_then(|r| r.go) {
                                    g.link.queue(&Msg::Go { race, go });
                                }
                            }
                        }
                        Msg::Left(race) if joined => {
                            if let Some(m) = self.state.member(id).filter(|m| m.race == race) {
                                m.race = 0;
                                m.loaded = false;
                                m.ready = false;
                                self.state.snaps.remove(&id);
                                h.dirty = true;
                            }
                        }
                        Msg::Say(t) if joined => {
                            g.said += 1;
                            if g.said > CHATS_PER_SECOND {
                                continue;
                            }
                            let t = wire::text(&t, 60);
                            let name = self
                                .state
                                .member(id)
                                .map(|m| m.profile.name().to_string())
                                .unwrap_or_default();
                            if !t.is_empty() {
                                self.state.say(name.clone(), t.clone());
                                self.events.push(NetEvent::Chat(Chat {
                                    name: name.clone(),
                                    text: t.clone(),
                                }));
                                for g in &mut h.guests {
                                    g.link.queue(&Msg::Chat {
                                        name: name.clone(),
                                        text: t.clone(),
                                    });
                                }
                            }
                        }
                        _ => kick.push(peer),
                    }
                }
            }
        }
        // Peers that never introduced themselves.
        for g in &h.guests {
            if now > g.since + JOIN_MS && !self.state.members.iter().any(|m| m.peer == g.peer + 1) {
                kick.push(g.peer);
            }
        }
        if let Some(race) = &mut self.state.race {
            if race.go.is_none() {
                let id = race.id;
                let loaded = self.state.members.iter().all(|m| m.race != id || m.loaded);
                let waited = now.saturating_sub(h.race_began);
                let ready = if race.cfg.warmup {
                    (loaded && h.warmed) || waited > WARMUP_MS
                } else {
                    loaded || waited > LOAD_MS
                };
                if ready {
                    let go = now as f64 + 900.;
                    race.go = Some(go);
                    for g in &mut h.guests {
                        g.link.queue(&Msg::Go { race: id, go });
                    }
                }
            }
        }
        if (h.dirty && now >= h.lobby_sent + 50) || now >= h.lobby_sent + LOBBY_MS {
            let changed = std::mem::take(&mut h.dirty);
            h.lobby_sent = now;
            let msg = Msg::Lobby {
                members: self.state.members.clone(),
                cfg: self.state.cfg.clone(),
            };
            for g in &mut h.guests {
                // Do not pile up unchanged news behind a slow peer.
                let joined = self.state.members.iter().any(|m| m.peer == g.peer + 1);
                if joined && (g.link.out.is_empty() || changed && g.link.out.len() < 64) {
                    g.link.queue(&msg);
                }
            }
            let meta = serde_json::json!({
                "track": self.state.cfg.track,
                "free": self.state.cfg.free,
                "players": self.state.members.len(),
                "racing": self.state.race.is_some(),
                "host": self.state.members.first().map_or("", |m| m.profile.name()),
            });
            if let (Some(ad), Ok(meta)) = (h.session.room_mut(), serde_json::to_vec(&meta)) {
                let _ = ad.set_metadata(&meta);
            }
        }
        for g in &mut h.guests {
            if !g.link.flush(&mut h.session, g.peer) {
                kick.push(g.peer);
            }
        }
        // The engine reports the peers it drops on request itself.
        kick.sort_unstable();
        kick.dedup();
        for peer in kick {
            let _ = h.session.disconnect(peer);
            h.guests.retain(|g| g.peer != peer);
            self.state.members.retain(|m| m.peer != peer + 1);
            self.state.snaps.remove(&(peer + 1));
            h.dirty = true;
        }
    }

    fn poll_client(&mut self) {
        let Role::Client(c) = &mut self.role else {
            return;
        };
        let now = self.now;
        let mut events = Vec::new();
        if !c.health.poll(&mut c.session, now, &mut events) {
            self.drop_room(Some("네트워크 오류로 방에서 나왔어요"));
            return;
        }
        let mut start = false;
        let mut gone = None;
        for event in events {
            match event {
                Event::Connected { peer, .. } => {
                    c.server = Some(peer);
                    let profile = WireProfile::new(&self.profile).clean();
                    c.link.queue(&Msg::Hello {
                        version: VERSION,
                        profile,
                    });
                }
                Event::Disconnected { reason, .. } => {
                    gone = Some(match reason {
                        Disconnect::ServerFull => "방이 꽉 찼어요",
                        _ if !c.welcomed => "방에 들어가지 못했어요. 게임 버전이 같은지 확인하세요",
                        _ => "방장이 나갔어요",
                    });
                }
                Event::Message {
                    channel: Channel::Latest,
                    data,
                    ..
                } => match Fast::decode(&data) {
                    Ok(Fast::Pong { at, host }) => {
                        let rtt = (now as f64 - at).max(0.);
                        c.samples.push_back((rtt, host + rtt / 2. - now as f64));
                        while c.samples.len() > 24 {
                            c.samples.pop_front();
                        }
                        // The quickest answers measure the clock best.
                        let mut best: Vec<_> = c.samples.iter().copied().collect();
                        best.sort_by(|a, b| a.0.total_cmp(&b.0));
                        best.truncate(5);
                        c.offset = best.iter().map(|x| x.1).sum::<f64>() / best.len() as f64;
                    }
                    Ok(Fast::Snap {
                        from,
                        seq,
                        index,
                        count,
                        bytes,
                    }) if from != c.me && self.state.members.iter().any(|m| m.peer == from) => {
                        if let Some(s) = self.state.part(from, seq, index, count, bytes) {
                            self.state.store(from, s);
                        }
                    }
                    _ => {}
                },
                Event::Message { data, .. } => {
                    let msg = match c.link.inbox.push(&data) {
                        Ok(Some(msg)) => msg,
                        Ok(None) => continue,
                        Err(_) => {
                            gone = Some("잘못된 데이터를 받아 방에서 나왔어요");
                            continue;
                        }
                    };
                    match msg {
                        Msg::Welcome { you, room } => {
                            c.me = you;
                            c.welcomed = true;
                            c.name = wire::text(&room, 24);
                        }
                        Msg::Refused(why) => {
                            self.notice = Some(wire::text(&why, 60));
                            gone = Some("");
                        }
                        Msg::Lobby { mut members, cfg } => {
                            members.truncate(MAX_PLAYERS);
                            for m in &mut members {
                                m.profile = m.profile.clean();
                                m.slot = m.slot.min(MAX_PLAYERS as u8 - 1);
                                if m.peer == c.me && Some(m.race) == c.left {
                                    m.race = 0;
                                }
                            }
                            self.state.members = members;
                            self.state.cfg = cfg.clean();
                        }
                        Msg::Chat { name, text } => {
                            let (name, text) = (wire::text(&name, 10), wire::text(&text, 60));
                            self.events.push(NetEvent::Chat(Chat {
                                name: name.clone(),
                                text: text.clone(),
                            }));
                            self.state.say(name, text);
                        }
                        Msg::Start(mut r) => {
                            r.players.truncate(MAX_PLAYERS);
                            r.players
                                .retain(|p| usize::from(p.1) < MAX_PLAYERS && p.2 <= 40);
                            r.cfg = r.cfg.clean();
                            r.sd = if r.sd.is_finite() {
                                r.sd.clamp(0., 1.)
                            } else {
                                0.
                            };
                            r.go = r.go.filter(|g| g.is_finite());
                            let new = self.state.race.as_ref().map(|o| o.id) != Some(r.id);
                            if new {
                                self.state.clear_race();
                                c.loaded = None;
                            }
                            for m in &mut self.state.members {
                                if r.players.iter().any(|p| p.0 == m.peer) {
                                    m.race = r.id;
                                }
                            }
                            start |= new && r.players.iter().any(|p| p.0 == c.me);
                            self.state.race = Some(r);
                        }
                        Msg::Go { race, go } => {
                            if let Some(r) = &mut self.state.race {
                                if r.id == race && go.is_finite() {
                                    r.go = Some(go);
                                }
                            }
                        }
                        Msg::Left(race) => {
                            if self.state.race.as_ref().is_some_and(|r| r.id == race) {
                                self.state.clear_race();
                                c.loaded = None;
                                start = false;
                                self.events.push(NetEvent::RaceEnded);
                            }
                        }
                        Msg::Results { race, mut rows } => {
                            if self.state.race.as_ref().is_some_and(|r| r.id == race) {
                                rows.truncate(32);
                                for row in &mut rows {
                                    row.name = wire::text(&row.name, 10);
                                    row.time = if row.time.is_finite() {
                                        row.time.clamp(0., 86_400.)
                                    } else {
                                        0.
                                    };
                                }
                                self.events.push(NetEvent::Results(rows));
                            }
                        }
                        _ => gone = Some("잘못된 데이터를 받아 방에서 나왔어요"),
                    }
                }
            }
        }
        if !c.welcomed && now > c.since + JOIN_MS {
            gone = Some("방을 찾을 수 없어요");
        }
        if let Some(server) = c.server {
            if now >= c.pinged + PING_MS || (c.samples.len() < 5 && now >= c.pinged + 50) {
                c.pinged = now;
                let ping = Fast::Ping {
                    at: now as f64,
                    rtt: c.samples.back().map_or(0, |s| s.0.max(1.) as u32),
                };
                let _ = c.session.send(server, Channel::Latest, &ping.encode());
            }
            if c.samples.len() >= 3 {
                if let Some(race) = c.loaded.take() {
                    c.link.queue(&Msg::Loaded(race));
                }
            }
            if now >= c.profile_sent + PROFILE_MS {
                if let Some(p) = c.profile_due.take() {
                    c.profile_sent = now;
                    c.link.queue(&Msg::Profile(p));
                }
            }
            if !c.link.flush(&mut c.session, server) {
                gone = Some("연결이 너무 느려 방에서 나왔어요");
            }
        }
        if let Some(why) = gone {
            let welcomed = c.welcomed;
            self.drop_room((!why.is_empty()).then_some(why));
            if welcomed {
                self.events.push(NetEvent::HostLeft);
            }
            return;
        }
        if start {
            self.start_event();
        }
    }

    fn open(&mut self, session: Session) {
        self.state = State::default();
        self.role = Role::Client(Box::new(Joined {
            session,
            server: None,
            link: Link::default(),
            me: 0,
            welcomed: false,
            since: self.now,
            name: String::new(),
            offset: 0.,
            samples: VecDeque::new(),
            pinged: 0,
            loaded: None,
            left: None,
            health: Health::default(),
            profile_due: None,
            profile_sent: 0,
        }));
    }
}

impl LanBackend for Net {
    fn rooms(&mut self) -> Vec<Room> {
        if self.browser.is_none() {
            self.browser = Browser::listen(protocol(), self.config.discovery).ok();
            self.others = other_versions()
                .filter_map(|v| {
                    let b = Browser::listen(protocol_of(v), self.config.discovery);
                    b.ok().map(|b| (v, b))
                })
                .collect();
        }
        let Some(b) = &self.browser else {
            return Vec::new();
        };
        let same = b.rooms().iter().map(|r| (None, r));
        let other = self.others.iter().flat_map(|(v, b)| {
            let newer = Some(*v > VERSION);
            b.rooms().iter().map(move |r| (newer, r))
        });
        same.chain(other)
            .map(|(newer, r)| {
                let meta: serde_json::Value =
                    serde_json::from_slice(r.room.metadata()).unwrap_or_default();
                Room {
                    id: format!("{}#{}", r.address, r.room.id()),
                    name: wire::text(r.room.name(), 24),
                    host: wire::text(meta["host"].as_str().unwrap_or(""), 10),
                    track: wire::text(meta["track"].as_str().unwrap_or("spa"), 24),
                    free: meta["free"].as_bool().unwrap_or(false),
                    players: meta["players"].as_u64().unwrap_or(1).min(8) as usize,
                    racing: meta["racing"].as_bool().unwrap_or(false),
                    newer,
                }
            })
            .collect()
    }

    fn lobby(&self) -> Option<Lobby> {
        let (name, address, me, am_host) = match &self.role {
            Role::Host(h) => (h.name.clone(), h.address.clone(), HOST, true),
            Role::Client(c) if c.welcomed => (c.name.clone(), String::new(), c.me, false),
            _ => return None,
        };
        let cfg = &self.state.cfg;
        let race = self.state.race.as_ref().map(|r| r.id);
        Some(Lobby {
            name,
            address,
            members: self
                .state
                .members
                .iter()
                .map(|m| Member {
                    name: m.profile.name().into(),
                    color: m.profile.colour(),
                    car: m.profile.car().into(),
                    me: m.peer == me,
                    host: m.peer == HOST,
                    ready: m.ready,
                    racing: Some(m.race) == race,
                    ping_ms: m.ping,
                })
                .collect(),
            cfg: NetCfg {
                m: if cfg.free { "free" } else { "race" }.into(),
                l: cfg.laps,
                ai: cfg.ai,
                sk: cfg.skill,
                kl: cfg.klass.clone(),
                gr: cfg.grip.clone(),
                god: cfg.god,
                weather: cfg.weather.clone(),
                tun: cfg.tun,
                warmup: cfg.warmup,
                tyre_sim: cfg.tyre_sim,
            },
            track: cfg.track.clone(),
            am_host,
            am_ready: self.state.members.iter().any(|m| m.peer == me && m.ready),
            racing: race.is_some(),
            chat: self.state.chat.iter().cloned().collect(),
        })
    }

    fn host(&mut self, nick: &str, room: &str) {
        self.profile.pilot.name = wire::text(nick, 10);
        let bind = self.config.bind;
        let clients = MAX_PLAYERS as u16 - 1;
        let session = Session::host(bind, protocol(), clients)
            .or_else(|_| Session::host(SocketAddrV4::new(*bind.ip(), 0), protocol(), clients));
        let Ok(mut session) = session else {
            self.notice = Some("방을 만들 수 없어요. 네트워크를 확인하세요".into());
            return;
        };
        let mut name = bytes_of(&wire::text(room, 24), 96);
        if name.trim().is_empty() {
            name = format!("{} 님의 방", self.profile.pilot.name);
        }
        let port = session.local_addr().map_or(0, |a| a.port());
        let ip = if self.config.discovery.interface.is_loopback() {
            Some(Ipv4Addr::LOCALHOST)
        } else {
            lan_ip()
        };
        let address = ip.map_or_else(String::new, |ip| format!("{ip}:{port}"));
        let id = entropy();
        let ad = Ad::new(id, &name);
        if ad.is_ok_and(|ad| session.advertise(self.config.discovery, ad).is_err()) {
            self.notice = Some("방 목록에 알리지 못했어요. 주소로 접속하게 하세요".into());
        }
        self.browser = None;
        self.others.clear();
        self.state = State {
            cfg: self.state.cfg.clone(),
            ..State::default()
        };
        self.state.members.push(WireMember {
            peer: HOST,
            slot: 0,
            profile: WireProfile::new(&self.profile).clean(),
            ready: true,
            race: 0,
            loaded: false,
            ping: None,
        });
        self.role = Role::Host(Box::new(Hosting {
            session,
            name,
            address,
            guests: Vec::new(),
            next_race: 1,
            race_began: 0,
            warmed: false,
            lobby_sent: 0,
            dirty: true,
            health: Health::default(),
            ad: id,
            advertise_at: self.now + 5000,
        }));
    }

    fn join(&mut self, nick: &str, id: &str) {
        self.profile.pilot.name = wire::text(nick, 10);
        let key = id.split_once('#').and_then(|(a, i)| {
            Some(RoomKey {
                address: a.parse().ok()?,
                id: i.parse().ok()?,
            })
        });
        let session = key.and_then(|k| Session::join(k, protocol(), entropy(), self.now).ok());
        match session {
            Some(s) => self.open(s),
            None => self.notice = Some("방을 찾을 수 없어요".into()),
        }
    }

    fn connect(&mut self, nick: &str, address: &str) {
        self.profile.pilot.name = wire::text(nick, 10);
        let a = address.trim();
        let address = a
            .parse::<SocketAddrV4>()
            .ok()
            .or_else(|| Some(SocketAddrV4::new(a.parse().ok()?, DEFAULT_PORT)));
        let session =
            address.and_then(|a| Session::connect(a, protocol(), entropy(), self.now).ok());
        match session {
            Some(s) => self.open(s),
            None => self.notice = Some("주소를 확인하세요. 예: 192.168.0.5".into()),
        }
    }

    fn leave(&mut self) {
        // Say goodbye so that nobody has to wait for a time-out.
        match &mut self.role {
            Role::Host(h) => {
                let peers: Vec<PeerId> = h.session.connected().collect();
                for p in peers {
                    let _ = h.session.disconnect(p);
                }
            }
            Role::Client(c) => {
                if let Some(s) = c.server {
                    let _ = c.session.disconnect(s);
                }
            }
            Role::Idle => {}
        }
        self.drop_room(None);
    }

    fn set_config(&mut self, track: &str, c: &NetCfg) {
        let Role::Host(h) = &mut self.role else {
            return;
        };
        let cfg = RoomCfg {
            track: track.into(),
            free: c.m == "free",
            laps: c.l,
            ai: c.ai,
            skill: c.sk,
            klass: c.kl.clone(),
            grip: c.gr.clone(),
            god: c.god,
            tun: c.tun,
            tyre_sim: c.tyre_sim,
            warmup: c.warmup,
            weather: c.weather.clone(),
        };
        // `clean` turns the warm-up off for free driving; keep the choice.
        let warmup = cfg.warmup;
        let mut cfg = cfg.clean();
        cfg.warmup = warmup;
        if cfg != self.state.cfg {
            self.state.cfg = cfg;
            h.dirty = true;
        }
    }

    fn set_car(&mut self, car: &str) {
        if let Some(car) = VehicleId::from_key(car) {
            if car != self.profile.car {
                self.profile.car = car;
                self.publish_profile();
            }
        }
    }

    fn set_ready(&mut self, ready: bool) {
        if let Role::Client(c) = &mut self.role {
            c.link.queue(&Msg::Ready(ready));
        }
    }

    fn start(&mut self) {
        let Role::Host(h) = &mut self.role else {
            return;
        };
        // While a race runs this starts everyone over.
        // Grid positions are shuffled by the host.
        let mut seed = entropy();
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let joined = self.state.members.clone();
        let mut grid: Vec<u32> = (1..=joined.len() as u32).collect();
        for i in (1..grid.len()).rev() {
            grid.swap(i, (next() % (i as u64 + 1)) as usize);
        }
        let host_car = self.profile.car.key().to_string();
        let race = WireRace {
            id: h.next_race,
            players: joined
                .iter()
                .zip(grid)
                .map(|(m, g)| (m.peer, m.slot, g))
                .collect(),
            sd: (next() % 1_000_000) as f64 / 1e6,
            go: None,
            cfg: self.state.cfg.clean(),
            host_car,
        };
        h.next_race += 1;
        h.race_began = self.now;
        h.warmed = false;
        h.dirty = true;
        self.state.clear_race();
        for m in &mut self.state.members {
            m.race = race.id;
        }
        let msg = Msg::Lobby {
            members: self.state.members.clone(),
            cfg: self.state.cfg.clone(),
        };
        for g in &mut h.guests {
            g.link.queue(&msg);
            g.link.queue(&Msg::Start(race.clone()));
        }
        self.state.race = Some(race);
        self.start_event();
    }

    fn say(&mut self, text: &str) {
        let t = wire::text(text, 60);
        if t.is_empty() {
            return;
        }
        match &mut self.role {
            Role::Host(h) => {
                let name = self.profile.pilot.name.clone();
                self.state.say(name.clone(), t.clone());
                self.events.push(NetEvent::Chat(Chat {
                    name: name.clone(),
                    text: t.clone(),
                }));
                for g in &mut h.guests {
                    g.link.queue(&Msg::Chat {
                        name: name.clone(),
                        text: t.clone(),
                    });
                }
            }
            Role::Client(c) => c.link.queue(&Msg::Say(t)),
            Role::Idle => {}
        }
    }

    fn notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}

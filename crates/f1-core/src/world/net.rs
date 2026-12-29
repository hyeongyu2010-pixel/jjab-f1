//! 온라인 경기 (`NetWorld`): 내 차는 내가 계산하고, 남의 차는 받은 상태로 지금
//! 위치를 예측한다. 값과 규칙은 [`crate::snapshot`].

use std::f64::consts::PI;

use super::*;
use crate::jsmath::{max, min, or};
use crate::ped::{stride_len, Ped, PedState};
use crate::physics::{Dent, DentKind};
use crate::rope::RopeState;
use crate::snapshot::{
    claim_rule, pack_cars, predict, unpack_cars, CarState, Claim, DentRec, NetCar, NetFrame,
    NetPose, NetSetup, NetState, PedRec, Predicted, RemotePed, RopeRec, Snapshot, MAX_CARS,
    MAX_PEERS,
};
use crate::tow::tow_car_setup;

const PAL: [&str; 8] = [
    "#1c55d6", "#e8731a", "#3fae5a", "#8a3fc0", "#e0457b", "#f2b632", "#3aa0d8", "#6b7178",
];
const PST: [PedState; 7] = [
    PedState::Ground,
    PedState::Air,
    PedState::Tumble,
    PedState::Getup,
    PedState::Climb,
    PedState::Enter,
    PedState::Exit,
];
const EMO: [&str; 4] = ["", "angry", "cross", "stop"];
const KIND: [DentKind; 6] = [
    DentKind::Scrape,
    DentKind::Front,
    DentKind::Rear,
    DentKind::CornerF,
    DentKind::CornerR,
    DentKind::Side,
];

fn r2(v: f64) -> f64 {
    round(v * 100.0) / 100.0
}

fn len3(v: [f64; 3]) -> f64 {
    hypot(hypot(v[0], v[1]), v[2])
}

impl World {
    /// 온라인 경기를 만든다. `options.mode`는 대기실 설정을 따른다.
    pub fn new_net(
        track: Arc<Track>,
        terrain: Arc<Terrain>,
        mut options: WorldOptions,
        ctx: PhysicsContext,
        rng: Rng,
        setup: NetSetup,
    ) -> World {
        options.mode = setup.race.cfg.mode;
        options.p2 = None;
        options.tyre_sim = setup.race.cfg.tyre_sim;
        options.warmup_lap = setup.race.cfg.warmup;
        options.weather = setup.race.cfg.weather;
        let mut w = World::empty(track, terrain, options, ctx, rng);
        let seed = (setup.race.sd * 4_294_967_295.0) as u32;
        w.net = Some(Box::new(NetState::new(setup)));
        w.set_weather(seed);
        w.net_populate();
        if w.track.roam {
            w.park_spares();
        }
        w.net_settle();
        w
    }

    fn ns(&self) -> &NetState {
        self.net.as_deref().expect("online")
    }

    fn ns_mut(&mut self) -> &mut NetState {
        self.net.as_deref_mut().expect("online")
    }

    fn nc(&mut self, id: usize) -> &mut NetCar {
        self.ns_mut().cars.entry(id).or_default()
    }

    fn add_net(
        &mut self,
        nid: u8,
        spec: SpecPatch,
        tyre: TyreId,
        kind: VehicleId,
        pilot: Option<Pilot>,
    ) -> usize {
        let i = self.add_car(spec, tyre, kind, pilot);
        let id = self.cars[i].id;
        let n = self.ns_mut();
        n.cars.insert(
            id,
            NetCar {
                nid,
                ..NetCar::default()
            },
        );
        n.by_nid.insert(nid, id);
        i
    }

    /// 경기 중에 내가 만든 차 (견인차).
    pub(crate) fn net_register_local(&mut self, i: usize) {
        let id = self.cars[i].id;
        let tow = self.cars[i].kind == VehicleId::Tow;
        let n = self.ns_mut();
        let nid = if tow {
            60 + n.slot % MAX_PEERS
        } else {
            90 + (id % 100) as u8
        };
        n.cars.insert(
            id,
            NetCar {
                nid,
                own: Some(n.me),
                ..NetCar::default()
            },
        );
        n.by_nid.insert(nid, id);
    }

    fn net_populate(&mut self) {
        let t = self.track.clone();
        let race = self.ns().race.clone();
        let me = self.ns().me;
        let cfg = race.cfg;
        let late = self.ns().late;
        let mut mine = None;
        for p in &race.players {
            let n = self.ns();
            if p.peer != me && !n.connected.contains(&p.peer) {
                continue;
            }
            if p.peer != me && late && !n.present.contains(&p.peer) {
                continue;
            }
            let i = self.add_player(p.peer, p.slot, p.grid);
            if p.peer == me {
                mine = Some(i);
            }
        }
        let mine = match mine {
            Some(i) => i,
            None => self.add_player(me, 0, race.players.len() as u32 + 1),
        };
        let me_id = self.cars[mine].id;
        self.players.push(Player::new(me_id, self.options.pit_t));

        let np = race
            .players
            .iter()
            .map(|p| p.grid)
            .max()
            .unwrap_or(1)
            .max(1);
        for k in 0..cfg.ai as usize {
            let g = np as usize + 1 + k;
            let ty = match cfg.klass {
                Some(klass) => klass_car(klass, g, cfg.hc),
                None if race.players.is_empty() => cfg.hc,
                None => {
                    let peer = race.players[k % race.players.len()].peer;
                    self.ns().profiles.get(&peer).map_or(cfg.hc, |p| p.car)
                }
            };
            let base = base_spec(ty);
            let v = sin(g as f64 * 12.9) * 0.5 + 0.5;
            let spec = SpecPatch {
                ice: Some(base.ice * (1.0 - 0.018 * v)),
                cla: Some(base.cla * (1.0 - 0.02 * (1.0 - v))),
                cheat: Some(0.0),
                ..SpecPatch::EMPTY
            };
            let tyre = [TyreId::Soft, TyreId::Medium, TyreId::Soft, TyreId::Hard][g % 4];
            let pool = &people::DRIVERS;
            let pilot =
                Pilot::from_driver(&pool[(k * 3 + (race.sd * 20.0).floor() as usize) % pool.len()]);
            let i = self.add_net(8 + k as u8, spec, tyre, ty, Some(pilot.clone()));
            let id = self.cars[i].id;
            let e = &mut self.entries[i];
            e.racer = true;
            e.home = Some(pilot);
            e.grid = Some(g as u32);
            let nc = self.nc(id);
            nc.ai = true;
            nc.seed = g as f64;
            nc.skill = cfg.skill
                * (1.0 - (g as f64 / (np as f64 + f64::from(cfg.ai))) * 0.022
                    + sin(g as f64 * 7.7) * 0.006);
            let c = &mut self.cars[i];
            c.far = true;
            c.driver = DriverKind::Ai;
            if cfg.mode == GameMode::Race {
                self.grid_slot(i, g);
            } else {
                let j =
                    round(t.n as f64 * ((k + 1) as f64 / (f64::from(cfg.ai) + 1.0))) as usize % t.n;
                self.cars[i].place(&*t, j as f64, f64::from(t.line[j]), 60.0);
            }
            self.entries[i].last_i = self.cars[i].loc.i;
        }

        use VehicleId as V;
        let dirt = crate::physics::m::truthy(t.dirt);
        let extra: &[V] = if cfg.mode == GameMode::Free {
            if dirt {
                &[
                    V::Rally,
                    V::Dune,
                    V::Monster,
                    V::Volt,
                    V::Verm,
                    V::Silver,
                    V::Stella,
                    V::F1,
                ]
            } else {
                &[
                    V::Silver,
                    V::Alpen,
                    V::Verm,
                    V::Nero,
                    V::Stella,
                    V::Hyper,
                    V::Volt,
                    V::F1,
                ]
            }
        } else if dirt {
            &[V::Rally, V::Dune, V::Monster]
        } else {
            &[V::Nero, V::Stella, V::Hyper]
        };
        let mut list = vec![(V::Gt, 62.0), (V::Suv, 72.0)];
        list.extend(
            extra
                .iter()
                .enumerate()
                .map(|(k, &v)| (v, 50.0 - k as f64 * 12.0)),
        );
        list.push((V::Hook, 84.0));
        for (k, (ty, s)) in list.into_iter().enumerate() {
            let i = self.add_net(40 + k as u8, SpecPatch::EMPTY, TyreId::Medium, ty, None);
            let j = t.idx(round(s / t.ds) as i64);
            let d = self.pit_d(j, 3.2);
            self.cars[i].place(&*t, j as f64, d, 0.0);
            self.cars[i].parked = true;
        }
    }

    fn add_player(&mut self, peer: u32, slot: u8, grid: u32) -> usize {
        let t = self.track.clone();
        let n = self.ns();
        let cfg = n.race.cfg;
        let me = peer == n.me;
        let late = n.late;
        let prof = n.profiles.get(&peer).cloned();
        let cheat = prof.as_ref().is_some_and(|p| p.cheat) && cfg.tun;
        let ty = if cheat {
            VehicleId::F1
        } else {
            prof.as_ref().map_or(cfg.hc, |p| p.car)
        };
        let mut pilot = prof
            .as_ref()
            .map_or_else(|| Pilot::new("", 0), |p| p.pilot.clone());
        pilot.team = usize::from(slot % 8);
        pilot.me = me;
        pilot.peer = Some(peer);
        let spec = if cheat {
            CHEAT
        } else if cfg.tun {
            prof.as_ref().map_or(SpecPatch::EMPTY, |p| p.spec)
        } else {
            SpecPatch::EMPTY
        };
        let tyre = prof.as_ref().map_or(TyreId::Soft, |p| p.tyre);
        let i = self.add_net(slot, spec, tyre, ty, Some(pilot.clone()));
        let id = self.cars[i].id;
        let grid_no = if grid != 0 {
            grid
        } else {
            30 + u32::from(slot)
        };
        {
            let e = &mut self.entries[i];
            e.racer = true;
            e.is_cheat = cheat;
            e.paint = pilot.paint;
            e.home = Some(pilot);
            e.grid = Some(grid_no);
        }
        let nc = self.nc(id);
        nc.home_of = Some(peer);
        nc.own = Some(peer);
        nc.human = true;
        // 도색: 같은 차를 고른 사람이 있으면 자리 색
        let n = self.ns();
        let same = |c: &Car| c.kind == ty && c.id != id;
        let dup = self
            .cars
            .iter()
            .any(|c| same(c) && n.cars.get(&c.id).is_some_and(|x| x.human));
        let pal = PAL[usize::from(slot) % 8].to_string();
        let mut livery = if ty == VehicleId::F1 {
            prof.and_then(|p| p.col)
        } else if dup {
            Some([pal.clone(), "#f3f5f7".into(), "#17191c".into()])
        } else {
            None
        };
        if let Some(l) = &mut livery {
            let first = l[0].to_lowercase();
            let taken = self.cars.iter().zip(&self.entries).any(|(c, e)| {
                same(c)
                    && e.livery
                        .as_ref()
                        .is_some_and(|x| x[0].to_lowercase() == first)
            });
            if taken {
                l[0] = pal;
            }
        }
        self.entries[i].livery = livery;
        if cfg.mode == GameMode::Race && grid != 0 && !(me && late) {
            self.grid_slot(i, grid as usize);
        } else {
            let k = t.idx(round((90.0 + 10.0 * f64::from(slot)) / t.ds) as i64);
            let d = self.pit_d(k, 4.0);
            self.cars[i].place(&*t, k as f64, d, 0.0);
            self.nc(id).pit_start = true;
        }
        self.entries[i].last_i = self.cars[i].loc.i;
        if me {
            self.ns_mut().slot = slot;
            self.entries[i].assist_set = true;
        } else {
            self.cars[i].far = true;
            self.cars[i].driver = DriverKind::Human;
        }
        i
    }

    fn net_settle(&mut self) {
        self.settle();
        let (sd, late) = (self.ns().race.sd, self.ns().late);
        self.go_at = 5.6 + sd * 2.0;
        let far: Vec<usize> = self.cars.iter().filter(|c| c.far).map(|c| c.id).collect();
        for id in far {
            self.nc(id).ns = None;
        }
        let mine = self.players[0].me;
        let pit_start = self.nc(mine).pit_start;
        let race = self.options.mode == GameMode::Race;
        // 방장이 `go`를 정하기 전까지 웜업 바퀴를 돈다
        if !late && !pit_start && self.ns().race.go.is_none() && self.wants_warmup() {
            self.start_warmup();
        }
        if late || race && pit_start {
            self.phase = Phase::Race;
            for c in &mut self.cars {
                c.hold = false;
            }
            if race {
                let n = self.track.n as i64;
                if let Some(i) = self.index_of(mine) {
                    let e = &mut self.entries[i];
                    e.raw = 1;
                    e.lap_mark = Some(n);
                    e.started = true;
                    e.valid = false;
                }
            }
        }
    }

    // ------------------------------------------------------------- 누가 맡고 있나

    /// 내가 계산하는 차인지.
    pub fn net_mine(&self, i: usize) -> bool {
        let n = self.ns();
        let c = &self.cars[i];
        !c.far
            && n.cars.get(&c.id).is_some_and(|x| match x.own {
                Some(o) => o == n.me,
                None => x.ai && n.sh == n.me,
            })
    }

    fn net_owner(&self, id: usize) -> Option<u32> {
        let n = self.ns();
        n.cars.get(&id).and_then(|x| x.own.or(x.ai.then_some(n.sh)))
    }

    pub(crate) fn net_claim(&mut self, i: usize) {
        let id = self.cars[i].id;
        let me = self.ns().me;
        let x = self.nc(id);
        x.own = Some(me);
        x.cl = x.cl.wrapping_add(1);
        if self.cars[i].far {
            self.wake_up(i);
        }
        self.cars[i].far = false;
        self.cars[i].ghost = false;
        self.nc(id).ns = None;
    }

    fn wake_up(&mut self, i: usize) {
        let n = self.track.n as i64;
        let c = &mut self.cars[i];
        c.air = 0;
        c.fly = 0.0;
        let om = c.v_f / c.d.rw;
        for w in &mut c.wh {
            w.om = om;
            w.sx = 0.0;
            w.sy = 0.0;
            w.o.i = c.loc.i;
        }
        c.hit = 0.0;
        c.hold = false;
        c.asleep = false;
        let e = &mut self.entries[i];
        e.last_i = c.loc.i;
        if e.racer {
            e.raw = e.prog.div_euclid(n);
            e.lap_mark = Some(e.lap_mark.unwrap_or(0).max(e.raw * n));
        }
    }

    /// 운전 중에 빼앗기면 빼앗은 사람 반대쪽으로 굴러 떨어진다.
    fn thrown(&mut self, i: usize, by: u32) {
        let t = self.track.clone();
        let s = match self.ns().peds.iter().find(|p| p.peer == by && p.on) {
            Some(p) => p.ped.p,
            None => {
                let d = self.door(i, None);
                [d[0], d[1], d[2]]
            }
        };
        let cp = self.cars[i].p;
        let mirror = |q: [f64; 3]| [2.0 * cp[0] - q[0], 0.0, 2.0 * cp[2] - q[2]];
        let mut d = self.door(i, Some(mirror(s)));
        let mut o = Loc::default();
        t.locate(d[0], d[2], self.cars[i].loc.i, &mut o);
        if o.d.abs() > f64::from(if o.d > 0.0 { t.bl[o.i] } else { t.br[o.i] }) - 0.6 {
            d = self.door(i, Some(mirror([d[0], d[1], d[2]])));
        }
        let Some(mut p) = self.pl().ped.take() else {
            return;
        };
        self.put_person(&mut p, d[0], d[2], 0.0, cp[1]);
        let c = &self.cars[i];
        p.ped.helmet = c.kind == VehicleId::F1;
        p.ped.knock([
            (d[0] - cp[0]) * 1.5 + c.v[0] * 0.7,
            1.8,
            (d[2] - cp[2]) * 1.5 + c.v[2] * 0.7,
        ]);
        self.pl().ped = Some(p);
        self.last = None;
        self.ns_mut().robbed = Some(by);
        let name = self.peer_name(by);
        self.emit(EventKind::Robbed { name });
    }

    fn peer_name(&self, peer: u32) -> String {
        self.ns()
            .profiles
            .get(&peer)
            .map_or_else(String::new, |p| p.pilot.name.clone())
    }

    /// 그 차를 남에게 넘긴다. `by`는 빼앗은 사람.
    fn lose(&mut self, i: usize, by: Option<u32>) {
        let id = self.cars[i].id;
        if self.player().car == Some(id) && self.player().mode == PlayerMode::Drive {
            self.pl().tr = None;
            self.exit(true);
            match by {
                Some(by) => self.thrown(i, by),
                None => self.msg("다른 사람이 먼저 탔어요"),
            }
        } else if self.player().tr.is_some_and(|r| r.car == id) {
            let p = self.pl();
            p.tr = None;
            if let Some(p) = &mut p.ped {
                p.ped.state = PedState::Ground;
                p.sit = 0.0;
                p.ped.sit = false;
            }
        }
        if self.tow.as_ref().is_some_and(|t| t.c == i || t.v == i) {
            self.drop_tow();
        }
        if self.cars[i].driver == DriverKind::Ai && self.entries[i].driver.is_some() {
            self.entries[i].driver = None;
            self.cars[i].driver = DriverKind::None;
        }
        self.entries[i].go_t = 0.0;
        let c = &mut self.cars[i];
        c.far = true;
        c.towed = false;
        c.wait_tow = false;
        c.kin = false;
    }

    pub(crate) fn drop_tow(&mut self) {
        let Some(t) = self.tow.take() else { return };
        for i in [t.c, t.v] {
            let c = &mut self.cars[i];
            c.towed = false;
            c.wait_tow = false;
            c.kin = false;
            for w in &mut c.wh {
                w.om = 0.0;
            }
        }
        self.cars[t.v].parked = true;
        self.cars[t.v].lit = false;
    }

    // ------------------------------------------------------------- 매 프레임

    /// 온라인 경기의 화면 프레임 하나.
    pub fn net_update(&mut self, dt: f64, f: NetFrame) {
        let now = f.now / 1000.0;
        let dt = clamp(dt, 0.0, 0.25);
        self.time += dt;
        let n = self.ns_mut();
        n.now = f.now;
        n.sh = f.host;
        if let Some(r) = f.race {
            if r.id == n.race.id {
                n.race = r;
            }
        }
        n.profiles.extend(f.profiles);
        n.connected = f.connected;
        n.present = f.present;
        self.adopt();
        self.packets(now, &f.packets);
        self.leavers();
        let (go, mode) = (self.ns().race.go, self.ns().race.cfg.mode);
        if go.is_some() {
            self.finish_warmup();
        }
        if self.phase == Phase::Grid {
            let t = go.map_or(-1.0, |go| (f.now - go) / 1000.0);
            self.light_t = max(0.0, t);
            self.ns_mut().waiting = go.is_none();
            let l = if t < 0.0 {
                0
            } else {
                clamp((t - 0.6).floor(), 0.0, 5.0) as u32
            };
            if l > self.lights {
                self.lights = l;
                self.emit(EventKind::Light { n: l });
            }
            if t > self.go_at + 0.6 {
                self.phase = Phase::Race;
                self.lights = 0;
                self.emit(EventKind::Go);
                for (c, e) in self.cars.iter_mut().zip(&mut self.entries) {
                    if c.driver != DriverKind::None && !c.far {
                        e.go_t = 0.13 + self.rng.next_f64() * 0.22;
                    } else {
                        c.hold = false;
                    }
                }
            }
        }
        if self.phase == Phase::Race {
            self.race_t = match go {
                Some(go) if mode == GameMode::Race => {
                    max(0.0, (f.now - go) / 1000.0 - self.go_at - 0.6)
                }
                _ => self.race_t + dt,
            };
        }
        self.acc = min(self.acc + dt, 0.3);
        self.ns_mut().nt = now - self.acc;
        while self.acc >= TICK {
            self.acc -= TICK;
            self.ns_mut().nt += TICK;
            for i in 0..self.cars.len() {
                if self.cars[i].far {
                    self.follow(i, TICK);
                }
            }
            self.tick(TICK);
        }
        self.net_peds(dt, now);
    }

    /// 맡은 사람이 없는 AI 차는 방장이 돌린다 (한 프레임에 한 대씩 넘겨받는다).
    fn adopt(&mut self) {
        let t = self.track.clone();
        let mut ad = false;
        for i in 0..self.cars.len() {
            let id = self.cars[i].id;
            let Some(x) = self.ns().cars.get(&id) else {
                continue;
            };
            if !x.ai || x.own.is_some() {
                continue;
            }
            let (had, skill, seed) = (x.ns.is_some(), x.skill, x.seed);
            let m = self.ns().sh == self.ns().me;
            if m && self.cars[i].far && (!ad || self.phase == Phase::Grid) {
                ad = true;
                if had {
                    self.wake_up(i);
                }
                self.cars[i].far = false;
                self.nc(id).ns = None;
                if self.cars[i].driver != DriverKind::None && !self.entries[i].out {
                    let opts = DriverOpts {
                        skill: Some(skill),
                        seed: Some(seed),
                        use_: None,
                    };
                    self.entries[i].driver =
                        Some(Driver::new(&self.cars[i], &t, opts, &self.ctx.grip));
                    self.cars[i].driver = DriverKind::Ai;
                }
                if self.phase != Phase::Grid {
                    self.cars[i].hold = false;
                }
            } else if !m && !self.cars[i].far {
                self.cars[i].far = true;
                self.entries[i].driver = None;
            }
        }
    }

    pub(crate) fn net_scoring(&mut self, h: f64) {
        let n = self.track.n as i64;
        let racers = self.entries.iter().filter(|e| e.racer);
        let gone = self
            .net
            .as_deref()
            .expect("online")
            .gone
            .iter()
            .map(|g| &g.1);
        self.fin = racers
            .chain(gone)
            .filter(|e| e.fin_t.is_some_and(|t| t > 0.0))
            .count() as u32;
        self.done = self.fin > 0;
        let nrs: Vec<(usize, (i32, i32))> = self
            .cars
            .iter()
            .enumerate()
            .filter(|(i, c)| c.far && self.entries[*i].racer)
            .filter_map(|(i, c)| Some((i, self.ns().cars.get(&c.id)?.nr?)))
            .collect();
        for (i, (raw, ni)) in nrs {
            let race_t = self.race_t;
            let loc = self.cars[i].loc.i as i64;
            let e = &mut self.entries[i];
            e.lap_t += h;
            let ni = i64::from(ni);
            let mut d = loc - ni;
            if 2 * d < -n {
                d += n;
            }
            if 2 * d > n {
                d -= n;
            }
            let pr = i64::from(raw) * n + ni + d;
            if pr > e.max_p.unwrap_or(-1_000_000_000) {
                let a = e.max_p.unwrap_or(pr).div_euclid(24);
                let b = pr.div_euclid(24);
                if b > a && b >= 0 {
                    e.stamp.insert(b, race_t);
                }
                e.max_p = Some(pr);
            }
            e.prog = pr;
        }
    }

    /// 완주 순서는 완주 시각으로 정한다.
    pub(crate) fn net_finish_order(&mut self) {
        let mut list: Vec<(f64, bool, usize)> = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if let Some(t) = e.fin_t.filter(|&t| e.racer && t > 0.0) {
                list.push((t, false, i));
            }
        }
        for (i, g) in self.ns().gone.iter().enumerate() {
            if let Some(t) = g.1.fin_t.filter(|&t| t > 0.0) {
                list.push((t, true, i));
            }
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (k, (_, gone, i)) in list.into_iter().enumerate() {
            let place = k as u32 + 1;
            if gone {
                self.ns_mut().gone[i].1.finished = place;
            } else {
                self.entries[i].finished = place;
            }
        }
    }

    /// 걷는 다른 사람도 AI가 피한다.
    pub(crate) fn net_obstacles(&mut self) {
        let t = self.track.clone();
        let n = self.net.as_deref_mut().expect("online");
        for r in &mut n.peds {
            if r.on && !(r.sit > 0.5) {
                let p = r.ped.p;
                let hint = r.ped.go.i;
                t.locate(p[0], p[2], hint, &mut r.ped.go);
                self.obs_peds.push(PedObstacle { loc: r.ped.go, p });
            }
        }
    }

    /// 손을 든 다른 사람 앞에도 AI 차가 선다.
    pub(crate) fn net_hailing(&mut self, h: f64) {
        for k in 0..self.ns().peds.len() {
            let r = &self.ns().peds[k];
            if r.on && r.ped.emote == "stop" {
                let (go, mut hc) = (r.ped.go, r.hc);
                self.hail_one(&go, &mut 0.0, &mut hc, h);
                self.ns_mut().peds[k].hc = hc;
            } else {
                self.ns_mut().peds[k].hc.car = None;
            }
        }
    }

    // ------------------------------------------------------------- 받은 상태

    fn packets(&mut self, now: f64, list: &[(u32, Snapshot)]) {
        for (peer, w) in list {
            let peer = *peer;
            let n = self.ns_mut();
            let last = n.wt.iter().position(|x| x.0 == peer);
            let seen = last.map_or(0.0, |k| n.wt[k].1);
            if peer == n.me || w.race != n.race.id || !(w.t > seen) || w.t > n.now + 4000.0 {
                continue;
            }
            match last {
                Some(k) => n.wt[k].1 = w.t,
                None => n.wt.push((peer, w.t)),
            }
            let t = w.t / 1000.0;
            let mut got = Vec::new();
            for s in unpack_cars(&w.cars) {
                got.push(s.id);
                self.take(peer, s, t, now);
            }
            for d in &w.dents {
                self.take_dent(peer, d);
            }
            self.take_ped(peer, w.ped.as_ref(), t);
            self.take_rope(peer, w.rope);
            let ids: Vec<usize> = self.cars.iter().map(|c| c.id).collect();
            for id in ids {
                let n = self.ns_mut();
                let Some(x) = n.cars.get_mut(&id) else {
                    continue;
                };
                if x.nid >= 60 && x.own == Some(peer) && !got.contains(&x.nid) {
                    x.miss += 1;
                    if x.miss > 20 {
                        self.remove(id);
                    }
                }
            }
        }
    }

    fn take(&mut self, peer: u32, s: CarState, t: f64, now: f64) {
        let found = self
            .ns()
            .by_nid
            .get(&s.id)
            .and_then(|&id| self.index_of(id));
        let i = match found {
            Some(i) => i,
            None if s.id < MAX_PEERS => {
                let n = self.ns();
                let Some(a) = n.race.players.iter().find(|a| a.slot == s.id).copied() else {
                    return;
                };
                if a.peer == n.me || !n.profiles.contains_key(&a.peer) {
                    return;
                }
                let i = self.add_player(a.peer, s.id, a.grid);
                self.cars[i].hold = false;
                let car = self.cars[i].id;
                self.emit(EventKind::View { car });
                i
            }
            None if (60..60 + MAX_PEERS).contains(&s.id) => {
                let (spec, _) = tow_car_setup();
                let i = self.add_net(s.id, spec, TyreId::Hard, VehicleId::Tow, None);
                let car = self.cars[i].id;
                self.nc(car).own = Some(peer);
                self.cars[i].far = true;
                self.emit(EventKind::View { car });
                i
            }
            None => return,
        };
        let id = self.cars[i].id;
        let owner = self.net_owner(id);
        let x = self.nc(id);
        match claim_rule(x.cl, x.own, owner, peer, s.cl) {
            Claim::Ignore => return,
            Claim::Update => {}
            Claim::Win => {
                if self.net_mine(i) {
                    self.lose(i, None);
                }
                self.nc(id).own = Some(peer);
            }
            Claim::Newer => {
                if self.net_mine(i) {
                    self.lose(i, Some(peer));
                }
                let x = self.nc(id);
                x.cl = s.cl;
                x.own = Some(peer);
                self.cars[i].far = true;
                self.cars[i].parked = false;
            }
        }
        let me = self.ns().me;
        if !self.cars[i].far {
            if self.nc(id).own == Some(me) {
                return;
            }
            self.cars[i].far = true;
        }
        let (own, ai) = {
            let x = self.nc(id);
            x.miss = 0;
            (x.own, x.ai)
        };
        let occ = s.fl & 1 != 0;
        let profile_pilot = self.ns().profiles.get(&peer).map(|p| p.pilot.clone());
        let track = self.track.clone();
        {
            let c = &mut self.cars[i];
            c.ghost = false;
            c.driver = if !occ {
                DriverKind::None
            } else if ai && own.is_none() {
                DriverKind::Ai
            } else {
                DriverKind::Human
            };
            self.entries[i].driver = None;
            if occ && own.is_some() {
                self.entries[i].pilot_now = profile_pilot.map(|mut p| {
                    p.peer = Some(peer);
                    p
                });
            } else if ai && own.is_none() {
                self.entries[i].pilot_now = None;
            }
        }
        self.entries[i].ap = None;
        let c = &mut self.cars[i];
        c.boost = s.fl & 2 != 0;
        c.aero_cmd = f64::from(s.fl >> 2 & 1);
        c.dead = s.fl & 8 != 0;
        c.parked = s.fl & 32 != 0;
        c.lit = s.fl2 & 1 != 0;
        c.nitro = if s.fl2 & 2 != 0 { 0.3 } else { 0.0 };
        c.nitro_l = usize::from(s.fl2 >> 2 & 3).max(1);
        c.air = s.fl2 >> 4 & 1;
        if c.d.auto {
            c.set_fsd(usize::from(s.fl2 >> 5).min(5), track.dirt);
        }
        let e = &mut self.entries[i];
        e.out = s.fl & 16 != 0;
        e.started = s.fl & 64 != 0;
        e.valid = true;
        if u32::from(s.fix) != c.fixed & 255 {
            c.repair();
            c.fixed = u32::from(s.fix);
        }
        c.dm.f = s.dm[0];
        c.dm.r = s.dm[1];
        c.dm.l = s.dm[2];
        c.dm.k = s.dm[3];
        c.dm.e = s.dm[4];
        c.damage = s.dm.iter().copied().fold(0.0, max);
        for k in 0..4 {
            let l = s.lost >> k & 1 != 0;
            if l && !c.lost[k] {
                c.lost_ev += 1;
            }
            c.lost[k] = l;
        }
        if c.tyre != s.ty {
            c.set_tyre(s.ty);
        }
        if s.id >= 60 {
            c.bed_a = 0.304 * s.bed;
            c.bed_z = 2.3 * s.bed;
        }
        let n = track.n;
        let at = (s.i.max(0) as usize).min(n - 1);
        let d = (((c.loc.i as f64 - at as f64 + n as f64 * 1.5) % n as f64) - n as f64 / 2.0).abs();
        // 날아서 옮겨 간 경우 트랙 위치를 맞춘다
        if d > 60.0 {
            c.loc.i = at;
            for w in &mut c.wh {
                w.o.i = at;
            }
        }
        if e.racer {
            let x = self.net.as_deref_mut().expect("online");
            let x = x.cars.entry(id).or_default();
            if x.nr.is_some_and(|nr| s.raw > nr.0) {
                e.lap_t = 0.0;
            }
            x.nr = Some((s.raw, at as i32));
            e.laps = u32::from(s.laps);
            e.fin_t = (s.fin != 0.0).then_some(s.fin);
            if s.fin == 0.0 {
                e.finished = 0;
            }
            if s.bl != 0.0 {
                e.best_lap = Some(s.bl);
            }
        }
        let nt = self.ns().nt;
        let x = self.nc(id);
        x.cmd = Some(s);
        if x.hit_t.is_some_and(|h| t < h + 0.02) {
            return;
        }
        let old = x.ns;
        let sp = len3(s.v);
        let al = old
            .filter(|o| t > o.t && t - o.t < 0.3)
            .map_or(0.0, |o| clamp((sp - len3(o.v)) / (t - o.t), -60.0, 40.0));
        let pose = NetPose {
            p: s.p,
            q: s.q,
            v: s.v,
            w: s.w,
            t,
            al: old.map_or(0.0, |o| or(o.al, 0.0) * 0.4 + al * 0.6),
            sp,
        };
        x.ns = Some(pose);
        if !x.sn {
            x.sn = true;
            x.er = [0.0; 3];
            let o = predict(&pose, now);
            self.cars[i].p = o.p;
            self.cars[i].q = o.q;
        } else {
            let o = predict_at(&pose, nt);
            let p = self.cars[i].p;
            let e = [p[0] - o.p[0], p[1] - o.p[1], p[2] - o.p[2]];
            let far = len3(e) > 7.0;
            self.nc(id).er = if far { [0.0; 3] } else { e };
            if far {
                self.cars[i].q = o.q;
            }
        }
    }

    /// 남의 차를 지금 위치로 옮긴다.
    fn follow(&mut self, i: usize, h: f64) {
        let id = self.cars[i].id;
        let t = self.track.clone();
        let (phase, time) = (self.phase, self.time);
        let n = self.net.as_deref_mut().expect("online");
        let nt = n.nt;
        let x = n.cars.entry(id).or_default();
        let c = &mut self.cars[i];
        let (Some(pose), Some(s)) = (x.ns, x.cmd) else {
            c.speed = 0.0;
            c.v_f = 0.0;
            if phase != Phase::Grid && time > 4.0 {
                c.ghost = true;
            }
            return;
        };
        let st = nt - pose.t;
        let o = predict_at(&pose, nt);
        let f = crate::jsmath::exp(-h / 0.11);
        let g = 1.0 - crate::jsmath::exp(-h / 0.06);
        for k in 0..3 {
            x.er[k] *= f;
            c.p[k] = o.p[k] + x.er[k];
        }
        let dot: f64 = (0..4).map(|k| c.q[k] * o.q[k]).sum();
        let sg = if dot < 0.0 { -1.0 } else { 1.0 };
        for k in 0..4 {
            c.q[k] += (o.q[k] * sg - c.q[k]) * g;
        }
        let l = 1.0 / hypot(hypot(c.q[0], c.q[1]), hypot(c.q[2], c.q[3]));
        for k in 0..4 {
            c.q[k] *= l;
        }
        c.rotm();
        let live = st < 0.9;
        c.v = if live { o.v } else { [0.0; 3] };
        c.w = if live { pose.w } else { [0.0; 3] };
        c.ghost = st > 3.0;
        let r = c.r;
        c.v_f = -(c.v[0] * r[2] + c.v[1] * r[5] + c.v[2] * r[8]);
        c.v_r = c.v[0] * r[0] + c.v[1] * r[3] + c.v[2] * r[6];
        c.speed = len3(c.v);
        let hint = c.loc.i;
        t.locate(c.p[0], c.p[2], hint, &mut c.loc);
        t.surface(&mut c.loc);
        let kk = min(1.0, h * 14.0);
        c.steer += (s.steer - c.steer) * kk;
        c.thr += (s.thr - c.thr) * kk;
        c.brk += (s.brk - c.brk) * kk;
        c.gear = s.gear;
        c.rpm += (s.rpm - c.rpm) * kk;
        c.soc = s.soc * c.spec.battery;
        c.hit *= 0.96;
        c.scrape *= 0.95;
        c.aero += clamp(c.aero_cmd * c.spec.active_aero - c.aero, -h * 7.0, h * 4.0);
        c.on_track = Some(if s.surf > 1 { 0 } else { 4 });
        c.asleep = c.parked && c.speed < 0.1;
        let height = c.hcg();
        let rw = c.d.rw;
        let om = c.v_f / rw;
        for w in &mut c.wh {
            let (lx, ly, lz) = (w.lx, -height, w.lz);
            w.om = om;
            w.rot += w.om * h;
            w.x = if w.front { c.sag_f } else { c.sag_r };
            w.fz = if c.air != 0 { 0.0 } else { 3000.0 };
            w.slip = s.slip;
            w.surf = s.surf;
            w.vy = 0.0;
            w.vx = w.om * rw + if s.slip > 1.1 { 7.0 } else { 0.0 };
            w.cx = c.p[0] + r[0] * lx + r[1] * ly + r[2] * lz;
            w.cy = c.p[1] + r[3] * lx + r[4] * ly + r[5] * lz;
            w.cz = c.p[2] + r[6] * lx + r[7] * ly + r[8] * lz;
        }
    }

    fn take_dent(&mut self, peer: u32, d: &DentRec) {
        if !d.iter().all(|v| v.is_finite()) {
            return;
        }
        let Some(i) = self
            .ns()
            .by_nid
            .get(&(d[0] as u8))
            .and_then(|&id| self.index_of(id))
        else {
            return;
        };
        if !self.cars[i].far
            || self.net_owner(self.cars[i].id) != Some(peer)
            || !(d[1] > f64::from(self.cars[i].dent_n))
        {
            return;
        }
        let c = &mut self.cars[i];
        c.dent_n = d[1] as u32;
        c.dents.push(Dent {
            kind: KIND.get(d[2] as usize).copied().unwrap_or(DentKind::Side),
            x: clamp(d[3], -3.0, 3.0),
            y: clamp(d[4], 0.0, 2.0),
            z: clamp(d[5], -4.0, 4.0),
            dx: clamp(d[6], -1.0, 1.0),
            dz: clamp(d[7], -1.0, 1.0),
            s: clamp(d[8], 0.0, 40.0),
            vt: d[9],
            wall: None,
            sd: Some(d[10]),
        });
        if c.dents.len() > 24 {
            c.dents.remove(0);
        }
        if d[8] > 4.0 {
            c.hit = max(c.hit, d[8]);
        }
    }

    fn take_ped(&mut self, peer: u32, a: Option<&PedRec>, t: f64) {
        let track = self.track.clone();
        let n = self.net.as_deref_mut().expect("online");
        let mut k = n.peds.iter().position(|p| p.peer == peer);
        let Some(a) = a.filter(|a| a.iter().all(|v| v.is_finite())) else {
            if let Some(k) = k {
                n.peds[k].on = false;
            }
            return;
        };
        if k.is_none() {
            let mut id = n
                .profiles
                .get(&peer)
                .map_or_else(|| Pilot::new("", 0), |p| p.pilot.clone());
            id.team = 0;
            let mut ped = Ped::new();
            ped.p = [a[1], a[2], a[3]];
            ped.yaw = a[4];
            ped.go.i = track.nearest_index(a[1], a[3]);
            n.peds.push(RemotePed {
                peer,
                on: false,
                ped,
                id,
                sit: 0.0,
                hc: HailState::default(),
                base: [a[1], a[2], a[3]],
                ty: a[4],
                pt: t,
                er: [0.0; 3],
            });
            k = Some(n.peds.len() - 1);
        }
        let r = &mut n.peds[k.expect("remote ped")];
        let was = r.on;
        r.on = true;
        let state = PST.get(a[0] as usize).copied().unwrap_or(PedState::Ground);
        let p = &mut r.ped;
        if state != p.state {
            p.state = state;
            p.t = 0.0;
        }
        r.base = [a[1], a[2], a[3]];
        p.v = [a[5], a[6], a[7]];
        r.ty = a[4];
        r.pt = t;
        p.crouch = clamp(a[8], 0.0, 1.0);
        p.helmet = a[9] != 0.0;
        r.sit = clamp(a[10], 0.0, 1.0);
        p.sit = r.sit > 0.5;
        p.rx = a[11];
        p.air = a[12];
        p.land = clamp(a[13], 0.0, 1.0);
        p.emote = EMO.get(a[14] as usize).copied().unwrap_or("").to_string();
        p.ledge = Some(crate::ped::Ledge {
            a: [0.0; 3],
            b: [0.0; 3],
            top: 0.0,
            t: clamp(a[15], 0.0, 1.0),
            d: 0.0,
            d0: [0.0; 2],
        });
        r.er = if was {
            std::array::from_fn(|k| p.p[k] - r.base[k])
        } else {
            [0.0; 3]
        };
        if len3(r.er) > 5.0 {
            r.er = [0.0; 3];
        }
        if !was {
            p.yaw = a[4];
        }
    }

    fn net_peds(&mut self, dt: f64, now: f64) {
        for r in &mut self.net.as_deref_mut().expect("online").peds {
            if !r.on {
                continue;
            }
            let p = &mut r.ped;
            p.t += dt;
            let a = clamp(now - r.pt, 0.0, 0.3);
            let f = crate::jsmath::exp(-dt / 0.1);
            for k in 0..3 {
                r.er[k] *= f;
                p.p[k] = r.base[k] + p.v[k] * a * if k == 1 { 0.5 } else { 1.0 } + r.er[k];
            }
            p.sp = hypot(p.v[0], p.v[2]);
            #[allow(clippy::approx_constant)]
            let d = ((r.ty - p.yaw + PI) % 6.2832 + 6.2832) % 6.2832 - PI;
            p.yaw += d * min(1.0, dt * 14.0);
            p.phase = (p.phase + p.sp * dt / stride_len(p.sp)) % 1.0;
        }
    }

    /// 다른 사람이 건 견인줄: 줄 길이는 건 사람이 정하고, 당기는 힘은 각자 자기
    /// 차에만 준다.
    fn take_rope(&mut self, peer: u32, k: Option<RopeRec>) {
        let mut cur = self
            .ropes
            .iter()
            .find(|r| r.rope.far && r.peer == Some(peer))
            .map(|r| (r.rope.id, r.rope.v, r.rope.c));
        let k = k.filter(|k| k.len.is_finite());
        let id = |nid: u8| self.ns().by_nid.get(&nid).copied();
        let v = k.and_then(|k| id(k.v));
        let c = k.and_then(|k| id(k.c));
        if let Some((rid, rv, rc)) = cur {
            if v != Some(rv) || c != Some(rc) {
                self.drop_rope(rid);
                cur = None;
            }
        }
        let (Some(k), Some(v), Some(c)) = (k, v, c) else {
            return;
        };
        let (Some(vi), Some(ci)) = (self.index_of(v), self.index_of(c)) else {
            return;
        };
        if v == c || self.cars[vi].d.hook.is_none() {
            return;
        }
        let rid = match cur {
            Some((rid, ..)) => rid,
            None => {
                if self.cars[ci].rope.is_some() || self.cars[vi].hook_r.is_some() {
                    return;
                }
                self.add_rope(vi, ci);
                let slot = self.ropes.last_mut().expect("rope");
                slot.peer = Some(peer);
                slot.mine = false;
                slot.rope.far = true;
                let (a, b) = pair(&mut self.cars, vi, ci);
                slot.rope.attach(a, b, Some(k.len));
                let rid = slot.rope.id;
                if self.own(c) {
                    let by = Some(self.peer_name(peer));
                    self.emit(EventKind::Rope {
                        notice: RopeNotice::Caught,
                        car: Some(c),
                        by,
                    });
                }
                rid
            }
        };
        let time = self.time;
        if let Some(r) = self.ropes.iter_mut().find(|r| r.rope.id == rid) {
            r.rope.len = clamp(k.len, 2.0, 90.0);
            r.rope.va = usize::from(k.va != 0);
            r.rope.cb = usize::from(k.cb != 0);
            r.seen = time;
        }
    }

    // ------------------------------------------------------------- 내보내는 상태

    /// 내가 맡은 차와 내 캐릭터의 상태.
    pub fn snap(&mut self) -> Snapshot {
        let mine: Vec<usize> = (0..self.cars.len()).filter(|&i| self.net_mine(i)).collect();
        let me = self.players[0].me;
        let car = self.player().car;
        let drive = self.player().mode == PlayerMode::Drive;
        let n = self.net.as_deref().expect("online");
        let nid = |id: usize| n.cars.get(&id).map_or(0, |x| x.nid);
        let my_nid = nid(me);
        let pr = |i: usize| {
            let c = &self.cars[i];
            if nid(c.id) == my_nid || car == Some(c.id) {
                3
            } else if c.driver != DriverKind::None || c.speed > 0.3 {
                2
            } else {
                1
            }
        };
        let mut list = mine;
        let mut rot = n.rot;
        if list.len() > MAX_CARS {
            rot += 1;
            list.sort_by_key(|&i| {
                (
                    std::cmp::Reverse(pr(i)),
                    (usize::from(nid(self.cars[i].id)) * 7 + rot * 3) % 13,
                )
            });
            list.truncate(MAX_CARS);
        }
        self.ns_mut().rot = rot;
        let time = self.time;
        let mut out = Vec::with_capacity(list.len());
        for i in list {
            let id = self.cars[i].id;
            let e = &self.entries[i];
            let (raw, laps, fin, bl, retired, started) = (
                e.raw,
                e.laps,
                e.fin_t.unwrap_or(0.0),
                e.best_lap.unwrap_or(0.0),
                e.out,
                e.started,
            );
            let c = &self.cars[i];
            let mut sl = 0.0;
            let mut sf = 0u8;
            for w in &c.wh {
                if w.fz > 50.0 {
                    sl = max(sl, w.slip);
                    sf = sf.max(if w.surf == 4 { 0 } else { w.surf });
                }
            }
            let occ = c.driver != DriverKind::None || car == Some(id) && drive;
            let flag = |b: bool, v: u8| if b { v } else { 0 };
            let fl = flag(occ, 1)
                | flag(c.boost, 2)
                | flag(c.aero_cmd != 0.0, 4)
                | flag(c.dead, 8)
                | flag(retired, 16)
                | flag(c.parked && !occ, 32)
                | flag(started, 64);
            let fl2 = flag(c.lit, 1)
                | if c.nitro > 0.0 {
                    2 | (c.nitro_l.max(1) as u8) << 2
                } else {
                    0
                }
                | flag(c.air != 0, 16)
                | (c.fsd as u8) << 5;
            let lost = c
                .lost
                .iter()
                .enumerate()
                .fold(0u8, |a, (k, &b)| a | flag(b, 1 << k));
            let (fixed, dent_n) = (c.fixed, c.dent_n);
            let st = CarState {
                id: 0,
                cl: 0,
                p: c.p,
                q: c.q,
                v: c.v,
                w: c.w,
                steer: c.steer,
                thr: c.thr,
                brk: c.brk,
                gear: c.gear,
                fl,
                fl2,
                rpm: c.rpm,
                slip: sl,
                lost,
                surf: sf,
                dm: [c.dm.f, c.dm.r, c.dm.l, c.dm.k, c.dm.e],
                raw: raw as i32,
                i: c.loc.i as i32,
                soc: c.soc / c.spec.battery,
                ty: c.tyre,
                fix: (fixed & 255) as u8,
                laps: laps.min(255) as u8,
                fin,
                bed: c.bed_a / 0.304,
                bl,
            };
            let x = self
                .net
                .as_deref_mut()
                .expect("online")
                .cars
                .entry(id)
                .or_default();
            out.push(CarState {
                id: x.nid,
                cl: x.cl,
                ..st
            });
            let nid = x.nid;
            let fresh = fixed != x.fixed_p;
            x.fixed_p = fixed;
            let k = dent_n.saturating_sub(x.dent_p);
            if k > 0 {
                x.dent_p = dent_n;
            }
            let n = self.net.as_deref_mut().expect("online");
            if fresh {
                n.dq.retain(|d| d.0[0] != f64::from(nid));
            }
            if k > 0 {
                let dents = &self.cars[i].dents;
                let take = (k.min(6) as usize).min(dents.len());
                for (j, e) in dents[dents.len() - take..].iter().enumerate() {
                    let kind = KIND.iter().position(|&x| x == e.kind).unwrap_or(0);
                    n.dq.push((
                        [
                            f64::from(nid),
                            f64::from(dent_n) - take as f64 + j as f64 + 1.0,
                            kind as f64,
                            r2(e.x),
                            r2(e.y),
                            r2(e.z),
                            r2(e.dx),
                            r2(e.dz),
                            r2(e.s),
                            r2(or(e.vt, 0.0)),
                            r2(or(e.sd.unwrap_or(0.0), 0.0)),
                        ],
                        time,
                    ));
                }
            }
        }
        // 찌그러짐은 내 차 4개, 그 밖의 최근 4개
        let n = self.ns_mut();
        let last4 = |v: Vec<(DentRec, f64)>| {
            let skip = v.len().saturating_sub(4);
            v.into_iter().skip(skip)
        };
        let id = f64::from(my_nid);
        let (own, other): (Vec<_>, Vec<_>) = n.dq.drain(..).partition(|d| d.0[0] == id);
        let other: Vec<_> = other.into_iter().filter(|d| time - d.1 < 2.5).collect();
        n.dq.extend(last4(own));
        n.dq.extend(last4(other));

        let pl = self.player();
        let ped = pl
            .ped
            .as_ref()
            .filter(|_| pl.mode == PlayerMode::Foot || pl.tr.is_some())
            .map(|p| {
                let q = &p.ped;
                let flag = |v: f64| r2(or(v, 0.0));
                let mut a: PedRec = [
                    PST.iter().position(|&s| s == q.state).unwrap_or(0) as f64,
                    r2(q.p[0]),
                    r2(q.p[1]),
                    r2(q.p[2]),
                    r2(q.yaw),
                    r2(q.v[0]),
                    r2(q.v[1]),
                    r2(q.v[2]),
                    flag(q.crouch),
                    f64::from(u8::from(q.helmet)),
                    flag(p.sit),
                    flag(q.rx),
                    flag(q.air),
                    flag(q.land),
                    EMO.iter().position(|&e| e == q.emote).unwrap_or(0) as f64,
                    q.ledge.map_or(0.0, |l| r2(l.t)),
                ];
                if pl.tr.is_some() {
                    a[5] = 0.0;
                    a[6] = 0.0;
                    a[7] = 0.0;
                }
                a
            });
        let n = self.net.as_deref().expect("online");
        let rope = self
            .ropes
            .iter()
            .find(|r| !r.rope.far && r.rope.k == RopeState::On)
            .map(|r| RopeRec {
                v: n.cars.get(&r.rope.v).map_or(0, |x| x.nid),
                c: n.cars.get(&r.rope.c).map_or(0, |x| x.nid),
                len: r2(r.rope.len),
                va: r.rope.va as u8,
                cb: r.rope.cb as u8,
            });
        Snapshot {
            race: n.race.id,
            t: round(n.nt * 1e4) / 10.0,
            cars: pack_cars(&out),
            dents: n.dq.iter().map(|d| d.0).collect(),
            ped,
            rope,
        }
    }

    // ------------------------------------------------------------- 충돌

    /// 내가 맡은 차만 실제로 튕기고, 상대 쪽은 상대가 계산한다.
    pub(crate) fn net_bump(&mut self, i: usize, j: usize) -> f64 {
        let (a, b) = (&self.cars[i], &self.cars[j]);
        if a.ghost || b.ghost || a.far && b.far {
            return 0.0;
        }
        if !a.far && !b.far {
            let s = {
                let (a, b) = pair(&mut self.cars, i, j);
                let rng = &mut self.rng;
                collide(a, b, &mut || rng.next_f64())
            };
            if s > 0.2 {
                let (x, y) = (self.net_mine(i), self.net_mine(j));
                if x && !y {
                    self.net_claim(j);
                } else if y && !x {
                    self.net_claim(i);
                }
            }
            return s;
        }
        let (f, o) = if a.far { (i, j) } else { (j, i) };
        if !self.net_mine(o) {
            return 0.0;
        }
        let c = &self.cars[f];
        let (p, v, w, god, fid) = (c.p, c.v, c.w, c.god, c.id);
        self.cars[f].god = true;
        let s = {
            let (a, b) = pair(&mut self.cars, i, j);
            let rng = &mut self.rng;
            collide(a, b, &mut || rng.next_f64())
        };
        self.cars[f].god = god;
        let n = self.net.as_deref_mut().expect("online");
        let nt = n.nt;
        let x = n.cars.entry(fid).or_default();
        let c = &mut self.cars[f];
        if s > 0.8 && x.ns.is_some() && !(nt - x.hit_t.unwrap_or(0.0) < 0.35) {
            x.hit_t = Some(nt);
            x.ns = Some(NetPose {
                p: c.p,
                q: c.q,
                v: c.v,
                w: c.w,
                t: nt,
                al: 0.0,
                sp: len3(c.v),
            });
            x.er = [0.0; 3];
        } else {
            c.p = p;
            c.v = v;
            c.w = w;
        }
        s
    }

    // ------------------------------------------------------------- 타고 내리기

    /// 차를 빼앗겨 탈 차가 없을 때 불러올 수 있는 빈 차의 `id`.
    pub fn spare(&self) -> Option<usize> {
        let n = self.net.as_deref()?;
        let robbed = n.robbed?;
        let pl = self.player();
        let p = pl.ped.as_ref()?;
        if pl.mode != PlayerMode::Foot || pl.tr.is_some() || p.ped.state != PedState::Ground {
            return None;
        }
        let mut best = None;
        let mut v = 1e9;
        for (c, e) in self.cars.iter().zip(&self.entries) {
            let x = n.cars.get(&c.id);
            let nid = x.map_or(0, |x| x.nid);
            if (60..60 + MAX_PEERS).contains(&nid)
                || c.driver != DriverKind::None
                || c.towed
                || c.kin
                || !e.racer && (!c.parked || c.speed > 1.0)
            {
                continue;
            }
            let h = x.and_then(|x| x.home_of);
            let walking = h
                .filter(|&h| h != n.me && h != robbed)
                .is_some_and(|h| n.peds.iter().any(|p| p.peer == h && p.on));
            if walking {
                continue;
            }
            let rank = if h == Some(n.me) {
                0.0
            } else if h == Some(robbed) {
                1.0
            } else if e.racer {
                2.0
            } else {
                3.0
            };
            let k = rank * 1e6 + hypot(c.p[0] - p.ped.p[0], c.p[2] - p.ped.p[2]);
            if k < v {
                v = k;
                best = Some(c.id);
            }
        }
        best
    }

    /// 빈 차를 곁으로 불러 탄다.
    pub fn call_car(&mut self, id: usize) -> bool {
        let t = self.track.clone();
        let Some(i) = self.index_of(id) else {
            return false;
        };
        let Some(p) = self.player().ped.as_ref() else {
            return false;
        };
        let o = p.ped.go;
        let l = if o.d > 0.0 { 1.0 } else { -1.0 };
        let w = f64::from(if l > 0.0 { t.wl[o.i] } else { t.wr[o.i] });
        self.net_claim(i);
        let c = &mut self.cars[i];
        c.repair();
        c.set_tyre(c.tyre);
        c.soc = c.spec.battery;
        c.parked = false;
        c.dead = false;
        self.entries[i].out = false;
        c.place(
            &*t,
            o.i as f64,
            l * clamp(o.d.abs() - 2.4, 0.0, w - 1.4),
            0.0,
        );
        for q in &mut c.wh {
            q.om = 0.0;
        }
        self.entries[i].valid = false;
        self.enter(Some(id))
    }

    /// 고장 났을 때 새 차 받기: 경기는 그대로 두고 내 차만 새것으로.
    pub fn respawn(&mut self) {
        if let Some(id) = self.spare() {
            self.call_car(id);
            return;
        }
        let id = if self.player().mode == PlayerMode::Drive {
            self.player().car
        } else {
            self.last
        };
        let Some(i) = id.and_then(|id| self.index_of(id)) else {
            return;
        };
        if !self.net_mine(i) || self.phase != Phase::Race {
            return;
        }
        self.drop_tow();
        let c = &mut self.cars[i];
        c.repair();
        c.set_tyre(c.tyre);
        c.soc = c.spec.battery;
        self.entries[i].out = false;
        self.reset_at(i);
        self.msg("새 차로 바꿨어요");
    }

    // ------------------------------------------------------------- 나간 사람

    fn leavers(&mut self) {
        let left: Vec<u32> = {
            let n = self.ns();
            n.wt.iter()
                .map(|w| w.0)
                .filter(|p| !n.present.contains(p))
                .collect()
        };
        for peer in left {
            self.ns_mut().wt.retain(|w| w.0 != peer);
            self.drop_peer(peer);
        }
        if self.phase != Phase::Grid && !self.ns().swept && self.race_t > 4.0 {
            self.ns_mut().swept = true;
            let ids: Vec<usize> = self.cars.iter().map(|c| c.id).collect();
            for id in ids {
                let n = self.ns();
                let Some(x) = n.cars.get(&id) else { continue };
                if let Some(h) = x.home_of {
                    if h != n.me && x.own == Some(h) && !x.sn && !n.connected.contains(&h) {
                        self.remove(id);
                    }
                }
            }
        }
    }

    fn drop_peer(&mut self, peer: u32) {
        let ids: Vec<usize> = self.cars.iter().map(|c| c.id).collect();
        for id in ids {
            let Some(x) = self.ns().cars.get(&id) else {
                continue;
            };
            if x.own != Some(peer) {
                continue;
            }
            if x.home_of == Some(peer) || x.nid >= 60 {
                self.remove(id);
                continue;
            }
            let x = self.nc(id);
            x.own = None;
            x.ai = false;
            x.ns = None;
            let Some(i) = self.index_of(id) else { continue };
            let c = &mut self.cars[i];
            c.far = false;
            c.air = 0;
            c.driver = DriverKind::None;
            c.parked = true;
            c.v = [0.0; 3];
            c.w = [0.0; 3];
            for w in &mut c.wh {
                w.om = 0.0;
            }
            self.entries[i].driver = None;
            self.entries[i].pilot_now = None;
        }
        let n = self.ns_mut();
        if let Some(k) = n.peds.iter().position(|p| p.peer == peer) {
            n.peds.remove(k);
            self.emit(EventKind::PedGone { peer });
        }
    }

    fn remove(&mut self, id: usize) {
        let Some(i) = self.index_of(id) else { return };
        if self.player().car == Some(id) {
            self.lose(i, None);
        }
        if self.tow.as_ref().is_some_and(|t| t.c == i || t.v == i) {
            self.drop_tow();
        }
        let c = self.cars.remove(i);
        let e = self.entries.remove(i);
        // 견인차는 배열 인덱스로 가리킨다
        if let Some(t) = &mut self.tow {
            if t.c > i {
                t.c -= 1;
            }
            if t.v > i {
                t.v -= 1;
            }
        }
        let n = self.ns_mut();
        if let Some(x) = n.cars.remove(&id) {
            n.by_nid.remove(&x.nid);
        }
        if e.racer && e.fin_t.is_some_and(|t| t > 0.0) {
            n.gone.push((c, e));
        }
        self.emit(EventKind::Unview { car: id });
    }
}

/// [`predict`], also a little way back. The original never goes back, as its
/// states were always older than the frame they arrived in; on a LAN one can be
/// newer, and the car would then stand still for that frame.
fn predict_at(pose: &NetPose, now: f64) -> Predicted {
    let mut o = predict(pose, now);
    let early = clamp(pose.t - now, 0.0, 0.25);
    for (p, v) in o.p.iter_mut().zip(pose.v) {
        *p -= v * early;
    }
    o
}

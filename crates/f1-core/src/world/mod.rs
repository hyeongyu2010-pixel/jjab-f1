//! 레이스 진행과 차량/사람 상호작용 (`world.js`).
//!
//! - [`World::update`]를 화면 프레임마다 부른다. 안에서 1/125 s 틱으로 나누고,
//!   틱마다 차 물리를 [`STEP`] 8번 돌린다.
//! - 화면, UI, 오디오, 네트워크는 공개 필드를 `&World`로 읽는다. [`World::cars`]와
//!   [`World::entries`]는 같은 순서다. 차를 가리키는 값은 모두 [`Car::id`]다
//!   ([`World::index_of`]). 예외는 [`Tow::c`], [`Tow::v`]로, 배열 인덱스다.
//! - 사건은 [`World::events`]에 순서대로 쌓인다. 프레임마다
//!   [`World::take_events`]로 비운다 (200개를 넘으면 오래된 것부터 버린다).
//! - 조작은 `world.players[n].input`에 넣는다.
//! - 원본의 `Math.random`은 [`World::rng`] 하나만 쓴다.

// 원본의 `!(a > b)`는 NaN일 때 참이다. 뒤집어 쓰지 않는다.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

mod auto;
mod crowd;
mod drive;
mod events;
mod foot;
mod heist;
mod lift;
mod loose;
mod net;
mod parked;
mod police;
mod purse;
mod race;
mod repair;
mod rng;
mod service;
mod staff;
mod traffic;
mod types;
mod tyres;
mod visit;
mod warmup;
mod weather;

use std::sync::Arc;

pub use events::{Event, EventKind, FlyStage, FsdNotice, RopeNotice};
pub use heist::{Break, Heist};
pub use lift::Lift;
pub use loose::Loose;
pub use parked::Parked;
pub use police::{Crime, Police};
pub use purse::{price, Deal, Purse, Refusal, BAG, RICH, SPRAY};
pub use rng::Rng;
pub use service::Broken;
pub use staff::Staff;
pub use traffic::{Guide, Traffic};
pub use types::*;
pub(crate) use tyres::grip_limit;
pub use tyres::{PitReason, PitStop, TyreHud, TyreRace, WheelHud};
pub use visit::Visit;
pub use warmup::WarmState;

use crate::ai::{lap_sim, zones, Driver, DriverOpts, Obstacle, PedObstacle};
use crate::city::SEA;
use crate::jsmath::{clamp, hypot, round, sin};
use crate::people;
use crate::physics::{collide, Car, DriverKind, Loc, PhysicsContext, STEP};
use crate::rope::Rope;
use crate::terrain::Terrain;
use crate::tow::Tow;
use crate::track::Track;
use crate::vehicles::{base_spec, SpecPatch, TyreId, VehicleId, CHEAT};
use crate::weather::{WeatherKind, WeatherState};

/// 게임 틱 (s).
pub const TICK: f64 = 1.0 / 125.0;

const SUPER: [VehicleId; 6] = [
    VehicleId::Silver,
    VehicleId::Alpen,
    VehicleId::Verm,
    VehicleId::Nero,
    VehicleId::Stella,
    VehicleId::Volt,
];
const ALL: [VehicleId; 8] = [
    VehicleId::Silver,
    VehicleId::Alpen,
    VehicleId::Verm,
    VehicleId::Nero,
    VehicleId::Stella,
    VehicleId::Volt,
    VehicleId::Hyper,
    VehicleId::F1,
];
/// `OFFS`: 오프로드 등급의 AI 차.
pub const OFFS: [VehicleId; 5] = [
    VehicleId::Rally,
    VehicleId::Dune,
    VehicleId::Rally,
    VehicleId::Monster,
    VehicleId::Dune,
];

/// AI와 2P가 아닌 등급 규칙: 출발 자리 `g`의 차종.
pub(crate) fn klass_car(klass: Klass, g: usize, mine: VehicleId) -> VehicleId {
    match klass {
        Klass::Same => mine,
        Klass::F1 => VehicleId::F1,
        Klass::Hk => VehicleId::Hk731,
        Klass::Off => OFFS[g % 5],
        Klass::Super => SUPER[(g * 5 + 1) % 6],
        Klass::All => ALL[(g * 5 + 3) % 8],
    }
}

/// 견인줄 하나: 물리([`Rope`])와 월드가 더하는 값.
#[derive(Debug, Clone)]
pub struct RopeSlot {
    pub rope: Rope,
    /// 플레이어가 건 줄.
    pub mine: bool,
    /// 끌고 온 고장 차를 피트에 세워 둔 시간.
    pub fix: f64,
    /// 온라인: 마지막으로 소식을 받은 시각.
    pub seen: f64,
    /// 온라인: 건 사람.
    pub peer: Option<u32>,
}

/// 최고 랩.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Best {
    pub t: f64,
    /// 차의 `id`.
    pub car: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// 웜업 바퀴 (`warmup_lap`을 켰을 때만).
    Warmup,
    /// 출발등이 켜지는 중.
    Grid,
    Race,
}

/// 자유 주행에서 나갈 수 있는 거리.
const EDGE: f64 = 5250.0;

/// 경기 하나의 전체 상태.
#[derive(Debug, Clone)]
pub struct World {
    pub track: Arc<Track>,
    pub terrain: Arc<Terrain>,
    pub options: WorldOptions,
    /// 접지력 단계와 차량 이름.
    pub ctx: PhysicsContext,
    pub rng: Rng,
    pub cars: Vec<Car>,
    /// `cars`와 같은 순서의 경기 상태.
    pub entries: Vec<Entry>,
    /// 플레이어 1명 또는 2명.
    pub players: Vec<Player>,
    /// 지금 처리 중인 플레이어 (원본의 `sw`).
    sw: usize,
    pub ropes: Vec<RopeSlot>,
    pub tow: Option<Tow>,
    /// 차를 빼앗기거나 리타이어해 걸어 다니는 선수.
    pub npcs: Vec<Person>,
    pub events: Vec<Event>,
    pub time: f64,
    pub race_t: f64,
    acc: f64,
    /// 웜업 바퀴를 시작하고 지난 시간.
    warm_t: f64,
    weather: Option<Box<WeatherState>>,
    pub tk: u64,
    pub phase: Phase,
    /// 켜진 출발등 수.
    pub lights: u32,
    light_t: f64,
    /// 출발등이 꺼지는 시각.
    pub go_at: f64,
    pub best: Option<Best>,
    /// 순위대로의 차 `id`.
    pub order: Vec<usize>,
    /// 결승선을 지난 차 수.
    pub fin: u32,
    pub done: bool,
    /// 마지막으로 켠 자율주행 단계.
    pub fsd_last: usize,
    far_t: f64,
    /// 비행 중 지형 높이 질의의 힌트 (`_fg`).
    fly_q: Loc,
    /// 마지막으로 내린 차의 `id`.
    pub last: Option<usize>,
    next_id: usize,
    next_rope: usize,
    /// 스트레이트 모드 구간.
    zone: Arc<[f32]>,
    obs_peds: Vec<PedObstacle>,
    /// 온라인 경기 상태 ([`crate::snapshot`]).
    pub net: Option<Box<crate::snapshot::NetState>>,
    /// 도시 자유 주행의 시내 차량. 온라인에는 없다.
    pub traffic: Option<Box<Traffic>>,
    /// 길가에 세워 둔 차.
    pub parked: Option<Box<Parked>>,
    /// 도시의 보행자.
    pub crowd: Option<Box<crate::city::crowd::Crowd>>,
    /// 슈퍼카 매장.
    pub heist: Option<Box<Heist>>,
    /// 움직이는 중인 해온타워의 승강기.
    pub lift: Option<Lift>,
    /// 건물 안의 사람들.
    pub staff: Vec<Staff>,
    /// 돈과 차고.
    pub purse: Option<Box<Purse>>,
    pub police: Option<Box<Police>>,
    /// 플레이어마다 도시 둘레의 서킷에서 재는 랩.
    pub visits: Vec<Option<Visit>>,
    /// 치여서 날아간 거리의 물건.
    pub loose: Vec<Loose>,
    /// 물에 빠진 차의 `id`와 지난 시간.
    wet: Vec<(usize, f64)>,
    /// 도시 지도에 찍은 목적지.
    pub guide: Option<Guide>,
}

/// 두 원소를 함께 빌린다.
pub(crate) fn pair<T>(v: &mut [T], a: usize, b: usize) -> (&mut T, &mut T) {
    assert!(a != b);
    if a < b {
        let (x, y) = v.split_at_mut(b);
        (&mut x[a], &mut y[0])
    } else {
        let (x, y) = v.split_at_mut(a);
        (&mut y[0], &mut x[b])
    }
}

impl World {
    /// `new World(T, G, o)`
    pub fn new(
        track: Arc<Track>,
        terrain: Arc<Terrain>,
        mut options: WorldOptions,
        ctx: PhysicsContext,
        rng: Rng,
    ) -> World {
        if track.roam {
            options.mode = GameMode::Free;
            options.n_ai = 0;
        }
        let mut w = World::empty(track, terrain, options, ctx, rng);
        // 경기의 난수를 쓰지 않고 씨앗만 얻는다
        let seed = (w.rng.clone().next_f64() * 4_294_967_295.0) as u32;
        w.set_weather(seed);
        w.populate();
        if w.track.roam {
            w.park_players();
            w.park_spares();
        }
        w.settle();
        if w.track.roam {
            w.start_traffic();
            w.start_parked();
            w.start_heist();
            w.start_police();
            w.start_crowd();
            w.start_staff();
            w.start_purse();
        }
        w
    }

    pub(crate) fn empty(
        track: Arc<Track>,
        terrain: Arc<Terrain>,
        options: WorldOptions,
        ctx: PhysicsContext,
        rng: Rng,
    ) -> World {
        let zone: Arc<[f32]> = Arc::from(zones(&track));
        World {
            track,
            terrain,
            options,
            ctx,
            rng,
            cars: Vec::new(),
            entries: Vec::new(),
            players: Vec::new(),
            sw: 0,
            ropes: Vec::new(),
            tow: None,
            npcs: Vec::new(),
            events: Vec::new(),
            time: 0.0,
            race_t: 0.0,
            acc: 0.0,
            warm_t: 0.0,
            weather: None,
            tk: 0,
            phase: Phase::Grid,
            lights: 0,
            light_t: 0.0,
            go_at: 0.0,
            best: None,
            order: Vec::new(),
            fin: 0,
            done: false,
            fsd_last: 0,
            far_t: 0.0,
            fly_q: Loc::default(),
            last: None,
            next_id: 0,
            next_rope: 0,
            zone,
            obs_peds: Vec::new(),
            traffic: None,
            parked: None,
            crowd: None,
            heist: None,
            lift: None,
            staff: Vec::new(),
            purse: None,
            police: None,
            visits: Vec::new(),
            loose: Vec::new(),
            wet: Vec::new(),
            guide: None,
            net: None,
        }
    }

    fn populate(&mut self) {
        let t = self.track.clone();
        let o = self.options.clone();
        let me = Pilot {
            team: 0,
            me: true,
            ..o.me.clone()
        };
        let pool: Vec<&people::Driver> = people::DRIVERS.iter().filter(|d| d.no != me.no).collect();
        let n_ai = if o.mode == GameMode::Time {
            0
        } else {
            o.n_ai as usize
        };
        let tot = n_ai + 1 + usize::from(o.p2.is_some());
        let grid = if o.mode == GameMode::Race {
            (o.grid as usize).clamp(1, tot)
        } else {
            n_ai + 1
        };
        let grid2 = o.p2.as_ref().map(|_| {
            if grid < tot {
                grid + 1
            } else {
                grid.wrapping_sub(1)
            }
        });
        let mut q = 0usize;
        let sk = o.skill;
        let mut p1: Option<usize> = None;
        let mut p2: Option<Player> = None;
        for g in 1..=tot {
            if Some(g) == grid2 {
                let p = o.p2.as_ref().expect("second player");
                let i = self.add_car(p.spec, p.tyre, p.car, Some(p.me.clone()));
                let e = &mut self.entries[i];
                e.racer = true;
                e.home = Some(p.me.clone());
                e.livery = p.livery.clone();
                e.grid = Some(g as u32);
                e.assist_set = true;
                match o.mode {
                    GameMode::Race => self.grid_slot(i, g),
                    GameMode::Free => {
                        let k = t.idx(round(-14.0 / t.ds) as i64);
                        let d = self.pit_d(k, 4.0);
                        self.cars[i].place(&*t, k as f64, d, 0.0);
                    }
                    GameMode::Time => {
                        let k = t.idx(-(round((t.len * 0.06 + 14.0) / t.ds) as i64));
                        self.cars[i].place(&*t, k as f64, f64::from(t.line[k]), 160.0);
                    }
                }
                self.entries[i].last_i = self.cars[i].loc.i;
                let mut pl = Player::new(self.cars[i].id, o.pit_t);
                pl.prof = self.profile(i, p.tyre);
                p2 = Some(pl);
                continue;
            }
            let mine = g == grid;
            let my = o.car;
            let ty = if mine { my } else { klass_car(o.klass, g, my) };
            let base = base_spec(ty);
            let mut spec = if mine {
                if o.cheat {
                    o.spec.merged(&CHEAT)
                } else {
                    o.spec
                }
            } else {
                let mut s = if o.same && ty == my {
                    o.spec
                } else {
                    SpecPatch::EMPTY
                };
                s.cheat = Some(0.0);
                s
            };
            let pilot = if mine {
                me.clone()
            } else {
                q += 1;
                Pilot::from_driver(pool[(q - 1) % pool.len()])
            };
            if !mine {
                let v = sin(g as f64 * 12.9) * 0.5 + 0.5;
                spec.ice = Some(
                    crate::physics::m::or(spec.ice.unwrap_or(f64::NAN), base.ice)
                        * (1.0 - 0.018 * v),
                );
                spec.cla = Some(
                    crate::physics::m::or(spec.cla.unwrap_or(f64::NAN), base.cla)
                        * (1.0 - 0.02 * (1.0 - v)),
                );
            }
            let tyre = if mine {
                o.tyre
            } else {
                [TyreId::Soft, TyreId::Medium, TyreId::Soft, TyreId::Hard][g % 4]
            };
            let kind = if o.cheat && mine { VehicleId::F1 } else { ty };
            let i = self.add_car(spec, tyre, kind, Some(pilot.clone()));
            let e = &mut self.entries[i];
            e.racer = true;
            e.is_cheat = mine && o.cheat;
            e.home = Some(pilot);
            e.grid = Some(g as u32);
            if mine {
                p1 = Some(self.cars[i].id);
                e.assist_set = true;
            } else {
                let skill = sk
                    * (1.0 - (g as f64 / (n_ai as f64 + 1.0)) * 0.022
                        + sin(g as f64 * 7.7) * 0.006);
                let opts = DriverOpts {
                    skill: Some(skill),
                    seed: Some(g as f64),
                    use_: None,
                };
                e.driver = Some(Driver::new(&self.cars[i], &t, opts, &self.ctx.grip));
                self.cars[i].driver = DriverKind::Ai;
            }
            if o.mode == GameMode::Race {
                self.grid_slot(i, g);
            } else if mine {
                let free = o.mode == GameMode::Free;
                let back = t.idx(-(round(t.len * 0.06 / t.ds) as i64));
                let fi = if free { t.n - 6 } else { back };
                let d = if free {
                    self.pit_d(t.n - 6, 4.0)
                } else {
                    f64::from(t.line[back])
                };
                self.cars[i].place(&*t, fi as f64, d, if free { 0.0 } else { 160.0 });
            } else {
                let k = round(t.n as f64 * (q as f64 / (n_ai as f64 + 1.0))) as usize % t.n;
                let kmh = f64::from(self.entries[i].driver.as_ref().expect("ai").prof[k]) * 3.0;
                self.cars[i].place(&*t, k as f64, f64::from(t.line[k]), kmh);
            }
            self.entries[i].last_i = self.cars[i].loc.i;
        }
        let me_id = p1.expect("player car");
        self.players.push(Player::new(me_id, o.pit_t));
        self.players.extend(p2);
        // 피트에 세워둔 차
        if o.mode != GameMode::Time {
            use VehicleId as V;
            let free = o.mode == GameMode::Free;
            let dirt = crate::physics::m::truthy(t.dirt);
            let extra: &[VehicleId] = match (free, dirt) {
                (true, true) => &[
                    V::Rally,
                    V::Dune,
                    V::Monster,
                    V::Volt,
                    V::Verm,
                    V::Silver,
                    V::Stella,
                    V::F1,
                ],
                (true, false) => &[
                    V::Silver,
                    V::Alpen,
                    V::Verm,
                    V::Nero,
                    V::Stella,
                    V::Hyper,
                    V::Volt,
                    V::F1,
                ],
                (false, true) => &[V::Rally, V::Dune, V::Monster],
                (false, false) => &[V::Nero, V::Stella, V::Hyper],
            };
            let mut list = vec![(V::Gt, 62.0), (V::Suv, 72.0), (V::Hook, 84.0)];
            list.extend(
                extra
                    .iter()
                    .filter(|&&v| free || v != o.car)
                    .enumerate()
                    .map(|(k, &v)| (v, 50.0 - k as f64 * 12.0)),
            );
            for (ty, s) in list {
                let i = self.add_car(SpecPatch::EMPTY, TyreId::Medium, ty, None);
                let k = t.idx(round(s / t.ds) as i64);
                let d = self.pit_d(k, 3.2);
                self.cars[i].place(&*t, k as f64, d, 0.0);
                self.cars[i].parked = true;
            }
        }
    }

    /// 피트 차로 바깥쪽에서 `m` 안쪽의 횡위치.
    pub(crate) fn pit_d(&self, i: usize, m: f64) -> f64 {
        let t = &self.track;
        let w = if t.pit.side > 0.0 { &t.wl } else { &t.wr };
        t.pit.side * (f64::from(w[i]) + t.pit.off1 - m)
    }

    fn settle(&mut self) {
        let t = self.track.clone();
        let me = self.index_of(self.players[0].me).expect("me");
        self.players[0].prof = self.profile(me, self.cars[me].tyre);
        if self.options.mode == GameMode::Race {
            self.phase = Phase::Grid;
        } else {
            self.phase = Phase::Race;
            self.race_t = 0.0;
        }
        self.best = None;
        self.order = self
            .cars
            .iter()
            .zip(&self.entries)
            .filter(|(_, e)| e.racer)
            .map(|(c, _)| c.id)
            .collect();
        self.rank();
        self.light_t = 0.0;
        self.go_at = 5.6 + self.rng.next_f64() * 2.0;
        let race = self.options.mode == GameMode::Race;
        for c in &mut self.cars {
            for _ in 0..60 {
                if !race && c.speed > 5.0 {
                    break;
                }
                c.hold = true;
                c.step(&*t, &self.ctx.grip, STEP);
            }
            c.hold = race;
        }
        if self.options.mode == GameMode::Free && self.options.p2.is_none() && !self.track.roam {
            self.exit(true);
        }
        if self.net.is_none() && self.wants_warmup() {
            self.start_warmup();
        }
    }

    pub(crate) fn grid_slot(&mut self, i: usize, g: usize) {
        let t = self.track.clone();
        let s = -(9.0 + (g as f64 - 1.0) * 8.0);
        let fi = s / t.ds;
        let d = if g % 2 == 1 { 1.0 } else { -1.0 }
            * crate::physics::m::min(3.2, f64::from(t.wl[0]) * 0.5);
        self.cars[i].place(&*t, fi, d, 0.0);
        self.cars[i].hold = true;
    }

    /// `addCar`: 새 차를 넣고 인덱스를 돌려준다.
    pub(crate) fn add_car(
        &mut self,
        spec: SpecPatch,
        tyre: TyreId,
        kind: VehicleId,
        pilot: Option<Pilot>,
    ) -> usize {
        let mut c = Car::new(spec, tyre, kind);
        c.id = self.next_id;
        self.next_id += 1;
        self.cars.push(c);
        self.entries.push(Entry::new(pilot));
        let i = self.cars.len() - 1;
        self.fit_tyre_model(i);
        i
    }

    /// 그 차의 지금 성능으로 구한 속도 프로파일 (`lapSim(..., .93).v`).
    pub(crate) fn profile(&self, i: usize, tyre: TyreId) -> Arc<[f32]> {
        Arc::from(lap_sim(&self.track, &self.cars[i].spec, tyre, 0.93, &self.ctx.grip).v)
    }

    // ------------------------------------------------------------- 조회

    /// Paints car `i`, as a paint shop does; `None` is its factory look.
    pub fn repaint(&mut self, i: usize, paint: Option<crate::paint::Paint>) {
        self.entries[i].paint = paint.map(crate::paint::Paint::clean);
    }

    /// `id`인 차의 인덱스.
    pub fn index_of(&self, id: usize) -> Option<usize> {
        match self.cars.get(id) {
            Some(c) if c.id == id => Some(id),
            _ => self.cars.iter().position(|c| c.id == id),
        }
    }

    pub fn car(&self, id: usize) -> Option<&Car> {
        self.index_of(id).map(|i| &self.cars[i])
    }

    pub fn entry(&self, id: usize) -> Option<&Entry> {
        self.index_of(id).map(|i| &self.entries[i])
    }

    /// 지금 처리 중인 플레이어.
    pub fn player(&self) -> &Player {
        &self.players[self.sw]
    }

    pub(crate) fn pl(&mut self) -> &mut Player {
        &mut self.players[self.sw]
    }

    /// 지금 플레이어가 타고 있는 차의 인덱스 (`this.car`).
    pub(crate) fn cur_car(&self) -> Option<usize> {
        self.player().car.and_then(|id| self.index_of(id))
    }

    /// `n`번 플레이어로 바꿔 `f`를 실행한다 (원본의 `swap()`). 2P의 정비 타이어,
    /// 견인, 스킬에 쓴다.
    pub fn as_player<R>(&mut self, n: usize, f: impl FnOnce(&mut World) -> R) -> R {
        let prev = self.sw;
        self.sw = n.min(self.players.len() - 1);
        let r = f(self);
        self.sw = prev;
        r
    }

    /// 플레이어가 타고 있는 차인지 (`own`).
    pub fn own(&self, id: usize) -> bool {
        self.players.iter().any(|p| p.car == Some(id))
    }

    /// `who`: 원본은 "지금 처리 중이 아닌 쪽"의 차면 1이다. 2P를 처리하는 동안에는
    /// 2P의 알림이 1P 화면에 뜨는데, 그대로 옮긴다.
    pub(crate) fn who(&self, id: usize) -> u8 {
        u8::from(self.players.len() > 1 && self.players[1 - self.sw].car == Some(id))
    }

    /// 참가 차의 `id` (`racers()`). 온라인에서는 나간 뒤에도 남는 완주 차가 더해진다.
    pub fn racers(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .cars
            .iter()
            .zip(&self.entries)
            .filter(|(_, e)| e.racer)
            .map(|(c, _)| c.id)
            .collect();
        if let Some(n) = &self.net {
            v.extend(n.gone.iter().map(|(c, _)| c.id));
        }
        v
    }

    // ------------------------------------------------------------- 사건

    pub(crate) fn emit(&mut self, kind: EventKind) {
        let who = self.sw as u8;
        self.emit_who(who, kind);
    }

    pub(crate) fn emit_who(&mut self, who: u8, kind: EventKind) {
        self.events.push(Event { who, kind });
        if self.events.len() > 200 {
            self.events.remove(0);
        }
    }

    pub(crate) fn msg(&mut self, m: &str) {
        self.emit(EventKind::Msg(m.to_string()));
    }

    /// 쌓인 사건을 꺼낸다.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    // ------------------------------------------------------------- 갱신

    /// 화면 프레임 하나 (`update(dt)`). 온라인 경기는 [`World::net_update`]를 쓴다.
    pub fn update(&mut self, dt: f64) {
        let dt = crate::physics::m::min(dt, 0.05);
        self.time += dt;
        if self.phase == Phase::Grid {
            self.light_t += dt;
            let l = clamp((self.light_t - 0.6).floor(), 0.0, 5.0) as u32;
            if l > self.lights {
                self.lights = l;
                self.emit(EventKind::Light { n: l });
            }
            if self.light_t > self.go_at + 0.6 {
                self.phase = Phase::Race;
                self.lights = 0;
                self.race_t = 0.0;
                self.emit(EventKind::Go);
                for (c, e) in self.cars.iter_mut().zip(&mut self.entries) {
                    if c.driver != DriverKind::None {
                        e.go_t = 0.13 + self.rng.next_f64() * 0.22;
                    } else {
                        c.hold = false;
                    }
                }
            }
        } else if self.phase == Phase::Race {
            self.race_t += dt;
        }
        self.acc += dt;
        while self.acc >= TICK {
            self.acc -= TICK;
            self.tick(TICK);
        }
    }

    pub(crate) fn tick(&mut self, h: f64) {
        let track = self.track.clone();
        self.tk += 1;
        for i in 0..self.cars.len() {
            let id = self.cars[i].id;
            let own = self.own(id);
            let c = &mut self.cars[i];
            c.god = self.options.god && own || c.fsd == 1 || self.phase == Phase::Warmup;
            if c.fly_cd > 0.0 {
                c.fly_cd -= h;
            }
            if c.landed {
                c.landed = false;
                let who = self.who(id);
                self.emit_who(
                    who,
                    EventKind::Fly {
                        stage: FlyStage::Touchdown,
                    },
                );
            }
            let c = &mut self.cars[i];
            if c.d.push.is_some() {
                c.tame = c.driver == DriverKind::Ai;
            }
            let ap = self.entries[i].ap.is_some();
            if (c.fsd != 0 || ap)
                && !c.far
                && (!ap || !own || c.dead || c.towed || c.wait_tow || c.kin)
            {
                self.fsd_drop(i);
                if ap && own {
                    let who = self.who(id);
                    self.emit_who(
                        who,
                        EventKind::Fsd {
                            notice: FsdNotice::Bad,
                            level: None,
                        },
                    );
                }
            }
            let c = &mut self.cars[i];
            if c.far {
                self.entries[i].ap = None;
            }
            if c.air == 1 && !c.far && !own {
                c.air = 2;
                c.f_prof = None;
            }
        }
        for (c, e) in self.cars.iter_mut().zip(&mut self.entries) {
            if e.go_t > 0.0 {
                e.go_t -= h;
                if e.go_t <= 0.0 {
                    c.hold = false;
                }
            }
        }
        self.rope_tick(h);
        self.hailing(h);
        self.collect_obstacles();
        for i in 0..self.cars.len() {
            self.control_car(i, h);
        }
        if self.tk % 5 == 0 {
            for p in 0..self.players.len() {
                self.as_player(p, |w| w.auto_tow(h * 5.0));
            }
        }
        if let Some(mut tow) = self.tow.take() {
            let done = tow.step(self, &*track, h);
            // 바퀴의 트랙 위치도 차와 함께 옮긴다. 원본은 부서진 자리의 값을 남겨 두어,
            // 내려놓으면 먼 곳의 땅 높이를 읽고 차가 공중에서 떨어졌다.
            for i in [tow.c, tow.v] {
                let c = &mut self.cars[i];
                for w in &mut c.wh {
                    w.o.i = c.loc.i;
                }
            }
            if !done {
                self.tow = Some(tow);
            }
        }
        if self.tk % 3 == 0 {
            self.wake();
        }
        if self.weather.is_some() {
            self.weather_tick(h);
        }
        let n = round(h / STEP) as usize;
        for _ in 0..n {
            self.substep(&track);
        }
        if track.roam {
            self.visit_tick(h);
            self.loose_tick(h);
        }
        for i in 0..self.cars.len() {
            if track.roam && self.cars[i].p[1] < SEA + 2.5 {
                self.sink(i, h);
            }
            let c = &self.cars[i];
            if c.far {
                continue;
            }
            if !c.kin
                && !c.towed
                && (c.p[0].is_nan()
                    || c.p[1] < f64::from(track.py[c.loc.i]) - 30.0
                    || track.roam && (c.p[1] < -5.0 || hypot(c.p[0], c.p[2] + 300.0) > EDGE))
            {
                self.reset_at(i);
            }
            let own = self.own(self.cars[i].id);
            let c = &mut self.cars[i];
            c.asleep = c.driver == DriverKind::None
                && !own
                && c.rope.is_none()
                && c.hook_r.is_none()
                && c.speed < 0.05
                && c.hit < 0.05;
        }
        if self.traffic.is_some() {
            self.crowd_tick(h);
            self.traffic_tick(h);
            self.heist_tick(h);
            self.staff_tick(h);
            self.purse_tick(h);
            self.police_tick(h);
            if self.tk % 25 == 0 {
                self.parked_tick();
            }
        }
        self.collisions();
        self.step_ped(h);
        self.lift_tick(h);
        self.step_npcs(h);
        self.trans(h);
        if self.phase == Phase::Warmup {
            self.warmup_tick(h);
        }
        if self.phase == Phase::Race {
            if self.net.is_some() {
                self.net_scoring(h);
            }
            self.scoring(h);
            if self.options.tyre_sim && self.tk % 10 == 0 {
                self.tyre_tick();
            }
        }
    }

    fn collect_obstacles(&mut self) {
        self.obs_peds.clear();
        let p = &self.players[self.sw];
        if p.mode == PlayerMode::Foot {
            if let Some(p) = &p.ped {
                self.obs_peds.push(PedObstacle {
                    loc: *p.go(),
                    p: p.ped.p,
                });
            }
        }
        if self.net.is_some() {
            self.net_obstacles();
        }
    }

    /// 한 차의 운전과 변속, 방호벽.
    fn control_car(&mut self, i: usize, h: f64) {
        {
            let c = &self.cars[i];
            if c.towed || c.kin || c.far {
                return;
            }
        }
        let id = self.cars[i].id;
        let is_cheat = self.entries[i].is_cheat;
        let c = &mut self.cars[i];
        let dm = c.dm;
        if !c.dead
            && !is_cheat
            && (dm.e > 0.97
                || c.damage > 0.97 && dm.f + dm.r + dm.l + dm.k + dm.e > 1.24
                || c.lost.iter().filter(|&&x| x).count() > 1)
        {
            c.dead = true;
            if self.own(id) {
                let who = self.who(id);
                self.emit_who(who, EventKind::Dead);
            }
        }
        if self.players[0].car == Some(id) && self.players[0].mode == PlayerMode::Drive {
            self.pilot_car(i, h);
        } else if self.players.len() > 1 && self.players[1].car == Some(id) {
            self.as_player(1, |w| w.pilot_car(i, h));
        } else if self.entries[i].badge == Badge::Police && self.cars[i].driver == DriverKind::Ai {
            // `police_tick`이 몬다
        } else if self.entries[i].driver.is_some() && self.cars[i].driver == DriverKind::Ai {
            if self.phase == Phase::Warmup && self.entries[i].racer {
                self.drive_warm(i, h);
            } else if self.entries[i].tyre.pit.is_some() && self.entries[i].ret == 0.0 {
                self.drive_pit(i, h);
            } else {
                if self.cars[i].pit_lane {
                    self.pit_abort(i);
                }
                self.drive_ai(i, h);
            }
            // 리타이어하면 원본은 로프 처리를 건너뛰고 제어만 한다
            if self.cars[i].driver == DriverKind::None {
                self.control_physics(i);
                return;
            }
            if self.entries[i]
                .driver
                .as_ref()
                .is_some_and(|d| d.stuck > 3.2)
            {
                self.reset_at(i);
                let d = self.entries[i].driver.as_mut().expect("ai");
                d.stuck = 0.0;
                d.tried = 0;
            }
        } else {
            if self.cars[i].pit_lane || self.entries[i].tyre.pit.is_some() {
                self.pit_abort(i);
            }
            let park_roll = self.entries[i].park_roll;
            let c = &mut self.cars[i];
            c.thr = 0.0;
            c.brk = if park_roll { 0.12 } else { 1.0 };
            c.steer *= 0.98;
            c.boost = false;
        }
        if let Some(link) = self.cars[i].rope {
            if !self.own(id) {
                if let Some(k) = self.ropes.iter().position(|r| r.rope.id == link.rope) {
                    if self.ropes[k].rope.give {
                        if let Some(v) = self.index_of(self.ropes[k].rope.v) {
                            let (v, c) = pair(&mut self.cars, v, i);
                            self.ropes[k].rope.coast(h, v, c);
                        }
                    }
                }
            }
        }
        self.control_physics(i);
    }

    fn control_physics(&mut self, i: usize) {
        let rng = &mut self.rng;
        self.cars[i].control(&*self.track, &mut || rng.next_f64());
    }

    /// AI 드라이버 한 틱. 차 배열의 다른 차와 보행자를 장애물로 넘긴다.
    pub(crate) fn run_driver(&mut self, i: usize, d: &mut Driver, h: f64, peds_only: bool) {
        d.halt = self.entries[i].halt;
        d.halt_d = self.entries[i].halt_d;
        let (a, rest) = self.cars.split_at_mut(i);
        let (c, b) = rest.split_first_mut().expect("car");
        let cars = a
            .iter()
            .chain(b.iter())
            // 온라인에서 소식이 끊긴 차는 보이지 않는 것으로 친다
            .filter(move |o| !peds_only && !o.ghost && !o.pit_lane)
            .map(Obstacle::Car)
            .chain(self.obs_peds.iter().map(|&p| Obstacle::Ped(p)));
        d.update(c, &self.track, h, Some(cars));
    }

    pub(crate) fn drive_ai(&mut self, i: usize, h: f64) {
        let t = self.track.clone();
        let mut d = self.entries[i].driver.take().expect("ai");
        if self.entries[i].finished != 0 && self.entries[i].fin_cool {
            d.limit = 45.0;
        }
        self.run_driver(i, &mut d, h, false);
        let c = &mut self.cars[i];
        let e = &mut self.entries[i];
        if c.hold {
            c.thr = 0.6;
        }
        let lost = c.lost.contains(&true);
        if e.ret == 0.0 && (lost || c.damage > 0.97) {
            e.ret = 0.01;
        }
        let mut retire = false;
        if e.ret != 0.0 {
            e.ret += h;
            let w = f64::from(if c.loc.d > 0.0 {
                t.wl[c.loc.i]
            } else {
                t.wr[c.loc.i]
            });
            d.limit = crate::physics::m::max(
                if e.ret < 11.0 && c.loc.d.abs() < w + 1.2 && !lost {
                    7.0
                } else {
                    0.0
                },
                24.0 - e.ret * 4.5,
            );
            d.retire = crate::physics::m::or(crate::physics::m::sign(c.loc.d), 1.0);
            d.stuck = 0.0;
            retire = c.v_f.abs() < 1.3 && e.ret > 3.0;
        }
        self.entries[i].driver = Some(d);
        if retire {
            self.retire_car(i);
        }
    }

    fn substep(&mut self, track: &Track) {
        for k in 0..self.ropes.len() {
            let r = &self.ropes[k].rope;
            if let (Some(v), Some(c)) = (self.index_of(r.v), self.index_of(r.c)) {
                let (v, c) = pair(&mut self.cars, v, c);
                self.ropes[k].rope.step(STEP, v, c);
            }
        }
        let players = &self.players;
        for c in &mut self.cars {
            if c.towed || c.kin || c.far {
                continue;
            }
            if c.asleep && !c.hold {
                if c.hit > 0.05
                    || players.iter().any(|p| p.car == Some(c.id))
                    || c.driver != DriverKind::None
                {
                    c.asleep = false;
                } else {
                    continue;
                }
            }
            c.step(track, &self.ctx.grip, STEP);
        }
    }

    fn collisions(&mut self) {
        for i in 0..self.cars.len() {
            for j in i + 1..self.cars.len() {
                let (a, b) = (&self.cars[i], &self.cars[j]);
                // 피트 차로의 AI는 서로 비켜 지나간 것으로 친다
                if a.towed
                    || b.towed
                    || a.pit_lane
                    || b.pit_lane
                    || a.kin && b.kin && self.traffic.is_some()
                {
                    continue;
                }
                if let Some(t) = &self.tow {
                    if a.kin && j == t.c || b.kin && i == t.c {
                        continue;
                    }
                }
                // 대부분의 쌍은 여기서 끝난다 (`collide`의 첫 검사와 같다)
                let (dx, dz) = (b.p[0] - a.p[0], b.p[2] - a.p[2]);
                if dx * dx + dz * dz > crate::physics::near2(a, b) || (a.p[1] - b.p[1]).abs() > 1.4
                {
                    continue;
                }
                let s = self.bump(i, j);
                if s != 0.0 && !s.is_nan() {
                    self.cars[i].asleep = false;
                    self.cars[j].asleep = false;
                    if s > 1.2 && (self.own(self.cars[i].id) || self.own(self.cars[j].id)) {
                        self.emit(EventKind::Hit { v: s });
                    }
                }
            }
        }
    }

    fn bump(&mut self, i: usize, j: usize) -> f64 {
        if self.net.is_some() {
            return self.net_bump(i, j);
        }
        let (a, b) = pair(&mut self.cars, i, j);
        let rng = &mut self.rng;
        collide(a, b, &mut || rng.next_f64())
    }

    /// 두 점의 수평 거리.
    pub(crate) fn flat_dist(a: [f64; 3], b: [f64; 3]) -> f64 {
        hypot(a[0] - b[0], a[2] - b[2])
    }
}

//! What the HUD shows, read from the world. All use of [`World`] for drawing
//! is here, so changes to it stay local.
use crate::bindings::{Act, Bindings};
use crate::menu::{car_name, design_col, fmt};
use crate::settings::Settings;
use f1_core::ped::Wall;
use f1_core::people::TEAMS;
use f1_core::tow::TowPhase;
use f1_core::tyre::TempState;
use f1_core::vehicles::{Shape, VehicleId};
use f1_core::world::WheelHud;
use f1_core::world::{price, Deal, SPRAY};
use f1_core::world::{GameMode, Phase, PitChoice, PlayerMode, World};

#[derive(Clone, Debug, PartialEq)]
pub struct Dash {
    pub kmh: u32,
    pub gear: String,
    /// Lit rev lamps of 15.
    pub revs: usize,
    /// Fill 0..1, white while boosting, and the flight-charge colour.
    pub ers: Option<(f32, bool, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tag {
    Plain,
    On,
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WheelState {
    pub temp: f64,
    pub wear: f64,
    pub lost: bool,
    pub front: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DamageState {
    pub f1: bool,
    /// Front, rear, left, right, engine.
    pub parts: [f64; 5],
    pub wheels: [WheelState; 4],
    /// Temperature and wear from the tyre model, when it is on.
    pub tyres: Option<[WheelHud; 4]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoardRow {
    pub pos: u32,
    pub color: String,
    pub name: String,
    pub right: String,
    pub me: bool,
    pub out: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LapPanel {
    pub head: String,
    pub time: String,
    pub invalid: bool,
    pub best: String,
    pub pole: Option<String>,
    /// The board's fastest lap and who drove it.
    pub leader: Option<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PromptKind {
    Hint,
    Tow,
    Again,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub key: String,
    pub text: String,
    pub kind: PromptKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub z: f64,
    /// Radius on the 360 px minimap.
    pub r: f32,
    pub fill: String,
    pub edge: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DriftState {
    pub big: String,
    pub small: String,
    /// Level 0..3.
    pub level: u32,
    pub nitro: bool,
    /// Charge time for the three bars.
    pub charge: Option<f64>,
}

/// The chase in the open city.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WantedState {
    pub stars: u8,
    /// Out of sight: the stars blink.
    pub blink: bool,
    /// How far the police are with the arrest, 0..1.
    pub caught: f32,
    /// Where they look, and how far around it.
    pub search: Option<([f64; 2], f64)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudState {
    /// Money and what is not safe yet, in the free-roam city.
    pub money: Option<(u64, u64)>,
    /// 담고 있는 돈가방이 찬 정도.
    pub bag: Option<f32>,
    pub wanted: Option<WantedState>,
    pub dash: Option<Dash>,
    pub tags: Vec<(String, Tag)>,
    pub damage: Option<DamageState>,
    /// Empty in time attack.
    pub board: Vec<BoardRow>,
    /// Index of the player's row when it is below the visible ones.
    pub mine: Option<usize>,
    pub lap: Option<LapPanel>,
    pub prompts: Vec<Prompt>,
    pub dots: Vec<Dot>,
    /// Where the player is, for the city's map.
    pub center: Option<[f64; 2]>,
    /// The way to the target set on the city's map.
    pub route: Vec<[f64; 2]>,
    pub drift: Option<DriftState>,
    /// Mouse steering indicator.
    pub steer: Option<f32>,
}

/// Money as people say it: `12억 4000만원`.
pub fn won(sum: u64) -> String {
    let sum = (sum + 5000) / 10_000 * 10_000;
    let (eok, man) = (sum / 100_000_000, sum % 100_000_000 / 10_000);
    match (eok, man) {
        (0, 0) => "0원".into(),
        (0, m) => format!("{m}만원"),
        (e, 0) => format!("{e}억원"),
        (e, m) => format!("{e}억 {m}만원"),
    }
}

/// Seconds each one-off hint has been shown.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hints {
    pub fly: f32,
    pub drift: f32,
    pub auto: f32,
    /// Hints show pad buttons.
    pub pad: bool,
}

/// The text of a tyre change choice (`PITT`).
pub fn pit_text(c: PitChoice) -> &'static str {
    use f1_core::vehicles::TyreId;
    match c {
        PitChoice::Same => "지금과 같은 타이어로 교체",
        PitChoice::Tyre(TyreId::Soft) => "소프트로 교체",
        PitChoice::Tyre(TyreId::Medium) => "미디엄으로 교체",
        PitChoice::Tyre(TyreId::Hard) => "하드로 교체",
        PitChoice::Keep => "타이어 교체 안 함",
    }
}

fn in_pit(w: &World, k: usize) -> bool {
    let t = &w.track;
    if t.roam {
        return false;
    }
    let c = &w.cars[k];
    let i = c.loc.i;
    let s = t.s_signed(i);
    let half = f64::from(if t.pit.side > 0. { t.wl[i] } else { t.wr[i] });
    s > t.pit.a && s < t.pit.b && c.loc.d * t.pit.side > half + t.pit.off0
}

/// `towable()`: a tow truck can be called.
fn towable(w: &World) -> bool {
    if w.tow.is_some() || w.phase == Phase::Grid {
        return false;
    }
    let bad = |i: usize| {
        let c = &w.cars[i];
        c.dead || c.lost.contains(&true) || c.damage > 0.6
    };
    let p = w.player();
    if p.mode == PlayerMode::Drive {
        return p
            .car
            .and_then(|id| w.index_of(id))
            .is_some_and(|i| bad(i) && w.cars[i].speed < 4. && !in_pit(w, i));
    }
    let Some(ped) = p.ped.as_ref() else {
        return false;
    };
    w.cars.iter().enumerate().any(|(i, c)| {
        bad(i) && (c.p[0] - ped.ped.p[0]).hypot(c.p[2] - ped.ped.p[2]) < 14. && !in_pit(w, i)
    })
}

fn short_name(n: &str) -> &str {
    n.strip_suffix('.').unwrap_or(n)
}

impl HudState {
    /// The state for player `n` (0 or 1). `height` is that view's height,
    /// which bounds the standings.
    pub fn from_world(
        w: &World,
        n: usize,
        s: &Settings,
        b: &Bindings,
        height: f32,
        hints: &mut Hints,
        dt: f32,
    ) -> HudState {
        let Some(player) = w.players.get(n) else {
            return HudState::default();
        };
        let two = w.players.len() > 1;
        let car = (player.mode == PlayerMode::Drive)
            .then(|| player.car.and_then(|id| w.index_of(id)))
            .flatten();
        let mut h = HudState::default();
        h.car_panels(w, car);
        h.board(w, player.me, s, height, two);
        let me = w.index_of(player.me);
        let shown = car.filter(|&i| w.entries[i].racer).or(me);
        if let Some(i) = shown.filter(|_| !w.track.roam) {
            let e = &w.entries[i];
            let race = w.options.mode == GameMode::Race;
            h.lap = Some(LapPanel {
                head: if race {
                    format!(
                        "랩 {} / {} · {}위",
                        (e.laps + 1).min(w.options.laps),
                        w.options.laps,
                        e.pos
                    )
                } else {
                    w.track.meta.name.to_string()
                },
                time: fmt(e.started.then_some(e.lap_t)),
                invalid: !e.valid,
                best: format!("이번 최고 {}", fmt(e.best_lap)),
                pole: (w.track.pole > 0.).then(|| {
                    let label = if w.track.pole_note.is_some() {
                        "2026 연습 최고"
                    } else {
                        "2026 폴"
                    };
                    format!("{label} {}", fmt(Some(w.track.pole)))
                }),
                leader: None,
            });
        }
        if let Some(v) = w.visits.get(n).and_then(|v| v.as_ref()) {
            let city = w.track.city.as_ref();
            h.lap = Some(LapPanel {
                head: city
                    .and_then(|c| c.circuits.get(v.circuit))
                    .map_or(String::new(), |c| c.track.meta.name.to_string()),
                time: fmt(v.lap),
                invalid: v.lap.is_some() && !v.valid,
                best: format!("이번 최고 {}", fmt(v.best)),
                pole: v.last.map(|t| format!("지난 랩 {}", fmt(Some(t)))),
                leader: None,
            });
        }
        // Seeing a drift or a booster once is enough; drop the hint for good.
        if h.drift.is_some() {
            hints.drift = 99.;
        }
        h.prompts(w, n, car, b, s, hints, dt);
        h.dots(w, n, car, s);
        h
    }

    fn car_panels(&mut self, w: &World, car: Option<usize>) {
        let Some(i) = car else { return };
        let (c, e) = (&w.cars[i], &w.entries[i]);
        let ev = matches!(c.d.shape, Shape::Ev);
        let gear = if c.gear < 0 {
            "R".into()
        } else if c.speed < 0.5 && c.thr < 0.05 {
            "N".into()
        } else if ev && c.gear > 0 {
            "D".into()
        } else {
            c.gear.to_string()
        };
        let r = if ev {
            c.thr * 0.9
        } else {
            (c.rpm / c.d.red - 0.55) / 0.42
        };
        let f1 = c.kind == VehicleId::F1;
        let mut ers = None;
        if let Some(f) = c.d.fly {
            let k = if c.air == 1 {
                c.fly / f.t
            } else if c.air != 0 {
                0.
            } else {
                1. - c.fly_cd.max(0.) / f.cd
            };
            ers = Some((k as f32, c.air != 0, true));
        }
        if f1 {
            let k = c.soc / c.spec.battery;
            ers = Some((k as f32, c.boost, false));
        }
        self.dash = Some(Dash {
            kmh: (c.v_f.abs() * 3.6).round() as u32,
            gear,
            revs: (r * 15.).round().clamp(0., 15.) as usize,
            ers,
        });

        let mut tag = |t: String, k: Tag| self.tags.push((t, k));
        if c.d.hook.is_some() {
            match c
                .hook_r
                .and_then(|l| w.ropes.iter().find(|r| r.rope.id == l.rope))
            {
                Some(r) => tag(
                    format!(
                        "견인줄 {:.0}m · 당기는 힘 {:.1}톤",
                        r.rope.dist,
                        r.rope.tension / 9810.
                    ),
                    Tag::On,
                ),
                None => tag("고리 준비됨".into(), Tag::Plain),
            }
        }
        if c.rope.is_some() && c.d.hook.is_none() {
            tag("견인줄에 걸림".into(), Tag::Bad);
        }
        if let Some(a) = &e.ap {
            let t = if a.to.is_some() {
                "자율주행 감속 중".into()
            } else {
                format!("자율주행 {}단계", a.level)
            };
            tag(t, Tag::On);
        }
        if c.d.fly.is_some() {
            let t = if c.air == 1 {
                format!("비행 {:.1}초", c.fly)
            } else if c.air != 0 {
                "착륙 중".into()
            } else if c.fly_cd > 0. {
                format!("충전 {}초", c.fly_cd.ceil())
            } else {
                "비행 준비".into()
            };
            let k = if c.air != 0 || c.fly_cd <= 0. {
                Tag::On
            } else {
                Tag::Plain
            };
            tag(t, k);
        }
        if c.air != 0 {
            let alt = c.p[1] - c.fly_gh.unwrap_or(c.loc.h);
            tag(format!("고도 {}m", alt.round().max(0.)), Tag::Plain);
        }
        let on = |v: bool| if v { Tag::On } else { Tag::Plain };
        if f1 {
            tag("날개 개방".into(), on(c.aero > 0.5));
            tag("부스트".into(), on(c.boost));
        }
        if c.tc < 0.96 && w.options.assist.tc {
            tag("TC".into(), Tag::On);
        }
        if c.abs[0].min(c.abs[1]) < 0.97 && c.brk > 0.1 {
            tag("ABS".into(), Tag::On);
        }
        if c.tow > 0.25 {
            tag("슬립스트림".into(), Tag::On);
        }
        let wear = c.wh.iter().map(|w| w.wear).fold(0., f64::max);
        tag(
            format!(
                "{} {}%",
                c.tyre.compound().name,
                ((1. - wear) * 100.).round()
            ),
            if wear > 0.6 { Tag::Bad } else { Tag::Plain },
        );
        if let Some(t) = w.tyre_hud(c.id) {
            let bad = t.wheels.iter().find(|x| x.state != TempState::Ok);
            let text = match bad.map(|x| x.state) {
                Some(TempState::Cold) => " · 차가움",
                Some(TempState::Hot) => " · 과열",
                _ => "",
            };
            tag(
                format!("접지 {}%{text}", t.grip_pct.round()),
                if bad.is_some() { Tag::Bad } else { Tag::Plain },
            );
        }
        if c.god {
            tag("무적".into(), Tag::On);
        }
        if c.damage > 0.15 {
            tag(format!("손상 {}%", (c.damage * 100.).round()), Tag::Bad);
        }
        if c.nitro > 0. {
            self.drift = Some(DriftState {
                big: "부스터!".into(),
                small: format!("{}단계", c.nitro_l),
                level: c.nitro_l as u32,
                nitro: true,
                charge: None,
            });
        } else if let Some(d) = e.ds.filter(|d| d.p > 150.) {
            let m = 1 + (d.t / 2.).floor().min(3.) as u32;
            let times = if m > 1 {
                format!(" ×{m}")
            } else {
                String::new()
            };
            self.drift = Some(DriftState {
                big: crate::menu::thousands((d.p / 10.).round() * 10.),
                small: format!("드리프트 {}°{times}", d.a.round()),
                level: d.l,
                nitro: false,
                charge: w.options.dboost.then_some(d.c),
            });
        }
        self.damage = Some(DamageState {
            tyres: w.tyre_hud(c.id).map(|t| t.wheels),
            f1,
            parts: [c.dm.f, c.dm.r, c.dm.l, c.dm.k, c.dm.e],
            wheels: std::array::from_fn(|k| WheelState {
                temp: c.wh[k].temp,
                wear: c.wh[k].wear,
                lost: c.lost[k],
                front: c.wh[k].front,
            }),
        });
    }

    fn board(&mut self, w: &World, me: usize, s: &Settings, height: f32, two: bool) {
        if w.options.mode == GameMode::Time || w.track.roam {
            return;
        }
        let room = (height - if two { 190. } else { 262. }) / if two { 21. } else { 25. };
        let n = w.order.len().min((room.floor() as usize).max(5));
        let at = w.order.iter().position(|&id| id == me);
        let leader = w.order.first().copied();
        let extra = at.filter(|&i| i >= n).map(|_| me);
        for id in w.order.iter().copied().take(n).chain(extra) {
            let Some(i) = w.index_of(id) else { continue };
            let (c, e) = (&w.cars[i], &w.entries[i]);
            let home = e.home.as_ref();
            let team = home.map_or(0, |p| p.team) % TEAMS.len();
            let color = if let Some(c) = e.colour() {
                c
            } else if id == me && !e.is_cheat && home.is_some_and(|p| p.me) {
                s.col[0].clone()
            } else if c.kind == VehicleId::F1 {
                TEAMS[team].c[0].into()
            } else {
                design_col(c.kind).into()
            };
            let right = if e.out {
                "중단".into()
            } else if Some(id) == leader {
                if w.options.mode == GameMode::Race {
                    format!("{}랩", (e.laps + 1).min(w.options.laps))
                } else {
                    "선두".into()
                }
            } else {
                e.gap
                    .filter(|&g| g > 0.)
                    .map_or_else(String::new, |g| format!("+{g:.1}"))
            };
            if id == me {
                self.mine = Some(self.board.len());
            }
            self.board.push(BoardRow {
                pos: e.pos,
                color,
                name: w.label(id),
                right,
                me: id == me,
                out: e.out,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn prompts(
        &mut self,
        w: &World,
        n: usize,
        car: Option<usize>,
        b: &Bindings,
        s: &Settings,
        hints: &mut Hints,
        dt: f32,
    ) {
        let player = &w.players[n];
        let two = w.players.len() > 1;
        let pad = hints.pad;
        let key = |a: Act| {
            let a = if n == 1 { a.second().unwrap_or(a) } else { a };
            crate::pad::hint(b, pad, a)
        };
        let mut list: Vec<Prompt> = Vec::new();
        if let Some(l) = w.lift.filter(|l| l.who == n) {
            list.push(Prompt {
                key: "승강기".into(),
                text: format!("{}층", l.floor()),
                kind: PromptKind::Hint,
            });
        }
        let mut add = |a: Act, text: String| {
            list.push(Prompt {
                key: key(a),
                text,
                kind: PromptKind::Hint,
            });
        };
        let name = |v: VehicleId| car_name(s, v);
        let c = car.map(|i| (&w.cars[i], &w.entries[i]));
        let started = w.phase != Phase::Grid;
        if let (PlayerMode::Foot, Some(p), None) = (player.mode, &player.ped, &player.tr) {
            use f1_core::ped::PedState;
            let up = p.ped.state != PedState::Tumble;
            // `nearest` looks from the current player of the world.
            let near = up
                .then(|| {
                    w.cars
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.air == 0 && (c.p[1] - p.ped.p[1]).abs() < 2.5)
                        .map(|(i, _)| {
                            let d = w.door(i, Some(p.ped.p));
                            (i, (d[0] - p.ped.p[0]).hypot(d[2] - p.ped.p[2]))
                        })
                        .filter(|x| x.1 < 4.6)
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                })
                .flatten();
            let driven = |i: usize| w.entries[i].driver.is_some();
            match near {
                _ if w.at_vault(n) => {
                    let p = w.purse.as_ref();
                    let t = match p.map(|p| (p.shut > 0., p.fill)) {
                        Some((_, f)) if f >= 1. => "가방이 가득 찼어요. 달아나세요".into(),
                        Some((_, f)) if f > 0. => {
                            format!("누르고 있으면 가방 채우기 {}%", (f * 100.).round())
                        }
                        Some((true, _)) => "금고가 비었어요. 나중에 다시 오세요".into(),
                        _ => "누르고 있으면 가방 채우기".into(),
                    };
                    add(Act::enter, t);
                }
                _ if w.lift.is_some_and(|l| l.who == n) => {}
                _ if w.lift_near(n).is_some() => {
                    let down = w.lift_near(n) == Some(true);
                    let t = if down {
                        "승강기로 로비 내려가기"
                    } else {
                        "승강기로 전망대 올라가기"
                    };
                    add(Act::enter, t.into());
                }
                Some((i, _)) if w.cars[i].speed < 12. => {
                    let id = w.cars[i].id;
                    let other = two && w.players[1 - n].car == Some(id);
                    let verb = if w.for_sale(id) {
                        "훔치기"
                    } else if driven(i) || other {
                        "빼앗아 타기"
                    } else {
                        "타기"
                    };
                    add(Act::enter, format!("{} {verb}", name(w.cars[i].kind)));
                }
                _ if up && (0..w.cars.len()).any(|i| driven(i) && !w.entries[i].out) => {
                    let t = if p.hail > 0. {
                        "차를 세우는 중"
                    } else {
                        "손 들어 차 세우기"
                    };
                    add(Act::enter, t.into());
                }
                _ => {}
            }
            if let Some(Deal::Buy(id)) = w.deal_near(n) {
                let kind = w.car(id).map(|c| c.kind);
                let cost = won(kind.and_then(price).unwrap_or(0));
                let offered = w.purse.as_ref().and_then(|p| p.offer);
                let t = if kind.is_some_and(|k| s.garage.iter().any(|g| g == k.key())) {
                    "이미 가진 차".into()
                } else if offered.is_some_and(|o| o.0 == id) {
                    format!("한 번 더 누르면 {cost}에 구매")
                } else {
                    format!("구매 {cost}")
                };
                add(Act::again, t);
            }
            // `wallAt`: a low wall within reach can be climbed.
            let ground = (&*w.track, &*w.terrain);
            let low = |(q, wall): (f64, Wall)| wall != Wall::Building && q.abs() < 1.1;
            if p.ped.wall_at(&ground).into_iter().flatten().any(low) {
                add(Act::jump, "담 넘기".into());
            }
        } else if let Some((c, _)) = c {
            if c.speed < 3. && c.air == 0 && started && w.time > 4. {
                add(Act::enter, "내리기".into());
            }
            if w.deal_near(n) == Some(Deal::Paint) {
                add(Act::again, format!("도색 {}", won(SPRAY)));
            }
        }
        if player.mode == PlayerMode::Foot && w.deal_near(n) == Some(Deal::Call) {
            add(Act::again, "내 차고에서 차 부르기".into());
        }
        if let Some(left) = w.warmup_left(n) {
            let text = if left > 0. {
                format!("웜업 바퀴 · 자리까지 {} m · 건너뛰기", left.round())
            } else {
                "웜업 바퀴 · 자리 도착 · 건너뛰기".into()
            };
            add(Act::skip_warmup, text);
        }
        if let Some((c, e)) = c {
            if c.air == 1 {
                add(Act::boost, "상승".into());
                add(Act::drift, "하강".into());
                add(Act::skill, "착륙".into());
            } else if c.d.fly.is_some()
                && c.air == 0
                && c.fly_cd <= 0.
                && started
                && hints.fly <= 14.
            {
                hints.fly += dt;
                add(Act::skill, "10초 비행".into());
            }
            if c.d.hook.is_some() && started {
                if c.hook_r.is_some() {
                    add(Act::boost, "줄 감기".into());
                    add(Act::drift, "줄 풀기".into());
                    add(Act::skill, "고리 풀기".into());
                } else if let Some(t) = player.aim.and_then(|id| w.car(id)) {
                    let d = (t.p[0] - c.p[0]).hypot(t.p[2] - c.p[2]);
                    add(
                        Act::skill,
                        format!("고리 걸기: {} {d:.0}m", short_name(t.d.name)),
                    );
                }
            }
            if c.d.auto && !c.dead && e.ap.is_some() && hints.auto <= 9. {
                hints.auto += dt;
                add(Act::brk, "자율주행 끄기".into());
                if !two {
                    add(Act::map, "지도에서 목적지 고르기".into());
                }
            }
            if c.speed > 14.
                && c.air == 0
                && e.ap.is_none()
                && c.d.hook.is_none()
                && started
                && hints.drift <= 9.
                && !e.is_cheat
            {
                hints.drift += dt;
                let a = if c.kind == VehicleId::F1 {
                    Act::drift
                } else {
                    Act::boost
                };
                add(a, "누른 채 꺾으면 드리프트, 놓으면 부스터".into());
            }
            if c.air == 0 && c.speed > 3. && c.speed < 9. && c.on_track == Some(0) {
                let to = if w.track.roam {
                    "도로로 복귀"
                } else {
                    "트랙으로 복귀"
                };
                add(Act::reset, to.into());
            }
            if car.is_some_and(|i| in_pit(w, i)) && started {
                add(Act::tyre, pit_text(player.pit_t).into());
            }
            if e.pit_t > 0.1 {
                let need = if e.svc > 0. { e.svc } else { 2.4 };
                let pct = (e.pit_t / need.max(0.8) * 100.).round().min(99.);
                list.push(Prompt {
                    key: "정비".into(),
                    text: format!("{pct}%"),
                    kind: PromptKind::Hint,
                });
            }
        }
        let tow = w.tow.as_ref().filter(|t| !two || car == Some(t.c));
        if let Some(t) = tow {
            if !t.pit && t.k != TowPhase::Fade {
                let text = match t.k {
                    TowPhase::Come => "빨리 오게 하기",
                    TowPhase::Go => "피트로 바로 이동",
                    _ => "빨리 싣기",
                };
                list.insert(
                    0,
                    Prompt {
                        key: key(Act::tow),
                        text: text.into(),
                        kind: PromptKind::Tow,
                    },
                );
            }
        } else if w.tow.is_none() && towable(w) {
            list.insert(
                0,
                Prompt {
                    key: key(Act::tow),
                    text: "견인차 부르기".into(),
                    kind: PromptKind::Tow,
                },
            );
        }
        if car.is_some_and(|i| player.mode == PlayerMode::Drive && w.needs_repair(i)) {
            let at = usize::from(list.first().is_some_and(|p| p.kind == PromptKind::Tow));
            list.insert(
                at,
                Prompt {
                    key: key(Act::repair),
                    text: "제자리 수리".into(),
                    kind: PromptKind::Hint,
                },
            );
        }
        let spare = w.spare().is_some();
        if spare || w.broken() != f1_core::world::Broken::No {
            let at = usize::from(list.first().is_some_and(|p| p.kind == PromptKind::Tow));
            let text = if spare {
                "빈 차 불러와 타기"
            } else {
                "새 차로 다시 시작"
            };
            list.insert(
                at,
                Prompt {
                    key: crate::pad::hint(b, hints.pad, Act::again),
                    text: text.into(),
                    kind: PromptKind::Again,
                },
            );
        }
        list.retain(|p| !p.key.is_empty() && p.key != "없음");
        self.prompts = list;
    }

    fn dots(&mut self, w: &World, n: usize, car: Option<usize>, _s: &Settings) {
        let player = &w.players[n];
        for (i, c) in w.cars.iter().enumerate() {
            // Passing traffic is not marked.
            let still = c.parked && w.entries[i].badge != f1_core::world::Badge::None;
            if Some(i) == car || w.track.roam && (c.kin || still) {
                continue;
            }
            let e = &w.entries[i];
            let human = w.players.iter().any(|p| p.car == Some(c.id));
            let team = e.home.as_ref().map_or(0, |p| p.team) % TEAMS.len();
            let (r, fill, edge) = if human {
                let fill = e.colour().unwrap_or_else(|| "#ffd23c".into());
                (9., fill, "#ffffff")
            } else {
                let fill = if e.badge == f1_core::world::Badge::Police {
                    "#2f7fe0"
                } else if !e.racer {
                    "#8b9297"
                } else if c.kind == VehicleId::F1 {
                    TEAMS[team].c[0]
                } else {
                    design_col(c.kind)
                };
                (6., fill.into(), "#101214")
            };
            self.dots.push(Dot {
                x: c.p[0],
                z: c.p[2],
                r,
                fill,
                edge,
            });
        }
        self.money = w.purse.as_ref().map(|q| (q.money, q.loot));
        self.bag = w
            .purse
            .as_ref()
            .filter(|q| q.filling == Some(n))
            .map(|q| q.fill as f32);
        self.wanted = w
            .police
            .as_ref()
            .filter(|q| q.level > 0)
            .map(|q| WantedState {
                stars: q.level,
                blink: q.searching(),
                caught: q.caught as f32,
                search: q.searching().then_some(([q.seen[0], q.seen[2]], q.radius)),
            });
        for v in w.track.city.iter().flat_map(|c| &c.venues) {
            self.dots.push(Dot {
                x: v.c[0],
                z: v.c[1],
                r: 8.,
                fill: venue_colour(v.kind).into(),
                edge: "#101214",
            });
        }
        let mine = match (&player.ped, car) {
            (Some(p), None) => Some((p.ped.p[0], p.ped.p[2])),
            (_, Some(i)) => Some((w.cars[i].p[0], w.cars[i].p[2])),
            _ => None,
        };
        self.center = mine.map(|(x, z)| [x, z]);
        if let Some(g) = &w.guide {
            self.route.clone_from(&g.route);
            self.dots.push(Dot {
                x: g.to[0],
                z: g.to[1],
                r: 11.,
                fill: "#1f7bff".into(),
                edge: "#ffffff",
            });
        }
        if let Some((x, z)) = mine {
            self.dots.push(Dot {
                x,
                z,
                r: 10.,
                fill: "#cf2318".into(),
                edge: "#ffffff",
            });
        }
        if let Some(d) = car.and_then(|i| w.entries[i].ap.as_ref()?.dest) {
            self.dots.push(Dot {
                x: d.x,
                z: d.z,
                r: 11.,
                fill: "#1f7bff".into(),
                edge: "#ffffff",
            });
        }
    }
}

/// The colour of a place on the maps.
pub(super) fn venue_colour(k: f1_core::city::venue::VenueKind) -> &'static str {
    use f1_core::city::venue::VenueKind as V;
    match k {
        V::Showroom => "#f2b632",
        V::Bank => "#3fbf6b",
        V::Police => "#2f7fe0",
        V::Paint => "#e8552b",
        V::Tower => "#8fd3e8",
    }
}

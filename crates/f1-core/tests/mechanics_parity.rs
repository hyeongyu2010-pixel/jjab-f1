//! 줄(`rope.js`), 보행자(`ped.js`), 견인차(`tow.js`)가 원본과 같게 움직이는지
//! 확인한다. 허용 오차는 [`physics_golden`]에 있다.

mod physics_golden;

use f1_core::ped::{stride_len, Ped, PedEvent, PedInput, PedState};
use f1_core::physics::Car;
use f1_core::rope::{self, Rope, RopeEvent, RopeState};
use f1_core::tow::{tow_car_setup, Tow, TowEvent, TowHost, TowPhase};
use f1_core::vehicles::{Grip, VehicleId};
use physics_golden::*;
use serde_json::Value;

#[test]
fn rope_aim_matches_the_original() {
    let case = Case::load("rope", "aim");
    let t = track("monza");
    let mut c = Check::default();
    for (k, row) in list(&case.json["cases"]).iter().enumerate() {
        let mut v = stock_car(vehicle(&row["truck"]));
        v.place(t, num(&row["fi"]), 0.0, 0.0);
        let yaw = num(&row["yaw"]);
        if yaw != 0.0 {
            let [x, y, z, w] = v.q;
            let (s, co) = ((yaw / 2.0).sin(), (yaw / 2.0).cos());
            v.q = [
                co * x + s * z,
                co * y + s * w,
                co * z - s * x,
                co * w - s * y,
            ];
            v.rotm();
        }
        v.id = 100;
        let others: Vec<Car> = list(&row["others"])
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let mut car = stock_car(VehicleId::from_key("sedan").unwrap());
                car.id = i;
                car.place(t, num(&o["fi"]), num(&o["d"]), 0.0);
                car.towed = o["towed"] == true;
                car
            })
            .collect();
        let best = rope::aim(std::iter::once(&v).chain(&others), &v);
        let got = best.map_or(-1, |i| i as i64);
        c.eq(&format!("aim {k}"), got, num(&row["result"]) as i64);
    }
    c.done("rope aim");
}

#[test]
fn rope_pull_matches_the_original() {
    let t = track("monza");
    let gp = Grip::from_key("high");
    let mut total = Check::default();
    for case in Case::all("rope") {
        if case.name == "aim" {
            continue;
        }
        let j = &case.json;
        let opt = &j["options"];
        let mut rnd = Rng::new(&j["rngSeed"]);
        let mut v = stock_car(VehicleId::from_key("hook").unwrap());
        let mut o = stock_car(vehicle(&j["target"]));
        v.id = 0;
        o.id = 1;
        v.place(t, num(&j["truckStartIndex"]), 0.0, 0.0);
        let (at, side) = (num(&j["targetStartIndex"]), num(&j["targetD"]));
        o.place(t, at, side, 0.0);
        let mut r = Rope::new(0, &v, &o);
        o.far = opt["far"] == 1;
        if opt["fsd"] == 1 {
            o.fsd = 1;
        }
        let reel = if opt["reel"].is_null() {
            0.0
        } else {
            num(&opt["reel"])
        };
        let m = case.matrix("rope");
        let (a, b) = (case.matrix("truck"), case.matrix("target"));
        let mut row = 0;
        let mut c = Check::default();
        for k in 0..1200 {
            if k == 100 {
                v.thr = 1.0;
            }
            if k == 700 {
                v.thr = 0.0;
                v.brk = 1.0;
            }
            let tick = r.tick(1.0 / 125.0, &mut v, &mut o, false);
            if r.k == RopeState::On {
                r.reel = reel;
                if r.give {
                    r.coast(1.0 / 125.0, &v, &mut o);
                }
            }
            v.control(t, &mut || rnd.next_f64());
            o.control(t, &mut || rnd.next_f64());
            for _ in 0..8 {
                r.step(0.001, &mut v, &mut o);
                v.step(t, &gp, 0.001);
                o.step(t, &gp, 0.001);
            }
            if row < m.rows && m.get(row, "tick") == f64::from(k) {
                let tol = if k < 25 { &EARLY } else { &LONG };
                let what = format!("{} tick {k}", case.name);
                let result = match tick.event {
                    None => 0.0,
                    Some(RopeEvent::Hit) => 1.0,
                    Some(RopeEvent::Miss) => 2.0,
                    Some(RopeEvent::Slip) => 3.0,
                };
                let state = match r.k {
                    RopeState::Fly => 0.0,
                    RopeState::On => 1.0,
                    RopeState::Off => 2.0,
                };
                c.eq(&what, result, m.get(row, "tickResult"));
                c.eq(&what, state, m.get(row, "state"));
                c.eq(&what, r.va as f64, m.get(row, "va"));
                c.eq(&what, r.cb as f64, m.get(row, "cb"));
                c.eq(&what, f64::from(u8::from(r.give)), m.get(row, "give"));
                // 둘째 값은 허용 오차 종류를 고르는 이름이다
                for (key, kind, got) in [
                    ("L", "p0", r.len),
                    ("D", "p0", r.dist),
                    ("T", "", r.tension),
                    ("h0", "p0", r.h[0]),
                    ("h1", "p0", r.h[1]),
                    ("h2", "p0", r.h[2]),
                    ("a0", "p0", r.a[0]),
                    ("a1", "p0", r.a[1]),
                    ("a2", "p0", r.a[2]),
                    ("b0", "p0", r.b[0]),
                    ("b1", "p0", r.b[1]),
                    ("b2", "p0", r.b[2]),
                ] {
                    c.value(|| format!("{what} {key}"), kind, got, m.get(row, key), tol);
                }
                let skip = ["rngCalls"];
                c.car(&format!("{what} truck"), &a, row, &v, 0, tol, &skip);
                c.car(&format!("{what} target"), &b, row, &o, 0, tol, &skip);
                row += 1;
            }
            if !c.failures.is_empty() {
                break;
            }
        }
        if c.failures.is_empty() {
            c.eq("rope rows", row, m.rows);
        }
        println!("{}", c.summary(&case.name));
        total.count += c.count;
        total.failures.extend(c.failures.into_iter().take(6));
    }
    total.done("rope pull");
}

fn state_index(s: PedState) -> f64 {
    match s {
        PedState::Ground => 0.0,
        PedState::Air => 1.0,
        PedState::Tumble => 2.0,
        PedState::Getup => 3.0,
        PedState::Climb => 4.0,
        PedState::Enter => 5.0,
        PedState::Exit => 6.0,
        PedState::Seat => 7.0,
    }
}

fn ped_value(p: &Ped, name: &str) -> f64 {
    match name {
        "p0" => p.p[0],
        "p1" => p.p[1],
        "p2" => p.p[2],
        "v0" => p.v[0],
        "v1" => p.v[1],
        "v2" => p.v[2],
        "yaw" => p.yaw,
        "state" => state_index(p.state),
        "t" => p.t,
        "phase" => p.phase,
        "sp" => p.sp,
        "go.i" => p.go.i as f64,
        "go.d" => p.go.d,
        "crouch" => p.crouch,
        "land" => p.land,
        "lean" => p.lean,
        "rx" => p.rx,
        "air" => p.air,
        "helmet" => f64::from(u8::from(p.helmet)),
        "sit" => f64::from(u8::from(p.sit)),
        "emote" => ["", "angry", "cross", "stop"]
            .iter()
            .position(|e| *e == p.emote)
            .unwrap() as f64,
        "downT" => p.down_t,
        "spin0" => p.spin[0],
        "ledge.t" => p.ledge.map_or(f64::NAN, |l| l.t),
        "hail" => p.hail,
        _ => panic!("ped field {name}"),
    }
}

#[test]
fn ped_matches_the_original() {
    let stride = Case::load("ped", "stride").matrix("stride");
    let mut total = Check::default();
    for r in 0..stride.rows {
        let got = stride_len(stride.get(r, "speed"));
        let want = stride.get(r, "len");
        total.value(|| "stride".to_string(), "", got, want, &EARLY);
    }
    let ground = (track("monza"), terrain("monza"));
    let mut cases = Case::all("ped");
    cases.extend(
        Case::all("extra")
            .into_iter()
            .filter(|c| !c.json["steps"].is_null()),
    );
    for case in cases {
        if case.name == "stride" {
            continue;
        }
        let j = &case.json;
        let cars: Vec<Car> = list(&j["cars"])
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let mut car = stock_car(vehicle(&x["type"]));
                car.id = i;
                car.p = std::array::from_fn(|i| num(&x["p"][i]));
                car.v = std::array::from_fn(|i| num(&x["v"][i]));
                car.r = std::array::from_fn(|i| num(&x["R"][i]));
                car
            })
            .collect();
        let init = &j["init"];
        let mut p = Ped::new();
        let (x, z, yaw) = (num(&init["x"]), num(&init["z"]), num(&init["yaw"]));
        p.put(&ground, x, z, yaw, Some(num(&init["y"])));
        if !init["lift"].is_null() && num(&init["lift"]) != 0.0 {
            p.p[1] += num(&init["lift"]);
            p.state = PedState::Air;
        }
        let m = case.matrix("ped");
        let steps = int(&j["steps"]);
        let logged: Vec<usize> = if j["loggedSteps"].is_null() {
            (0..steps).collect()
        } else {
            list(&j["loggedSteps"]).iter().map(int).collect()
        };
        let mut inp = PedInput::default();
        let mut events = Vec::new();
        let mut got_events = Vec::new();
        let mut row = 0;
        let mut c = Check::default();
        for k in 0..steps {
            for s in list(&j["script"]).iter().filter(|s| int(&s["at"]) == k) {
                if let Some(v) = s["knock"].as_array() {
                    p.knock(std::array::from_fn(|i| num(&v[i])));
                    continue;
                }
                for (key, v) in s["set"].as_object().unwrap() {
                    let b = *v == Value::Bool(true);
                    match key.as_str() {
                        "x" => inp.x = num(v),
                        "z" => inp.z = num(v),
                        "run" => inp.run = b,
                        "walk" => inp.walk = b,
                        "jump" => inp.jump = b,
                        "crouch" => inp.crouch = b,
                        _ => panic!("ped input {key}"),
                    }
                }
            }
            p.step(1.0 / 125.0, &ground, &cars, Some(&mut inp), &mut events);
            got_events.extend(events.drain(..).map(|e| (k, e)));
            if logged.get(row) == Some(&k) {
                let tol = if k < 200 { &EARLY } else { &LONG };
                for name in m.names() {
                    let got = ped_value(&p, name);
                    let what = || format!("{} step {k}", case.name);
                    c.value(what, name, got, m.get(row, name), tol);
                }
                row += 1;
            }
            if !c.failures.is_empty() {
                break;
            }
        }
        if c.failures.is_empty() {
            c.eq("ped rows", row, logged.len());
            let want = list(&j["events"]);
            let name = format!("{} events", case.name);
            c.eq(&name, got_events.len(), want.len());
            for ((k, e), w) in got_events.iter().zip(want) {
                let what = format!("{} event at {k}", case.name);
                c.eq(&what, *k, int(&w["step"]));
                let (name, extra) = match e {
                    PedEvent::Bump { v } => ("bump", *v),
                    PedEvent::Step { k, .. } => ("step", f64::from(*k)),
                    PedEvent::Jump => ("jump", f64::NAN),
                };
                c.eq(&what, name, w["t"].as_str().unwrap());
                let wanted = if name == "bump" { &w["v"] } else { &w["k"] };
                c.value(|| what.clone(), "", extra, num(wanted), &LONG);
            }
        }
        println!("{}", c.summary(&case.name));
        total.count += c.count;
        total.failures.extend(c.failures.into_iter().take(6));
    }
    total.done("ped");
}

struct TowWorld {
    cars: Vec<Car>,
    player: usize,
    racer: bool,
    raw: i32,
    events: Vec<(usize, TowEvent)>,
    tick: usize,
}

impl TowHost for TowWorld {
    fn cars(&self) -> &[Car] {
        &self.cars
    }
    fn cars_mut(&mut self) -> &mut [Car] {
        &mut self.cars
    }
    fn player_car(&self) -> Option<usize> {
        Some(self.player)
    }
    fn add_tow_car(&mut self) -> usize {
        let (spec, tyre) = tow_car_setup();
        let mut car = Car::new(spec, tyre, VehicleId::Tow);
        car.id = self.cars.len();
        self.cars.push(car);
        self.cars.len() - 1
    }
    fn emit(&mut self, e: TowEvent) {
        self.events.push((self.tick, e));
    }
    fn moved_to_pit(&mut self, _car: usize, from: usize, to: usize, forward_m: f64) -> bool {
        if self.racer && forward_m > 1500.0 {
            self.raw -= i32::from(to > from);
            return true;
        }
        false
    }
    fn repaired(&mut self, _car: usize) {}
}

#[test]
fn tow_truck_matches_the_original() {
    const PHASES: [TowPhase; 12] = [
        TowPhase::Come,
        TowPhase::Back,
        TowPhase::Ready,
        TowPhase::Hook,
        TowPhase::Winch,
        TowPhase::Level,
        TowPhase::Go,
        TowPhase::Fade,
        TowPhase::Park,
        TowPhase::Lower,
        TowPhase::Off,
        TowPhase::Leave,
    ];
    let t = track("monza");
    let mut total = Check::default();
    let mut ran = 0;
    for case in Case::all("extra") {
        if !case.name.starts_with("tow") {
            continue;
        }
        ran += 1;
        let j = &case.json;
        let opt = &j["opt"];
        let mut target = stock_car(VehicleId::from_key("sedan").unwrap());
        target.place(t, num(&opt["from"]), 2.5, 0.0);
        target.damage = 0.7;
        target.dm.k = 0.7;
        target.lost[3] = true;
        let mut other = stock_car(VehicleId::Gt);
        other.id = 1;
        let at = t.idx(int(&opt["from"]) as i64 + 300) as f64;
        other.place(t, at, -3.0, 0.0);
        let mut w = TowWorld {
            cars: vec![target, other],
            player: usize::from(opt["player"] != "target"),
            racer: opt["racer"] == true,
            raw: 0,
            events: Vec::new(),
            tick: 0,
        };
        let skips: Vec<usize> = list(&opt["skips"]).iter().map(int).collect();
        let mut tow = Tow::new(&mut w, t, 0);
        let m = case.matrix("tow");
        let (a, b) = (case.matrix("truck"), case.matrix("target"));
        let mut row = 0;
        let mut c = Check::default();
        let mut ticks = None;
        // At this tick the original sets the car down with its wheels still at
        // the breakdown and reads the ground far away; we move them with it.
        let cut = (case.name == "tow_player").then_some(4275);
        for k in 0..20_000 {
            if Some(k) == cut {
                break;
            }
            w.tick = k;
            if skips.contains(&k) {
                tow.skip();
            }
            let done = tow.step(&mut w, t, 1.0 / 125.0);
            if row < m.rows && m.get(row, "tick") == k as f64 {
                let what = format!("{} tick {k}", case.name);
                let phase = PHASES.iter().position(|p| *p == tow.k).unwrap();
                c.eq(&what, phase as f64, m.get(row, "k"));
                let has_cable = f64::from(u8::from(tow.cable.is_some()));
                c.eq(&what, has_cable, m.get(row, "cable"));
                let cable = tow.cable.unwrap_or_default();
                let truck = &w.cars[tow.v];
                for (key, kind, got) in [
                    ("S", "S", tow.s),
                    ("D", "D", tow.dd),
                    ("b", "", tow.b),
                    ("vel", "vel", tow.vel),
                    ("fade", "", tow.fade),
                    ("c0", "p0", cable[0][0]),
                    ("c1", "p0", cable[0][1]),
                    ("c2", "p0", cable[0][2]),
                    ("c3", "p0", cable[1][0]),
                    ("c4", "p0", cable[1][1]),
                    ("c5", "p0", cable[1][2]),
                    ("bedA", "", truck.bed_a),
                    ("bedZ", "p0", truck.bed_z),
                ] {
                    c.value(
                        || format!("{what} {key}"),
                        kind,
                        got,
                        m.get(row, key),
                        &LONG,
                    );
                }
                // 원본의 견인차 바퀴 회전각은 NaN이다 (tow.rs 참고)
                let skip = [".rot", "rngCalls"];
                c.car(&format!("{what} truck"), &a, row, truck, 0, &LONG, &skip);
                let skip = ["rngCalls"];
                c.car(
                    &format!("{what} target"),
                    &b,
                    row,
                    &w.cars[0],
                    0,
                    &LONG,
                    &skip,
                );
                row += 1;
            }
            if done {
                ticks = Some(k);
                break;
            }
            if !c.failures.is_empty() {
                break;
            }
        }
        if c.failures.is_empty() && cut.is_none() {
            c.eq("done at", ticks, Some(int(&j["ticks"])));
            c.eq("redo", u8::from(tow.redo), int(&j["redo"]) as u8);
            c.eq("raw", w.raw, num(&j["raw"]) as i32);
            let want = list(&j["events"]);
            c.eq("events", w.events.len(), want.len());
            for ((k, e), x) in w.events.iter().zip(want) {
                c.eq("event tick", *k as i64, num(&x["tick"]) as i64);
                let (name, msg) = match e {
                    TowEvent::Message(m) => ("towmsg", Some(*m)),
                    TowEvent::Beep { .. } => ("beep", None),
                    TowEvent::Cut => ("cut", None),
                };
                c.eq("event", name, x["t"].as_str().unwrap());
                if let Some(msg) = msg {
                    c.eq("message", msg, x["m"].as_str().unwrap());
                }
            }
        }
        println!("{}", c.summary(&case.name));
        total.count += c.count;
        total.failures.extend(c.failures.into_iter().take(10));
    }
    assert_eq!(ran, 2);
    total.done("tow");
}

//! `world.js` 골든 시나리오를 그대로 다시 돌려 사건, 결과, 차 위치를 비교하고,
//! `packCars`와 예측(`predict`)을 비교한다.

use std::fmt::Write as _;
use std::sync::Arc;

use f1_core::circuits::circuit;
use f1_core::physics::PhysicsContext;
use f1_core::snapshot::{pack_cars, predict, unpack_cars, CarState, NetPose};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::{Assist, Grip, SpecPatch, TyreId, VehicleId};
use f1_core::world::{
    Event, EventKind, GameMode, Klass, Phase, Pilot, PitChoice, PlayerMode, Rng, SecondPlayer,
    World, WorldOptions,
};
use serde_json::Value;

const DT: f64 = 1.0 / 60.0;

fn num(v: &Value) -> f64 {
    match v {
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Object(o) => match o.get("$f").and_then(Value::as_str) {
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            Some("-0") => -0.0,
            _ => f64::NAN,
        },
        v => v.as_f64().unwrap_or(f64::NAN),
    }
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn fixture(path: &str) -> Value {
    let p = format!("{}/tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&p).expect("fixture")).expect("json")
}

fn options(o: &Value) -> WorldOptions {
    let flag = |v: &Value| num(v) == 1.0;
    let car = |v: &Value| VehicleId::from_key(v.as_str().unwrap()).unwrap();
    let tyre = |v: &Value| TyreId::from_key(v.as_str().unwrap()).unwrap();
    let pilot = |v: &Value| Pilot {
        team: num(&v["team"]) as usize,
        ..Pilot::new(v["name"].as_str().unwrap(), num(&v["no"]) as u32)
    };
    assert!(o["spec"].as_object().is_some_and(|s| s.is_empty()));
    let a = &o["assist"];
    let mut assist = Assist::NORMAL;
    assist.tc = flag(&a["tc"]);
    assist.abs = flag(&a["abs"]);
    assist.steer = flag(&a["steer"]);
    assist.brake = flag(&a["brake"]);
    assist.gear = flag(&a["gear"]);
    WorldOptions {
        tyre_sim: false,
        warmup_lap: false,
        weather: f1_core::weather::WeatherKind::Clear,
        mode: match o["mode"].as_str().unwrap() {
            "race" => GameMode::Race,
            "time" => GameMode::Time,
            _ => GameMode::Free,
        },
        n_ai: num(&o["nAI"]) as u32,
        skill: num(&o["skill"]),
        laps: num(&o["laps"]) as u32,
        grid: num(&o["grid"]) as u32,
        klass: match o["klass"].as_str().unwrap() {
            "f1" => Klass::F1,
            "hk" => Klass::Hk,
            "off" => Klass::Off,
            "super" => Klass::Super,
            "all" => Klass::All,
            _ => Klass::Same,
        },
        same: flag(&o["same"]),
        car: car(&o["car"]),
        spec: SpecPatch::EMPTY,
        tyre: tyre(&o["tyre"]),
        me: pilot(&o["me"]),
        assist,
        auto_tow: flag(&o["autoTow"]),
        drift_a: num(&o["driftA"]),
        dboost: flag(&o["dboost"]),
        god: flag(&o["god"]),
        pit_t: match o["pitT"].as_str().unwrap() {
            "same" => PitChoice::Same,
            "keep" => PitChoice::Keep,
            t => PitChoice::Tyre(TyreId::from_key(t).unwrap()),
        },
        cheat: flag(&o["cheat"]),
        p2: (!o["p2"].is_null()).then(|| {
            let p = &o["p2"];
            SecondPlayer {
                car: car(&p["car"]),
                spec: SpecPatch::EMPTY,
                tyre: tyre(&p["tyre"]),
                me: pilot(&p["me"]),
                livery: None,
            }
        }),
        // the city and its money are ours; the original has neither
        ..Default::default()
    }
}

/// 시나리오의 `act()`.
fn act(w: &mut World, a: &Value) {
    let t = w.track.clone();
    let car = match &a["car"] {
        Value::Null => None,
        Value::String(s) if s == "me" => w.index_of(w.players[0].me),
        Value::String(s) if s == "cur" => w.players[0].car.or(w.last).and_then(|id| w.index_of(id)),
        Value::String(s) => {
            let k = VehicleId::from_key(s).unwrap();
            w.cars
                .iter()
                .position(|c| c.kind == k && (c.parked || c.d.hook.is_some()))
        }
        v => w.index_of(num(v) as usize),
    };
    let or0 = |v: &Value| if v.is_null() { 0.0 } else { num(v) };
    let place = |w: &mut World, i: usize, fi: usize, d: f64, kmh: f64| {
        w.cars[i].place(&*t, fi as f64, d, kmh);
        w.entries[i].last_i = w.cars[i].loc.i;
    };
    let put = |w: &mut World, x: f64, z: f64, yaw: f64, y: f64| {
        let terrain = w.terrain.clone();
        let p = w.players[0].ped.as_mut().expect("walking player");
        p.ped.put(&(&*t, &*terrain), x, z, yaw, Some(y));
    };
    match a["op"].as_str().unwrap() {
        "input" => {
            let p = usize::from(a["p2"] == true);
            let input = &mut w.players[p].input;
            for (k, v) in a["set"].as_object().unwrap() {
                let x = num(v);
                let on = x != 0.0;
                match k.as_str() {
                    "thr" => input.thr = x,
                    "brk" => input.brk = x,
                    "steer" => input.steer = x,
                    "boost" => input.boost = on,
                    "aero" => input.aero = x as i32,
                    "drift" => input.drift = on,
                    "analog" => input.analog = on,
                    "sens" => input.sens = x,
                    "up" => input.up = on,
                    "dn" => input.dn = on,
                    "x" => input.x = x,
                    "z" => input.z = x,
                    "run" => input.run = on,
                    "walk" => input.walk = on,
                    "jump" => input.jump = on,
                    "crouch" => input.crouch = on,
                    _ => panic!("input {k}"),
                }
            }
        }
        "call" => match a["fn"].as_str().unwrap() {
            "enter" => {
                w.enter(None);
            }
            "exit" => {
                w.exit(false);
            }
            "skill" => w.skill(),
            "cycleTyre" => {
                w.cycle_tyre();
            }
            "callTow" => {
                w.call_tow();
            }
            f => panic!("call {f}"),
        },
        "place" => {
            let i = car.unwrap();
            let fi = if a["s"].is_null() {
                num(&a["fi"]) as usize
            } else {
                t.idx((num(&a["s"]) / t.ds).round() as i64)
            };
            let mut d = or0(&a["d"]);
            if !a["pit"].is_null() {
                let half = if t.pit.side > 0.0 { &t.wl } else { &t.wr };
                d = t.pit.side * (f64::from(half[fi]) + t.pit.off0 + num(&a["pit"]));
            }
            let kmh = or0(&a["kmh"]);
            place(w, i, fi, d, kmh);
            let yaw = or0(&a["yaw"]);
            if yaw != 0.0 {
                let c = &mut w.cars[i];
                let [x, y, z, qw] = c.q;
                let (s, k) = ((yaw / 2.0).sin(), (yaw / 2.0).cos());
                c.q = [k * x + s * z, k * y + s * qw, k * z - s * x, k * qw - s * y];
                c.rotm();
                let (r, v) = (c.r, kmh / 3.6);
                c.v = [-r[2] * v, -r[5] * v, -r[8] * v];
            }
        }
        "placeAhead" => {
            let i = car.unwrap();
            let r = if a["ref"] == "me" {
                w.index_of(w.players[0].me).unwrap()
            } else {
                w.index_of(num(&a["ref"]) as usize).unwrap()
            };
            let loc = w.cars[r].loc;
            let fi = t.idx(loc.i as i64 + (num(&a["dist"]) / t.ds).round() as i64);
            place(w, i, fi, or0(&a["d"]) + loc.d, or0(&a["kmh"]));
        }
        "damage" => {
            let c = &mut w.cars[car.unwrap()];
            for (k, v) in a["dm"].as_object().unwrap() {
                let v = num(v);
                match k.as_str() {
                    "f" => c.dm.f = v,
                    "r" => c.dm.r = v,
                    "l" => c.dm.l = v,
                    "k" => c.dm.k = v,
                    "e" => c.dm.e = v,
                    _ => panic!("dm {k}"),
                }
            }
            c.damage = [c.dm.f, c.dm.r, c.dm.l, c.dm.k, c.dm.e]
                .into_iter()
                .fold(0.0, f64::max);
            if !a["lost"].is_null() {
                for k in 0..4 {
                    c.lost[k] = num(&a["lost"][k]) != 0.0;
                }
            }
            if !a["dead"].is_null() {
                c.dead = num(&a["dead"]) != 0.0;
            }
        }
        "wear" => {
            for wh in &mut w.cars[car.unwrap()].wh {
                wh.wear = num(&a["wear"]);
            }
        }
        "set" => {
            let c = &mut w.cars[car.unwrap()];
            for (k, v) in a["set"].as_object().unwrap() {
                match k.as_str() {
                    "hold" => c.hold = num(v) != 0.0,
                    _ => panic!("set {k}"),
                }
            }
        }
        "pedToDoor" => {
            let i = car.unwrap();
            let d = w.door(i, None);
            let y = w.cars[i].p[1];
            put(w, d[0], d[2], 0.0, y);
        }
        "pedPut" => {
            let c = &w.cars[car.unwrap()];
            let (k, side) = (c.loc.i, num(&a["side"]));
            let (x, y, z) = (
                c.p[0] + f64::from(t.tz[k]) * side,
                c.p[1],
                c.p[2] - f64::from(t.tx[k]) * side,
            );
            put(w, x, z, or0(&a["yaw"]), y);
        }
        "pedAt" => {
            let k = t.idx((num(&a["s"]) / t.ds).round() as i64);
            let p = t.at(k as f64, num(&a["d"]));
            put(w, p.x, p.z, 0.0, p.y);
        }
        "cmd" => {
            w.fsd_cmd(num(&a["level"]) as usize);
        }
        "reset" => {
            let id = w.cars[car.unwrap()].id;
            w.reset(id);
        }
        "goAhead" => {
            let i = w.fsd_car().and_then(|id| w.index_of(id)).unwrap();
            let p = t.at(
                w.cars[i].loc.i as f64 + num(&a["dist"]) / t.ds,
                or0(&a["d"]),
            );
            w.fsd_go(p.x, p.z);
        }
        op => panic!("op {op}"),
    }
}

fn detail(e: &Event) -> String {
    match &e.kind {
        EventKind::Msg(m) => m.clone(),
        EventKind::TowMsg(m) => (*m).to_string(),
        EventKind::Lap { n, valid, .. } => format!("n{n} valid{}", u8::from(*valid)),
        EventKind::Finish { pos } => format!("pos{pos}"),
        EventKind::Sector { n, .. } => format!("s{n}"),
        EventKind::Light { n } => format!("{n}"),
        _ => String::new(),
    }
}

fn golden_detail(e: &Value) -> String {
    match e["t"].as_str().unwrap() {
        "msg" | "towmsg" => e["m"].as_str().unwrap_or_default().to_string(),
        "lap" => format!("n{} valid{}", num(&e["n"]), num(&e["valid"])),
        "finish" => format!("pos{}", num(&e["pos"])),
        "sector" => format!("s{}", num(&e["n"])),
        "light" => format!("{}", num(&e["n"])),
        _ => String::new(),
    }
}

struct Run {
    events: Vec<(u64, String, String)>,
    /// 처음으로 위치가 0.5 m 넘게 어긋난 (프레임, 차, 거리).
    drift: Option<(u64, usize, f64)>,
    world_diff: Option<String>,
    init_err: f64,
    world: World,
}

/// The original leaves a towed car's wheels at the track position of the
/// breakdown, so it drops from the air at the pit; we set it down. These
/// scenarios are compared only up to that drop (`tests/repair.rs` covers it).
const TOW_DROP: [(&str, u64); 1] = [("tow_manual_skip_suzuka.json", 1780)];

fn run(j: &Value, until: Option<u64>) -> Run {
    let id = j["track"].as_str().unwrap();
    let raws = all_raw();
    let raw = raws.iter().find(|r| r.id == id).unwrap();
    let track = Arc::new(Track::new(raw, circuit(id).unwrap()));
    let terrain = Arc::new(Terrain::new(&track));
    let ctx = PhysicsContext {
        grip: Grip::from_key(j["grip"].as_str().unwrap()),
        ..PhysicsContext::default()
    };
    let rng = Rng::new(num(&j["seed"]) as u32);
    let mut w = World::new(track, terrain, options(&j["options"]), ctx, rng);
    assert_eq!(
        w.rng.calls,
        num(&j["rng0"]) as u64,
        "{}: rng calls",
        j["case"]
    );
    assert!(
        (w.go_at - num(&j["goAt"])).abs() < 1e-9,
        "{}: goAt",
        j["case"]
    );
    let cars = list(&j["cars"]);
    assert_eq!(w.cars.len(), cars.len(), "{}: car count", j["case"]);
    for (c, g) in w.cars.iter().zip(cars) {
        assert_eq!(c.id, num(&g[0]) as usize);
        assert_eq!(c.kind.key(), g[1].as_str().unwrap(), "{}", j["case"]);
        assert_eq!(c.tyre.key(), g[2].as_str().unwrap(), "{}", j["case"]);
    }
    let mut init_err: f64 = 0.0;
    for row in list(&j["init"]) {
        let c = w.car(num(&row[0]) as usize).unwrap();
        init_err = init_err.max((c.p[0] - num(&row[1])).hypot(c.p[2] - num(&row[2])));
    }
    let frames = num(&j["frames"]) as u64;
    let checks = list(&j["checks"]);
    let mut next = 0;
    let mut out = Vec::new();
    let mut drift = None;
    let mut world_diff = None;
    for f in 0..until.unwrap_or(frames) {
        for a in list(&j["actions"]) {
            if num(&a["frame"]) as u64 == f {
                act(&mut w, a);
            }
        }
        w.update(DT);
        for e in w.take_events() {
            let k = e.kind.key();
            if !matches!(k, "step" | "bump" | "shift" | "beep") {
                out.push((f, k.to_string(), detail(&e)));
            }
        }
        if next < checks.len() && num(&checks[next]["f"]) as u64 == f {
            let g = &checks[next];
            next += 1;
            for row in list(&g["c"]) {
                let id = num(&row[0]) as usize;
                let e = w.car(id).map_or(f64::INFINITY, |c| {
                    (c.p[0] - num(&row[1])).hypot(c.p[2] - num(&row[3]))
                });
                if drift.is_none() && e > 0.5 {
                    drift = Some((f, id, e));
                }
            }
            let cur = w.players[0].car.map_or(-1.0, |c| c as f64);
            let mine = [
                f64::from(u8::from(w.phase == Phase::Race)),
                w.cars.len() as f64,
                w.ropes.len() as f64,
                cur,
                f64::from(u8::from(w.players[0].mode == PlayerMode::Foot)),
                w.tow.as_ref().map_or(-1.0, |t| t.k as u8 as f64),
            ];
            let gold: Vec<f64> = list(&g["w"]).iter().map(num).collect();
            if world_diff.is_none() && gold != mine {
                world_diff = Some(format!("frame {f}: {mine:?} != {gold:?}"));
            }
        }
    }
    Run {
        events: out,
        drift,
        world_diff,
        init_err,
        world: w,
    }
}

fn golden_events(j: &Value) -> Vec<(u64, String, String)> {
    list(&j["events"])
        .iter()
        .map(|e| {
            (
                num(&e["frame"]) as u64,
                e["t"].as_str().unwrap().to_string(),
                golden_detail(e),
            )
        })
        .collect()
}

/// 앞에서부터 같은 사건 수 (순서, 이름, 내용이 같고 프레임 차이가 `tol` 이하).
fn matching(a: &[(u64, String, String)], b: &[(u64, String, String)], tol: u64) -> usize {
    a.iter()
        .zip(b)
        .take_while(|(a, b)| a.1 == b.1 && a.2 == b.2 && a.0.abs_diff(b.0) <= tol)
        .count()
}

fn cases() -> Vec<String> {
    let dir = format!("{}/tests/fixtures/world", env!("CARGO_MANIFEST_DIR"));
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .expect("fixtures")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// 사건 순서와 시점(3프레임 안), 위치(0.5 m 안), 경기 상태(차 수, 줄, 타고 있는 차,
/// 견인 단계), 난수 소비, 순위, 랩 기록(0.5% 안)이 원본과 같아야 한다.
fn check(file: &str) -> Option<String> {
    let j = fixture(&format!("world/{file}"));
    let until = TOW_DROP.iter().find(|d| d.0 == file).map(|d| d.1);
    let r = run(&j, until);
    let mut g = golden_events(&j);
    g.retain(|e| until.is_none_or(|u| e.0 < u));
    let mut bad = String::new();
    let m = matching(&r.events, &g, 3);
    if m < g.len() || m < r.events.len() {
        let (a, b) = (g.get(m), r.events.get(m));
        let _ = writeln!(bad, "  event {m}: gold {a:?} rust {b:?}");
    }
    if r.init_err > 0.01 || r.drift.is_some() {
        let (i, d) = (r.init_err, r.drift);
        let _ = writeln!(bad, "  position: init {i}, (frame, car, m) {d:?}");
    }
    if let Some(d) = &r.world_diff {
        let _ = writeln!(bad, "  world {d}");
    }
    if until.is_some() {
        return (!bad.is_empty()).then(|| format!("{file}\n{bad}"));
    }
    if r.world.rng.calls != num(&j["rng"]) as u64 {
        let _ = writeln!(bad, "  rng {} != {}", r.world.rng.calls, j["rng"]);
    }
    let order: Vec<usize> = list(&j["order"]).iter().map(|v| num(v) as usize).collect();
    if r.world.order != order {
        let _ = writeln!(bad, "  order {:?} != {order:?}", r.world.order);
    }
    for res in list(&j["results"]) {
        let e = r.world.entry(num(&res["id"]) as usize);
        let times: Vec<f64> = list(&res["times"]).iter().map(num).collect();
        let same = e.is_some_and(|e| {
            f64::from(e.laps) == num(&res["laps"])
                && f64::from(e.finished) == num(&res["finished"])
                && e.times.len() == times.len()
                && e.times
                    .iter()
                    .zip(&times)
                    .all(|(a, b)| (a - b).abs() < b * 0.005)
        });
        if !same {
            let _ = writeln!(bad, "  result {res}");
        }
    }
    (!bad.is_empty()).then(|| format!("{file}\n{bad}"))
}

#[test]
fn world_scenarios_match_the_original() {
    let cases = cases();
    assert!(cases.len() >= 30);
    let bad: Vec<String> = std::thread::scope(|s| {
        let threads: Vec<_> = cases.iter().map(|c| s.spawn(move || check(c))).collect();
        threads
            .into_iter()
            .filter_map(|t| t.join().expect("scenario"))
            .collect()
    });
    assert!(bad.is_empty(), "{}", bad.join(""));
}
fn car_state(s: &Value) -> CarState {
    let int = |v: &Value, lo: f64, hi: f64| {
        let r = f1_core::jsmath::round(num(v));
        if r.is_nan() {
            0.0
        } else {
            r.clamp(lo, hi)
        }
    };
    let arr = |v: &Value| std::array::from_fn(|k| num(&v[k]));
    CarState {
        id: int(&s["id"], 0.0, 255.0) as u8,
        cl: (num(&s["cl"]) as i64 & 255) as u8,
        p: arr(&s["p"]),
        q: std::array::from_fn(|k| num(&s["q"][k])),
        v: arr(&s["v"]),
        w: arr(&s["w"]),
        steer: num(&s["steer"]),
        thr: num(&s["thr"]),
        brk: num(&s["brk"]),
        gear: int(&s["gear"], -127.0, 127.0) as i32,
        fl: int(&s["fl"], 0.0, 255.0) as u8,
        fl2: int(&s["fl2"], 0.0, 255.0) as u8,
        rpm: num(&s["rpm"]),
        slip: num(&s["slip"]),
        lost: num(&s["lost"]) as u8,
        surf: num(&s["surf"]) as u8,
        dm: std::array::from_fn(|k| num(&s["dm"][k])),
        raw: int(&s["raw"], -32767.0, 32767.0) as i32,
        i: int(&s["i"], -32767.0, 32767.0) as i32,
        soc: num(&s["soc"]),
        ty: s["ty"]
            .as_str()
            .and_then(TyreId::from_key)
            .unwrap_or(TyreId::Soft),
        fix: int(&s["fix"], 0.0, 255.0) as u8,
        laps: int(&s["laps"], 0.0, 255.0) as u8,
        fin: num(&s["fin"]),
        bed: num(&s["bed"]),
        bl: num(&s["bl"]),
    }
}

#[test]
fn pack_cars_is_byte_exact() {
    let j = fixture("net/pack.json");
    let mut checked = 0;
    for (k, case) in list(&j["cases"]).iter().enumerate() {
        let states: Vec<CarState> = list(&case["states"]).iter().map(car_state).collect();
        let hex = case["bytes"].as_str().expect("hex");
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
            .collect();
        // `ty`가 없는 상태는 0으로 압축된다 (타입이 있는 Rust에서는 나올 수 없다)
        if list(&case["states"])
            .iter()
            .any(|s| s["ty"].as_str().and_then(TyreId::from_key).is_none())
        {
            continue;
        }
        assert_eq!(pack_cars(&states), bytes, "case {k}");
        let back = unpack_cars(&bytes);
        let gold = list(&case["decoded"]);
        assert_eq!(back.len(), gold.len(), "case {k}: decoded count");
        for (a, g) in back.iter().zip(gold) {
            let b = car_state(g);
            // 다시 압축하면 같은 바이트가 나와야 한다 (q는 정규화되어 있다)
            assert_eq!(a.p, b.p);
            assert_eq!(a.v, b.v);
            for i in 0..4 {
                assert!((a.q[i] - b.q[i]).abs() < 1e-12);
            }
            assert_eq!(
                (a.gear, a.fl, a.fl2, a.lost, a.surf, a.raw, a.i, a.ty, a.laps),
                (b.gear, b.fl, b.fl2, b.lost, b.surf, b.raw, b.i, b.ty, b.laps)
            );
            assert_eq!(
                (a.steer, a.thr, a.rpm, a.fin, a.bl, a.bed, a.dm),
                (b.steer, b.thr, b.rpm, b.fin, b.bl, b.bed, b.dm)
            );
        }
        checked += 1;
    }
    assert!(checked > 0);
}

#[test]
fn predict_matches_the_original() {
    let j = fixture("net/predict.json");
    for (k, case) in list(&j["cases"]).iter().enumerate() {
        let s = &case["ns"];
        let arr = |v: &Value| std::array::from_fn(|k| num(&v[k]));
        let pose = NetPose {
            p: arr(&s["p"]),
            q: std::array::from_fn(|k| num(&s["q"][k])),
            v: arr(&s["v"]),
            w: arr(&s["w"]),
            t: num(&s["t"]),
            al: num(&s["al"]),
            sp: num(&s["sp"]),
        };
        let o = predict(&pose, num(&case["now"]));
        let g = &case["out"];
        for i in 0..3 {
            assert!((o.p[i] - num(&g["p"][i])).abs() < 1e-9, "case {k} p");
            assert!((o.v[i] - num(&g["v"][i])).abs() < 1e-9, "case {k} v");
        }
        for i in 0..4 {
            assert!((o.q[i] - num(&g["q"][i])).abs() < 1e-9, "case {k} q");
        }
    }
}

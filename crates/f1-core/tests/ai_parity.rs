//! `ai.js`와의 일치 시험. 기준값(`fixtures/ai`)은 Node로 원본 모듈을 실행해 만들었다.
//! 허용 오차는 플레이에서 차이가 나지 않는 수준이다.

use f1_core::ai::{lap_sim, spec_sheet, zones, Driver, DriverOpts, Obstacle, PedObstacle};
use f1_core::circuits::circuit;
use f1_core::physics::{collide, Car, DriverKind, Loc, STEP};
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::{fsd_spec, fsd_use, Grip, SpecPatch, TyreId, VehicleId, CHEAT};
use serde_json::Value;

const H: f64 = 1.0 / 125.0;

fn path(name: &str) -> String {
    format!("{}/tests/fixtures/ai/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(path(name)).expect(name)).expect(name)
}

fn num(v: &Value) -> f64 {
    match v.get("$f").and_then(Value::as_str) {
        Some("NaN") | Some("undefined") => f64::NAN,
        Some("Infinity") => f64::INFINITY,
        Some("-Infinity") => f64::NEG_INFINITY,
        Some("-0") => -0.0,
        _ => v.as_f64().unwrap_or_else(|| panic!("number: {v}")),
    }
}

fn int(v: &Value) -> usize {
    num(v) as usize
}

fn text(v: &Value) -> &str {
    v.as_str().expect("string")
}

fn list(v: &Value) -> &[Value] {
    v.as_array().expect("array")
}

fn track(id: &str) -> Track {
    let raw = all_raw();
    let r = raw.iter().find(|r| r.id == id).expect(id);
    Track::new(r, circuit(id).expect(id))
}

fn kind(v: &Value) -> VehicleId {
    VehicleId::from_key(text(v)).expect("vehicle")
}

fn tyre(v: &Value) -> TyreId {
    TyreId::from_key(text(v)).expect("tyre")
}

fn patch(v: &Value) -> SpecPatch {
    let mut p = SpecPatch::EMPTY;
    if let Some(o) = v.as_object() {
        for (k, x) in o {
            if x.get("$f").and_then(Value::as_str) != Some("undefined") {
                assert!(p.set(k, num(x)), "spec key {k}");
            }
        }
    }
    p
}

fn stock(k: VehicleId) -> Car {
    Car::new(SpecPatch::EMPTY, TyreId::Soft, k)
}

fn yaw_car(c: &mut Car, a: f64) {
    let [x, y, z, w] = c.q;
    let (s, k) = ((a / 2.0).sin(), (a / 2.0).cos());
    c.q = [k * x + s * z, k * y + s * w, k * z - s * x, k * w - s * y];
    c.rotm();
}

/// 최대 편차를 모아 한꺼번에 확인한다.
#[derive(Default)]
struct Check {
    failures: Vec<String>,
}

impl Check {
    fn near(&mut self, what: impl Fn() -> String, got: f64, want: f64, tol: f64) -> f64 {
        let d = (got - want).abs();
        if !(d <= tol || got == want || got.is_nan() && want.is_nan()) {
            self.failures
                .push(format!("{}: got {got}, want {want}", what()));
        }
        if d.is_nan() {
            0.0
        } else {
            d
        }
    }
    fn ok(&mut self, cond: bool, what: impl Fn() -> String) {
        if !cond {
            self.failures.push(what());
        }
    }
    fn done(self) {
        assert!(
            self.failures.is_empty(),
            "{} mismatches:\n{}",
            self.failures.len(),
            self.failures[..self.failures.len().min(30)].join("\n")
        );
    }
}

#[test]
fn zones_match() {
    let want = json("zones.json");
    for (id, ranges) in want.as_object().unwrap() {
        let t = track(id);
        let mut z = vec![0.0_f32; t.n];
        for r in list(ranges) {
            z[int(&r[0])..int(&r[1])].fill(1.0);
        }
        assert_eq!(zones(&t), z, "{id}");
    }
}

#[test]
fn lapsim_matches() {
    let want = json("lapsim.json");
    let prof: Vec<f32> = std::fs::read(path("lapsim.f32"))
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let mut c = Check::default();
    let (mut dv, mut dt) = (0.0_f64, 0.0_f64);
    for (id, runs) in want.as_object().unwrap() {
        let t = track(id);
        for r in list(runs) {
            let gp = Grip::from_key(text(&r["grip"]));
            let mut car = stock(kind(&r["type"]));
            // 원본은 계산된 제원 전체를 넘겼다
            car.spec.apply(&patch(&r["spec"]));
            let got = lap_sim(&t, &car.spec, tyre(&r["tyre"]), num(&r["use"]), &gp);
            let name = || format!("{id} {} {}", r["type"], r["label"]);
            let time = num(&r["time"]);
            dt = dt.max(c.near(name, got.time, time, time * 0.001) / time);
            c.near(name, got.vmax, num(&r["vmax"]), 0.36);
            c.near(name, got.vmin, num(&r["vmin"]), 0.36);
            if let Some(o) = r.get("profile") {
                for (i, &v) in got.v.iter().enumerate() {
                    let w = f64::from(prof[int(o) + i]);
                    dv = dv.max(c.near(name, f64::from(v), w, 0.1));
                }
            }
        }
    }
    println!("lapSim: max speed deviation {dv:e} m/s, max time deviation {dt:e} (relative)");
    c.done();
}

#[test]
fn spec_sheet_matches() {
    let want = json("specsheet.json");
    let mut c = Check::default();
    for s in list(&want["sheets"]) {
        let gp = Grip::from_key(s.get("grip").and_then(Value::as_str).unwrap_or("high"));
        let d = s["type"].as_str().map(|_| kind(&s["type"]).def());
        let spec = match text(&s["variant"]) {
            "mods" => patch(&s["spec"]),
            "cheat" => CHEAT,
            _ => SpecPatch::EMPTY,
        };
        let g = spec_sheet(&spec, d, &gp);
        for (k, got) in [
            ("t100", g.t100),
            ("t200", g.t200),
            ("t300", g.t300),
            ("top", g.top),
            ("g150", g.g150),
            ("g250", g.g250),
            ("b300", g.b300),
            ("pw", g.pw),
        ] {
            let w = num(&s["sheet"][k]);
            let name = || format!("{} {} {k}", s["type"], s["variant"]);
            c.near(name, got, w, w.abs() * 0.001 + 1e-9);
        }
    }
    c.done();
}

#[test]
fn target_and_plan_match() {
    let want = json("target_plan.json");
    let gp = Grip::default();
    let mut c = Check::default();
    let ids: Vec<&str> = list(&want["targetTrackOrder"]).iter().map(text).collect();
    let tracks: Vec<Track> = ids.iter().map(|id| track(id)).collect();

    let a = &want["arrays"]["target"];
    let fields: Vec<&str> = list(&a["fields"]).iter().map(text).collect();
    let data: Vec<f64> = std::fs::read(path("target_plan__target.f64"))
        .unwrap()
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| f64::from_le_bytes(*b))
        .collect();
    let types = [VehicleId::F1, VehicleId::Sedan, VehicleId::Rally];
    let mut drivers: Vec<Driver> = tracks
        .iter()
        .zip(types)
        .map(|(t, k)| {
            let mut car = stock(k);
            car.place(t, 50.0, 0.0, 0.0);
            let o = DriverOpts {
                skill: Some(0.97),
                seed: Some(3.0),
                use_: None,
            };
            Driver::new(&car, t, o, &gp)
        })
        .collect();
    let mut dmax = 0.0_f64;
    for row in data.chunks_exact(fields.len()) {
        let get = |name: &str| {
            if let Some(v) = a["const"].get(name) {
                return num(v);
            }
            let name = a["alias"].get(name).map_or(name, text);
            row[fields.iter().position(|f| *f == name).expect(name)]
        };
        let k = get("track") as usize;
        drivers[k].ext = get("ext");
        let (x, z, j) = drivers[k].target(
            &tracks[k],
            get("i") as usize,
            get("f"),
            get("dist"),
            get("off"),
        );
        dmax = dmax.max(c.near(|| "target x".into(), x, get("x"), 0.01));
        dmax = dmax.max(c.near(|| "target z".into(), z, get("z"), 0.01));
        c.near(|| "target j".into(), j as f64, get("j"), 0.0);
    }

    for (n, p) in list(&want["plans"]).iter().enumerate() {
        let t = &tracks[ids.iter().position(|i| *i == text(&p["track"])).unwrap()];
        let (i, d, v) = (int(&p["i"]), num(&p["d"]), num(&p["v"]));
        let mut me = stock(kind(&p["type"]));
        me.place(t, i as f64, d, v * 3.6);
        let o = DriverOpts {
            skill: Some(num(&p["skill"])),
            seed: Some(num(&p["seed"])),
            use_: None,
        };
        let mut drv = Driver::new(&me, t, o, &gp);
        let b = &p["before"];
        drv.off = num(&b["off"]);
        drv.want = num(&b["want"]);
        let others: Vec<Car> = list(&p["others"])
            .iter()
            .map(|o| {
                let mut car = stock(kind(&o["type"]));
                car.place(t, num(&o["fi"]), num(&o["d"]), num(&o["kmh"]));
                if num(&o["yaw"]) != 0.0 {
                    yaw_car(&mut car, num(&o["yaw"]));
                }
                car.v_f = num(&o["vF"]);
                car.parked = o["parked"].as_bool().unwrap();
                car.driver = match o["driver"].as_str() {
                    Some("human") => DriverKind::Human,
                    Some(_) => DriverKind::Ai,
                    None => DriverKind::None,
                };
                car
            })
            .collect();
        drv.plan(&me, t, others.iter().map(Obstacle::Car), v);
        let w = &p["after"];
        let name = |k: &str| format!("plan {n} {k}");
        dmax = dmax.max(c.near(|| name("want"), drv.want, num(&w["want"]), 0.01));
        c.near(|| name("lim"), drv.lim, num(&w["lim"]), 0.1);
        c.near(|| name("ext"), drv.ext, num(&w["ext"]), 0.01);
        c.near(|| name("jam"), drv.jam, num(&w["jam"]), 1e-9);
        c.near(|| name("wt"), drv.wt, num(&w["wt"]), 1e-9);
        c.ok(Some(drv.urge) == flag(&w["urge"]), || name("urge"));
        c.ok(Some(drv.close) == flag(&w["close"]), || name("close"));
    }
    println!("target/plan: max offset deviation {dmax:e} m");
    c.done();
}

/// JS의 참/거짓 (`urge`는 0/1, `close`는 bool).
fn flag(v: &Value) -> Option<bool> {
    v.as_bool().or_else(|| v.as_f64().map(|x| x != 0.0))
}

/// `World.fsdSet`과 같은 순서로 자율주행을 켠다.
fn fsd_driver(car: &mut Car, t: &Track, level: usize, gp: &Grip) -> Driver {
    let mut spec = car.stock();
    let p = fsd_spec(level, &spec, car.d, t.dirt);
    spec.apply(&p);
    let use_ = fsd_use(level, &car.stock()) * 0.955;
    let prof = lap_sim(t, &spec, car.tyre, use_, gp).v;
    let o = DriverOpts {
        skill: Some(1.0),
        ..Default::default()
    };
    let mut d = Driver::new(car, t, o, gp);
    d.off = car.loc.d - f64::from(t.line[car.loc.i]);
    d.prof = prof;
    car.set_fsd(level, t.dirt);
    d
}

/// `World.reset`
fn reset(t: &Track, car: &mut Car, d: &mut Driver) {
    let i = car.loc.i;
    car.dents.truncate(24);
    let line = f64::from(t.line[i]);
    car.place(t, i as f64, line.clamp(-3.0, 3.0), 0.0);
    for w in &mut car.wh {
        w.om = 0.0;
    }
    d.stuck = 0.0;
    d.tried = 0;
}

struct Lap {
    name: String,
    time: Option<f64>,
}

fn solo_lap(want: &Value, c: &mut Check) -> Lap {
    let id = text(&want["track"]);
    let t = track(id);
    let gp = Grip::from_key(text(&want["grip"]));
    let mut car = Car::new(SpecPatch::EMPTY, tyre(&want["tyre"]), kind(&want["type"]));
    let s0 = (-(60.0 / t.ds).round() as i64).rem_euclid(t.n as i64) as usize;
    car.place(&t, s0 as f64, f64::from(t.line[s0]), 0.0);
    let fsd = int(&want["fsd"]);
    let mut d = if fsd != 0 {
        fsd_driver(&mut car, &t, fsd, &gp)
    } else {
        let o = DriverOpts {
            skill: Some(num(&want["skill"])),
            seed: Some(3.0),
            use_: None,
        };
        Driver::new(&car, &t, o, &gp)
    };
    car.driver = DriverKind::Ai;
    let name = format!("{id} {} fsd{fsd}", car.kind.key());
    let (mut last, mut laps, mut start) = (car.loc.i, 0, 0);
    let (mut off_ticks, mut excursions, mut resets, mut was_off) = (0, 0, 0, false);
    let (mut max_hit, mut time) = (0.0_f64, None);
    let (mut early, mut sample) = (0, 0);
    let (mut d_off, mut d_d, mut d_v) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut rnd = || 0.5;
    for tick in 0..25_000_u32 {
        d.update(&mut car, &t, H, Some(std::iter::empty::<Obstacle<'_>>()));
        car.control(&t, &mut rnd);
        for _ in 0..8 {
            car.step(&t, &gp, STEP);
        }
        if d.stuck > 3.2 {
            reset(&t, &mut car, &mut d);
            resets += 1;
        }
        let off = car.on_track == Some(0);
        if off {
            off_ticks += 1;
            if !was_off {
                excursions += 1;
            }
        }
        was_off = off;
        max_hit = max_hit.max(car.hit);
        let i = car.loc.i;
        let mut done = false;
        if (i as f64 - last as f64) < -(t.n as f64) / 2.0 {
            laps += 1;
            if laps == 2 {
                time = Some(f64::from(tick - start) * H);
                done = true;
            }
            start = tick;
        }
        last = i;
        if tick < 500 && tick % 25 == 24 {
            let w = &want["early"][early];
            early += 1;
            let at = |k: &str| format!("{name} tick {tick} {k}");
            c.near(|| at("steer"), car.steer, num(&w[1]), 0.005);
            c.near(|| at("thr"), car.thr, num(&w[2]), 0.02);
            c.near(|| at("brk"), car.brk, num(&w[3]), 0.02);
            c.near(|| at("off"), d.off, num(&w[4]), 0.01);
            c.near(|| at("vT"), d.v_t, num(&w[5]), 0.1);
        }
        if tick % 125 == 0 {
            if let Some(w) = want["samples"].get(sample) {
                d_d = d_d.max((car.loc.d - num(&w[2])).abs());
                d_off = d_off.max((d.off - num(&w[3])).abs());
                d_v = d_v.max((car.v_f - num(&w[4])).abs());
            }
            sample += 1;
        }
        if done {
            break;
        }
    }
    let lap_time = want["lapTime"].as_f64();
    println!(
        "{name:28} lap {:8.3} (JS {:8.3})  off {off_ticks:4} (JS {:4})  resets {resets}  max dev: off {d_off:.2e} m, d {d_d:.2e} m, v {d_v:.2e} m/s",
        time.unwrap_or(f64::NAN),
        lap_time.unwrap_or(f64::NAN),
        int(&want["offTicks"]),
    );
    match (time, lap_time) {
        (Some(g), Some(w)) => {
            c.near(|| format!("{name} lap time"), g, w, w * 0.005);
        }
        (g, w) => c.ok(g == w, || format!("{name} lap {g:?} want {w:?}")),
    }
    let most = |w: &Value, slack: f64| num(w) * 1.05 + slack;
    c.ok(
        f64::from(off_ticks) <= most(&want["offTicks"], 10.0),
        || format!("{name} off-track ticks {off_ticks}"),
    );
    c.ok(excursions <= int(&want["excursions"]) + 1, || {
        format!("{name} excursions {excursions}")
    });
    c.ok(resets <= int(&want["resets"]), || {
        format!("{name} resets {resets}")
    });
    c.ok(max_hit <= most(&want["maxHit"], 0.5), || {
        format!("{name} hit {max_hit}")
    });
    c.ok(car.damage <= num(&want["damage"]) + 0.01, || {
        format!("{name} damage {}", car.damage)
    });
    c.ok(d_off <= 0.01, || format!("{name} line offset {d_off}"));
    Lap { name, time }
}

#[test]
fn solo_laps_match() {
    let want = json("laps.json");
    let mut c = Check::default();
    let laps: Vec<Lap> = list(&want).iter().map(|w| solo_lap(w, &mut c)).collect();
    let circuits = laps.iter().filter(|l| l.name.ends_with("f1 fsd0")).count();
    assert_eq!(circuits, 11);
    for l in &laps {
        assert!(l.time.is_some(), "{} did not finish", l.name);
    }
    c.done();
}

struct Entry {
    car: Car,
    driver: Option<Driver>,
}

#[test]
fn scenarios_match() {
    let want = json("scenarios.json");
    let gp = Grip::default();
    let mut c = Check::default();
    for s in list(&want) {
        let name = text(&s["name"]);
        let t = track(text(&s["track"]));
        let at = |v: &Value| (num(v) as i64).rem_euclid(t.n as i64) as usize;
        let mut cars: Vec<Entry> = list(&s["cars"])
            .iter()
            .enumerate()
            .map(|(k, x)| {
                let mut car = stock(kind(&x["type"]));
                car.id = k;
                car.place(&t, at(&x["at"]) as f64, num(&x["d"]), num(&x["kmh"]));
                let opt = |key: &str| x.get(key).map(num);
                if let Some(a) = opt("yaw") {
                    yaw_car(&mut car, a);
                }
                if x.get("driver").is_some() {
                    car.parked = true;
                    car.brk = 1.0;
                    return Entry { car, driver: None };
                }
                let mut d = match opt("fsd") {
                    Some(l) => fsd_driver(&mut car, &t, l as usize, &gp),
                    None => {
                        let o = DriverOpts {
                            skill: opt("skill"),
                            seed: Some(opt("seed").unwrap_or(3.0 + k as f64)),
                            use_: None,
                        };
                        Driver::new(&car, &t, o, &gp)
                    }
                };
                if let Some(v) = opt("limit") {
                    d.limit = v;
                }
                if let Some(v) = opt("retire") {
                    d.retire = v;
                }
                if let Some(v) = opt("haltD") {
                    d.halt = 3;
                    d.halt_d = Some(v);
                }
                car.driver = DriverKind::Ai;
                Entry {
                    car,
                    driver: Some(d),
                }
            })
            .collect();
        let ped = s.get("ped").map(|p| {
            let p_ = &s["pedP"];
            PedObstacle {
                loc: Loc {
                    i: int(&p["at"]),
                    d: num(&p["d"]),
                    ..Loc::default()
                },
                p: [num(&p_[0]), num(&p_[1]), num(&p_[2])],
            }
        });
        let (mut hits, mut resets, mut row) = (0, 0, 0);
        let mut reversed = vec![0; cars.len()];
        let mut rnd = || 0.5;
        let (mut d_off, mut d_d) = (0.0_f64, 0.0_f64);
        for tick in 0..int(&s["ticks"]) {
            #[allow(clippy::needless_range_loop)]
            for k in 0..cars.len() {
                let (before, rest) = cars.split_at_mut(k);
                let (e, after) = rest.split_first_mut().unwrap();
                if let Some(d) = &mut e.driver {
                    let others = before
                        .iter()
                        .chain(after.iter())
                        .map(|o| Obstacle::Car(&o.car))
                        .chain(ped.map(Obstacle::Ped));
                    d.update(&mut e.car, &t, H, Some(others));
                    if d.rev > 0.0 {
                        reversed[k] += 1;
                    }
                    if d.stuck > 3.2 {
                        reset(&t, &mut e.car, d);
                        resets += 1;
                    }
                } else {
                    e.car.thr = 0.0;
                    e.car.brk = 1.0;
                }
                e.car.control(&t, &mut rnd);
            }
            for _ in 0..8 {
                for e in &mut cars {
                    e.car.step(&t, &gp, STEP);
                }
            }
            for i in 0..cars.len() {
                let (a, b) = cars.split_at_mut(i + 1);
                for o in b {
                    if collide(&mut a[i].car, &mut o.car, &mut rnd) > 1.2 {
                        hits += 1;
                    }
                }
            }
            if tick % 50 == 49 {
                let w = &s["rows"][row];
                row += 1;
                for (k, e) in cars.iter().enumerate() {
                    let w = &w[k];
                    let at = |f: &str| format!("{name} tick {tick} car {k} {f}");
                    let car = &e.car;
                    let pos = car.loc.i as f64 + car.loc.f;
                    let mut gap = (pos - num(&w[0])).abs();
                    gap = gap.min(t.n as f64 - gap) * t.ds;
                    c.near(|| at("s"), gap, 0.0, 0.25);
                    d_d = d_d.max(c.near(|| at("d"), car.loc.d, num(&w[1]), 0.05));
                    c.near(|| at("v"), car.v_f, num(&w[2]), 0.1);
                    let d = e.driver.as_ref();
                    let off = d.map_or(0.0, |d| d.off);
                    d_off = d_off.max(c.near(|| at("off"), off, num(&w[3]), 0.01));
                    c.near(|| at("want"), d.map_or(0.0, |d| d.want), num(&w[4]), 0.01);
                    c.near(|| at("lim"), d.map_or(1e9, |d| d.lim), num(&w[5]), 0.1);
                    c.near(|| at("thr"), car.thr, num(&w[6]), 0.05);
                    c.near(|| at("brk"), car.brk, num(&w[7]), 0.05);
                    c.near(|| at("steer"), car.steer, num(&w[8]), 0.02);
                    c.near(|| at("gear"), f64::from(car.gear), num(&w[9]), 0.0);
                }
            }
        }
        println!("{name:24} hits {hits} resets {resets} reverse ticks {reversed:?}  max dev: off {d_off:.2e} m, d {d_d:.2e} m");
        c.ok(hits == int(&s["hits"]), || format!("{name} hits {hits}"));
        c.ok(resets == int(&s["resets"]), || {
            format!("{name} resets {resets}")
        });
        for (k, r) in reversed.iter().enumerate() {
            c.near(
                || format!("{name} car {k} reverse ticks"),
                f64::from(*r),
                num(&s["reversed"][k]),
                2.0,
            );
        }
    }
    c.done();
}

/// `cargo test --release -p f1-core --test ai_parity -- --ignored --nocapture`
#[test]
#[ignore = "timing"]
fn ai_cpu_cost() {
    let gp = Grip::default();
    let t = track("spa");
    let t0 = std::time::Instant::now();
    for _ in 0..20 {
        std::hint::black_box(lap_sim(
            &t,
            &stock(VehicleId::F1).spec,
            TyreId::Soft,
            0.93,
            &gp,
        ));
    }
    println!("lap_sim(spa): {:.2} ms", t0.elapsed().as_secs_f64() * 50.0);

    // 20대가 바짝 붙어 달린다
    let mut cars: Vec<Entry> = (0..20)
        .map(|g| {
            let mut car = stock(VehicleId::F1);
            let i = (t.n - 3 - g * 3) % t.n;
            car.place(&t, i as f64, if g % 2 == 1 { -3.0 } else { 3.0 }, 0.0);
            car.driver = DriverKind::Ai;
            let o = DriverOpts {
                seed: Some(g as f64),
                ..Default::default()
            };
            let d = Driver::new(&car, &t, o, &gp);
            Entry {
                car,
                driver: Some(d),
            }
        })
        .collect();
    let mut rnd = || 0.5;
    let mut spent = std::time::Duration::ZERO;
    let ticks = 5000;
    for _ in 0..ticks {
        #[allow(clippy::needless_range_loop)]
        for k in 0..cars.len() {
            let (before, rest) = cars.split_at_mut(k);
            let (e, after) = rest.split_first_mut().unwrap();
            let d = e.driver.as_mut().unwrap();
            let others = before
                .iter()
                .chain(after.iter())
                .map(|o| Obstacle::Car(&o.car));
            let t0 = std::time::Instant::now();
            d.update(&mut e.car, &t, H, Some(others));
            spent += t0.elapsed();
            e.car.control(&t, &mut rnd);
        }
        for _ in 0..8 {
            for e in &mut cars {
                e.car.step(&t, &gp, STEP);
            }
        }
    }
    let us = spent.as_secs_f64() * 1e6 / f64::from(ticks * 20);
    println!(
        "Driver::update with 20 cars: {us:.2} us per driver per tick ({:.2} ms of CPU per simulated second for 20)",
        us * 20.0 * 125.0 / 1000.0
    );
}

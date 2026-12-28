//! 차량 물리가 원본 `physics.js`와 같게 움직이는지 확인한다.
//! 허용 오차와 골든 값 형식은 [`physics_golden`]에 있다.

mod physics_golden;

use f1_core::physics::{self, collide, Car, Dent, FlightInput};
use f1_core::vehicles::{fsd_spec, fsd_use, Grip, Shape, VehicleId, FSD, SPEC};
use physics_golden::*;
use serde_json::Value;

/// 값 하나짜리 표: 원본 함수와 1e-9 상대 오차.
const TABLE: Tolerance = Tolerance {
    pos: 1e-9,
    speed: 1e-9,
    angle: 1e-9,
    rel: 1e-9,
};

fn close(c: &mut Check, what: &str, got: f64, want: f64) {
    c.value(|| what.to_string(), "", got, want, &TABLE);
}

fn spec_matches(c: &mut Check, what: &str, got: &f1_core::vehicles::Spec, want: &Value) {
    for (k, v) in want.as_object().unwrap() {
        let g = got.get(k).unwrap_or(f64::NAN);
        close(c, &format!("{what}.{k}"), g, num(v));
    }
}

#[test]
fn functions_match_the_original() {
    let mut c = Check::default();
    let case = Case::load("physics", "curves");
    let m = case.matrix("mf");
    for r in 0..m.rows {
        close(&mut c, "mf", physics::mf(m.get(r, "s")), m.get(r, "mf"));
    }
    let m = case.matrix("muLoad");
    for r in 0..m.rows {
        let got = physics::mu_load(m.get(r, "fz"));
        close(&mut c, "muLoad", got, m.get(r, "mu"));
    }
    let m = case.matrix("powCurve");
    for r in 0..m.rows {
        let rpm = m.get(r, "rpm");
        close(&mut c, "ice", physics::ice_curve(rpm), m.get(r, "ice"));
        for (shape, key) in [
            (Shape::Ice, "default"),
            (Shape::Na, "na"),
            (Shape::Turbo, "turbo"),
            (Shape::Ev, "ev"),
        ] {
            close(&mut c, key, physics::pow_curve(rpm, shape), m.get(r, key));
        }
    }
    let m = case.matrix("mguLimit");
    for r in 0..m.rows {
        let k = m.get(r, "kmh");
        let got = physics::mgu_limit(k, false);
        close(&mut c, "mgu", got, m.get(r, "normal"));
        let got = physics::mgu_limit(k, true);
        close(&mut c, "mgu boost", got, m.get(r, "boost"));
    }
    for row in list(&case.json["latK_brkK"]) {
        let gp = Grip::from_key(row["grip"].as_str().unwrap());
        let spec = stock_car(vehicle(&row["type"])).spec;
        let what = format!("{} {}", row["grip"], row["type"]);
        close(&mut c, &what, physics::lat_k(&spec, &gp), num(&row["latK"]));
        close(&mut c, &what, physics::brk_k(&spec, &gp), num(&row["brkK"]));
    }
    for row in list(&case.json["fsdSpec"]) {
        let kind = vehicle(&row["type"]);
        let level = int(&row["L"]);
        let base = stock_car(kind).spec;
        let patch = fsd_spec(level, &base, kind.def(), num(&row["dirt"]));
        let what = format!("fsd {} {level}", row["type"]);
        for (k, v) in row["fsdSpec"].as_object().unwrap() {
            let got = patch.get(k).unwrap_or(f64::NAN);
            close(&mut c, &format!("{what}.{k}"), got, num(v));
        }
        close(&mut c, &what, fsd_use(level, &base), num(&row["fsdUse"]));
    }
    assert_eq!(FSD.len(), 6);
    assert_eq!(SPEC.mass, 778.0);
    for id in ["canyon", "forest"] {
        for off in [0u8, 1] {
            let name = format!("roadMu_{id}_off{off}");
            if case.json["arrays"][&name].is_null() {
                continue;
            }
            let rs = track(id).rs.as_ref().unwrap();
            let got = physics::road_mu(rs, Some(f64::from(off)));
            c.eq(&name, got, case.f32s(&name));
        }
    }
    c.done("physics functions");
}

#[test]
fn derived_constants_match_the_original() {
    let mut c = Check::default();
    let case = Case::load("physics", "derived");
    let constants = Case::load("physics", "constants");
    let t = track("monza");
    for row in list(&case.json["cars"]) {
        let kind = vehicle(&row["type"]);
        let variant = row["variant"].as_str().unwrap();
        let what = format!("{} {variant}", row["type"]);
        let car = match variant {
            "stock" => stock_car(kind),
            "mods" => new_car(kind, &row["mods"], &Value::Null, &Value::Null),
            "cheat" => {
                let cheat = &constants.json["constants"]["CHEAT"];
                new_car(kind, &Value::Null, &Value::Null, cheat)
            }
            fsd => {
                let mut car = stock_car(kind);
                car.place(t, 0.0, 0.0, 0.0);
                car.set_fsd(fsd[3..].parse().unwrap(), t.dirt);
                for i in 0..3 {
                    close(&mut c, &what, car.p[i], num(&row["p"][i]));
                }
                car
            }
        };
        let d = &row["derived"];
        for (key, got) in [
            ("m", car.m),
            ("Ix", car.ix),
            ("Iy", car.iy),
            ("Iz", car.iz),
            ("kf", car.kf),
            ("kr", car.kr),
            ("cf", car.cf),
            ("cr", car.cr),
            ("arf", car.arf),
            ("arr", car.arr),
            ("sagF", car.sag_f),
            ("sagR", car.sag_r),
            ("hr", car.hr),
            ("brakeMax", car.brake_max),
        ] {
            close(&mut c, &format!("{what} {key}"), got, num(&d[key]));
        }
        for (got, want) in car.gears.iter().zip(list(&d["gears"])) {
            close(&mut c, &format!("{what} gear"), *got, num(want));
        }
        let name = format!("{what} push");
        c.eq(&name, car.push.is_some(), !d["push"].is_null());
        if let Some(p) = car.push {
            for (key, got) in [("v0", p.v0), ("a", p.a), ("b", p.b), ("vt", p.vt)] {
                close(&mut c, &name, got, num(&d["push"][key]));
            }
        }
        spec_matches(&mut c, &what, &car.spec, &d["spec"]);
        for (w, want) in car.wh.iter().zip(list(&d["wheels"])) {
            close(&mut c, &format!("{what} lx"), w.lx, num(&want["lx"]));
            close(&mut c, &format!("{what} lz"), w.lz, num(&want["lz"]));
        }
        if variant == "stock" {
            spec_matches(&mut c, &what, &car.stock(), &row["stock"]);
        }
    }
    c.done("derived constants");
}

#[test]
fn place_matches_the_original() {
    let mut c = Check::default();
    let case = Case::load("physics", "place");
    let m = case.matrix("state");
    for (r, i) in list(&case.json["inputs"]).iter().enumerate() {
        let id = i["track"].as_str().unwrap();
        let mut car = stock_car(vehicle(&i["type"]));
        car.place(track(id), num(&i["fi"]), num(&i["d"]), num(&i["kmh"]));
        let what = format!("row {r} {id} {}", i["type"]);
        c.car(&what, &m, r, &car, 0, &EARLY, &[]);
    }
    c.done("place");
}

/// 생성기의 `carRow`에서 충돌에 쓰는 상태를 가져온다.
#[allow(clippy::needless_range_loop)]
fn restore(car: &mut Car, m: &Matrix, r: usize) {
    for i in 0..3 {
        car.p[i] = m.get(r, &format!("p{i}"));
        car.v[i] = m.get(r, &format!("v{i}"));
        car.w[i] = m.get(r, &format!("w{i}"));
    }
    for i in 0..4 {
        car.q[i] = m.get(r, &format!("q{i}"));
    }
    for i in 0..9 {
        car.r[i] = m.get(r, &format!("R{i}"));
    }
    car.fsd = m.get(r, "fsd") as usize;
    car.god = m.get(r, "god") == 1.0;
}

fn dents_match(c: &mut Check, what: &str, got: &[Dent], want: &Value, tol: &Tolerance) {
    c.eq(&format!("{what} dent count"), got.len(), list(want).len());
    for (i, (g, w)) in got.iter().zip(list(want)).enumerate() {
        let what = format!("{what} dent {i}");
        c.eq(&what, g.kind.key(), w["kind"].as_str().unwrap());
        for (key, x) in [
            ("x", g.x),
            ("y", g.y),
            ("z", g.z),
            ("dx", g.dx),
            ("dz", g.dz),
            ("s", g.s),
            ("vt", g.vt),
            ("wall", g.wall.unwrap_or(f64::NAN)),
            ("sd", g.sd.unwrap_or(f64::NAN)),
        ] {
            c.value(|| format!("{what} {key}"), "", x, num(&w[key]), tol);
        }
    }
}

#[test]
fn collisions_match_the_original() {
    let mut c = Check::default();
    let case = Case::load("physics", "collide");
    let (before, after) = (case.matrix("before"), case.matrix("after"));
    let mut rng = Rng::new(&case.json["rngSeed"]);
    let t = track("monza");
    for (k, row) in list(&case.json["cases"]).iter().enumerate() {
        // 생성기는 배치에 쓴 난수도 같은 흐름에서 뽑는다
        let mut a = stock_car(vehicle(&row["a"]));
        let mut b = stock_car(vehicle(&row["b"]));
        a.place(t, 100.0, 0.0, 0.0);
        b.place(t, 100.0, 0.0, 0.0);
        restore(&mut a, &before, 2 * k);
        restore(&mut b, &before, 2 * k + 1);
        // 배치에 쓴 난수 수는 `before`의 마지막 값으로 맞춘다
        while (rng.calls as f64) < before.get(2 * k, "rngCalls") {
            rng.next_f64();
        }
        let s = collide(&mut a, &mut b, &mut || rng.next_f64());
        let what = format!("case {k} {} {}", row["a"], row["b"]);
        close(&mut c, &what, s, num(&row["result"]));
        c.eq(
            &format!("{what} rng"),
            rng.calls,
            int(&row["rngCallsAfter"]),
        );
        c.car(&what, &after, 2 * k, &a, 0, &EARLY, &["rngCalls"]);
        c.car(&what, &after, 2 * k + 1, &b, 0, &EARLY, &["rngCalls"]);
        dents_match(&mut c, &what, &a.dents, &row["dentsA"], &EARLY);
        dents_match(&mut c, &what, &b.dents, &row["dentsB"], &EARLY);
    }
    c.done("collide");
}

#[test]
fn impulses_match_the_original() {
    let mut c = Check::default();
    let case = Case::load("physics", "impulse_dent");
    let m = case.matrix("impulse");
    let mut rng = Rng::new(&case.json["rngSeed"]);
    let t = track("monza");
    let finals = list(&case.json["finalDents"]);
    let mut r = 0;
    let kinds = ["f1", "gt", "sky", "monster", "tow", "sedan"];
    for (n, kind) in kinds.into_iter().enumerate() {
        let mut car = stock_car(VehicleId::from_key(kind).unwrap());
        car.place(t, 200.0, 0.0, 0.0);
        for k in 0..120 {
            // 생성기가 입력에 쓴 난수: vx, vz, wy, 각도, rx, rz
            for _ in 0..6 {
                rng.next_f64();
            }
            car.v = [m.get(r, "vx"), 0.0, m.get(r, "vz")];
            car.w = [0.0, m.get(r, "wy"), 0.0];
            car.v_f = 40.0;
            car.hit = 0.0;
            let s = car.impulse(
                m.get(r, "rx"),
                m.get(r, "rz"),
                m.get(r, "nx"),
                m.get(r, "nz"),
                m.get(r, "e"),
                m.get(r, "mu"),
                &mut || rng.next_f64(),
            );
            let what = format!("{kind} hit {k}");
            for (key, got) in [
                ("result", s),
                ("vx_out", car.v[0]),
                ("vz_out", car.v[2]),
                ("wy_out", car.w[1]),
                ("hit", car.hit),
                ("damage", car.damage),
                ("dm_f", car.dm.f),
                ("dm_r", car.dm.r),
                ("dm_l", car.dm.l),
                ("dm_k", car.dm.k),
                ("dm_e", car.dm.e),
            ] {
                c.value(|| format!("{what} {key}"), "", got, m.get(r, key), &EARLY);
            }
            for (i, lost) in car.lost.iter().enumerate() {
                c.eq(&what, *lost, m.get(r, &format!("lost{i}")) == 1.0);
            }
            c.eq(&what, car.dents.len(), m.get(r, "dents") as usize);
            c.eq(&what, rng.calls, m.get(r, "rngCalls") as usize);
            r += 1;
        }
        dents_match(&mut c, kind, &car.dents, &finals[2 * n]["dents"], &EARLY);
        car.repair();
        let after = &finals[2 * n + 1]["afterRepair"];
        c.eq(kind, car.damage, num(&after["damage"]));
        c.eq(kind, f64::from(car.fixed), num(&after["fixed"]));
    }
    c.done("impulse and dents");
}

#[test]
fn gear_control_matches_the_original() {
    let mut c = Check::default();
    let case = Case::load("physics", "control_shift");
    let m = case.matrix("rows");
    let order = list(&case.json["vehicleOrder"]);
    let t = track("monza");
    let mut rng = Rng::new(&case.json["rngSeed"]);
    for r in 0..m.rows {
        let mut car = stock_car(vehicle(&order[m.get(r, "vehicle") as usize]));
        car.place(t, 100.0, 0.0, 0.0);
        car.gear = m.get(r, "gear") as i32;
        car.wh[2].om = m.get(r, "om");
        car.wh[3].om = m.get(r, "om");
        car.thr = m.get(r, "thr");
        car.brk = m.get(r, "brk");
        car.auto = m.get(r, "auto") == 1.0;
        car.v_f = m.get(r, "vF");
        car.control(t, &mut || rng.next_f64());
        let what = format!("row {r}");
        c.eq(&what, f64::from(car.gear), m.get(r, "gear_after_control"));
        c.eq(&what, car.shift_t, m.get(r, "shiftT"));
        car.shift_t = 0.0;
        c.eq(&what, f64::from(u8::from(car.shift(1))), m.get(r, "up_ok"));
        c.eq(&what, f64::from(car.gear), m.get(r, "gear_up"));
        car.shift_t = 0.0;
        c.eq(
            &what,
            f64::from(u8::from(car.shift(-1))),
            m.get(r, "down_ok"),
        );
        c.eq(&what, f64::from(car.gear), m.get(r, "gear_down"));
    }
    c.done("gear control");
}

fn yaw_car(car: &mut Car, a: f64) {
    let [x, y, z, w] = car.q;
    let (s, k) = ((a / 2.0).sin(), (a / 2.0).cos());
    car.q = [k * x + s * z, k * y + s * w, k * z - s * x, k * w - s * y];
    car.rotm();
}

/// `script`의 `set` 항목.
fn apply(car: &mut Car, key: &str, v: &Value) {
    let x = num(v);
    match key {
        "thr" => car.thr = x,
        "brk" => car.brk = x,
        "steer" => car.steer = x,
        "boost" => car.boost = x != 0.0,
        "aeroCmd" => car.aero_cmd = x,
        "deployMode" => car.deploy_mode = x as u8,
        "dz" => car.dz = x,
        "dB" => car.d_b = x,
        "nitro" => car.nitro = x,
        "nitroL" => car.nitro_l = x as usize,
        "vtop" => car.vtop = x,
        "wakeD" => car.wake_d = x,
        "wakeL" => car.wake_l = x,
        "hold" => car.hold = x != 0.0,
        "auto" => car.auto = x != 0.0,
        "tcOn" => car.tc_on = x != 0.0,
        "absOn" => car.abs_on = x != 0.0,
        "escOn" => car.esc_on = x != 0.0,
        "gear" => car.gear = x as i32,
        "soc" => car.soc = x,
        "damage" => car.damage = x,
        "dm" => {
            car.dm.f = num(&v["f"]);
            car.dm.r = num(&v["r"]);
            car.dm.l = num(&v["l"]);
            car.dm.k = num(&v["k"]);
            car.dm.e = num(&v["e"]);
        }
        "lost" => car.lost = std::array::from_fn(|i| num(&v[i]) != 0.0),
        "w" => car.w = std::array::from_fn(|i| num(&v[i])),
        "fI" => {
            for (k, v) in v.as_object().unwrap() {
                let x = num(v);
                let i: &mut FlightInput = &mut car.f_i;
                match k.as_str() {
                    "s" => i.s = x,
                    "up" => i.up = x,
                    "dn" => i.dn = x,
                    "k" => i.k = x,
                    "hs" => i.hs = Some(x),
                    _ => panic!("fI.{k}"),
                }
            }
        }
        _ => panic!("script key {key}"),
    }
}

/// 한 궤적을 원본과 같은 순서로 돌린다:
/// 스크립트 → 8스텝마다 `control` → `step` → 8번째 스텝 뒤 `collide`.
fn run_trace(case: &Case) -> Check {
    let j = &case.json;
    let t = track(j["track"].as_str().unwrap());
    let gp = Grip::from_key(j["grip"].as_str().unwrap());
    let mut rng = Rng::new(&j["rngSeed"]);
    let mut cars: Vec<Car> = Vec::new();
    for s in list(&j["cars"]) {
        let mut car = new_car(vehicle(&s["type"]), &s["mods"], &s["tyre"], &s["spec"]);
        car.id = cars.len();
        let or0 = |v: &Value| if v.is_null() { 0.0 } else { num(v) };
        car.place(t, num(&s["fi"]), or0(&s["d"]), or0(&s["kmh"]));
        if or0(&s["yaw"]) != 0.0 {
            yaw_car(&mut car, num(&s["yaw"]));
        }
        if s["align"] == true {
            let (r, v) = (car.r, or0(&s["kmh"]) / 3.6);
            car.v = [-r[2] * v, -r[5] * v, -r[8] * v];
        }
        // 객체 열쇠 순서는 결과에 영향이 없다
        if let Some(set) = s["set"].as_object() {
            for (k, v) in set {
                if k == "fsd" {
                    car.set_fsd(int(v), t.dirt);
                } else {
                    apply(&mut car, k, v);
                }
            }
        }
        if let Some(wheels) = s["wheels"].as_object() {
            for (i, o) in wheels {
                let w = &mut car.wh[i.parse::<usize>().unwrap()];
                for (k, v) in o.as_object().unwrap() {
                    match k.as_str() {
                        "T" => w.temp = num(v),
                        "core" => w.core = num(v),
                        "wear" => w.wear = num(v),
                        _ => panic!("wheel key {k}"),
                    }
                }
            }
        }
        cars.push(car);
    }

    let mut c = Check::default();
    let n = cars.len();
    for (i, car) in cars.iter().enumerate() {
        let init = case.matrix(&format!("init{i}"));
        c.car("init", &init, 0, car, rng.calls, &EARLY, &[]);
    }
    let logged: Vec<usize> = list(&j["loggedSubsteps"]).iter().map(int).collect();
    let rows: Vec<Matrix> = (0..n).map(|i| case.matrix(&format!("car{i}"))).collect();
    let mut row = 0;
    let script = list(&j["script"]);
    for k in 0..int(&j["substeps"]) {
        for ev in script.iter().filter(|e| int(&e["at"]) == k) {
            let i = if ev["car"].is_null() {
                0
            } else {
                int(&ev["car"])
            };
            let car = &mut cars[i];
            if let Some(set) = ev["set"].as_object() {
                for (key, v) in set {
                    apply(car, key, v);
                }
            }
            match ev["call"].as_str() {
                Some("takeoff") => car.takeoff(),
                Some("land") => {
                    car.air = 2;
                    car.fly = 0.0;
                    car.f_prof = Some(Case::load("extra", "fprof_sky").f32s("v").into());
                    car.loc.i = t.nearest_index(car.p[0], car.p[2]);
                }
                Some("shift") => {
                    car.shift(num(&ev["arg"]) as i32);
                }
                Some("setFsd") => car.set_fsd(int(&ev["arg"]), t.dirt),
                Some("repair") => car.repair(),
                Some(other) => panic!("call {other}"),
                None => {}
            }
        }
        if k % 8 == 0 {
            for car in &mut cars {
                car.control(t, &mut || rng.next_f64());
            }
        }
        for car in &mut cars {
            car.step(t, &gp, 0.001);
        }
        if k % 8 == 7 {
            for i in 0..n {
                for j in i + 1..n {
                    let (a, b) = cars.split_at_mut(j);
                    collide(&mut a[i], &mut b[0], &mut || rng.next_f64());
                }
            }
        }
        if logged.get(row) == Some(&k) {
            let tol = if k < 200 { &EARLY } else { &LONG };
            for (i, car) in cars.iter().enumerate() {
                let what = format!("{} k={k} car{i}", case.name);
                c.car(&what, &rows[i], row, car, rng.calls, tol, &[]);
            }
            row += 1;
        }
        // 어긋나기 시작한 스텝만 보면 된다
        if !c.failures.is_empty() {
            return c;
        }
    }
    c.eq("logged rows", row, logged.len());
    for (i, car) in cars.iter().enumerate() {
        let what = format!("{} car{i}", case.name);
        dents_match(&mut c, &what, &car.dents, &j["dents"][i], &LONG);
    }
    c.eq("rng calls", rng.calls, int(&j["rngCalls"]));
    c
}

#[test]
fn scripted_runs_match_the_original() {
    let mut failed = Vec::new();
    let mut ran = 0;
    let mut vehicles = std::collections::HashSet::new();
    for case in Case::all("physics") {
        if case.json["loggedSubsteps"].is_null() {
            continue;
        }
        for car in list(&case.json["cars"]) {
            vehicles.insert(car["type"].as_str().unwrap().to_string());
        }
        let c = run_trace(&case);
        println!("{}", c.summary(&case.name));
        if !c.failures.is_empty() {
            let first = c.failures[..c.failures.len().min(6)].join("\n  ");
            failed.push(format!("{}:\n  {first}", case.name));
        }
        ran += 1;
    }
    assert_eq!(vehicles.len(), VehicleId::ALL.len());
    assert!(ran >= 90, "only {ran} traces");
    assert!(
        failed.is_empty(),
        "{} of {ran} runs differ\n{}",
        failed.len(),
        failed.join("\n")
    );
}

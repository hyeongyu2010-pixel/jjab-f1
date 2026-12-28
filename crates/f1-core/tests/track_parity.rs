//! 원본 JS와의 일치 시험: 트랙, 지형, 원본 데이터 생성, 데이터 표, 기록판, 수학
//! 함수. 기준값(`fixtures/track/*.json`)은 Node로 원본 모듈을 실행해 만들었다.
//!
//! 비트 단위 일치가 아니라 플레이에 영향이 없는 정도를 요구한다. 허용 오차:
//!
//! - 위치, 높이, 폭: 1 mm ([`POS`])
//! - 법선, 접선, 뱅크, 경사 등 각도와 비율: 1e-4 ([`ANG`])
//! - 곡률: 1e-5 1/m ([`CURV`])
//! - 랩을 따라 잰 거리: 1 cm ([`LAP`])
//! - 개수, 인덱스, 노면 종류, 구간 표시, 문자열: 정확히 같음 ([`EXACT`])
//!
//! float 배열은 표본과 전체 합을 이 오차로 비교한다. u8 배열은 전체 바이트의
//! FNV-1a 해시가 같아야 한다.
use f1_core::board::{self, Board, BoardConfig, Entry, Record};
use f1_core::circuits::{circuit, Circuit, Mark, Sky, Trap, Trees, Wall, CIRCUITS};
use f1_core::jsmath;
use f1_core::people::{code, DRIVERS, TEAMS};
use f1_core::rawgen::{build_raw, s_near, RawOpts};
use f1_core::terrain::{fbm, noise, Terrain};
use f1_core::track::{gauss, hash, Loc, Track};
use f1_core::track_data::{all_raw, RawTrack};
use serde_json::{json, Value};

const EXACT: f64 = 0.0;
const POS: f64 = 1e-3;
const ANG: f64 = 1e-4;
const CURV: f64 = 1e-5;
const LAP: f64 = 1e-2;
/// 수학 함수 결과의 상대 오차. `pow`는 V8과 드물게 1 ulp 다르다.
const MATH_REL: f64 = 1e-12;

type Unary = fn(f64) -> f64;
type Binary = fn(f64, f64) -> f64;

/// 불일치를 모았다가 마지막에 한꺼번에 알린다.
#[derive(Default)]
struct Check {
    failures: Vec<String>,
    count: usize,
    max_dev: f64,
}

impl Check {
    fn near(&mut self, what: &str, got: f64, want: f64, tol: f64) {
        self.count += 1;
        if got == want || got.is_nan() && want.is_nan() {
            return;
        }
        let dev = (got - want).abs();
        self.max_dev = if dev.is_nan() {
            f64::INFINITY
        } else {
            self.max_dev.max(dev)
        };
        if dev.is_nan() || dev > tol {
            self.failures
                .push(format!("{what}: got {got:?}, want {want:?} (tol {tol:e})"));
        }
    }

    fn num(&mut self, what: &str, got: f64, want: &Value, tol: f64) {
        self.near(what, got, want.as_f64().unwrap_or(f64::NAN), tol);
    }

    fn row(&mut self, what: &str, got: &[f64], want: &[Value], tol: &[f64]) {
        assert_eq!(got.len(), want.len(), "{what}: column count");
        assert_eq!(got.len(), tol.len(), "{what}: tolerance count");
        for (col, ((&g, w), &tol)) in got.iter().zip(want).zip(tol).enumerate() {
            self.num(&format!("{what} col {col}"), g, w, tol);
        }
    }
    fn eq<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, got: T, want: T) {
        self.count += 1;
        if got != want {
            self.failures
                .push(format!("{what}: got {got:?}, want {want:?}"));
        }
    }

    fn f32s(&mut self, what: &str, got: &[f32], want: &Value, tol: f64) {
        self.eq(
            &format!("{what} len"),
            got.len() as u64,
            want["len"].as_u64().unwrap(),
        );
        for (k, w) in want["sample"].as_array().unwrap().iter().enumerate() {
            if let Some(&g) = got.get(k * 149) {
                self.num(&format!("{what}[{}]", k * 149), g.into(), w, tol);
            }
        }
        let sum: f64 = got.iter().map(|&v| f64::from(v)).sum();
        self.num(&format!("{what} sum"), sum, &want["sum"], tol);
    }

    fn u8s(&mut self, what: &str, got: &[u8], want: &Value) {
        self.eq(
            &format!("{what} len"),
            got.len() as u64,
            want["len"].as_u64().unwrap(),
        );
        let h = got.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &v| {
            (h ^ u64::from(v)).wrapping_mul(0x0100_0000_01b3)
        });
        self.eq(
            &format!("{what} hash"),
            format!("{h:016x}"),
            want["hash"].as_str().unwrap().to_string(),
        );
    }
    fn done(self) {
        println!(
            "compared {} values, {} mismatches, max deviation {:e}",
            self.count,
            self.failures.len(),
            self.max_dev
        );
        assert!(
            self.failures.is_empty(),
            "{} mismatches (max deviation {:e}):\n{}",
            self.failures.len(),
            self.max_dev,
            self.failures[..self.failures.len().min(40)].join("\n")
        );
    }
}

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/track/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(&path).expect(&path)).expect(&path)
}

fn list(v: &Value) -> &[Value] {
    v.as_array().expect("array")
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn u(v: &Value) -> usize {
    v.as_u64().expect("index") as usize
}

fn check_track(c: &mut Check, id: &str, t: &Track, want: &Value) {
    c.eq(&format!("{id} n"), t.n as u64, want["n"].as_u64().unwrap());
    for (name, got, tol) in [
        ("len", t.len, LAP),
        ("ds", t.ds, POS),
        ("dirt", t.dirt, EXACT),
        ("pole", t.pole, EXACT),
    ] {
        c.num(&format!("{id} {name}"), got, &want[name], tol);
    }
    c.eq(
        &format!("{id} poleNote"),
        t.pole_note.as_deref(),
        want["poleNote"].as_str(),
    );
    let a = &want["arrays"];
    for (name, got, tol) in [
        ("px", &t.px, POS),
        ("py", &t.py, POS),
        ("pz", &t.pz, POS),
        ("tx", &t.tx, ANG),
        ("tz", &t.tz, ANG),
        ("wl", &t.wl, POS),
        ("wr", &t.wr, POS),
        ("line", &t.line, POS),
        ("s", &t.s, LAP),
        ("seg", &t.seg, POS),
        ("slope", &t.slope, ANG),
        ("k", &t.k, CURV),
        ("bank", &t.bank, ANG),
        ("lx", &t.lx, POS),
        ("lz", &t.lz, POS),
        ("lk", &t.lk, CURV),
        ("lkv", &t.lkv, CURV),
        ("lds", &t.lds, POS),
        ("kerbL", &t.kerb_l, ANG),
        ("kerbR", &t.kerb_r, ANG),
        ("bl", &t.bl, POS),
        ("br", &t.br, POS),
    ] {
        c.f32s(&format!("{id} {name}"), got, &a[name], tol);
    }
    c.u8s(&format!("{id} tl"), &t.tl, &a["tl"]);
    c.u8s(&format!("{id} tr"), &t.tr, &a["tr"]);
    c.eq(
        &format!("{id} has py0"),
        t.py0.is_some(),
        !a["py0"].is_null(),
    );
    if let (Some(py0), Some(vcap), Some(rs)) = (&t.py0, &t.vcap, &t.rs) {
        c.f32s(&format!("{id} py0"), py0, &a["py0"], POS);
        c.f32s(&format!("{id} vcap"), vcap, &a["vcap"], POS);
        c.u8s(&format!("{id} rs"), rs, &a["rs"]);
    }

    let corners = list(&want["corners"]);
    c.eq(&format!("{id} corners"), t.corners.len(), corners.len());
    for (got, w) in t.corners.iter().zip(corners) {
        let num = w["num"]
            .as_str()
            .map_or_else(|| w["num"].to_string(), str::to_string);
        c.eq(
            &format!("{id} corner"),
            (got.i, got.num.as_str(), got.name),
            (u(&w["i"]), num.as_str(), w["name"].as_str().unwrap()),
        );
    }
    let p = &want["pit"];
    for (name, got) in [
        ("side", t.pit.side),
        ("a", t.pit.a),
        ("b", t.pit.b),
        ("off0", t.pit.off0),
        ("off1", t.pit.off1),
    ] {
        c.num(&format!("{id} pit.{name}"), got, &p[name], POS);
    }
    let cross = list(&want["cross"]);
    c.eq(&format!("{id} cross"), t.cross.len(), cross.len());
    for (got, w) in t.cross.iter().zip(cross) {
        c.eq(
            &format!("{id} cross idx"),
            (got.a, got.b, got.up, got.lo),
            (u(&w["a"]), u(&w["b"]), u(&w["up"]), u(&w["lo"])),
        );
        c.num(&format!("{id} cross d"), got.d, &w["d"], POS);
        c.num(&format!("{id} cross gap"), got.gap, &w["gap"], POS);
    }
}

fn check_queries(c: &mut Check, id: &str, t: &Track, q: &Value) {
    for (k, row) in list(&q["locate"]).iter().enumerate() {
        let w = list(row);
        let (x, z) = (f(&w[0]), f(&w[1]));
        let mut o = Loc::default();
        t.locate(x, z, u(&w[2]), &mut o);
        t.surface(&mut o);
        #[rustfmt::skip]
        let got = [
            o.i as f64, o.f, o.d, o.ax, o.az, o.h, f64::from(o.surf), o.e, o.sl, o.sd,
            o.nx, o.ny, o.nz, t.lerp(&t.wl, o.i, o.f), t.lerp(&t.bl, o.i, o.f),
        ];
        #[rustfmt::skip]
        let tol = [
            EXACT, ANG, POS, ANG, ANG, POS, EXACT, POS, ANG, ANG,
            ANG, ANG, ANG, POS, POS,
        ];
        c.row(&format!("{id} locate {k}"), &got, &w[3..], &tol);
    }
    for (k, row) in list(&q["at"]).iter().enumerate() {
        let w = list(row);
        let o = t.at(f(&w[0]), f(&w[1]));
        #[rustfmt::skip]
        let got = [
            o.i as f64, o.f, o.x, o.y, o.z, o.h, f64::from(o.surf), o.e, o.sl, o.sd,
            o.nx, o.ny, o.nz,
        ];
        #[rustfmt::skip]
        let tol = [
            EXACT, ANG, POS, POS, POS, POS, EXACT, POS, ANG, ANG,
            ANG, ANG, ANG,
        ];
        c.row(&format!("{id} at {k}"), &got, &w[2..], &tol);
    }
    for row in list(&q["nearest"]) {
        c.eq(
            &format!("{id} nearest"),
            t.nearest_index(f(&row[0]), f(&row[1])),
            u(&row[2]),
        );
    }
    for row in list(&q["rough"]) {
        let (h, slope) = t.rough(f(&row[0]), f(&row[1]));
        c.row(
            &format!("{id} rough"),
            &[h, slope],
            &list(row)[2..],
            &[POS, ANG],
        );
    }
}

fn check_terrain(c: &mut Check, id: &str, t: &Track, want: &Value) {
    let g = Terrain::new(t);
    let grid = [g.c, g.w as f64, g.h as f64, g.x0, g.z0, g.x1, g.z1];
    c.row(
        &format!("{id} grid"),
        &grid,
        list(&want["grid"]),
        &[POS, EXACT, EXACT, POS, POS, POS, POS],
    );
    let a = &want["arrays"];
    c.f32s(&format!("{id} e"), &g.e, &a["e"], POS);
    c.f32s(&format!("{id} g"), &g.g, &a["g"], POS);
    c.f32s(&format!("{id} apL"), &g.ap[0], &a["apL"], POS);
    c.f32s(&format!("{id} apR"), &g.ap[1], &a["apR"], POS);
    c.f32s(&format!("{id} trees"), &g.trees, &a["trees"], POS);

    let stands = list(&want["stands"]);
    c.eq(&format!("{id} stands"), g.stands.len(), stands.len());
    for (s, w) in g.stands.iter().zip(stands) {
        #[rustfmt::skip]
        let got = [s.i0 as f64, s.m as f64, s.sg, s.dep, s.hh, s.off];
        let w_row: Vec<Value> = ["i0", "m", "sg", "dep", "hh", "off"]
            .iter()
            .map(|k| w[*k].clone())
            .collect();
        let tol = [EXACT, EXACT, EXACT, POS, POS, POS];
        c.row(&format!("{id} stand"), &got, &w_row, &tol);
        c.eq(&format!("{id} roof"), s.roof, w["roof"].as_bool().unwrap());
    }
    let p = g.pit_b;
    let w = &want["pitB"];
    for (name, got) in [
        ("s0", p.s0),
        ("s1", p.s1),
        ("off", p.off),
        ("dep", p.dep),
        ("h", p.h),
        ("side", p.side),
    ] {
        c.num(&format!("{id} pitB.{name}"), got, &w[name], POS);
    }
    for (k, row) in list(&want["h"]).iter().enumerate() {
        let (x, z) = (f(&row[0]), f(&row[1]));
        let got = [
            g.h(x, z),
            noise(x / 77.0, z / 77.0),
            fbm(x / 130.0 + 40.0, z / 130.0 + 11.0),
        ];
        c.row(
            &format!("{id} h {k}"),
            &got,
            &list(row)[2..],
            &[POS, ANG, ANG],
        );
    }
    let ground_row = |o: &Loc, r: f64| {
        [
            r,
            o.i as f64,
            o.d,
            o.q,
            f64::from(o.surf),
            o.inside,
            f64::from(u8::from(o.far)),
            o.stand.map_or(-1.0, |s| s as f64),
        ]
    };
    for (k, row) in list(&want["ground"]).iter().enumerate() {
        let w = list(row);
        let mut o = Loc {
            i: u(&w[3]),
            ..Loc::default()
        };
        let r = g.ground(t, f(&w[0]), f(&w[1]), f(&w[2]), &mut o);
        let tol = [POS, EXACT, POS, POS, EXACT, POS, EXACT, EXACT];
        c.row(
            &format!("{id} ground {k}"),
            &ground_row(&o, r),
            &w[4..],
            &tol,
        );
    }
    for row in list(&want["nearStand"]) {
        c.eq(
            &format!("{id} nearStand"),
            g.near_stand(t, f(&row[0]), f(&row[1])),
            f(&row[2]) == 1.0,
        );
    }
    let mut o = Loc::default();
    for (k, row) in list(&want["sequence"]).iter().enumerate() {
        let w = list(row);
        let r = g.ground(t, f(&w[0]), f(&w[1]), f(&w[2]), &mut o);
        let got = [
            r,
            o.i as f64,
            o.d,
            f64::from(o.tick),
            f64::from(u8::from(o.far)),
        ];
        let tol = [POS, EXACT, POS, EXACT, EXACT];
        c.row(&format!("{id} sequence {k}"), &got, &w[3..], &tol);
    }
}

#[test]
fn every_track_and_terrain_matches_the_original() {
    let mut c = Check::default();
    let raws = all_raw();
    assert_eq!(raws.len(), 13);
    for raw in &raws {
        let id = raw.id.as_str();
        let want = fixture(&format!("track_{id}"));
        let t = Track::new(raw, circuit(id).expect("circuit"));
        check_track(&mut c, id, &t, &want["track"]);
        check_queries(&mut c, id, &t, &want["queries"]);
        check_terrain(&mut c, id, &t, &want["terrain"]);
    }
    c.done();
}

fn check_raw(c: &mut Check, what: &str, got: &RawTrack, want: &Value) {
    c.eq(
        &format!("{what} n"),
        got.n as u64,
        want["n"].as_u64().unwrap(),
    );
    c.num(&format!("{what} L"), got.length, &want["L"], EXACT);
    for (name, a) in [
        ("x", &got.x),
        ("y", &got.y),
        ("z", &got.z),
        ("line", &got.line),
        ("wr", &got.wr),
        ("wl", &got.wl),
    ] {
        let w: Vec<i64> = list(&want[name])
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        let g: Vec<i64> = a.iter().map(|&v| i64::from(v)).collect();
        c.eq(&format!("{what} {name}"), g, w);
    }
    let corners: Vec<f64> = list(&want["corners"]).iter().map(f).collect();
    c.eq(&format!("{what} corners"), got.corners.clone(), corners);
    let cnum: Vec<String> = list(&want["cnum"]).iter().map(|v| v.to_string()).collect();
    c.eq(&format!("{what} cnum"), got.cnum.clone(), cnum);
}

#[test]
fn generated_raw_tracks_match_the_original() {
    let mut c = Check::default();
    let want = fixture("raw");
    let off = f1_core::offtracks::off_raw();
    for (got, w) in off.iter().zip(list(&want["off"])) {
        let id = got.id.clone();
        check_raw(&mut c, &id, got, w);
        let data = got.off.as_ref().expect("off data");
        let jumps = list(&w["off"]["jumps"]);
        c.eq(&format!("{id} jumps"), data.jumps.len(), jumps.len());
        for (j, w) in data.jumps.iter().zip(jumps) {
            c.num(&format!("{id} jump s"), j.s, &w["s"], LAP);
        }
        let zones = list(&w["off"]["zones"]);
        c.eq(&format!("{id} zones"), data.zones.len(), zones.len());
        for (z, w) in data.zones.iter().zip(zones) {
            c.num(&format!("{id} zone a"), z.a, &w["a"], LAP);
            c.num(&format!("{id} zone b"), z.b, &w["b"], LAP);
            c.num(&format!("{id} zone s"), f64::from(z.s), &w["s"], EXACT);
        }
    }
    for v in list(&want["variants"]) {
        let name = v["name"].as_str().unwrap();
        let o = &v["options"];
        let points: Vec<[f64; 4]> = list(&v["points"])
            .iter()
            .map(|p| std::array::from_fn(|j| f(&p[j])))
            .collect();
        let raw = build_raw(
            &points,
            RawOpts {
                id: o["id"].as_str().unwrap(),
                w: o["w"].as_f64().unwrap_or(6.0),
                sm: o["sm"].as_u64().unwrap_or(6) as usize,
                sz: o["sz"].as_u64().unwrap_or(14) as usize,
                corner: o["corner"].as_f64(),
                start: o["start"].as_array().map(|a| [f(&a[0]), f(&a[1])]),
            },
        );
        check_raw(&mut c, name, &raw, &v["raw"]);
        for row in list(&v["sNear"]) {
            c.num(
                &format!("{name} sNear"),
                s_near(&raw, f(&row[0]), f(&row[1])),
                &row[2],
                LAP,
            );
        }
    }
    c.done();
}

/// [`Circuit`]을 원본 객체 모양의 JSON으로 만든다.
fn circuit_json(k: &Circuit) -> Value {
    let trap = match k.trap {
        Trap::Gravel => "gravel",
        Trap::Mix => "mix",
        Trap::Asphalt => "asphalt",
        Trap::Sand => "sand",
        Trap::Grass => "grass",
    };
    let l = &k.look;
    let mut look = json!({
        "sun": l.sun,
        "sky": match l.sky { Sky::Broken => "broken", Sky::Clear => "clear" },
        "grass": l.grass,
        "trees": match l.trees {
            Trees::Conifer => "conifer",
            Trees::Broad => "broad",
            Trees::Scrub => "scrub",
            Trees::Cactus => "cactus",
        },
        "dens": l.dens, "hills": l.hills, "haze": l.haze, "rocks": l.rocks,
    });
    if let Some(m) = l.mark {
        look["mark"] = json!(match m {
            Mark::Wheel => "wheel",
            Mark::City => "city",
            Mark::Alps => "alps",
            Mark::Tower => "tower",
            Mark::Sea => "sea",
            Mark::Dome => "dome",
            Mark::Mesa => "mesa",
        });
    }
    if let Some(v) = l.fog {
        look["fog"] = json!(v);
    }
    if let Some(v) = l.dirt_c {
        look["dirtC"] = json!(v);
    }
    if let Some(v) = l.dust {
        look["dust"] = json!(v);
    }
    let mut o = json!({
        "name": k.name, "en": k.en, "where": k.where_, "turns": k.turns, "base": k.base,
        "wide": k.wide, "trap": trap, "pit": k.pit, "look": look,
    });
    if !k.names.is_empty() {
        o["names"] = k.names.iter().map(|&(n, s)| (n, json!(s))).collect();
    }
    if !k.bank.is_empty() {
        o["bank"] = k
            .bank
            .iter()
            .map(|b| json!({"a": b.a, "b": b.b, "r": b.r, "v": b.v}))
            .collect();
    }
    if k.off_road {
        o["kind"] = json!("off");
        o["dirt"] = json!(k.dirt);
        o["wall"] = json!(match k.wall.expect("wall") {
            Wall::Rock => "rock",
            Wall::Log => "log",
        });
    }
    o
}

/// 정수와 실수 표기를 맞춘다 (13과 13.0).
fn normalize(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(a) => a.iter().map(normalize).collect(),
        Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), normalize(v))).collect(),
        other => other.clone(),
    }
}

#[test]
fn data_tables_and_helpers_match_the_original() {
    let mut c = Check::default();
    let want = fixture("data");
    let circuits = want["circuits"].as_object().unwrap();
    c.eq("circuit count", CIRCUITS.len(), circuits.len());
    for k in &CIRCUITS {
        c.eq(
            k.id,
            normalize(&circuit_json(k)),
            normalize(&circuits[k.id]),
        );
    }
    let teams: Value = TEAMS
        .iter()
        .map(|t| json!({"name": t.name, "c": t.c}))
        .collect();
    c.eq("teams", teams, want["teams"].clone());
    let drivers: Value = DRIVERS
        .iter()
        .map(|d| {
            let a = d.face;
            json!({"name": d.name, "no": d.no, "team": d.team, "face": {
                "skin": a.skin, "hair": a.hair, "hc": a.hc, "eye": a.eye, "jaw": a.jaw,
                "nose": a.nose, "cheek": a.cheek, "brow": a.brow, "beard": a.beard,
            }})
        })
        .collect();
    c.eq("drivers", normalize(&drivers), normalize(&want["drivers"]));
    let codes: Value = DRIVERS.iter().map(|d| json!(code(d.name))).collect();
    c.eq("codes", codes, want["codes"].clone());
    c.eq(
        "grip names",
        json!(board::GRIP_N),
        want["gripNames"].clone(),
    );

    let input: Vec<f64> = list(&want["gauss"]["input"]).iter().map(f).collect();
    for row in list(&want["gauss"]["out"]) {
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        for b in gauss(&input, f(&row["sig"]))
            .iter()
            .flat_map(|v| v.to_le_bytes())
        {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        c.eq(
            "gauss",
            format!("{h:016x}"),
            row["hash"].as_str().unwrap().to_string(),
        );
    }
    for row in list(&want["noise"]) {
        let (x, y) = (f(&row[0]), f(&row[1]));
        c.row(
            "noise",
            &[noise(x, y), fbm(x, y)],
            &list(row)[2..],
            &[ANG, ANG],
        );
    }
    for row in list(&want["hash"]) {
        c.num("hash", hash(f(&row[0])), &row[1], ANG);
    }
    for row in list(&want["clampSmooth"]) {
        let (a, b, x) = (f(&row[0]), f(&row[1]), f(&row[2]));
        let got = [jsmath::clamp(x, a, b), jsmath::smooth(a, b, x)];
        c.row("clamp/smooth", &got, &list(row)[3..], &[ANG, ANG]);
    }
    c.done();
}

#[test]
fn js_math_matches_v8() {
    let mut c = Check::default();
    let want = fixture("math");
    let unary: [(&str, Unary); 9] = [
        ("sin", jsmath::sin),
        ("cos", jsmath::cos),
        ("tan", jsmath::tan),
        ("atan", jsmath::atan),
        ("tanh", jsmath::tanh),
        ("asin", jsmath::asin),
        ("acos", jsmath::acos),
        ("exp", jsmath::exp),
        ("log", jsmath::log),
    ];
    let tol = |want: &Value| want.as_f64().map_or(0.0, |w| w.abs().max(1.0) * MATH_REL);
    for (name, op) in unary {
        for row in list(&want[name]) {
            let x = f(&row[0]);
            c.num(&format!("{name}({x:?})"), op(x), &row[1], tol(&row[1]));
        }
    }
    let binary: [(&str, Binary); 3] = [
        ("atan2", jsmath::atan2),
        ("pow", jsmath::pow),
        ("hypot", jsmath::hypot),
    ];
    for (name, op) in binary {
        for row in list(&want[name]) {
            let (x, y) = (f(&row[0]), f(&row[1]));
            let what = format!("{name}({x:?}, {y:?})");
            c.num(&what, op(x, y), &row[2], tol(&row[2]));
        }
    }
    for row in list(&want["hypot3"]) {
        let got = jsmath::hypot3(f(&row[0]), f(&row[1]), f(&row[2]));
        c.num("hypot3", got, &row[3], tol(&row[3]));
    }
    for row in list(&want["round"]) {
        let x = f(&row[0]);
        let r = jsmath::round(x);
        c.num(&format!("round({x:?})"), r, &row[1], EXACT);
        c.eq(
            &format!("round({x:?}) is -0"),
            r == 0.0 && r.is_sign_negative(),
            f(&row[2]) == 1.0,
        );
    }
    for row in list(&want["int32"]) {
        let x = f(&row[0]);
        c.num("int32", f64::from(jsmath::to_int32(x)), &row[1], EXACT);
        c.num("uint32", f64::from(jsmath::to_uint32(x)), &row[2], EXACT);
    }
    for row in list(&want["toFixed"]) {
        let x = f(&row[0]);
        for (d, col) in [(3, 1), (0, 2)] {
            c.eq(
                &format!("toFixed({x:?}, {d})"),
                jsmath::to_fixed(x, d),
                row[col].as_str().unwrap().to_string(),
            );
        }
    }
    c.done();
}

fn entry_json(e: &Entry) -> Value {
    let r = &e.record;
    json!([
        r.car,
        r.grip as i64,
        r.ms as i64,
        r.pid,
        r.name,
        r.day as i64,
        e.me
    ])
}

#[test]
fn board_and_time_format_match_the_original() {
    let mut c = Check::default();
    let want = fixture("board");
    let now = f(&want["now"]);
    let cfg = &want["cfg"];
    let mut b = Board::new(
        BoardConfig {
            pid: cfg["pid"].as_str().unwrap().into(),
            tracks: list(&cfg["tracks"])
                .iter()
                .map(|t| (t[0].as_str().unwrap().into(), f(&t[1])))
                .collect(),
            cars: list(&cfg["cars"])
                .iter()
                .map(|v| v.as_str().unwrap().into())
                .collect(),
        },
        None,
        now,
    );
    for (k, op) in list(&want["ops"]).iter().enumerate() {
        let r = &op["r"];
        let s = |i: usize| r[i].as_str().unwrap().to_string();
        let got = b.put(
            Record {
                track: s(0),
                car: s(1),
                grip: f(&r[2]),
                ms: f(&r[3]),
                pid: s(4),
                name: s(5),
                day: f(&r[6]),
            },
            now,
        );
        c.eq(&format!("put {k}"), got, op["ok"].as_bool().unwrap());
    }
    let rows = |b: &Board, t: &str, car: Option<&str>, grip: Option<u8>| -> Value {
        b.list(t, car, grip).iter().map(entry_json).collect()
    };
    let before = &want["before"];
    c.eq("list spa", rows(&b, "spa", None, None), before[0].clone());
    c.eq(
        "list spa f1",
        rows(&b, "spa", Some("f1"), None),
        before[1].clone(),
    );
    c.eq(
        "list spa grip 1",
        rows(&b, "spa", None, Some(1)),
        before[2].clone(),
    );
    c.eq(
        "monza rows",
        b.list("monza", None, None).len() as u64,
        before[3].as_u64().unwrap(),
    );
    b.rename("새이름");
    let saved: Value = serde_json::from_str(&b.save().expect("dirty")).unwrap();
    c.eq("saved", saved.clone(), want["saved"].clone());
    c.eq(
        "after spa",
        rows(&b, "spa", None, None),
        want["after"][0].clone(),
    );
    c.eq(
        "after monza",
        rows(&b, "monza", None, None),
        want["after"][1].clone(),
    );
    assert_eq!(b.save(), None);
    let reloaded = Board::new(b.cfg.clone(), Some(&saved.to_string()), now);
    c.eq("reload", reloaded.records(), b.records());
    for row in list(&want["fmt"]) {
        let t = match &row[0] {
            Value::Null => None,
            Value::String(_) => Some(f64::INFINITY),
            v => Some(f(v)),
        };
        c.eq(
            &format!("fmt {t:?}"),
            board::fmt(t),
            row[1].as_str().unwrap().to_string(),
        );
    }
    c.done();
}

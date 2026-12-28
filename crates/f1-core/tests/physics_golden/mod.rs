//! 원본 JS가 만든 골든 값 읽기와 비교. 차량 물리, 보행자, 줄, 견인차 시험이 함께 쓴다.
//!
//! 기본은 `tests/fixtures/physics/`의 솎아낸 사본이다. 환경 변수
//! `F1_GOLDEN_DIR`에 전체 골든 디렉터리를 주면 모든 기록 행을 비교한다.
//!
//! 허용 오차는 "플레이에 영향이 없는 차이"가 기준이다.
//!
//! | 구간 | 위치 | 속도 | 각도 | 그 밖 |
//! |---|---|---|---|---|
//! | 처음 200 스텝 ([`EARLY`]) | 1 mm | 0.01 m/s | 1e-4 rad | 상대 1e-4 |
//! | 그 뒤 ([`LONG`]) | 5 cm | 0.05 m/s | 1e-3 rad | 상대 5e-3 |
//!
//! 기어, 노면, 상태 같은 이산 값은 같아야 한다.

// chunks_exact는 더 낮은 컴파일러에서도 되게 그대로 둔다
#![allow(dead_code, unknown_lints, clippy::chunks_exact_to_as_chunks)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use f1_core::circuits::circuit;
use f1_core::physics::{Car, Loc};
use f1_core::terrain::Terrain;
use f1_core::track::Track;
use f1_core::track_data::all_raw;
use f1_core::vehicles::{base_spec, SpecPatch, TyreId, VehicleId};
use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub struct Tolerance {
    pub pos: f64,
    pub speed: f64,
    pub angle: f64,
    /// 그 밖의 값: `rel * max(|기대값|, 1)`
    pub rel: f64,
}

pub const EARLY: Tolerance = Tolerance {
    pos: 1e-3,
    speed: 0.01,
    angle: 1e-4,
    rel: 1e-4,
};
pub const LONG: Tolerance = Tolerance {
    pos: 0.05,
    speed: 0.05,
    angle: 1e-3,
    rel: 5e-3,
};

pub fn dir() -> PathBuf {
    std::env::var_os("F1_GOLDEN_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/physics"),
        PathBuf::from,
    )
}

/// `{"$f": "NaN"}` 형식의 숫자. 불리언은 0/1, 없으면 NaN.
pub fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap(),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Object(o) => match o.get("$f").and_then(Value::as_str) {
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            Some("-0") => -0.0,
            _ => f64::NAN,
        },
        _ => f64::NAN,
    }
}

pub fn int(v: &Value) -> usize {
    num(v) as usize
}

pub fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

pub struct Matrix {
    pub rows: usize,
    fields: Vec<String>,
    constant: HashMap<String, f64>,
    alias: HashMap<String, String>,
    data: Vec<f64>,
}

impl Matrix {
    pub fn get(&self, row: usize, name: &str) -> f64 {
        let name = self.alias.get(name).map_or(name, String::as_str);
        if let Some(v) = self.constant.get(name) {
            return *v;
        }
        let j = self
            .fields
            .iter()
            .position(|f| f == name)
            .unwrap_or_else(|| panic!("no column {name}"));
        self.data[row * self.fields.len() + j]
    }

    /// 저장된 열과 상수, 별칭을 모두 합친 이름.
    pub fn names(&self) -> Vec<&str> {
        let mut n: Vec<&str> = self
            .fields
            .iter()
            .chain(self.constant.keys())
            .chain(self.alias.keys())
            .map(String::as_str)
            .collect();
        n.sort_unstable();
        n
    }
}

pub struct Case {
    pub name: String,
    pub json: Value,
    dir: PathBuf,
}

impl Case {
    pub fn load(module: &str, name: &str) -> Case {
        let dir = dir().join(module);
        let path = dir.join(format!("{name}.json"));
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{module}/{name}: {e}"));
        Case {
            name: name.to_string(),
            json: serde_json::from_str(&text).unwrap(),
            dir,
        }
    }

    /// 모듈의 모든 케이스.
    pub fn all(module: &str) -> Vec<Case> {
        let mut names: Vec<String> = std::fs::read_dir(dir().join(module))
            .unwrap()
            .filter_map(|e| {
                let n = e.unwrap().file_name().into_string().unwrap();
                let n = n.strip_suffix(".json")?;
                (n != "manifest").then(|| n.to_string())
            })
            .collect();
        names.sort();
        names.iter().map(|n| Case::load(module, n)).collect()
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        let file = self.json["arrays"][name]["file"].as_str().unwrap();
        std::fs::read(self.dir.join(file)).unwrap()
    }

    pub fn f32s(&self, name: &str) -> Vec<f32> {
        self.bytes(name)
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect()
    }

    pub fn matrix(&self, name: &str) -> Matrix {
        let a = &self.json["arrays"][name];
        assert_eq!(a["dtype"], "f64", "{}: {name}", self.name);
        let data = self
            .bytes(name)
            .chunks_exact(8)
            .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
            .collect();
        Matrix {
            rows: int(&a["shape"][0]),
            fields: list(&a["fields"])
                .iter()
                .map(|f| f.as_str().unwrap().to_string())
                .collect(),
            constant: a["const"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), num(v)))
                .collect(),
            alias: a["alias"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
                .collect(),
            data,
        }
    }
}

pub fn track(id: &str) -> &'static Track {
    static TRACKS: OnceLock<HashMap<String, (Track, Terrain)>> = OnceLock::new();
    &world(&TRACKS, id).0
}

pub fn terrain(id: &str) -> &'static Terrain {
    static TRACKS: OnceLock<HashMap<String, (Track, Terrain)>> = OnceLock::new();
    &world(&TRACKS, id).1
}

fn world(
    cell: &'static OnceLock<HashMap<String, (Track, Terrain)>>,
    id: &str,
) -> &'static (Track, Terrain) {
    let map = cell.get_or_init(|| {
        let raws = all_raw();
        ["monza", "zandvoort", "canyon", "forest"]
            .into_iter()
            .map(|id| {
                let raw = raws.iter().find(|r| r.id == id).unwrap();
                let track = Track::new(raw, circuit(id).unwrap());
                let terrain = Terrain::new(&track);
                (id.to_string(), (track, terrain))
            })
            .collect()
    });
    &map[id]
}

/// 골든 생성기의 `Math.random` 대체 (mulberry32).
pub struct Rng {
    state: u32,
    pub calls: usize,
}

impl Rng {
    pub fn new(seed: &Value) -> Rng {
        Rng {
            state: num(seed) as u32,
            calls: 0,
        }
    }

    pub fn next_f64(&mut self) -> f64 {
        self.calls += 1;
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let s = self.state;
        let mut t = (s ^ (s >> 15)).wrapping_mul(s | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

pub fn vehicle(v: &Value) -> VehicleId {
    VehicleId::from_key(v.as_str().unwrap()).unwrap()
}

/// 생성기의 `newCar`.
pub fn new_car(kind: VehicleId, mods: &Value, tyre: &Value, over: &Value) -> Car {
    let base = base_spec(kind);
    let mut given = SpecPatch::EMPTY;
    if let Some(over) = over.as_object() {
        for (k, v) in over {
            assert!(given.set(k, num(v)), "unknown spec key {k}");
        }
    } else if let Some(mods) = mods.as_object() {
        for (k, v) in mods {
            let mut x = base.get(k).unwrap() * num(v);
            if k == "diff" {
                x = x.min(0.95);
            }
            assert!(given.set(k, x), "unknown spec key {k}");
        }
    }
    let tyre = tyre
        .as_str()
        .map_or(TyreId::Soft, |t| TyreId::from_key(t).unwrap());
    Car::new(given, tyre, kind)
}

pub fn stock_car(kind: VehicleId) -> Car {
    new_car(kind, &Value::Null, &Value::Null, &Value::Null)
}

fn flag(b: bool) -> f64 {
    f64::from(u8::from(b))
}

fn loc_value(o: &Loc, name: &str) -> f64 {
    match name {
        "i" => o.i as f64,
        "f" => o.f,
        "d" => o.d,
        "ax" => o.ax,
        "az" => o.az,
        "h" => o.h,
        "surf" => f64::from(o.surf),
        "e" => o.e,
        "sl" => o.sl,
        "sd" => o.sd,
        "nx" => o.nx,
        "ny" => o.ny,
        "nz" => o.nz,
        _ => panic!("loc.{name}"),
    }
}

/// `CAR_FIELDS`의 한 항목.
pub fn car_value(c: &Car, name: &str, rng_calls: usize) -> f64 {
    let at = |prefix: &str| name.strip_prefix(prefix).and_then(|r| r.parse().ok());
    if let Some(i) = at("p") {
        let i: usize = i;
        return c.p[i];
    }
    if let Some(i) = at("v") {
        let i: usize = i;
        return c.v[i];
    }
    if let Some(i) = at("q") {
        let i: usize = i;
        return c.q[i];
    }
    if let Some(i) = at("w") {
        let i: usize = i;
        return c.w[i];
    }
    if let Some(i) = at("R") {
        let i: usize = i;
        return c.r[i];
    }
    if let Some(i) = at("abs") {
        let i: usize = i;
        return c.abs[i];
    }
    if let Some(i) = at("lost") {
        let i: usize = i;
        return flag(c.lost[i]);
    }
    if let Some(rest) = name.strip_prefix("wh") {
        let (i, f) = rest.split_once('.').unwrap();
        let w = &c.wh[i.parse::<usize>().unwrap()];
        if let Some(f) = f.strip_prefix("o.") {
            return loc_value(&w.o, f);
        }
        return match f {
            "om" => w.om,
            "kap" => w.kap,
            "x" => w.x,
            "xv" => w.xv,
            "fz" => w.fz,
            "fx" => w.fx,
            "fy" => w.fy,
            "sx" => w.sx,
            "sy" => w.sy,
            "slip" => w.slip,
            "T" => w.temp,
            "core" => w.core,
            "wear" => w.wear,
            "rot" => w.rot,
            "surf" => f64::from(w.surf),
            "vx" => w.vx,
            "vy" => w.vy,
            "cx" => w.cx,
            "cy" => w.cy,
            "cz" => w.cz,
            "mu" => w.mu,
            _ => panic!("wheel field {f}"),
        };
    }
    if let Some(f) = name.strip_prefix("loc.") {
        return loc_value(&c.loc, f);
    }
    if let Some(f) = name.strip_prefix("fI.") {
        let i = &c.f_i;
        return match f {
            "s" => i.s,
            "up" => i.up,
            "dn" => i.dn,
            "k" => i.k,
            "hx" => i.hx,
            "hz" => i.hz,
            "hs" => i.hs.unwrap_or(f64::NAN),
            "want" => i.want.map_or(f64::NAN, f64::from),
            _ => panic!("fI.{f}"),
        };
    }
    match name {
        "steer" => c.steer,
        "thr" => c.thr,
        "brk" => c.brk,
        "gear" => f64::from(c.gear),
        "rpm" => c.rpm,
        "shiftT" => c.shift_t,
        "shiftUp" => c.shift_up.map_or(f64::NAN, flag),
        "shifted" => f64::from(c.shifted),
        "clutch" => 0.0,
        "hold" => flag(c.hold),
        "soc" => c.soc,
        "aero" => c.aero,
        "aeroCmd" => c.aero_cmd,
        "boost" => flag(c.boost),
        "deployMode" => f64::from(c.deploy_mode),
        "pMgu" => c.p_mgu,
        "lapHarv" => c.lap_harv,
        "nitro" => c.nitro,
        "nitroL" => c.nitro_l as f64,
        "vtop" => c.vtop,
        "tc" => c.tc,
        "tcOn" => flag(c.tc_on),
        "absOn" => flag(c.abs_on),
        "auto" => flag(c.auto),
        "escOn" => flag(c.esc_on),
        "god" => flag(c.god),
        "tame" => flag(c.tame),
        "fsd" => c.fsd as f64,
        "speed" => c.speed,
        "vF" => c.v_f,
        "vR" => c.v_r,
        "df" => c.df,
        "gLat" => c.g_lat,
        "gLon" => c.g_lon,
        "gVert" => c.g_vert,
        "onTrack" => c.on_track.map_or(f64::NAN, f64::from),
        "airT" => c.air_t,
        "jumped" => c.jumped,
        "wakeD" => c.wake_d,
        "wakeL" => c.wake_l,
        "tow" => c.tow,
        "scrape" => c.scrape,
        "hit" => c.hit,
        "damage" => c.damage,
        "dead" => flag(c.dead),
        "dz" => c.dz,
        "dB" => c.d_b,
        "air" => f64::from(c.air),
        "fly" => c.fly,
        "fY" => c.f_y,
        "fP" => c.f_p,
        "fB" => c.f_b,
        "fH" => c.f_h,
        "fG" => c.f_g,
        "fV" => c.f_v,
        "flyGh" => c.fly_gh.unwrap_or(f64::NAN),
        "flyCd" => c.fly_cd,
        "landed" => flag(c.landed),
        "landS" => c.land_s.unwrap_or(f64::NAN),
        "m" => c.m,
        "dentN" => f64::from(c.dent_n),
        "scT" => f64::from(c.sc_t),
        "lostEv" => f64::from(c.lost_ev),
        "fixed" => f64::from(c.fixed),
        "asleep" => flag(c.asleep),
        "smashed" => flag(c.smashed),
        "dm.f" => c.dm.f,
        "dm.r" => c.dm.r,
        "dm.l" => c.dm.l,
        "dm.k" => c.dm.k,
        "dm.e" => c.dm.e,
        "dents" => c.dents.len() as f64,
        "rngCalls" => rng_calls as f64,
        _ => panic!("car field {name}"),
    }
}

enum Kind {
    Pos,
    Speed,
    Angle,
    Exact,
    Other,
}

fn kind(name: &str) -> Kind {
    let base = name.rsplit('.').next().unwrap();
    let indexed = |p: &str| {
        name.len() == p.len() + 1 && name.starts_with(p) && name.ends_with(char::is_numeric)
    };
    if matches!(
        base,
        "i" | "surf" | "lost" | "gear" | "shifted" | "shiftUp" | "hold" | "boost" | "deployMode"
    ) || matches!(
        base,
        "tcOn" | "absOn" | "auto" | "escOn" | "god" | "tame" | "fsd" | "onTrack" | "air" | "dead"
    ) || matches!(
        base,
        "landed" | "dents" | "dentN" | "scT" | "lostEv" | "fixed" | "asleep" | "smashed"
    ) || matches!(
        base,
        "rngCalls" | "nitroL" | "state" | "emote" | "helmet" | "sit"
    ) || indexed("lost")
    {
        return Kind::Exact;
    }
    if indexed("p")
        || matches!(
            base,
            "cx" | "cy" | "cz" | "d" | "h" | "x" | "fG" | "fH" | "S" | "D"
        )
    {
        return Kind::Pos;
    }
    if indexed("v")
        || matches!(
            base,
            "vF" | "vR" | "speed" | "vx" | "vy" | "fV" | "vel" | "sp"
        )
    {
        return Kind::Speed;
    }
    if indexed("q") || indexed("R") || matches!(base, "dB" | "fY" | "fP" | "fB" | "yaw") {
        return Kind::Angle;
    }
    Kind::Other
}

/// 비교 결과를 모은다.
#[derive(Default)]
pub struct Check {
    pub failures: Vec<String>,
    pub count: usize,
    /// 가장 큰 위치 차이 (m), 속도 차이 (m/s), 허용 오차 대비 비율.
    pub max_pos: f64,
    pub max_speed: f64,
    pub worst: f64,
    pub worst_at: String,
}

impl Check {
    pub fn value(
        &mut self,
        what: impl Fn() -> String,
        name: &str,
        got: f64,
        want: f64,
        tol: &Tolerance,
    ) {
        self.count += 1;
        // 원본의 undefined/null은 NaN으로 기록된다. 이식본의 기본값 0은 같은 뜻이다
        if (got.is_nan() && want.is_nan()) || (want.is_nan() && got == 0.0) || got == want {
            return;
        }
        let diff = (got - want).abs();
        let limit = match kind(name) {
            Kind::Pos => {
                self.max_pos = self.max_pos.max(diff);
                tol.pos
            }
            Kind::Speed => {
                self.max_speed = self.max_speed.max(diff);
                tol.speed
            }
            Kind::Angle => tol.angle,
            Kind::Exact => 0.0,
            Kind::Other => tol.rel * want.abs().max(1.0),
        };
        let ratio = if limit > 0.0 {
            diff / limit
        } else {
            f64::INFINITY
        };
        if ratio > self.worst {
            self.worst = ratio;
            self.worst_at = format!("{} {name}", what());
        }
        // NaN 차이도 실패다
        if !matches!(diff.partial_cmp(&limit), Some(o) if o.is_le()) {
            self.failures
                .push(format!("{} {name}: got {got:?} want {want:?}", what()));
        }
    }

    pub fn eq<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, got: T, want: T) {
        self.count += 1;
        if got != want {
            self.failures
                .push(format!("{what}: got {got:?} want {want:?}"));
        }
    }

    /// 행렬의 한 행과 차 한 대.
    #[allow(clippy::too_many_arguments)]
    pub fn car(
        &mut self,
        what: &str,
        m: &Matrix,
        row: usize,
        car: &Car,
        rng_calls: usize,
        tol: &Tolerance,
        skip: &[&str],
    ) {
        // 첫 번째로 어긋난 항목을 알 수 있게 CAR_FIELDS 순서에 가깝게 돈다
        for name in m.names() {
            if skip.iter().any(|s| name.ends_with(s)) {
                continue;
            }
            let got = car_value(car, name, rng_calls);
            let mut want = m.get(row, name);
            // 원본은 `escOn !== 0`으로 판정하므로 undefined는 켜짐이다
            if name == "escOn" && want.is_nan() {
                want = 1.0;
            }
            self.value(|| what.to_string(), name, got, want, tol);
        }
    }

    pub fn summary(&self, title: &str) -> String {
        format!(
            "{title}: {} values, max pos {:.2e} m, max speed {:.2e} m/s, worst {:.2e} x tol ({})",
            self.count, self.max_pos, self.max_speed, self.worst, self.worst_at
        )
    }

    pub fn done(self, title: &str) {
        println!("{}", self.summary(title));
        assert!(
            self.failures.is_empty(),
            "{title}: {} mismatches\n{}",
            self.failures.len(),
            self.failures[..self.failures.len().min(25)].join("\n")
        );
    }
}

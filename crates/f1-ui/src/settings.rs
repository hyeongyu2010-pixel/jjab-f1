//! `ui.js` DEF plus the port's additions, saved through [`SettingsStore`].
use crate::bindings;
use f1_core::paint::Paint;
use f1_render::Quality;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const VERSION: u32 = 1;

/// The host's storage (the engine's, in the game).
pub trait SettingsStore {
    fn load(&mut self) -> Option<Vec<u8>>;
    fn save(&mut self, data: &[u8]) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub skin: u8,
    pub hair: u8,
    pub hc: u8,
    pub eye: u8,
    pub jaw: f64,
    pub nose: f64,
    pub cheek: f64,
    pub brow: f64,
    pub beard: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Me {
    pub name: String,
    pub no: u32,
    pub team_name: String,
    pub face: Face,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Two {
    pub on: bool,
    pub car: String,
    /// `lr` or `tb`.
    pub split: String,
    pub name: String,
    pub tyre: String,
    /// The player chose the car.
    pub set: bool,
    /// 2P's own paint per vehicle key.
    pub paint: BTreeMap<String, Paint>,
}

/// Room settings the host keeps (`st.net`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetCfg {
    pub m: String,
    pub l: u32,
    pub ai: u32,
    pub sk: f64,
    pub kl: String,
    pub gr: String,
    pub god: bool,
    pub tun: bool,
    /// Extras chosen by the host, as in single player.
    #[serde(default)]
    pub warmup: bool,
    #[serde(default = "yes")]
    pub tyre_sim: bool,
    /// A `WeatherKind` key, for the off-road tracks.
    #[serde(default = "clear")]
    pub weather: String,
}

fn clear() -> String {
    "clear".into()
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Assist {
    pub tc: bool,
    pub abs: bool,
    pub steer: bool,
    pub brake: bool,
    pub gear: bool,
    pub line: bool,
}

/// The graphics dialog. Starts from a preset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gfx {
    pub msaa: u32,
    pub shadow: u32,
    pub casc: u32,
    pub sh_far: f64,
    pub ao: u32,
    pub refl: u32,
    /// Car mesh quality and the distance of the detailed model.
    pub car: f64,
    pub car_lod: f64,
    pub grass: f64,
    pub trees: f64,
    pub tree_near: f64,
    pub crowd: f64,
    pub far: f64,
    pub blur: f64,
    pub parts: f64,
    pub bloom: bool,
    pub rays: bool,
}

pub const PRESETS: [&str; 5] = ["low", "mid", "high", "ultra", "extreme"];

impl Gfx {
    pub fn preset(key: &str) -> Gfx {
        let q = Quality::by_key(key).unwrap_or(Quality::HIGH);
        let i = PRESETS.iter().position(|p| *p == key).unwrap_or(2);
        // `main.js:25`
        let (car, car_lod) = [(0.55, 12.), (1., 45.), (1.2, 70.), (1.5, 110.), (1.8, 180.)][i];
        Gfx {
            msaa: q.msaa,
            shadow: q.shadow_size,
            casc: q.cascades,
            sh_far: f64::from(q.shadow_far),
            ao: q.ao,
            refl: q.reflections,
            car,
            car_lod,
            grass: f64::from(q.grass),
            trees: f64::from(q.trees),
            tree_near: f64::from(q.tree_near),
            crowd: f64::from(q.crowd),
            far: f64::from(q.far),
            blur: f64::from(q.blur),
            parts: f64::from(q.particles),
            bloom: q.bloom,
            rays: q.rays,
        }
    }

    /// The renderer's settings, over the preset `key`.
    pub fn quality(&self, key: &str) -> Quality {
        let mut q = Quality::by_key(key).unwrap_or(Quality::HIGH);
        q.msaa = self.msaa;
        q.shadow_size = self.shadow;
        q.cascades = self.casc;
        q.shadow_far = self.sh_far as f32;
        q.ao = self.ao;
        q.reflections = self.refl;
        q.grass = self.grass as f32;
        q.trees = self.trees as f32;
        q.tree_near = self.tree_near as f32;
        q.crowd = self.crowd as f32;
        q.far = self.far as f32;
        q.blur = self.blur as f32;
        q.particles = self.parts as f32;
        q.bloom = self.bloom;
        q.rays = self.rays;
        q
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pad {
    /// Stick dead zone, 0..0.5.
    pub deadzone: f64,
    /// Steering multiplier.
    pub sens: f64,
    /// Steering response exponent (1 is linear).
    pub curve: f64,
    /// Trigger travel mapped to 0..1.
    pub trigger_low: f64,
    pub trigger_high: f64,
    pub invert_steer: bool,
    pub invert_look_x: bool,
    pub invert_look_y: bool,
    /// Treat the triggers as each other.
    pub swap_triggers: bool,
    /// Pad of each player: -1 automatic, -2 none, else the engine device id.
    pub player: [i32; 2],
    /// Vibration strength, 0 is off.
    pub rumble: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lan {
    pub nick: String,
    pub room: String,
    pub ip: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub version: u32,
    pub track: String,
    pub car: String,
    /// Tuning multipliers by car and slider key.
    pub mods: BTreeMap<String, BTreeMap<String, f64>>,
    pub tyre: String,
    pub me: Me,
    pub col: [String; 3],
    pub helmet: String,
    /// 도색 per vehicle key; a vehicle without one looks as built.
    pub paint: BTreeMap<String, Paint>,
    pub mode: String,
    pub auto_tow: bool,
    /// `key` or `mouse`.
    pub steer: String,
    pub msens: f64,
    pub god: bool,
    pub pit_t: String,
    pub grip: String,
    pub drift_a: u32,
    pub dboost: bool,
    pub drift_best: u64,
    pub two: Two,
    pub net: NetCfg,
    pub n_ai: u32,
    pub skill: f64,
    pub laps: u32,
    pub grid: u32,
    pub klass: String,
    pub same: bool,
    pub assist: Assist,
    pub sens: f64,
    pub vol: f64,
    pub snd: bool,
    pub preset: Option<String>,
    /// Lines of the 3D picture, one of [`RESOLUTIONS`]; 0 follows the window.
    pub resolution: u32,
    /// Set when a value of the graphics dialog was changed by hand.
    pub gfx: Option<Gfx>,
    pub fps: bool,
    pub keys: bindings::Saved,
    /// Best lap by `<track>_<car>`, seconds.
    pub best: BTreeMap<String, f64>,
    /// Custom car names.
    pub names: BTreeMap<String, String>,
    pub fsd_seen: bool,
    /// "조작 방식": `auto` follows the device last used, `pad` or `key`.
    pub input_mode: String,
    pub pad: Pad,
    pub lan: Lan,
    /// Messages telling when to pit.
    pub pit_message: bool,
    pub warmup_lap: bool,
    /// The stronger tyre temperature and wear model.
    pub tyre_sim: bool,
    /// Weather of the off-road maps, a key of [`WEATHER`].
    pub weather: String,
    /// Cars and people of the free-roam city, keys of [`DENSITY`].
    pub traffic: String,
    pub crowd: String,
    /// Time of day in the free-roam city, a key of [`HOURS`].
    pub hour: String,
    /// Police in the free-roam city.
    pub police: bool,
    /// 도시에서 번 돈 (원)과 산 차 (vehicle keys).
    pub money: u64,
    pub garage: Vec<String>,
}

/// Times of day in the city.
pub const HOURS: [(&str, &str); 3] = [("day", "낮"), ("dusk", "노을"), ("night", "밤")];

/// How busy the city is.
pub const DENSITY: [(&str, &str); 3] = [("few", "적음"), ("normal", "보통"), ("many", "많음")];

/// Render resolution choices: lines and name.
pub const RESOLUTIONS: [(u32, &str); 6] = [
    (0, "창 크기에 맞춤"),
    (720, "1280×720"),
    (900, "1600×900"),
    (1080, "1920×1080"),
    (1440, "2560×1440"),
    (2160, "3840×2160"),
];

/// Weather keys and their names.
pub const WEATHER: [(&str, &str); 7] = [
    ("clear", "맑음"),
    ("cloudy", "흐림"),
    ("rain", "비"),
    ("snow", "눈"),
    ("blizzard", "눈보라"),
    ("fog", "안개"),
    ("random", "무작위"),
];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: VERSION,
            track: "spa".into(),
            car: "f1".into(),
            mods: BTreeMap::new(),
            tyre: "soft".into(),
            me: Me {
                name: "나".into(),
                no: 1,
                team_name: "한결 레이싱".into(),
                face: Face {
                    skin: 1,
                    hair: 1,
                    hc: 0,
                    eye: 0,
                    jaw: 0.5,
                    nose: 0.5,
                    cheek: 0.5,
                    brow: 0.5,
                    beard: 0.,
                },
            },
            col: ["#f4f5f7".into(), "#d8291c".into(), "#17191c".into()],
            helmet: "#d8291c".into(),
            paint: BTreeMap::new(),
            mode: "race".into(),
            auto_tow: false,
            steer: "key".into(),
            msens: 1.,
            god: false,
            pit_t: "same".into(),
            grip: "high".into(),
            drift_a: 38,
            dboost: true,
            drift_best: 0,
            two: Two {
                on: false,
                car: "f1".into(),
                split: "lr".into(),
                name: "2P".into(),
                tyre: "soft".into(),
                set: false,
                paint: BTreeMap::new(),
            },
            net: NetCfg {
                m: "race".into(),
                l: 3,
                ai: 4,
                sk: 0.94,
                kl: "mine".into(),
                gr: "high".into(),
                god: false,
                tun: true,
                warmup: false,
                tyre_sim: true,
                weather: clear(),
            },
            n_ai: 19,
            skill: 0.97,
            laps: 3,
            grid: 12,
            klass: "same".into(),
            same: false,
            assist: ASSISTS[1].1,
            sens: 0.,
            vol: 0.7,
            snd: true,
            preset: None,
            resolution: 0,
            gfx: None,
            fps: false,
            keys: bindings::Saved::default(),
            best: BTreeMap::new(),
            names: BTreeMap::new(),
            fsd_seen: false,
            input_mode: "auto".into(),
            pad: Pad {
                deadzone: 0.1,
                sens: 1.,
                curve: 1.4,
                trigger_low: 0.,
                trigger_high: 1.,
                invert_steer: false,
                invert_look_x: false,
                invert_look_y: false,
                swap_triggers: false,
                player: [-1, -1],
                rumble: 0.7,
            },
            lan: Lan {
                nick: String::new(),
                room: String::new(),
                ip: String::new(),
            },
            pit_message: true,
            warmup_lap: true,
            tyre_sim: true,
            weather: "clear".into(),
            traffic: "many".into(),
            crowd: "many".into(),
            hour: "day".into(),
            police: true,
            money: 50_000_000,
            garage: Vec::new(),
        }
    }
}

/// `ASS`: the assist presets.
pub const ASSISTS: [(&str, Assist); 3] = [
    ("입문", assist(true, true, true, true, true)),
    ("일반", assist(true, true, true, false, true)),
    ("프로", assist(false, false, false, false, false)),
];

const fn assist(tc: bool, abs: bool, steer: bool, brake: bool, gear: bool) -> Assist {
    Assist {
        tc,
        abs,
        steer,
        brake,
        gear,
        line: true,
    }
}

/// `main.js` merge: objects merge, everything else replaces; a value of the
/// wrong type keeps the default.
fn merge(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                match a.get_mut(&k) {
                    Some(slot) => merge(slot, v),
                    None => {
                        a.insert(k, v);
                    }
                }
            }
        }
        (slot, v) => {
            let same = matches!(
                (&*slot, &v),
                (Value::Null, _)
                    | (_, Value::Null)
                    | (Value::Bool(_), Value::Bool(_))
                    | (Value::Number(_), Value::Number(_))
                    | (Value::String(_), Value::String(_))
                    | (Value::Array(_), Value::Array(_))
            );
            if same {
                *slot = v;
            }
        }
    }
}

impl Settings {
    /// Saved settings over the defaults. Anything unreadable is dropped.
    pub fn from_slice(data: &[u8]) -> Settings {
        let Ok(saved) = serde_json::from_slice::<Value>(data) else {
            return Settings::default();
        };
        let mut all = serde_json::to_value(Settings::default()).unwrap_or(Value::Null);
        if let Value::Object(o) = saved {
            // Top level keys one at a time, so one bad value loses only itself.
            for (k, v) in o {
                let mut next = all.clone();
                merge(&mut next, Value::Object([(k, v)].into_iter().collect()));
                if serde_json::from_value::<Settings>(next.clone()).is_ok() {
                    all = next;
                }
            }
        }
        let mut s: Settings = serde_json::from_value(all).unwrap_or_default();
        s.version = VERSION;
        s.sanitize();
        s
    }

    fn sanitize(&mut self) {
        let c = |v: &mut f64, a: f64, b: f64, d: f64| {
            *v = if v.is_finite() { v.clamp(a, b) } else { d };
        };
        c(&mut self.pad.deadzone, 0., 0.5, 0.1);
        c(&mut self.pad.sens, 0.3, 2., 1.);
        c(&mut self.pad.curve, 0.5, 3., 1.4);
        c(&mut self.pad.trigger_low, 0., 0.45, 0.);
        c(&mut self.pad.trigger_high, 0.55, 1., 1.);
        c(&mut self.msens, 0.5, 2., 1.);
        c(&mut self.pad.rumble, 0., 1., 0.7);
        if !["auto", "pad", "key"].contains(&self.input_mode.as_str()) {
            self.input_mode = "auto".into();
        }
        c(&mut self.vol, 0., 1., 0.7);
        if !WEATHER.iter().any(|w| w.0 == self.weather) {
            self.weather = "clear".into();
        }
        if !HOURS.iter().any(|h| h.0 == self.hour) {
            self.hour = "day".into();
        }
        for v in [&mut self.traffic, &mut self.crowd] {
            if !DENSITY.iter().any(|d| d.0 == *v) {
                *v = "many".into();
            }
        }
        self.money = self.money.min(f1_core::world::RICH);
        let mut kept = Vec::new();
        for key in std::mem::take(&mut self.garage) {
            let sold = f1_core::vehicles::VehicleId::from_key(&key)
                .is_some_and(|id| f1_core::world::price(id).is_some());
            if sold && !kept.contains(&key) {
                kept.push(key);
            }
        }
        self.garage = kept;
        self.laps = self.laps.clamp(1, 30);
        self.grid = self.grid.clamp(1, 22);
        self.n_ai = self.n_ai.min(21);
        self.me.no = self.me.no.clamp(1, 99);
        for p in self.paint.values_mut().chain(self.two.paint.values_mut()) {
            *p = p.clean();
        }
    }

    pub fn to_vec(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    pub fn load(store: &mut dyn SettingsStore) -> Settings {
        store
            .load()
            .map_or_else(Settings::default, |d| Settings::from_slice(&d))
    }

    pub fn save(&self, store: &mut dyn SettingsStore) -> Result<(), String> {
        store.save(&self.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Mem(Option<Vec<u8>>);
    impl SettingsStore for Mem {
        fn load(&mut self) -> Option<Vec<u8>> {
            self.0.clone()
        }
        fn save(&mut self, d: &[u8]) -> Result<(), String> {
            self.0 = Some(d.to_vec());
            Ok(())
        }
    }

    #[test]
    fn round_trip() {
        let mut store = Mem::default();
        assert_eq!(Settings::load(&mut store), Settings::default());
        let mut s = Settings {
            track: "monza".into(),
            ..Default::default()
        };
        s.me.name = "현규".into();
        s.mods
            .entry("f1".into())
            .or_default()
            .insert("ice".into(), 1.5);
        s.gfx = Some(Gfx::preset("low"));
        s.best.insert("spa_f1".into(), 101.25);
        s.pit_message = false;
        s.save(&mut store).expect("save");
        assert_eq!(Settings::load(&mut store), s);
    }

    #[test]
    fn partial_and_broken_data_keep_defaults() {
        let s = Settings::from_slice(br#"{"laps":5,"grid":"x","me":{"name":"A"},"zzz":1}"#);
        assert_eq!(
            (s.laps, s.grid, s.me.name.as_str(), s.me.no),
            (5, 12, "A", 1)
        );
        assert!(s.pit_message && s.warmup_lap && s.tyre_sim);
        assert_eq!(Settings::from_slice(b"nope"), Settings::default());
    }

    #[test]
    fn old_graphics_settings_load() {
        let s = Settings::from_slice(br#"{"preset":"mid"}"#);
        assert_eq!(s.resolution, 0);
        let mut old = serde_json::to_value(Gfx::preset("low")).expect("json");
        old["scale"] = 0.8.into();
        old["auto"] = true.into();
        let data = serde_json::json!({ "gfx": old, "resolution": 1440 });
        let s = Settings::from_slice(data.to_string().as_bytes());
        assert_eq!((s.gfx, s.resolution), (Some(Gfx::preset("low")), 1440));
    }

    #[test]
    fn gfx_maps_to_quality() {
        for p in PRESETS {
            assert_eq!(Gfx::preset(p).quality(p), Quality::by_key(p).expect(p));
        }
    }
}

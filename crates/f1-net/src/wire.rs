//! What goes over the wire. Everything decoded here is untrusted: lengths are
//! bounded, numbers are clamped or must be finite, and unknown ids fall back
//! the way `cleanProfile` and `cleanCfg` in `net.js` do.

use f1_core::circuits::circuit;
use f1_core::city::street::ROAM;
use f1_core::paint::Paint;
use f1_core::people::Face;
use f1_core::snapshot::{unpack_cars, NetConfig, NetProfile, RopeRec, Snapshot, CAR_BYTES};
use f1_core::vehicles::{SpecPatch, TyreId, VehicleId};
use f1_core::weather::WeatherKind;
use f1_core::world::{GameMode, Klass, Pilot};
use serde::{Deserialize, Serialize};

pub use engine::net::MAX_PAYLOAD;

/// Version of this protocol. Other versions neither see nor reach each other.
pub const VERSION: u16 = 3;
/// Players in a room.
pub const MAX_PLAYERS: usize = 8;
/// Cars in one snapshot (`MAX_CARS`).
const MAX_CARS: usize = f1_core::snapshot::MAX_CARS;
const MAX_DENTS: usize = 64;
/// Longest reassembled message.
const MAX_MESSAGE: usize = 16 * 1024;
const MAX_CHUNKS: usize = MAX_MESSAGE / (MAX_PAYLOAD - 8) + 1;

/// Attribute names of `car.spec`, for sending performance changes.
const SPEC_KEYS: [&str; 41] = [
    "ice",
    "mgu",
    "battery",
    "harvest",
    "mass",
    "grip",
    "cla",
    "cda",
    "aeroBal",
    "activeAero",
    "brake",
    "bias",
    "springF",
    "springR",
    "arbF",
    "arbR",
    "ride",
    "diff",
    "final",
    "lock",
    "cheat",
    "awd",
    "aiUse",
    "roll",
    "hcg",
    "gmax",
    "tq",
    "mx",
    "eff",
    "gk",
    "off",
    "offG",
    "simK",
    "simDf",
    "simL",
    "dfMax",
    "vmx",
    "pa",
    "pb",
    "paK",
    "traction",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireFace {
    skin: u8,
    hair: u8,
    hc: u8,
    eye: u8,
    jaw: f64,
    nose: f64,
    cheek: f64,
    brow: f64,
    beard: f64,
}

/// A player's profile as sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireProfile {
    name: String,
    no: u32,
    team: usize,
    face: Option<WireFace>,
    helmet: Option<String>,
    car: String,
    tyre: String,
    spec: Vec<(String, f64)>,
    cheat: bool,
    col: Option<[String; 3]>,
    paint: Option<Paint>,
}

/// Printable text of at most `max` characters.
pub fn text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

fn colour(s: &str) -> Option<String> {
    let ok = s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
    ok.then(|| s.to_string())
}

fn num(v: f64, lo: f64, hi: f64, or: f64) -> f64 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        or
    }
}

impl WireProfile {
    pub fn new(p: &NetProfile) -> Self {
        Self {
            name: p.pilot.name.clone(),
            no: p.pilot.no,
            team: p.pilot.team,
            face: p.pilot.face.map(|f| WireFace {
                skin: f.skin,
                hair: f.hair,
                hc: f.hc,
                eye: f.eye,
                jaw: f.jaw,
                nose: f.nose,
                cheek: f.cheek,
                brow: f.brow,
                beard: f.beard,
            }),
            helmet: p.pilot.helmet.clone(),
            car: p.car.key().into(),
            tyre: p.tyre.key().into(),
            spec: SPEC_KEYS
                .iter()
                .filter_map(|&k| Some((k.to_string(), p.spec.get(k)?)))
                .collect(),
            cheat: p.cheat,
            col: p.col.clone(),
            paint: p.pilot.paint,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn car(&self) -> &str {
        &self.car
    }
    pub fn colour(&self) -> String {
        self.col
            .as_ref()
            .map_or_else(|| "#d8291c".into(), |c| c[1].clone())
    }

    /// The profile with everything out of range replaced.
    pub fn clean(&self) -> Self {
        Self::new(&self.profile(0))
    }

    /// The core's profile for the player `peer`.
    pub fn profile(&self, peer: u32) -> NetProfile {
        let name = text(&self.name, 10);
        let name = if name.trim().is_empty() {
            "선수".into()
        } else {
            name
        };
        let mut pilot = Pilot::new(name, self.no.clamp(1, 99));
        pilot.team = self.team.min(f1_core::people::TEAMS.len() - 1);
        pilot.peer = Some(peer);
        pilot.helmet = self.helmet.as_deref().and_then(colour);
        pilot.paint = self.paint.map(Paint::clean);
        pilot.face = self.face.as_ref().map(|f| Face {
            skin: f.skin.min(5),
            hair: f.hair.min(4),
            hc: f.hc.min(6),
            eye: f.eye.min(4),
            jaw: num(f.jaw, 0., 1., 0.5),
            nose: num(f.nose, 0., 1., 0.5),
            cheek: num(f.cheek, 0., 1., 0.5),
            brow: num(f.brow, 0., 1., 0.5),
            beard: num(f.beard, 0., 1., 0.),
        });
        let mut spec = SpecPatch::EMPTY;
        for (k, v) in self.spec.iter().take(SPEC_KEYS.len()) {
            // Slider values are all small and positive or zero.
            if v.is_finite() && v.abs() <= 1e6 {
                spec.set(k, *v);
            }
        }
        NetProfile {
            pilot,
            car: VehicleId::from_key(&self.car).unwrap_or(VehicleId::F1),
            spec,
            tyre: TyreId::from_key(&self.tyre).unwrap_or(TyreId::Soft),
            cheat: self.cheat,
            col: self
                .col
                .as_ref()
                .and_then(|c| Some([colour(&c[0])?, colour(&c[1])?, colour(&c[2])?])),
        }
    }
}

/// The room settings, chosen by the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomCfg {
    pub track: String,
    /// Free driving rather than a race.
    pub free: bool,
    pub laps: u32,
    pub ai: u32,
    pub skill: f64,
    /// `same`, `mine`, `f1`, `hk`, `super`, `off` or `all`.
    pub klass: String,
    /// `real`, `high` or `max`.
    pub grip: String,
    pub god: bool,
    /// Performance changes allowed.
    pub tun: bool,
    pub tyre_sim: bool,
    pub warmup: bool,
    /// A `WeatherKind` key; only the off-road tracks have weather.
    pub weather: String,
}

impl Default for RoomCfg {
    fn default() -> Self {
        Self {
            track: "spa".into(),
            free: false,
            laps: 3,
            ai: 0,
            skill: 0.97,
            klass: "same".into(),
            grip: "high".into(),
            god: false,
            tun: false,
            tyre_sim: true,
            warmup: false,
            weather: "clear".into(),
        }
    }
}

impl RoomCfg {
    pub fn clean(&self) -> Self {
        let pick =
            |v: &str, all: &[&str], or: &str| if all.contains(&v) { v } else { or }.to_string();
        // The free-roam city has no race and, online, no other traffic.
        let roam = self.track == ROAM;
        Self {
            track: if circuit(&self.track).is_some() {
                self.track.clone()
            } else {
                "spa".into()
            },
            free: self.free || roam,
            laps: self.laps.clamp(1, 30),
            ai: if roam { 0 } else { self.ai.min(12) },
            skill: num(self.skill, 0.85, 1.05, 0.97),
            klass: pick(
                &self.klass,
                &["same", "mine", "f1", "hk", "super", "off", "all"],
                "same",
            ),
            grip: pick(&self.grip, &["real", "high", "max"], "high"),
            god: self.god,
            tun: self.tun,
            tyre_sim: self.tyre_sim,
            warmup: self.warmup && !self.free && !roam,
            weather: match WeatherKind::from_key(&self.weather) {
                Some(w) if matches!(self.track.as_str(), "canyon" | "forest") => w.key(),
                _ => "clear",
            }
            .into(),
        }
    }

    /// The core's configuration; `host_car` is the host's car.
    pub fn net(&self, host_car: VehicleId) -> NetConfig {
        NetConfig {
            mode: if self.free {
                GameMode::Free
            } else {
                GameMode::Race
            },
            ai: self.ai,
            klass: match self.klass.as_str() {
                "same" => Some(Klass::Same),
                "f1" => Some(Klass::F1),
                "hk" => Some(Klass::Hk),
                "super" => Some(Klass::Super),
                "off" => Some(Klass::Off),
                "all" => Some(Klass::All),
                _ => None,
            },
            hc: host_car,
            skill: self.skill,
            tun: self.tun,
            tyre_sim: self.tyre_sim,
            warmup: self.warmup,
            weather: WeatherKind::from_key(&self.weather).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireMember {
    pub peer: u32,
    pub slot: u8,
    pub profile: WireProfile,
    pub ready: bool,
    /// Race the member is in, 0 for the lobby.
    pub race: u32,
    pub loaded: bool,
    pub ping: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireRace {
    pub id: u32,
    /// `(peer, slot, grid)`; grid 0 joined late.
    pub players: Vec<(u32, u8, u32)>,
    pub sd: f64,
    pub go: Option<f64>,
    pub cfg: RoomCfg,
    pub host_car: String,
}

/// A finishing line of the host's results.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResultRow {
    pub name: String,
    /// Race time in seconds.
    pub time: f64,
}

/// Messages on the ordered channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Msg {
    // To the host.
    Hello {
        version: u16,
        profile: WireProfile,
    },
    Profile(WireProfile),
    Ready(bool),
    /// The race's scene is built.
    Loaded(u32),
    /// Back in the lobby.
    Left(u32),
    Say(String),
    // To the others.
    Welcome {
        you: u32,
        room: String,
    },
    Refused(String),
    Lobby {
        members: Vec<WireMember>,
        cfg: RoomCfg,
    },
    Chat {
        name: String,
        text: String,
    },
    Start(WireRace),
    Go {
        race: u32,
        go: f64,
    },
    Results {
        race: u32,
        rows: Vec<ResultRow>,
    },
}

/// Cut a message into ordered-channel payloads `[1, index, count, bytes..]`.
pub fn chunks(msg: &Msg) -> Vec<Vec<u8>> {
    let data = serde_json::to_vec(msg).unwrap_or_default();
    let parts: Vec<&[u8]> = data.chunks(MAX_PAYLOAD - 8).collect();
    let n = parts.len() as u8;
    parts
        .iter()
        .enumerate()
        .map(|(i, p)| [&[1, i as u8, n], *p].concat())
        .collect()
}

/// Puts ordered chunks together again.
#[derive(Default)]
pub struct Assembler {
    data: Vec<u8>,
    next: u8,
}

/// The sender broke the protocol.
#[derive(Debug, PartialEq, Eq)]
pub struct Bad;

impl Assembler {
    pub fn push(&mut self, packet: &[u8]) -> Result<Option<Msg>, Bad> {
        let [1, index, count, rest @ ..] = packet else {
            return Err(Bad);
        };
        if *index != self.next
            || *count == 0
            || usize::from(*count) > MAX_CHUNKS
            || index >= count
            || self.data.len() + rest.len() > MAX_MESSAGE
        {
            return Err(Bad);
        }
        self.data.extend_from_slice(rest);
        self.next += 1;
        if self.next < *count {
            return Ok(None);
        }
        self.next = 0;
        let data = std::mem::take(&mut self.data);
        serde_json::from_slice(&data).map(Some).map_err(|_| Bad)
    }
}

/// Packets of the latest channel.
#[derive(Debug, PartialEq)]
pub enum Fast<'a> {
    /// Client clock and its last round trip in ms.
    Ping {
        at: f64,
        rtt: u32,
    },
    Pong {
        at: f64,
        host: f64,
    },
    /// Part of a snapshot of the player `from`.
    Snap {
        from: u32,
        seq: u32,
        index: u8,
        count: u8,
        bytes: &'a [u8],
    },
}

const SNAP_HEAD: usize = 11;

impl Fast<'_> {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match *self {
            Fast::Ping { at, rtt } => {
                out.push(2);
                out.extend(at.to_le_bytes());
                out.extend(rtt.to_le_bytes());
            }
            Fast::Pong { at, host } => {
                out.push(3);
                out.extend(at.to_le_bytes());
                out.extend(host.to_le_bytes());
            }
            Fast::Snap {
                from,
                seq,
                index,
                count,
                bytes,
            } => {
                out.push(4);
                out.extend(from.to_le_bytes());
                out.extend(seq.to_le_bytes());
                out.push(index);
                out.push(count);
                out.extend(bytes);
            }
        }
        out
    }

    pub fn decode(b: &[u8]) -> Result<Fast<'_>, Bad> {
        let mut r = Reader(b);
        let out = match r.u8()? {
            2 => Fast::Ping {
                at: r.f64()?,
                rtt: r.u32()?,
            },
            3 => Fast::Pong {
                at: r.f64()?,
                host: r.f64()?,
            },
            4 => {
                let (from, seq, index, count) = (r.u32()?, r.u32()?, r.u8()?, r.u8()?);
                if index >= count || count > 4 || r.0.is_empty() {
                    return Err(Bad);
                }
                return Ok(Fast::Snap {
                    from,
                    seq,
                    index,
                    count,
                    bytes: r.0,
                });
            }
            _ => return Err(Bad),
        };
        if r.0.is_empty() {
            Ok(out)
        } else {
            Err(Bad)
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Bad> {
        if self.0.len() < n {
            return Err(Bad);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Bad> {
        self.take(N)?.try_into().map_err(|_| Bad)
    }
    fn u8(&mut self) -> Result<u8, Bad> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, Bad> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, Bad> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn f64(&mut self) -> Result<f64, Bad> {
        let v = f64::from_le_bytes(self.array()?);
        if v.is_finite() {
            Ok(v)
        } else {
            Err(Bad)
        }
    }
    /// A finite value of a believable size, sent as `f32`.
    fn small(&mut self) -> Result<f64, Bad> {
        let v = f64::from(f32::from_le_bytes(self.array()?));
        if v.is_finite() && v.abs() < 1e7 {
            Ok(v)
        } else {
            Err(Bad)
        }
    }
}

/// The body of a snapshot, cut into `Fast::Snap` payloads.
pub fn snap_parts(s: &Snapshot) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    out.extend(s.race.to_le_bytes());
    out.extend(s.t.to_le_bytes());
    let cars = &s.cars[..s.cars.len().min(MAX_CARS * CAR_BYTES)];
    out.extend((cars.len() as u16).to_le_bytes());
    out.extend(cars);
    let dents = &s.dents[..s.dents.len().min(MAX_DENTS)];
    out.push(dents.len() as u8);
    let floats = |v: &[f64], out: &mut Vec<u8>| {
        for &x in v {
            out.extend((x as f32).to_le_bytes());
        }
    };
    for d in dents {
        floats(d, &mut out);
    }
    out.push(u8::from(s.ped.is_some()));
    if let Some(p) = &s.ped {
        floats(p, &mut out);
    }
    out.push(u8::from(s.rope.is_some()));
    if let Some(r) = &s.rope {
        out.extend([r.v, r.c, r.va, r.cb]);
        floats(&[r.len], &mut out);
    }
    out.chunks(MAX_PAYLOAD - SNAP_HEAD)
        .map(<[u8]>::to_vec)
        .collect()
}

/// Read and check a whole snapshot body.
pub fn snap_decode(b: &[u8]) -> Result<Snapshot, Bad> {
    let mut r = Reader(b);
    let race = r.u32()?;
    let t = r.f64()?;
    let len = usize::from(r.u16()?);
    if len % CAR_BYTES != 0 || len > MAX_CARS * CAR_BYTES {
        return Err(Bad);
    }
    let cars = r.take(len)?.to_vec();
    for c in unpack_cars(&cars) {
        let near = |v: &[f64]| v.iter().all(|x| x.is_finite() && x.abs() < 1e7);
        if !(near(&c.p) && near(&c.q) && near(&c.v) && near(&c.w) && near(&c.dm))
            || !(c.fin.is_finite() && c.bed.is_finite() && c.bl.is_finite() && c.soc.is_finite())
        {
            return Err(Bad);
        }
    }
    let n = usize::from(r.u8()?);
    if n > MAX_DENTS {
        return Err(Bad);
    }
    let mut dents = Vec::with_capacity(n);
    for _ in 0..n {
        let mut d = [0.; 11];
        for x in &mut d {
            *x = r.small()?;
        }
        dents.push(d);
    }
    let ped = match r.u8()? {
        0 => None,
        1 => {
            let mut p = [0.; 16];
            for x in &mut p {
                *x = r.small()?;
            }
            Some(p)
        }
        _ => return Err(Bad),
    };
    let rope = match r.u8()? {
        0 => None,
        1 => {
            let [v, c, va, cb] = r.array()?;
            let len = r.small()?;
            Some(RopeRec { v, c, len, va, cb })
        }
        _ => return Err(Bad),
    };
    if !r.0.is_empty() {
        return Err(Bad);
    }
    Ok(Snapshot {
        race,
        t,
        cars,
        dents,
        ped,
        rope,
    })
}

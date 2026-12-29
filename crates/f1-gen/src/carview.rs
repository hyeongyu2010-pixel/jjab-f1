//! The model half of `carview.js`: finished vehicle models, paint parameters,
//! per-frame poses, lights, crash damage, debris, the contact shadow and the
//! dash screen. Everything is plain data; the renderer owns the nodes.

use f1_core::paint::{hex, Paint};
use f1_core::physics::{Car, Dent, DentKind};
use f1_core::vehicles::VehicleId;

use crate::carmodel::{build_f1, build_road, pilot, Model};
use crate::geom::{box_geo, js_round, merge, v3, DMat3, DMat4, DVec3, Geo};
use crate::offcars::build_off;
use crate::paint::{Canvas, Color, Image, TextAlign, TextBaseline};
use crate::roadcars::{build_design, design};

/// The finished model of a vehicle at quality `q` (1 for the near LOD): every
/// part carries `aZ`, `aO` (ambient occlusion) and `aD` (damage).
///
/// The far LOD uses [`lod_quality`].
pub fn model(id: VehicleId, q: f64) -> Model {
    let kind = id.key();
    let mut m = match kind {
        "f1" => {
            let mut m = build_f1(q);
            m.pilot = Some(pilot(q));
            m
        }
        "dune" | "monster" => build_off(kind, id.def(), q),
        _ if design(kind).is_some() => build_design(kind, id.def(), q),
        _ => build_road(kind, q),
    };
    let h = if m.lm || kind == "f1" { 0.55 } else { 0.8 };
    let optional = [
        &mut m.bed,
        &mut m.front,
        &mut m.rear,
        &mut m.pilot,
        &mut m.inner,
        &mut m.winglet,
    ];
    for g in optional
        .into_iter()
        .flatten()
        .chain([&mut m.body, &mut m.wf, &mut m.wr, &mut m.helm])
    {
        complete(g);
    }
    ground_ao(&mut m.body, h);
    m
}

/// Model quality of the far LOD, given the car quality setting.
pub fn lod_quality(id: VehicleId, quality: f64) -> f64 {
    if id.key() == "f1" {
        quality.min(0.42)
    } else {
        0.4
    }
}

/// The model of a car in city traffic: 0 near, 1 across the street, 2 far.
pub fn civil_model(id: VehicleId, step: usize) -> Model {
    let mut m = model(id, [1.0, 0.4, 0.1][step]);
    if step > 0 {
        let n = [0, 18, 9][step];
        let d = id.def();
        m.wf = crate::carmodel::plain_wheel(d.rw, 0.22, n);
        m.wr = crate::carmodel::plain_wheel(d.rw, if id.long() { 0.38 } else { 0.24 }, n);
        complete(&mut m.wf);
        complete(&mut m.wr);
        m.inner = None;
    }
    m
}

fn complete(g: &mut Geo) {
    if g.attr("aO").is_none() {
        g.fill("aO", 1.0);
    }
    if g.attr("aD").is_none() {
        g.fill("aD", 0.0);
    }
}

/// Darken faces that look down or sit near the ground.
fn ground_ao(g: &mut Geo, h: f64) {
    let ao: Vec<f32> = (0..g.count())
        .map(|i| {
            let (y, ny) = (g.pos(i).y, g.normal(i).y);
            ((0.62 + 0.38 * ny) * (0.45 + 0.55 * (y / h).clamp(0.0, 1.0)) + 0.18).clamp(0.12, 1.0)
                as f32
        })
        .collect();
    g.set("aO", 1, ao);
}

// --- paint -----------------------------------------------------------------

/// The car's three livery colours. `livery` is a custom or online livery,
/// `mine` the local player's own F1 colours.
pub fn colors(
    id: VehicleId,
    team: [&str; 3],
    livery: Option<[&str; 3]>,
    cheat: bool,
    mine: Option<[&str; 3]>,
) -> [String; 3] {
    let kind = id.key();
    let c = if cheat {
        ["#ffcc33", "#111111", "#ffffff"]
    } else if let Some(l) = livery {
        l
    } else if kind == "f1" {
        mine.unwrap_or(team)
    } else if let Some(d) = design(kind) {
        d.col
    } else {
        match kind {
            "gt" => ["#dfe3e6", "#c4281c", "#111418"],
            "tow" => ["#e3a716", "#1b1d20", "#f1f1ee"],
            "dune" => ["#e6a21a", "#1a1d20", "#c9301f"],
            "monster" => ["#5a1fa8", "#101215", "#7be02a"],
            "hook" => ["#c9281c", "#14171a", "#e8e6df"],
            "van" => ["#e9ebec", "#22262b", "#8a9097"],
            "bus" => ["#2f6fb2", "#e9ebec", "#22262b"],
            "truck" => ["#2b5d8c", "#c9d2d8", "#22262b"],
            _ => ["#d8641c", "#f1f1ee", "#111418"],
        }
    };
    c.map(str::to_string)
}

/// A little above the middle of the painted body.
fn split_height(model: &Model) -> f32 {
    let (Some(at), Some(zone)) = (model.body.attr("position"), model.body.attr("aZ")) else {
        return 0.7;
    };
    let mut y: Vec<f32> = at
        .data
        .chunks_exact(3)
        .zip(&zone.data)
        .filter(|(_, &z)| z == 1.0)
        .map(|(p, _)| p[1])
        .collect();
    y.sort_by(f32::total_cmp);
    y.get(y.len() * 6 / 10).copied().unwrap_or(0.7)
}

/// Uniforms of `shaders/car.wgsl` that stay fixed for one car. The dynamic
/// ones (brake, rain, heat, head lamps) are the instance parameter.
#[derive(Clone, Debug)]
pub struct CarPaint {
    pub colors: [String; 3],
    /// F1 paint pattern, team index modulo 4.
    pub pattern: u32,
    /// Whether the material has the F1 decal texture.
    pub decal: bool,
    /// Whether the material has a drawing atlas (colour and mask textures).
    pub atlas: bool,
    /// Atlas layout: 1 for prototypes, 2 for the hk731.
    pub atlas_kind: u32,
    pub arch: Option<[f64; 3]>,
    pub helmet_at: [f64; 3],
    pub helmet: String,
    pub tyre: String,
    pub gold: bool,
    /// `[x, y, width, height]` of the steering wheel screen.
    pub screen: Option<[f64; 4]>,
    /// The player's own paint; `colors` are then its colours.
    pub custom: Option<Paint>,
    /// Height the two tone pattern changes at.
    pub split: f32,
}

impl CarPaint {
    /// Base material values (`MeshPhysicalMaterial`).
    pub const ROUGHNESS: f32 = 0.4;
    pub const CLEARCOAT: f32 = 1.0;
    pub const CLEARCOAT_ROUGHNESS: f32 = 0.05;

    /// `team` is the team index, `tyre` the compound colour and `helmet` the
    /// F1 driver's own helmet colour.
    pub fn new(
        id: VehicleId,
        model: &Model,
        colors: [String; 3],
        team: usize,
        tyre: &str,
        helmet: Option<&str>,
        cheat: bool,
    ) -> CarPaint {
        let kind = id.key();
        let d = design(kind);
        let helmet = match (d, helmet) {
            (Some(d), _) => d.cal.to_string(),
            (None, Some(h)) => h.to_string(),
            (None, None) => colors[2].clone(),
        };
        CarPaint {
            pattern: (team % 4) as u32,
            decal: kind == "f1",
            atlas: d.is_some(),
            atlas_kind: if model.lm {
                1
            } else if kind == "hk731" {
                2
            } else {
                0
            },
            arch: model.arch,
            helmet_at: model.hp.unwrap_or([0.0, 0.74, -0.09]),
            helmet,
            tyre: tyre.to_string(),
            gold: cheat,
            screen: None,
            custom: None,
            split: split_height(model),
            colors,
        }
    }

    /// `Material::color` of the car shader: the rim colour of an own paint.
    pub fn color(&self) -> [f32; 4] {
        match self.custom.and_then(|p| p.rim) {
            Some(rim) => {
                let [r, g, b] = Color::parse(&hex(rim)).linear();
                [r, g, b, 1.0]
            }
            None => [1.0, 1.0, 1.0, 0.0],
        }
    }

    /// `Material::uv_scale` and `normal_scale` of the car shader, which hold
    /// the rest of an own paint.
    pub fn codes(&self) -> ([f32; 2], f32) {
        let Some(p) = self.custom else {
            return ([1.0, 1.0], 1.0);
        };
        let code = 16 + u32::from(p.finish) + 8 * u32::from(p.pattern) + 64 * u32::from(p.glass);
        let caliper = p.caliper.map_or(-1.0, |[r, g, b]| {
            (u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)) as f32
        });
        ([code as f32, caliper], self.split)
    }

    /// The steering wheel screen, once the dash is in use.
    pub fn with_screen(mut self, eye: [f64; 3]) -> CarPaint {
        self.screen = Some([eye[0], eye[1] - 0.185, 0.24, 0.075]);
        self
    }

    /// `MaterialU::user` of the car shader, colours in linear space.
    pub fn uniforms(&self) -> [[f32; 4]; 8] {
        let rgbw = |c: &str, w: f32| {
            let [r, g, b] = Color::parse(c).linear();
            [r, g, b, w]
        };
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        let f = |v: [f64; 4]| v.map(|x| x as f32);
        let arch = self.arch.unwrap_or_default();
        [
            rgbw(&self.colors[0], self.pattern as f32),
            rgbw(&self.colors[1], flag(self.decal)),
            rgbw(&self.colors[2], flag(self.gold)),
            rgbw(&self.helmet, flag(self.atlas)),
            rgbw(&self.tyre, self.atlas_kind as f32),
            f(self.screen.unwrap_or([0.0, 0.0, 1.0, 1.0])),
            [0.0; 4],
            f([arch[0], arch[1], arch[2], 0.0]),
        ]
    }
}

// --- per-frame pose --------------------------------------------------------

/// Root transform of the car: the body frame, `hcg` below the centre of mass.
pub fn root_matrix(car: &Car) -> DMat4 {
    let r = &car.r;
    let h = car.hcg();
    let p = v3(
        car.p[0] - r[1] * h,
        car.p[1] - r[4] * h,
        car.p[2] - r[7] * h,
    );
    DMat4::from_cols(
        v3(r[0], r[3], r[6]).extend(0.0),
        v3(r[1], r[4], r[7]).extend(0.0),
        v3(r[2], r[5], r[8]).extend(0.0),
        p.extend(1.0),
    )
}

/// State carried between frames for one car.
#[derive(Clone, Debug, Default)]
pub struct Anim {
    pub steer: f64,
    pub heat: f64,
    /// Fold-out wing of the sky car, 0..1.
    pub fold: f64,
}

/// A node placement: position and Euler rotation in `YXZ` order
/// (`R = Ry * Rx * Rz`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Node {
    pub at: DVec3,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub visible: bool,
}

impl Node {
    pub fn matrix(&self) -> DMat4 {
        let m = DMat3::from_rotation_y(self.yaw)
            * DMat3::from_rotation_x(self.pitch)
            * DMat3::from_rotation_z(self.roll);
        DMat4::from_cols(
            m.x_axis.extend(0.0),
            m.y_axis.extend(0.0),
            m.z_axis.extend(0.0),
            self.at.extend(1.0),
        )
    }
}

/// Instance parameter of the car shader.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lights {
    pub brake: f32,
    pub rain: f32,
    pub heat: f32,
    pub head: f32,
}

#[derive(Clone, Debug)]
pub struct Pose {
    /// Wheel nodes; the tyre mesh is turned by [`Pose::spin`] inside them.
    pub wheels: [Node; 4],
    /// `[pitch, yaw]` of each tyre mesh inside its node.
    pub spin: [[f64; 2]; 4],
    /// Steering wheel rotation, about X then Z.
    pub helm: [f64; 2],
    /// Pitch of the front and rear aero flaps.
    pub flaps: [f64; 2],
    /// Truck bed rotation about X and its position.
    pub bed: Option<(f64, DVec3)>,
    /// Scale X and roll of the two fold-out wings (sides +1 and -1).
    pub winglets: Option<[[f64; 2]; 2]>,
    pub lights: Lights,
    pub shadow_visible: bool,
}

/// Per-frame update. `distance` is from the camera, used for the shadow.
pub fn pose(car: &Car, model: &Model, anim: &mut Anim, dt: f64, distance: f64) -> Pose {
    let d = car.d;
    let f1 = car.kind.key() == "f1";
    anim.steer += (car.steer * car.spec.lock * std::f64::consts::PI / 180.0 - anim.steer)
        * (dt * 30.0).min(1.0);
    let mut wheels = [Node::default(); 4];
    let mut spin = [[0.0; 2]; 4];
    for (i, w) in car.wh.iter().enumerate().take(4) {
        let odd = i % 2 == 1;
        let side = if odd { car.dm.k } else { car.dm.l };
        let sag = if w.front { car.sag_f } else { car.sag_r };
        let (lo, hi) = match d.trav {
            Some(t) if t != 0.0 => (-t * 0.8, t),
            _ => (-0.06, 0.06),
        };
        let y = d.rw + (w.x - sag).max(lo).min(hi);
        let bend =
            (side - 0.35).max(0.0) * if w.front { 1.0 } else { 0.7 } * if odd { 1.0 } else { -1.0 };
        let toe = match (w.front, odd) {
            (true, true) => -0.045,
            (true, false) => 0.045,
            (false, true) => -0.025,
            (false, false) => 0.025,
        };
        wheels[i] = Node {
            at: v3(
                w.lx,
                y,
                w.lz + if w.front { car.dm.f * side * 0.1 } else { 0.0 },
            ),
            yaw: if w.front { -anim.steer } else { 0.0 } + bend * 0.16,
            pitch: 0.0,
            roll: bend * 0.2 + toe,
            visible: !car.lost[i],
        };
        spin[i] = if odd {
            [-w.rot, 0.0]
        } else {
            [w.rot, std::f64::consts::PI]
        };
    }
    anim.heat = (anim.heat + dt * (car.brk * car.speed * 0.012 - anim.heat * 0.5)).clamp(0.0, 1.0);
    let bed = model.bed.as_ref().map(|_| {
        let (a, z) = (car.bed_a, car.bed_z);
        let (s, k) = a.sin_cos();
        let at = model.bed_at;
        (a, v3(0.0, at[1] - z * s, at[2] + z * k))
    });
    let winglets = model.winglet.as_ref().map(|_| {
        let air = car.air != 0;
        anim.fold +=
            (f64::from(u8::from(air)) - anim.fold) * (dt * if air { 5.0 } else { 3.0 }).min(1.0);
        let k = anim.fold;
        let q = k * k * (3.0 - 2.0 * k);
        [1.0, -1.0].map(|s| [s * q.max(0.02), s * 0.16 * q])
    });
    Pose {
        wheels,
        spin,
        helm: [-0.35, -car.steer * if f1 { 2.6 } else { 2.2 }],
        flaps: [-0.19 * car.aero, -0.42 * car.aero],
        bed,
        winglets,
        lights: Lights {
            brake: if car.brk > 0.05 && !car.asleep {
                1.0
            } else {
                0.0
            },
            rain: if f1 && car.p_mgu < -1e4 { 0.8 } else { 0.0 },
            heat: anim.heat as f32,
            head: if f1 || (car.parked && !car.lit) {
                0.0
            } else {
                1.0
            },
        },
        shadow_visible: car.r[4] > 0.8 && distance < 400.0 && car.wh.iter().any(|w| w.fz > 50.0),
    }
}

/// Where the fold-out wing of side `s` (+1 or -1) is hinged.
pub fn winglet_hinge(s: f64) -> DVec3 {
    v3(s * 0.84, 0.34, 0.2)
}

/// The self-driving indicator lights: roof sensor surround and thin strips
/// front and back. Unlit, linear colour [`FSD_COLOR`], no fog.
pub fn fsd_light(pod: [f64; 2], half_length: f64) -> Geo {
    let [z, y] = pod;
    let b = |w: f64, h: f64, l: f64, x: f64, y: f64, z: f64, r: f64| {
        let mut g = box_geo(w, h, l);
        g.rotate_x(r).translate(x, y, z);
        g
    };
    let mut list = vec![
        b(0.15, 0.014, 0.012, 0.0, y + 0.012, z - 0.185, -0.3),
        b(0.12, 0.014, 0.012, 0.0, y + 0.012, z + 0.29, 0.3),
    ];
    for s in [-1.0, 1.0] {
        list.push(b(0.012, 0.014, 0.24, s * 0.128, y + 0.006, z + 0.03, 0.0));
    }
    list.push(b(0.6, 0.012, 0.012, 0.0, 0.52, -half_length + 0.004, 0.0));
    list.push(b(0.8, 0.012, 0.012, 0.0, 0.56, half_length + 0.004, 0.0));
    merge(list)
}

pub const FSD_COLOR: [f32; 3] = [0.25, 3.4, 3.0];

// --- contact shadow --------------------------------------------------------

/// The soft shadow under a car: a 48 x 112 black texture with alpha, and the
/// quad that carries it (0.015 above the ground, double sided, no depth write).
pub fn contact_shadow(car: &Car) -> (Image, Geo) {
    const A: usize = 48;
    const B: usize = 112;
    let f1 = car.kind.key() == "f1";
    let (hw, hl) = (car.d.hw, car.d.hl);
    let (w, l) = (hw + 0.45, hl + 0.55);
    let sd = |x: f64, z: f64, a: f64, b: f64| {
        let (dx, dz) = (x.abs() - a, z.abs() - b);
        dx.max(0.0).hypot(dz.max(0.0)) + dx.max(dz).min(0.0)
    };
    let mut rgba = vec![0u8; A * B * 4];
    for j in 0..B {
        for i in 0..A {
            let x = ((i as f64 + 0.5) / A as f64 * 2.0 - 1.0) * w;
            let z = ((j as f64 + 0.5) / B as f64 * 2.0 - 1.0) * l;
            let body = if f1 { hw * 0.62 } else { hw - 0.12 };
            let mut o = if f1 { 0.8 } else { 0.86 } * smooth(sd(x, z, body, hl - 0.3), 0.42, -0.3);
            for wheel in &car.wh {
                let s = sd(x - wheel.lx, z - wheel.lz, 0.15, 0.13);
                o = f64::max(o, 0.96 * smooth(s, 0.3, -0.06));
            }
            rgba[(j * A + i) * 4 + 3] = (255.0 * o) as u8;
        }
    }
    let mut quad = crate::geom::plane(w * 2.0, l * 2.0);
    quad.rotate_x(std::f64::consts::FRAC_PI_2)
        .scale(1.0, -1.0, 1.0);
    quad.compute_vertex_normals();
    let image = Image {
        width: A as u32,
        height: B as u32,
        rgba,
        srgb: false,
    };
    (image, quad)
}

fn smooth(v: f64, a: f64, b: f64) -> f64 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// --- dash screen -----------------------------------------------------------

/// What the steering wheel screen shows.
#[derive(Clone, Debug, Default)]
pub struct DashInfo {
    pub gear: String,
    /// Rev fraction, 0..1.
    pub rev: f64,
    pub lap: String,
    /// Battery, 0..1.
    pub battery: f64,
    pub speed_kmh: f64,
}

/// The 384 x 224 dash screen (sRGB). The original redraws every third frame.
pub fn dash(info: &DashInfo) -> Image {
    let r = info.rev.clamp(0.0, 1.0);
    let mut g = Canvas::new(384, 224);
    g.fill_style("#05080a");
    g.fill_rect(0.0, 0.0, 384.0, 224.0);
    for i in 0..15 {
        let lit = f64::from(i) / 15.0 < (r - 0.55) / 0.43;
        g.fill_style(match (lit, i) {
            (false, _) => "#1a2226",
            (true, 0..=5) => "#2fe06b",
            (true, 6..=10) => "#ff3b2e",
            _ => "#4aa3ff",
        });
        g.begin_path();
        g.arc(24.0 + f64::from(i) * 24.0, 18.0, 8.0, 0.0, 7.0);
        g.fill();
    }
    g.text_align(TextAlign::Center);
    g.text_baseline(TextBaseline::Middle);
    let mut text = |color: &str, weight: u16, px: f64, s: &str, x: f64, y: f64| {
        g.fill_style(color);
        g.saira(weight, px, false);
        g.fill_text(s, x, y, None);
    };
    text("#ffffff", 700, 138.0, &info.gear, 192.0, 124.0);
    let speed = format!("{}", js_round(info.speed_kmh.abs()));
    text("#ffffff", 700, 54.0, &speed, 68.0, 84.0);
    text("#8fd3ff", 600, 40.0, &info.lap, 312.0, 84.0);
    text("#9aa7ad", 600, 24.0, "km/h", 68.0, 122.0);
    text("#9aa7ad", 600, 24.0, "LAP", 312.0, 122.0);
    g.fill_style("#ffd23c");
    g.fill_rect(16.0, 182.0, 352.0 * info.battery.clamp(0.0, 1.0), 26.0);
    g.stroke_style("#59656b");
    g.line_width(3.0);
    g.stroke_rect(16.0, 182.0, 352.0, 26.0);
    g.into_image()
}

// --- damage ----------------------------------------------------------------

/// A piece that broke off, in the car frame at `at`.
#[derive(Clone, Debug)]
pub struct Debris {
    pub geo: Geo,
    pub at: DVec3,
    /// Wheels and the nose are big: they rest higher and bounce harder.
    pub big: bool,
    /// Set for a wheel; its radius.
    pub wheel: Option<f64>,
}

/// The deformable meshes of one car. Vertices move; the topology stays.
#[derive(Clone, Debug)]
pub struct Body {
    pub body: Geo,
    pub body_lo: Geo,
    pub front: Option<Geo>,
    pub rear: Option<Geo>,
    pub inner: Option<Geo>,
    /// Untouched copies of the above, in the same order.
    base: [Option<Geo>; 5],
    groups: [Option<(Vec<u32>, usize)>; 5],
    dents: usize,
    offset: usize,
    fixed: u32,
    nose_gone: bool,
    gone: Vec<&'static str>,
    wheels_off: [bool; 4],
    /// Bumped whenever a mesh changes, so the renderer knows to re-upload.
    pub revision: u64,
}

/// Index of the far body, which keeps its normals.
const LOW: usize = 1;
const INNER: usize = 4;

impl Body {
    pub fn new(model: &Model, low: &Model, fixed: u32) -> Body {
        let meshes = [
            Some(model.body.clone()),
            Some(low.body.clone()),
            model.front.clone(),
            model.rear.clone(),
            model.inner.clone(),
        ];
        Body {
            body: model.body.clone(),
            body_lo: low.body.clone(),
            front: model.front.clone(),
            rear: model.rear.clone(),
            inner: model.inner.clone(),
            base: meshes,
            groups: Default::default(),
            dents: 0,
            offset: 0,
            fixed,
            nose_gone: false,
            gone: Vec::new(),
            wheels_off: [false; 4],
            revision: 0,
        }
    }

    /// Whether the nose is gone (the front flap is then hidden).
    pub fn nose_gone(&self) -> bool {
        self.nose_gone
    }

    /// Applies what happened to `car` since the last call: repairs, new dents
    /// and lost wheels. `random` returns values in `[0, 1)`.
    pub fn sync(
        &mut self,
        car: &Car,
        model: &Model,
        mut random: impl FnMut() -> f64,
    ) -> Vec<Debris> {
        let mut debris = Vec::new();
        for i in 0..4 {
            if car.lost[i] && !self.wheels_off[i] {
                self.wheels_off[i] = true;
                let w = &car.wh[i];
                debris.push(Debris {
                    geo: if w.front { &model.wf } else { &model.wr }.clone(),
                    at: v3(w.lx, car.d.rw, w.lz),
                    big: true,
                    wheel: Some(car.d.rw),
                });
            }
        }
        if car.fixed != self.fixed {
            self.fixed = car.fixed;
            self.restore();
        }
        while self.dents < car.dents.len() + self.offset {
            let e = self
                .dents
                .checked_sub(self.offset)
                .and_then(|i| car.dents.get(i));
            self.dents += 1;
            if let Some(e) = e {
                self.dent(car, model, e, &mut random, &mut debris);
            }
        }
        // the list is capped: from here on count from its start
        if car.dents.len() >= 24 {
            self.offset = self.dents - car.dents.len();
        }
        debris
    }

    /// Puts every mesh back into shape.
    pub fn restore(&mut self) {
        self.nose_gone = false;
        self.dents = 0;
        self.offset = 0;
        self.gone.clear();
        self.wheels_off = [false; 4];
        let meshes = [
            Some(&mut self.body),
            Some(&mut self.body_lo),
            self.front.as_mut(),
            self.rear.as_mut(),
            self.inner.as_mut(),
        ];
        for (mesh, base) in meshes.into_iter().zip(&self.base) {
            if let (Some(mesh), Some(base)) = (mesh, base) {
                mesh.clone_from(base);
            }
        }
        self.revision += 1;
    }

    fn dent(
        &mut self,
        car: &Car,
        model: &Model,
        e: &Dent,
        random: &mut impl FnMut() -> f64,
        debris: &mut Vec<Debris>,
    ) {
        let shape = Shape::new(car, e, self.dents);
        let meshes = [
            (Some(&mut self.body), [0.0; 3]),
            (Some(&mut self.body_lo), [0.0; 3]),
            (self.front.as_mut(), model.front_at),
            (self.rear.as_mut(), model.rear_at),
            (self.inner.as_mut(), [0.0; 3]),
        ];
        for (slot, (mesh, at)) in meshes.into_iter().enumerate() {
            let (Some(mesh), Some(base)) = (mesh, &self.base[slot]) else {
                continue;
            };
            if slot == INNER && e.s < 9.0 {
                continue;
            }
            deform(mesh, base, at, &shape);
            if slot != LOW {
                let (group, count) = self.groups[slot].get_or_insert_with(|| groups(base));
                renormal(mesh, group, *count);
            }
        }
        self.revision += 1;

        let kind = car.kind.key();
        if kind == "f1" && car.dm.f > 0.5 && !self.nose_gone {
            self.nose_gone = true;
            self.drop_nose(model, debris);
        } else if e.s > 5.0 && e.kind != DentKind::Scrape {
            shards(e, random, debris);
        }
        let end_on = matches!(e.kind, DentKind::Front | DentKind::Rear);
        if kind != "f1"
            && !end_on
            && (e.s > 6.0 || (e.kind == DentKind::Scrape && shape.hash(11.0) > 0.8))
        {
            let mirror = if e.x < 0.0 { "mirL" } else { "mirR" };
            self.part(model, mirror, debris);
        }
        if car.dm.r > 0.6 {
            self.part(model, "wing", debris);
        }
    }

    /// Tears a mirror or spoiler off the body.
    fn part(&mut self, model: &Model, key: &'static str, debris: &mut Vec<Debris>) {
        if self.gone.contains(&key) {
            return;
        }
        let Some(parts) = &model.parts else { return };
        let bounds = match key {
            "mirL" => Some(parts.mir_l),
            "mirR" => Some(parts.mir_r),
            _ => parts.wing,
        };
        let (Some(b), Some(base)) = (bounds, &self.base[0]) else {
            return;
        };
        self.gone.push(key);
        let c = v3(b[0] + b[1], b[2] + b[3], b[4] + b[5]) * 0.5;
        let hidden = v3(c.x.clamp(-0.5, 0.5), 0.45, c.z.clamp(-1.5, 1.5));
        let zones: Vec<f32> = self
            .body
            .attr("aZ")
            .map(|a| a.data.clone())
            .unwrap_or_default();
        let (mut positions, mut ids) = (Vec::new(), Vec::new());
        for (i, zone) in zones.iter().enumerate() {
            let p = base.pos(i);
            let inside =
                p.x > b[0] && p.x < b[1] && p.y > b[2] && p.y < b[3] && p.z > b[4] && p.z < b[5];
            if inside {
                let q = self.body.pos(i) - c;
                positions.extend([q.x as f32, q.y as f32, q.z as f32]);
                ids.push(*zone);
                set_pos(&mut self.body, i, hidden);
            }
        }
        self.revision += 1;
        if positions.len() < 9 {
            return;
        }
        // whole triangles only
        ids.truncate(ids.len() / 3 * 3);
        positions.truncate(ids.len() * 3);
        debris.push(Debris {
            geo: piece(positions, ids, 0.4),
            at: c,
            big: false,
            wheel: None,
        });
    }

    fn drop_nose(&mut self, model: &Model, debris: &mut Vec<Debris>) {
        for (slot, mesh) in [&mut self.body, &mut self.body_lo].into_iter().enumerate() {
            let Some(base) = &self.base[slot] else {
                continue;
            };
            for i in 0..mesh.count() {
                let p = base.pos(i);
                if p.z < -2.52 && p.y < 0.3 && (p.x.abs() > 0.12 || p.y < 0.16) {
                    set_pos(mesh, i, v3(0.0, 0.24, -2.4));
                }
            }
        }
        if let Some(front) = &model.front {
            debris.push(Debris {
                geo: front.clone(),
                at: v3(0.0, 0.15, -2.9),
                big: true,
                wheel: None,
            });
        }
    }
}

fn set_pos(g: &mut Geo, i: usize, p: DVec3) {
    if let Some(a) = g.attr_mut("position") {
        a.data[i * 3..i * 3 + 3].copy_from_slice(&[p.x as f32, p.y as f32, p.z as f32]);
    }
}

fn piece(positions: Vec<f32>, zones: Vec<f32>, damage: f32) -> Geo {
    let mut g = Geo::from_positions(positions);
    g.set("aZ", 1, zones);
    g.fill("aO", 1.0);
    g.fill("aD", damage);
    g.compute_vertex_normals();
    g
}

fn shards(e: &Dent, random: &mut impl FnMut() -> f64, debris: &mut Vec<Debris>) {
    let count = (e.s * 0.5).min(7.0);
    let mut i = 0;
    while f64::from(i) < count {
        let q = (0.05 + random() * 0.16) as f32;
        let a = [-q, 0.0, -q * 0.6];
        let b = [q, 0.02, -q * 0.3];
        let c = [q * 0.3, q * 0.2, q * 0.7];
        let positions = [a, b, c, a, c, b].concat();
        debris.push(Debris {
            geo: piece(positions, vec![(i % 3) as f32; 6], 0.5),
            at: v3(e.x, 0.4, e.z),
            big: false,
            wheel: None,
        });
        i += 1;
    }
}

/// How one accident pushes the vertices around. The angle, strength, place and
/// the random seed give every dent its own shape.
struct Shape<'a> {
    e: &'a Dent,
    k: f64,
    seed: f64,
    z0: f64,
    z1: f64,
    folds: f64,
    phase: f64,
    asym: f64,
    ride: f64,
}

impl<'a> Shape<'a> {
    fn new(car: &Car, e: &'a Dent, number: usize) -> Shape<'a> {
        let mut s = Shape {
            e,
            k: ((e.s - 2.0) / 16.0).clamp(0.04, 1.0),
            seed: e.sd.unwrap_or(number as f64 * 13.7),
            z0: -car.d.hl + if car.kind.key() == "f1" { -0.4 } else { 0.0 },
            z1: car.d.hl,
            folds: 0.0,
            phase: 0.0,
            asym: 0.0,
            ride: car.d.hr,
        };
        s.folds = 2.0 + (s.hash(1.0) * 3.0).floor();
        s.phase = s.hash(2.0) * 6.28;
        s.asym = s.hash(3.0) - 0.5;
        s
    }

    fn hash(&self, x: f64) -> f64 {
        let s = (x * 12.9898 + self.seed).sin() * 43758.5;
        s - s.floor()
    }

    /// A round local dent.
    fn spot(&self, p: DVec3, o: &mut DVec3, depth: f64, radius: f64) -> f64 {
        let (e, sd) = (self.e, self.seed);
        let (dx, dy, dz) = (p.x - e.x, (p.y - e.y) * 0.8, p.z - e.z);
        let f = (-(dx * dx + dy * dy + dz * dz) / (radius * radius) * 1.9).exp();
        if f < 0.02 {
            return 0.0;
        }
        let n = (p.x * 23.0 + sd).sin() * (p.y * 31.0 + sd * 2.0).sin()
            + (p.z * 27.0 + sd).sin() * (p.x * 17.0 - p.y * 13.0).sin();
        let m = f * depth * (1.0 + 0.45 * n);
        o.x += e.dx * m;
        o.y += -0.12 * m + n * f * 0.03 * self.k;
        o.z += e.dz * m;
        f
    }

    /// Front (`end` -1) or rear (`end` 1) compression: folds, a lifted bonnet
    /// and bulging sides.
    fn crush(&self, p: DVec3, o: &mut DVec3, end: f64, width: f64, cx: f64) -> f64 {
        let k = self.k;
        let len = 0.75 + 0.7 * k;
        let u = if end < 0.0 {
            (self.z0 + len - p.z) / len
        } else {
            (p.z - (self.z1 - len)) / len
        }
        .clamp(0.0, 1.0);
        if u <= 0.0 {
            return 0.0;
        }
        let wx = if width > 2.0 {
            1.0 + self.asym * p.x * 0.8
        } else {
            (-(p.x - cx).powi(2) / (width * width)).exp()
        };
        let depth = (0.1 + 0.62 * k) * wx;
        let q = u.powf(1.25);
        o.z += -end * depth * q;
        let fold = (u * std::f64::consts::PI * self.folds + self.phase).sin() * u;
        let up = smooth(p.y, self.ride + 0.3, 0.62);
        o.y += up
            * wx
            * k
            * (0.3 * (u * std::f64::consts::PI * 0.92).sin().powi(2) * (1.0 + self.asym)
                + 0.045 * fold)
            - (1.0 - up) * 0.05 * k * u * wx;
        o.x += sign(p.x)
            * smooth(p.x.abs(), 0.35, 0.85)
            * wx
            * k
            * (0.085 * fold + 0.06 * (u * 3.14_f64).sin())
            + if width < 2.0 {
                self.e.dx * depth * q * 0.55
            } else {
                0.0
            };
        u * wx * (0.35 + k)
    }

    /// Adds the displacement of the vertex at `p` and returns how damaged it is.
    #[allow(clippy::approx_constant)]
    fn apply(&self, p: DVec3, o: &mut DVec3) -> f64 {
        let (e, k, sd) = (self.e, self.k, self.seed);
        // which side the hit came from
        let s = if e.dx == 0.0 { 1.0 } else { -sign(e.dx) };
        match e.kind {
            DentKind::Front => self.crush(p, o, -1.0, 9.0, 0.0),
            DentKind::Rear => self.crush(p, o, 1.0, 9.0, 0.0),
            DentKind::CornerF | DentKind::CornerR => {
                let end = if e.kind == DentKind::CornerF {
                    -1.0
                } else {
                    1.0
                };
                let a = self.crush(p, o, end, 0.55 + 0.35 * self.hash(4.0), e.x);
                let b = self.spot(p, o, 0.1 + 0.2 * k, 0.5);
                a.max(b)
            }
            DentKind::Side => {
                let near = smooth(p.x * s, -0.15, 0.75);
                if near <= 0.0 {
                    return 0.0;
                }
                let len = 0.42 + 0.75 * k + 0.3 * self.hash(5.0);
                let dz = (p.z - e.z) / len;
                let f = (-dz * dz * 1.4).exp() * near;
                let py = 0.55 + 0.45 * (-(p.y - 0.5 - 0.25 * self.hash(6.0)).powi(2) / 0.12).exp();
                let edge = (-(dz.abs() - 1.05).powi(2) * 9.0).exp() * near;
                let depth = 0.06 + 0.42 * k;
                o.x += e.dx
                    * depth
                    * f
                    * py
                    * (1.0 + 0.18 * (p.z * 19.0 + sd).sin() * (p.y * 14.0 + self.phase).sin())
                    - e.dx * 0.05 * k * edge;
                o.y += if p.y > 0.8 {
                    0.07 * k * f * (1.0 - near * 0.4)
                } else {
                    -0.03 * k * f
                };
                o.z += sign(dz) * 0.05 * k * edge + e.dz * depth * 0.4 * f;
                f * (0.3 + k)
            }
            DentKind::Scrape => {
                let near = smooth(p.x * s, 0.5, 0.92);
                if near <= 0.0 {
                    return 0.0;
                }
                let len = 0.8 + 1.5 * self.hash(7.0);
                let f = smooth(len - (p.z - e.z).abs(), 0.0, 0.5) * near;
                let yb = 0.22 + 0.5 * self.hash(8.0);
                let streak = (-(p.y - yb).powi(2) / (0.02 + 0.05 * self.hash(9.0))).exp();
                let line = 0.5 + 0.5 * (p.y * (55.0 + 40.0 * self.hash(10.0)) + sd).sin();
                o.x += e.dx * f * (0.012 + 0.05 * k) * (streak * 0.9 + 0.25 * line);
                f * (streak * 0.8 + 0.15) * (0.35 + 0.65 * line)
            }
        }
    }
}

fn sign(x: f64) -> f64 {
    crate::geom::sign(x)
}

fn deform(mesh: &mut Geo, base: &Geo, at: [f64; 3], shape: &Shape<'_>) {
    let origin = v3(at[0], at[1], at[2]);
    let base = base.positions();
    let mut damage = mesh.attr("aD").map(|a| a.data.clone()).unwrap_or_default();
    let Some(positions) = mesh.attr_mut("position") else {
        return;
    };
    let a = &mut positions.data;
    for (j, d) in damage.iter_mut().enumerate() {
        let i = j * 3;
        let p = v3(
            f64::from(base[i]),
            f64::from(base[i + 1]),
            f64::from(base[i + 2]),
        ) + origin;
        let mut o = DVec3::ZERO;
        let f = shape.apply(p, &mut o);
        if f <= 0.0 {
            continue;
        }
        for (q, step) in [o.x, o.y, o.z].into_iter().enumerate() {
            let moved = (f64::from(a[i + q]) + step) as f32;
            let rest = f64::from(base[i + q]);
            let limit = if q == 1 { 0.5 } else { 0.85 };
            a[i + q] = f64::from(moved).clamp(rest - limit, rest + limit) as f32;
        }
        if f64::from(a[i + 1]) + origin.y < 0.035 {
            a[i + 1] = (0.035 - origin.y) as f32;
        }
        *d = (f64::from(*d) + f * 0.8).min(1.0) as f32;
    }
    mesh.set("aD", 1, damage);
}

/// Vertices that share a smooth surface (same place, similar normal).
fn groups(g: &Geo) -> (Vec<u32>, usize) {
    let mut seen = std::collections::HashMap::new();
    let group = (0..g.count())
        .map(|i| {
            let (p, n) = (g.pos(i), g.normal(i));
            let key = [
                js_round(p.x * 5000.0),
                js_round(p.y * 5000.0),
                js_round(p.z * 5000.0),
                js_round(n.x * 12.0),
                js_round(n.y * 12.0),
                js_round(n.z * 12.0),
            ]
            .map(|v| v as i32);
            let next = seen.len() as u32;
            *seen.entry(key).or_insert(next)
        })
        .collect();
    (group, seen.len())
}

/// Recomputes normals so that dented smooth surfaces stay smooth.
fn renormal(g: &mut Geo, group: &[u32], count: usize) {
    let mut sum = vec![[0.0f32; 3]; count];
    for tri in g.triangles() {
        let [a, b, c] = tri.map(|i| g.pos(i as usize));
        let n = (b - a).cross(c - a);
        for i in tri {
            let s = &mut sum[group[i as usize] as usize];
            for (s, n) in s.iter_mut().zip([n.x, n.y, n.z]) {
                *s = (f64::from(*s) + n) as f32;
            }
        }
    }
    let Some(normals) = g.attr_mut("normal") else {
        return;
    };
    for (n, &k) in normals.data.chunks_exact_mut(3).zip(group) {
        let s = sum[k as usize].map(f64::from);
        let len = v3(s[0], s[1], s[2]).length();
        if len > 1e-12 {
            for (n, s) in n.iter_mut().zip(s) {
                *n = (s / len) as f32;
            }
        }
    }
}

/// A flying or resting piece of a car.
#[derive(Clone, Copy, Debug)]
pub struct Flight {
    pub at: DVec3,
    pub velocity: DVec3,
    /// Euler angles (`XYZ`) and their rates.
    pub angle: DVec3,
    pub spin: DVec3,
    pub radius: f64,
    pub wheel: bool,
    pub rest: bool,
}

impl Flight {
    /// Throws a piece off a car. `root` is [`root_matrix`].
    pub fn new(
        piece: &Debris,
        root: DMat4,
        car_velocity: [f64; 3],
        mut random: impl FnMut() -> f64,
    ) -> Flight {
        let mut velocity = v3(
            car_velocity[0] * 0.6 + (random() - 0.5) * 7.0,
            2.0 + random() * 4.0,
            car_velocity[2] * 0.6 + (random() - 0.5) * 7.0,
        );
        let spin = v3(
            random() * 9.0 - 4.0,
            random() * 9.0 - 4.0,
            random() * 9.0 - 4.0,
        );
        if piece.wheel.is_some() {
            velocity.x *= 1.5;
            velocity.z *= 1.5;
        }
        Flight {
            at: root.transform_point3(piece.at),
            velocity,
            angle: DVec3::ZERO,
            spin,
            radius: piece.wheel.unwrap_or(if piece.big { 0.1 } else { 0.02 }),
            wheel: piece.wheel.is_some(),
            rest: false,
        }
    }

    /// `ground` returns the terrain height under a position.
    pub fn step(&mut self, dt: f64, ground: impl FnOnce(DVec3) -> f64) {
        if self.rest {
            return;
        }
        self.velocity.y -= 9.81 * dt;
        self.at += self.velocity * dt;
        let h = ground(self.at) + self.radius;
        self.angle += self.spin * dt;
        if self.at.y < h {
            self.at.y = h;
            self.velocity.y *= if self.wheel { -0.55 } else { -0.3 };
            let f = (-dt * if self.wheel { 0.8 } else { 5.0 }).exp();
            self.velocity.x *= f;
            self.velocity.z *= f;
            self.spin *= f;
            if self.velocity.length() < 0.4 {
                self.rest = true;
                self.angle.x = js_round(self.angle.x / 3.1416) * 3.1416;
                self.angle.z = 0.0;
            }
        }
    }
}

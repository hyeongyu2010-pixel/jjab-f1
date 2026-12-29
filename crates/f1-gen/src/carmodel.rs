//! F1 car, safety 4x4, tow truck, wheels, pilot, helmet and steering wheel
//! (`carmodel.js`). Ground is y = 0, forward is -Z, right is +X and z = 0 is
//! the centre of mass.

use std::f64::consts::PI;

use crate::geom::{
    box_geo, circle, creased, cylinder, extrude, flip, grid, lathe, loft, merge, read3, v3,
    wing as airfoil, Bevel, DVec3, Geo, Loft,
};
use crate::paint::{Canvas, Color, Image, TextAlign, TextBaseline};

/// Paint zone ids stored in the `aZ` attribute.
pub mod zone_id {
    pub const CARBON: u8 = 0;
    pub const P1: u8 = 1;
    pub const P2: u8 = 2;
    pub const P3: u8 = 3;
    pub const RUB: u8 = 4;
    pub const METAL: u8 = 5;
    pub const LIGHT: u8 = 6;
    pub const BLACK: u8 = 7;
    pub const GLASS: u8 = 8;
    pub const STRIPE: u8 = 9;
    pub const HEL: u8 = 10;
    pub const SUIT: u8 = 11;
    pub const SKIN: u8 = 12;
    pub const DISC: u8 = 13;
    pub const CHROME: u8 = 14;
    pub const SCREEN: u8 = 15;
    pub const WHITE: u8 = 16;
    pub const HEAD: u8 = 17;
}
use zone_id::*;

/// Bounding boxes `[x0, x1, y0, y1, z0, z1]` of the body panels that can tear off.
#[derive(Clone, Copy, Debug)]
pub struct Parts {
    pub mir_l: [f64; 6],
    pub mir_r: [f64; 6],
    pub wing: Option<[f64; 6]>,
}

/// The meshes and pivots of one vehicle, in the car frame.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub body: Geo,
    /// Active aero flaps, relative to `front_at` / `rear_at`.
    pub front: Option<Geo>,
    pub rear: Option<Geo>,
    pub front_at: [f64; 3],
    pub rear_at: [f64; 3],
    /// Wheels around their axle (X), outer face toward +X.
    pub wf: Geo,
    pub wr: Geo,
    /// Steering wheel, placed at `wheel_at`.
    pub helm: Geo,
    pub eye: [f64; 3],
    pub wheel_at: [f64; 3],
    pub pilot: Option<Geo>,
    /// Truck bed of the recovery truck, relative to `bed_at`.
    pub bed: Option<Geo>,
    pub bed_at: [f64; 3],
    /// Cabin interior, shown in the cockpit view.
    pub inner: Option<Geo>,
    /// One fold-out wing panel (the sky car).
    pub winglet: Option<Geo>,
    /// `[front axle z, rear axle z, radius]` of the wheel arch discard.
    pub arch: Option<[f64; 3]>,
    /// Le Mans style prototype body.
    pub lm: bool,
    pub parts: Option<Parts>,
    /// `[front z, rear z, half width]` of the cabin.
    pub cab: Option<[f64; 3]>,
    /// Helmet centre used by the helmet zone.
    pub hp: Option<[f64; 3]>,
}

/// Geometry list with the helpers the original calls `A` and `both`.
#[derive(Default)]
pub(crate) struct Kit(pub Vec<Geo>);

impl Kit {
    pub fn add(&mut self, g: Geo) {
        self.0.push(g);
    }
    pub fn both(&mut self, g: Geo) {
        let m = mirror(&g);
        self.0.push(g);
        self.0.push(m);
    }
    pub fn merged(self) -> Geo {
        merge(self.0)
    }
}

/// `n(v)`: a segment count scaled by the quality factor.
pub(crate) fn seg(v: f64, q: f64) -> usize {
    crate::geom::js_round(v * q).max(6.0) as usize
}

/// Non-indexed geometry with only position, normal and a zone id.
pub fn zone(g: Geo, z: u8) -> Geo {
    let mut g = g.to_non_indexed();
    g.retain(&["position", "normal"]);
    g.fill("aZ", f32::from(z));
    g
}

/// Mirror across x = 0 and restore the winding.
pub fn mirror(g: &Geo) -> Geo {
    let mut h = g.clone();
    for a in &mut h.attrs {
        if a.name == "position" || a.name == "normal" {
            for p in a.data.chunks_exact_mut(3) {
                p[0] = -p[0];
            }
        }
        let s = a.size;
        for t in a.data.chunks_exact_mut(3 * s) {
            for c in 0..s {
                t.swap(s + c, 2 * s + c);
            }
        }
    }
    h
}

/// A loft painted with one zone.
pub(crate) fn zloft(s: &[[f64; 8]], m: usize, n: usize, z: u8) -> Geo {
    zone(loft(s, m, n, &Loft::default()), z)
}

pub(crate) fn zloft_with(s: &[[f64; 8]], m: usize, n: usize, z: u8, o: &Loft<'_>) -> Geo {
    zone(loft(s, m, n, o), z)
}

/// A round tube painted with one zone.
pub fn tube(points: &[[f64; 3]], r: f64, seg: usize, rad: usize, z: u8, squash: f64) -> Geo {
    zone(crate::geom::tube(points, |_| r, seg, rad, squash), z)
}

/// The plane a [`plate`] outline is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Outline is (z, y); thickness along -X.
    X,
    /// Outline is (x, z); thickness along -Y.
    Y,
    /// Outline is (x, y); thickness along +Z.
    Z,
}

/// A bevelled flat plate.
pub fn plate(pts: &[[f64; 2]], th: f64, z: u8, axis: Axis) -> Geo {
    let bevel = Bevel {
        thickness: (th * 0.3).min(0.006),
        size: 0.005,
    };
    let mut g = extrude(pts, th, Some(bevel));
    match axis {
        Axis::Y => {
            g.rotate_x(PI / 2.0);
        }
        Axis::X => {
            g.rotate_y(-PI / 2.0);
        }
        Axis::Z => {}
    }
    zone(creased(&g, 0.5), z)
}

/// A box of size `whd` centred on `at`.
pub fn bx(whd: [f64; 3], at: [f64; 3], z: u8) -> Geo {
    let mut g = box_geo(whd[0], whd[1], whd[2]);
    g.translate(at[0], at[1], at[2]);
    zone(g, z)
}

/// A box rotated about X, Y then Z before it is moved to `at`.
pub fn bx_rot(whd: [f64; 3], at: [f64; 3], z: u8, r: [f64; 3]) -> Geo {
    let mut g = box_geo(whd[0], whd[1], whd[2]);
    g.rotate_x(r[0]).rotate_y(r[1]).rotate_z(r[2]);
    g.translate(at[0], at[1], at[2]);
    zone(g, z)
}

/// A wing painted with one zone. See [`crate::geom::wing`].
pub fn wing(st: &[[f64; 5]], th: f64, m: usize, z: u8, camber: f64) -> Geo {
    zone(airfoil(st, th, m, camber), z)
}

/// Spoke pattern of a road car rim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RimStyle {
    Spoke,
    Twin,
    Swirl,
    Disc,
}

#[derive(Clone, Copy, Debug)]
pub struct Rim {
    pub rim: f64,
    pub n: usize,
    pub style: RimStyle,
    /// Spoke radius, 0.0125 when absent.
    pub w: Option<f64>,
    /// Spoke zone, metal when absent.
    pub zone: Option<u8>,
}

/// Lathed ring around the axle with outward winding.
fn ring(points: &[[f64; 2]], z: u8, n: usize, dir: i8, hw: f64) -> Geo {
    let pts: Vec<[f64; 2]> = points.iter().map(|p| [p[0].max(0.001), p[1]]).collect();
    let mut l = lathe(&pts, n);
    l.rotate_z(-PI / 2.0);
    let mut l = l.to_non_indexed();
    let o = &mut l.attr_mut("position").expect("position").data;
    let mut d = 0.0;
    for t in o.chunks_exact(9) {
        let a = read3(t, 0);
        let u = read3(t, 1) - a;
        let v = read3(t, 2) - a;
        let nx = if a.x.abs() > hw * 0.5 || dir == 2 {
            if dir == 2 {
                0.001
            } else {
                0.2 * crate::geom::sign(a.x)
            }
        } else {
            0.0
        };
        d += (u.y * v.z - u.z * v.y) * nx
            + (u.z * v.x - u.x * v.z) * a.y
            + (u.x * v.y - u.y * v.x) * a.z;
    }
    let s = if dir == 2 { 1.0 } else { f64::from(dir) };
    if d * s < 0.0 {
        flip(o);
    }
    zone(creased(&l, 0.6), z)
}

fn reversed<const N: usize>(mut p: [[f64; 2]; N]) -> [[f64; 2]; N] {
    p.reverse();
    p
}

/// A wheel of radius `rad` and width `wd`; `st` selects a road car rim.
pub fn wheel(rad: f64, wd: f64, q: f64, st: Option<&Rim>) -> Geo {
    let n = crate::geom::js_round(56.0 * q) as usize + 12;
    let hw = wd / 2.0;
    let rm = st.map_or(0.233, |s| s.rim);
    let mut g = Kit::default();
    g.add(ring(
        &reversed([
            [rm, -hw + 0.018],
            [rm + 0.02, -hw + 0.004],
            [rad - 0.075, -hw],
            [rad - 0.03, -hw + 0.012],
            [rad - 0.008, -hw + 0.034],
            [rad, -hw + 0.07],
            [rad, 0.0],
            [rad, hw - 0.07],
            [rad - 0.008, hw - 0.034],
            [rad - 0.03, hw - 0.012],
            [rad - 0.075, hw],
            [rm + 0.02, hw - 0.004],
            [rm, hw - 0.018],
        ]),
        RUB,
        n,
        1,
        hw,
    ));
    if st.is_none() {
        let p = reversed([[rm + 0.052, hw + 0.0015], [rm + 0.078, hw + 0.0015]]);
        g.add(ring(&p, STRIPE, n, 2, hw));
    }
    g.add(ring(
        &reversed([
            [rm, hw - 0.02],
            [rm - 0.008, hw - 0.012],
            [rm - 0.02, hw - 0.03],
            [rm - 0.024, -hw + 0.03],
            [rm - 0.008, -hw + 0.012],
            [rm, -hw + 0.02],
        ]),
        METAL,
        n,
        -1,
        hw,
    ));
    if let Some(st) = st {
        let r1 = rm - 0.012;
        let f = hw - 0.012;
        if st.style == RimStyle::Disc {
            g.add(ring(
                &[[0.05, f - 0.02], [r1 * 0.62, f - 0.004], [r1, f - 0.02]],
                P2,
                n,
                2,
                hw,
            ));
            for k in 0..st.n {
                let mut b = bx_rot(
                    [0.012, r1 * 0.62, 0.02],
                    [f - 0.006, r1 * 0.6, 0.0],
                    BLACK,
                    [0.0; 3],
                );
                b.rotate_x(k as f64 / st.n as f64 * 6.283);
                g.add(b);
            }
        } else {
            for k in 0..st.n {
                let a = k as f64 / st.n as f64 * 6.283;
                let tw: &[f64] = match st.style {
                    RimStyle::Twin => &[-0.075, 0.075],
                    RimStyle::Swirl => &[0.12],
                    _ => &[0.0],
                };
                for &w in tw {
                    let r0 = st.w.unwrap_or(0.0125);
                    let s = crate::geom::tube(
                        &[
                            [f - 0.05, 0.04, w * 0.15],
                            [f - 0.012, r1 * 0.4, w * 0.22],
                            [f - 0.014, r1 * 0.75, w * 0.62],
                            [f - 0.02, r1, w],
                        ],
                        |t| r0 * (1.0 + 0.25 * t),
                        crate::geom::js_round(4.0 + 4.0 * q) as usize,
                        if q > 0.6 { 8 } else { 4 },
                        1.7,
                    );
                    let mut s = zone(s, st.zone.unwrap_or(METAL));
                    s.rotate_x(a);
                    g.add(s);
                }
            }
        }
        let p = reversed([[0.0, f - 0.014], [0.034, f - 0.016], [0.046, f - 0.034]]);
        g.add(ring(&p, BLACK, 20, 2, hw));
        for k in 0..5 {
            let mut c = cylinder(0.008, 0.008, 0.02, 6);
            c.rotate_z(1.5708).translate(f - 0.03, 0.056, 0.0);
            c.rotate_x(f64::from(k) * 1.2566);
            g.add(zone(c, METAL));
        }
        g.add(ring(
            &[
                [rm * 0.84, -0.01],
                [rm * 0.84, 0.012],
                [rm * 0.42, 0.012],
                [rm * 0.42, -0.01],
            ],
            DISC,
            40,
            1,
            hw,
        ));
        return g.merged();
    }
    g.add(ring(
        &[
            [0.17, -hw * 0.1],
            [0.17, -hw * 0.1 + 0.03],
            [0.08, -hw * 0.1 + 0.03],
            [0.08, -hw * 0.1],
        ],
        DISC,
        28,
        1,
        hw,
    ));
    g.add(ring(
        &reversed([
            [0.0, hw - 0.012],
            [0.03, hw - 0.012],
            [0.036, hw - 0.03],
            [0.05, hw - 0.06],
            [0.06, -0.02],
        ]),
        STRIPE,
        18,
        1,
        hw,
    ));
    let sp = if q > 0.6 { 11 } else { 7 };
    for k in 0..sp {
        let a = f64::from(k) / f64::from(sp) * 6.283;
        let s = crate::geom::tube(
            &[
                [hw - 0.055, 0.045, 0.0],
                [hw - 0.032, 0.12, 0.004],
                [hw - 0.03, 0.215, 0.0],
            ],
            |t| 0.011 + 0.009 * t,
            if q > 0.6 { 5 } else { 2 },
            if q > 0.6 { 6 } else { 4 },
            1.9,
        );
        let mut s = zone(s, METAL);
        s.rotate_x(a);
        g.add(s);
    }
    g.add(ring(&[[0.225, -0.01], [0.0, -0.012]], BLACK, 24, 2, hw));
    g.merged()
}

const F0: f64 = -1.85;

/// The F1 car without its pilot.
pub fn build_f1(q: f64) -> Model {
    let n = |v: f64| seg(v, q);
    let sh = |s: &[[f64; 8]]| -> Vec<[f64; 8]> {
        s.iter()
            .map(|r| {
                let mut r = *r;
                r[0] += F0;
                r
            })
            .collect()
    };
    let mut g = Kit::default();
    let open_cap = Loft {
        cap_a: false,
        ..Loft::default()
    };

    // nose and monocoque with the cockpit opening
    let open = |l: f64| {
        let l = l - F0;
        if !(1.2..=2.0).contains(&l) {
            return 0.0;
        }
        0.232
            * (((l - 1.2) / 0.34).min(1.0) * 1.57).sin().powf(0.55)
            * if l > 1.8 {
                1.0 - 0.32 * (l - 1.8) / 0.2
            } else {
                1.0
            }
    };
    let cockpit = |p: &mut DVec3, l: f64| {
        let w = open(l);
        if w > 0.02 && p.y > 0.4 && p.x.abs() < w {
            p.y = p.y.min(0.3);
        }
    };
    g.add(zloft_with(
        &sh(&[
            [-1.2, 0.0, 0.052, 0.215, 0.252, 2.2, 2.2, 0.5],
            [-1.12, 0.0, 0.082, 0.195, 0.285, 2.3, 2.4, 0.5],
            [-0.9, 0.0, 0.108, 0.186, 0.345, 2.6, 3.0, 0.5],
            [-0.5, 0.0, 0.135, 0.2, 0.432, 2.8, 3.2, 0.52],
            [-0.1, 0.0, 0.165, 0.215, 0.515, 3.0, 3.4, 0.55],
            [0.3, 0.0, 0.196, 0.215, 0.57, 3.2, 3.6, 0.58],
            [0.7, 0.0, 0.232, 0.18, 0.606, 3.3, 3.8, 0.6],
            [1.05, 0.0, 0.278, 0.12, 0.628, 3.4, 4.0, 0.62],
            [1.35, 0.0, 0.318, 0.085, 0.638, 3.4, 4.0, 0.64],
            [1.7, 0.0, 0.332, 0.07, 0.642, 3.4, 4.0, 0.64],
            [2.05, 0.0, 0.325, 0.07, 0.655, 3.2, 4.0, 0.6],
            [2.3, 0.0, 0.3, 0.07, 0.64, 2.8, 4.0, 0.55],
        ]),
        n(74.0),
        n(56.0),
        P1,
        &Loft {
            modify: Some(&cockpit),
            ..Loft::default()
        },
    ));
    g.add(tube(
        &[
            [-0.2, 0.646, F0 + 1.36],
            [0.0, 0.648, F0 + 1.2],
            [0.2, 0.646, F0 + 1.36],
            [0.238, 0.652, F0 + 1.6],
            [0.2, 0.672, F0 + 1.94],
        ],
        0.014,
        n(48.0),
        n(9.0),
        BLACK,
        1.0,
    ));
    g.add(mirror(&tube(
        &[
            [0.2, 0.646, F0 + 1.36],
            [0.238, 0.652, F0 + 1.6],
            [0.2, 0.672, F0 + 1.94],
        ],
        0.014,
        n(30.0),
        n(9.0),
        BLACK,
        1.0,
    )));
    // headrest, roll hoop, engine cover
    g.add(zloft(
        &sh(&[
            [1.86, 0.0, 0.2, 0.5, 0.7, 3.0, 3.0, 0.5],
            [2.0, 0.0, 0.21, 0.48, 0.735, 3.0, 3.0, 0.5],
            [2.16, 0.0, 0.2, 0.48, 0.75, 3.0, 3.0, 0.5],
        ]),
        5,
        n(26.0),
        BLACK,
    ));
    g.add(zloft_with(
        &sh(&[
            [1.93, 0.0, 0.098, 0.735, 0.925, 2.6, 2.6, 0.55],
            [2.0, 0.0, 0.128, 0.62, 0.955, 2.5, 2.8, 0.6],
            [2.2, 0.0, 0.158, 0.46, 0.95, 2.3, 3.0, 0.55],
            [2.6, 0.0, 0.172, 0.34, 0.87, 2.2, 3.0, 0.48],
            [3.1, 0.0, 0.15, 0.28, 0.705, 2.1, 3.0, 0.45],
            [3.6, 0.0, 0.108, 0.25, 0.54, 2.0, 2.6, 0.45],
            [4.02, 0.0, 0.062, 0.27, 0.415, 2.0, 2.2, 0.5],
        ]),
        n(40.0),
        n(38.0),
        P1,
        &open_cap,
    ));
    g.add(zloft_with(
        &sh(&[
            [1.935, 0.0, 0.086, 0.75, 0.912, 2.6, 2.6, 0.55],
            [2.1, 0.0, 0.05, 0.77, 0.88, 2.6, 2.6, 0.55],
        ]),
        3,
        n(24.0),
        BLACK,
        &open_cap,
    ));
    let mut fin = plate(
        &[
            [F0 + 2.55, 0.8],
            [F0 + 2.7, 0.86],
            [F0 + 3.4, 0.8],
            [F0 + 3.98, 0.7],
            [F0 + 4.0, 0.42],
            [F0 + 3.5, 0.5],
            [F0 + 3.0, 0.68],
        ],
        0.008,
        P2,
        Axis::X,
    );
    fin.translate(0.004, 0.0, 0.0);
    g.add(fin);
    // coke bottle and side pods
    g.add(zloft(
        &sh(&[
            [1.9, 0.0, 0.4, 0.06, 0.44, 3.0, 5.0, 0.3],
            [2.4, 0.0, 0.42, 0.06, 0.42, 2.8, 5.0, 0.3],
            [2.9, 0.0, 0.33, 0.06, 0.38, 2.6, 5.0, 0.3],
            [3.35, 0.0, 0.2, 0.08, 0.36, 2.6, 4.0, 0.4],
            [3.85, 0.0, 0.12, 0.16, 0.36, 2.6, 3.0, 0.5],
            [4.2, 0.0, 0.07, 0.24, 0.34, 2.4, 2.4, 0.5],
        ]),
        n(26.0),
        n(34.0),
        P1,
    ));
    g.both(zloft_with(
        &sh(&[
            [1.24, 0.5, 0.205, 0.375, 0.6, 4.5, 5.0, 0.55],
            [1.3, 0.515, 0.235, 0.345, 0.614, 4.4, 4.6, 0.6],
            [1.45, 0.53, 0.262, 0.27, 0.62, 4.0, 3.4, 0.68],
            [1.8, 0.54, 0.274, 0.16, 0.605, 3.6, 2.8, 0.74],
            [2.2, 0.51, 0.262, 0.1, 0.54, 3.2, 2.6, 0.74],
            [2.65, 0.43, 0.222, 0.075, 0.43, 2.8, 2.6, 0.7],
            [3.05, 0.33, 0.165, 0.07, 0.32, 2.5, 2.6, 0.6],
            [3.4, 0.24, 0.1, 0.075, 0.235, 2.4, 2.6, 0.5],
        ]),
        n(46.0),
        n(40.0),
        P2,
        &open_cap,
    ));
    g.both(zloft_with(
        &sh(&[
            [1.25, 0.5, 0.19, 0.392, 0.585, 4.5, 5.0, 0.55],
            [1.5, 0.48, 0.12, 0.42, 0.56, 4.0, 4.0, 0.55],
        ]),
        3,
        n(28.0),
        BLACK,
        &open_cap,
    ));
    g.both(bx([0.36, 0.012, 0.06], [0.5, 0.49, F0 + 1.28], CARBON));
    // floor, diffuser, plank
    {
        let o: Vec<[f64; 2]> = [
            [0.0, 0.92],
            [0.34, 0.92],
            [0.44, 1.0],
            [0.62, 1.1],
            [0.74, 1.32],
            [0.785, 1.6],
            [0.79, 2.7],
            [0.72, 2.86],
            [0.62, 2.98],
            [0.5, 3.06],
            [0.46, 3.3],
            [0.0, 3.3],
        ]
        .iter()
        .map(|&[x, l]| [x, -(l + F0)])
        .collect();
        let mut pts = o.clone();
        pts.extend(o[..o.len() - 1].iter().rev().map(|&[x, z]| [-x, z]));
        pts.dedup();
        let mut pl = plate(&pts, 0.02, CARBON, Axis::Y);
        pl.rotate_x(PI).translate(0.0, 0.036, 0.0);
        if pl.bounds().0[2] > -0.5 {
            pl.scale(1.0, 1.0, -1.0);
        }
        g.add(pl);
    }
    g.add(bx([0.3, 0.012, 2.5], [0.0, 0.03, F0 + 2.15], BLACK));
    g.both(wing(
        &[
            [0.76, F0 + 1.75, 0.075, 0.16, 8.0],
            [0.8, F0 + 1.75, 0.09, 0.15, 8.0],
        ],
        0.1,
        2,
        CARBON,
        0.09,
    ));
    g.both(bx([0.012, 0.075, 1.05], [0.785, 0.07, F0 + 2.2], CARBON));
    g.both(bx([0.05, 0.008, 0.95], [0.765, 0.108, F0 + 2.2], P3));
    {
        let d: Vec<Vec<DVec3>> = (0..=6)
            .map(|i| {
                let t = f64::from(i) / 6.0;
                [-0.49, -0.2, 0.2, 0.49]
                    .iter()
                    .map(|&x| v3(x, 0.045 + 0.24 * t * t, F0 + 3.28 + t * 0.68))
                    .collect()
            })
            .collect();
        let d2: Vec<Vec<DVec3>> = d
            .iter()
            .map(|r| r.iter().rev().map(|&p| p + v3(0.0, 0.014, 0.0)).collect())
            .collect();
        g.add(zone(creased(&grid(&d, false, false, false), 0.5), CARBON));
        g.add(zone(creased(&grid(&d2, false, false, false), 0.5), CARBON));
        for x in [-0.49, -0.27, -0.1, 0.1, 0.27, 0.49] {
            let mut s = plate(
                &[
                    [F0 + 3.28, 0.035],
                    [F0 + 3.6, 0.035],
                    [F0 + 3.96, 0.1],
                    [F0 + 3.96, 0.295],
                    [F0 + 3.62, 0.12],
                ],
                0.008,
                CARBON,
                Axis::X,
            );
            s.translate(x, 0.0, 0.0);
            g.add(s);
        }
    }
    for (x, l) in [(0.4, 1.0), (0.52, 1.06), (0.63, 1.16)] {
        let mut s = plate(
            &[
                [F0 + l - 0.16, 0.05],
                [F0 + l + 0.22, 0.05],
                [F0 + l + 0.26, 0.2],
                [F0 + l + 0.12, 0.4 - (x - 0.4) * 0.5],
                [F0 + l - 0.05, 0.38 - (x - 0.4) * 0.5],
            ],
            0.008,
            CARBON,
            Axis::X,
        );
        s.translate(x, 0.0, 0.0);
        g.both(s);
    }
    // front wing mounts and end plates
    let fw = |dy: f64, l: f64, c: f64, an: f64, x0: f64| {
        [
            [x0, l, 0.105 + dy, c, an * 0.55],
            [0.3, l - 0.01, 0.1 + dy, c, an * 0.8],
            [0.55, l + 0.02, 0.115 + dy, c, an],
            [0.86, l + 0.07, 0.125 + dy, c * 0.92, an],
        ]
    };
    g.both(wing(
        &fw(-0.018, F0 - 1.28, 0.235, 4.0, 0.0),
        0.12,
        n(18.0),
        P1,
        0.05,
    ));
    let mut ep = plate(
        &[
            [F0 - 1.26, 0.045],
            [F0 - 0.72, 0.05],
            [F0 - 0.7, 0.22],
            [F0 - 0.86, 0.285],
            [F0 - 1.08, 0.235],
            [F0 - 1.24, 0.13],
        ],
        0.012,
        P2,
        Axis::X,
    );
    ep.translate(0.875, 0.0, 0.0);
    g.both(ep);
    g.both(wing(
        &[
            [0.78, F0 - 0.98, 0.06, 0.26, 2.0],
            [0.95, F0 - 0.96, 0.05, 0.25, 2.0],
        ],
        0.06,
        3,
        CARBON,
        0.09,
    ));
    g.both(bx([0.02, 0.11, 0.2], [0.075, 0.175, F0 - 1.06], P1));
    // rear wing mounts
    let mut rep = plate(
        &[
            [F0 + 3.98, 0.36],
            [F0 + 4.12, 0.3],
            [F0 + 4.3, 0.36],
            [F0 + 4.46, 0.6],
            [F0 + 4.48, 0.9],
            [F0 + 4.36, 0.945],
            [F0 + 4.0, 0.92],
            [F0 + 3.93, 0.8],
            [F0 + 3.98, 0.6],
        ],
        0.014,
        P1,
        Axis::X,
    );
    rep.translate(0.535, 0.0, 0.0);
    g.both(rep);
    g.add(wing(
        &[
            [-0.53, F0 + 4.02, 0.79, 0.24, 9.0],
            [0.0, F0 + 4.0, 0.765, 0.26, 11.0],
            [0.53, F0 + 4.02, 0.79, 0.24, 9.0],
        ],
        0.11,
        n(16.0),
        CARBON,
        0.1,
    ));
    g.both(tube(
        &[
            [0.075, 0.32, F0 + 3.95],
            [0.075, 0.5, F0 + 3.98],
            [0.075, 0.7, F0 + 4.05],
            [0.075, 0.78, F0 + 4.12],
        ],
        0.012,
        n(12.0),
        6,
        CARBON,
        3.0,
    ));
    g.add(wing(
        &[
            [-0.44, F0 + 4.03, 0.4, 0.15, 14.0],
            [0.44, F0 + 4.03, 0.4, 0.15, 14.0],
        ],
        0.1,
        3,
        CARBON,
        0.09,
    ));
    // halo, mirrors, camera
    g.add(tube(
        &[
            [-0.335, 0.67, F0 + 2.06],
            [-0.335, 0.775, F0 + 1.92],
            [-0.3, 0.855, F0 + 1.62],
            [-0.17, 0.868, F0 + 1.34],
            [0.0, 0.868, F0 + 1.25],
            [0.17, 0.868, F0 + 1.34],
            [0.3, 0.855, F0 + 1.62],
            [0.335, 0.775, F0 + 1.92],
            [0.335, 0.67, F0 + 2.06],
        ],
        0.028,
        n(76.0),
        n(14.0),
        P3,
        0.8,
    ));
    g.add(tube(
        &[
            [0.0, 0.62, F0 + 1.06],
            [0.0, 0.74, F0 + 1.13],
            [0.0, 0.86, F0 + 1.25],
        ],
        0.02,
        n(8.0),
        8,
        P3,
        1.5,
    ));
    g.both(zloft_with(
        &sh(&[
            [1.3, 0.635, 0.02, 0.715, 0.735, 2.5, 2.5, 0.5],
            [1.34, 0.635, 0.085, 0.69, 0.76, 3.0, 3.0, 0.5],
            [1.42, 0.635, 0.098, 0.685, 0.765, 3.4, 3.4, 0.5],
        ]),
        n(8.0),
        n(18.0),
        P1,
        &Loft {
            cap_b: false,
            ..Loft::default()
        },
    ));
    g.both(bx(
        [0.172, 0.062, 0.004],
        [0.635, 0.725, F0 + 1.418],
        CHROME,
    ));
    g.both(tube(
        &[
            [0.3, 0.635, F0 + 1.34],
            [0.45, 0.7, F0 + 1.36],
            [0.56, 0.72, F0 + 1.37],
        ],
        0.008,
        6,
        5,
        CARBON,
        0.6,
    ));
    g.add(bx([0.05, 0.05, 0.16], [0.0, 0.985, F0 + 2.06], P3));
    g.add(bx([0.26, 0.014, 0.06], [0.0, 1.0, F0 + 2.04], CARBON));
    // suspension
    let rz = F0 + 3.4;
    let arms: [([f64; 3], [f64; 3], f64); 12] = [
        ([0.16, 0.48, F0 - 0.16], [0.66, 0.5, F0 - 0.01], 0.012),
        ([0.18, 0.5, F0 + 0.3], [0.66, 0.5, F0 + 0.02], 0.012),
        ([0.15, 0.235, F0 - 0.2], [0.67, 0.2, F0 - 0.01], 0.012),
        ([0.18, 0.22, F0 + 0.32], [0.67, 0.2, F0 + 0.02], 0.012),
        ([0.17, 0.5, F0 + 0.06], [0.64, 0.24, F0], 0.014),
        ([0.16, 0.44, F0 - 0.24], [0.64, 0.42, F0 - 0.12], 0.01),
        ([0.13, 0.33, rz - 0.45], [0.6, 0.5, rz - 0.01], 0.012),
        ([0.09, 0.37, rz + 0.22], [0.6, 0.5, rz + 0.02], 0.012),
        ([0.16, 0.15, rz - 0.4], [0.6, 0.2, rz - 0.01], 0.012),
        ([0.08, 0.22, rz + 0.3], [0.6, 0.2, rz + 0.02], 0.012),
        ([0.13, 0.28, rz], [0.6, 0.35, rz], 0.022),
        ([0.15, 0.2, rz - 0.12], [0.6, 0.46, rz - 0.02], 0.013),
    ];
    for (a, b, r) in arms {
        g.both(tube(&[a, b], r, 2, 6, CARBON, 0.45));
    }
    for st in [
        [
            [F0 - 0.15, 0.655, 0.035, 0.2, 0.5, 3.0, 3.0, 0.5],
            [F0, 0.665, 0.06, 0.16, 0.54, 3.0, 3.0, 0.5],
            [F0 + 0.17, 0.655, 0.035, 0.2, 0.5, 3.0, 3.0, 0.5],
        ],
        [
            [rz - 0.16, 0.56, 0.035, 0.2, 0.5, 3.0, 3.0, 0.5],
            [rz, 0.57, 0.06, 0.16, 0.54, 3.0, 3.0, 0.5],
            [rz + 0.17, 0.56, 0.035, 0.2, 0.5, 3.0, 3.0, 0.5],
        ],
    ] {
        g.both(zloft(&st, 6, n(14.0), CARBON));
    }
    // rain light, exhaust
    g.add(bx([0.07, 0.16, 0.03], [0.0, 0.315, F0 + 4.24], LIGHT));
    g.both(bx([0.012, 0.22, 0.012], [0.545, 0.62, F0 + 4.47], LIGHT));
    g.add(tube(
        &[[0.0, 0.4, F0 + 3.85], [0.0, 0.41, F0 + 4.12]],
        0.045,
        3,
        n(16.0),
        METAL,
        1.0,
    ));
    let mut c = circle(0.036, 16);
    c.translate(0.0, 0.41, F0 + 4.123);
    g.add(zone(c, BLACK));
    g.add(bx([0.4, 0.3, 0.7], [0.0, 0.22, F0 + 1.6], BLACK));

    // movable flaps, relative to their pivots
    let mut front = Kit::default();
    for (dy, l, c, an, z) in [(0.0, 0.0, 0.15, 17.0, P1), (0.052, 0.115, 0.13, 27.0, P2)] {
        let st = fw(dy, l, c, an, 0.1).map(|s| [s[0], s[1], s[2] - 0.1, s[3], s[4]]);
        front.both(wing(&st, 0.11, n(16.0), z, 0.1));
    }
    let mut rear = Kit::default();
    for (dy, l, c, an, z) in [(0.0, 0.0, 0.15, 24.0, P2), (0.075, 0.1, 0.13, 38.0, P1)] {
        rear.add(wing(
            &[
                [-0.525, l, dy, c, an],
                [0.0, l - 0.01, dy - 0.01, c, an],
                [0.525, l, dy, c, an],
            ],
            0.1,
            n(14.0),
            z,
            0.11,
        ));
    }
    Model {
        body: g.merged(),
        front: Some(front.merged()),
        rear: Some(rear.merged()),
        front_at: [0.0, 0.118, F0 - 1.05],
        rear_at: [0.0, 0.838, F0 + 4.22],
        wf: wheel(0.355, 0.285, q, None),
        wr: wheel(0.355, 0.375, q, None),
        helm: steering(),
        eye: [0.0, 0.785, F0 + 1.7],
        wheel_at: [0.0, 0.572, F0 + 1.27],
        ..Model::default()
    }
}

/// The seated F1 driver: helmet, torso and arms.
pub fn pilot(q: f64) -> Geo {
    let n = |v: f64| seg(v, q);
    let mut g = Kit::default();
    let mut h = helmet(q);
    h.translate(0.0, 0.74, F0 + 1.76);
    g.add(h);
    g.add(zloft(
        &[
            [F0 + 1.6, 0.0, 0.19, 0.3, 0.56, 2.4, 3.0, 0.5],
            [F0 + 1.75, 0.0, 0.22, 0.3, 0.635, 2.4, 3.0, 0.5],
            [F0 + 1.95, 0.0, 0.2, 0.3, 0.62, 2.4, 3.0, 0.5],
        ],
        6,
        n(24.0),
        SUIT,
    ));
    for s in [-1.0, 1.0] {
        g.add(tube(
            &[
                [s * 0.19, 0.56, F0 + 1.74],
                [s * 0.215, 0.5, F0 + 1.56],
                [s * 0.15, 0.555, F0 + 1.4],
            ],
            0.042,
            n(10.0),
            n(10.0),
            SUIT,
            1.0,
        ));
        g.add(tube(
            &[[s * 0.15, 0.555, F0 + 1.41], [s * 0.142, 0.572, F0 + 1.355]],
            0.036,
            3,
            n(10.0),
            BLACK,
            1.0,
        ));
    }
    g.merged()
}

/// Racing helmet around the head centre.
pub fn helmet(q: f64) -> Geo {
    let m = crate::geom::js_round(30.0 * q) as usize + 8;
    let n = crate::geom::js_round(44.0 * q) as usize + 12;
    let smooth = |a: f64, b: f64, x: f64| {
        let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let p: Vec<Vec<DVec3>> = (0..=m)
        .map(|i| {
            let v = i as f64 / m as f64;
            let a = v * PI;
            let y = -0.135 * a.cos() * if v < 0.5 { 0.93 } else { 1.0 };
            let r0 = a.sin();
            (0..n)
                .map(|k| {
                    let b = k as f64 / n as f64 * 6.28318;
                    let f = -b.cos();
                    let mut x = b.sin() * 0.124 * r0.powf(0.8);
                    let mut z = f * if f < 0.0 { 0.152 } else { 0.142 } * r0.powf(0.78);
                    if y < -0.02 && f < -0.2 {
                        z -= 0.02 * smooth(-0.02, -0.09, y) * -f;
                    }
                    if y < -0.07 {
                        x *= 0.95;
                    }
                    if y > 0.02 && f > 0.3 {
                        z += 0.012 * f;
                    }
                    v3(x, y, z)
                })
                .collect()
        })
        .collect();
    let body = zone(creased(&grid(&p, true, false, false), 0.8), HEL);
    let visor: Vec<Vec<DVec3>> = (0..=8)
        .map(|i| {
            let y = -0.034 + f64::from(i) / 8.0 * 0.078;
            (0..=20)
                .map(|k| {
                    let b = (f64::from(k) / 20.0 - 0.5) * 2.35;
                    let r0 = (-y / 0.135_f64).clamp(-1.0, 1.0).acos().sin();
                    v3(
                        b.sin() * 0.1275 * r0.powf(0.8),
                        y,
                        -b.cos() * 0.1555 * r0.powf(0.78) - 0.003,
                    )
                })
                .collect()
        })
        .collect();
    let mut vz = grid(&visor, false, false, false);
    let mut probe = vz.clone();
    probe.compute_vertex_normals();
    if probe.normal(30).z > 0.0 {
        flip(&mut vz.attr_mut("position").expect("position").data);
    }
    let mut g = Kit::default();
    g.add(body);
    g.add(zone(creased(&vz, 1.0), GLASS));
    let mut fin = plate(
        &[[-0.05, 0.118], [0.09, 0.138], [0.14, 0.1], [0.06, 0.112]],
        0.004,
        BLACK,
        Axis::X,
    );
    fin.translate(0.002, 0.0, 0.0);
    g.add(fin);
    for s in [-1.0, 1.0] {
        g.add(bx([0.012, 0.03, 0.03], [s * 0.124, 0.004, -0.015], BLACK));
    }
    g.add(bx([0.07, 0.018, 0.012], [0.0, -0.088, -0.158], BLACK));
    g.merged()
}

/// The steering wheel with its screen and buttons.
pub fn steering() -> Geo {
    let mut g = Kit::default();
    g.add(plate(
        &[
            [-0.13, -0.06],
            [-0.145, 0.0],
            [-0.135, 0.07],
            [-0.09, 0.085],
            [0.09, 0.085],
            [0.135, 0.07],
            [0.145, 0.0],
            [0.13, -0.06],
            [0.07, -0.085],
            [-0.07, -0.085],
        ],
        0.022,
        CARBON,
        Axis::Z,
    ));
    g.add(bx([0.11, 0.066, 0.006], [0.0, 0.035, 0.027], SCREEN));
    for s in [-1.0, 1.0] {
        g.add(tube(
            &[
                [s * 0.135, 0.078, 0.012],
                [s * 0.152, 0.03, 0.02],
                [s * 0.15, -0.03, 0.02],
                [s * 0.125, -0.07, 0.012],
            ],
            0.017,
            12,
            8,
            BLACK,
            1.3,
        ));
    }
    let colors = [P3, LIGHT, WHITE, P2];
    for i in 0..8 {
        let mut c = cylinder(0.008, 0.009, 0.012, 10);
        c.rotate_x(PI / 2.0).translate(
            (f64::from(i % 4) - 1.5) * 0.045,
            if i < 4 { -0.02 } else { -0.05 },
            0.03,
        );
        g.add(zone(c, colors[i as usize % 4]));
    }
    g.merged()
}

pub(crate) const T0T: f64 = -4.75;
pub(crate) const T1T: f64 = 1.15;

/// Relative luminance used to pick a readable ink colour (linear RGB).
pub(crate) fn luminance(hex: &str) -> f64 {
    let [r, g, b] = Color::hex(hex).linear();
    f64::from(r) * 0.3 + f64::from(g) * 0.59 + f64::from(b) * 0.11
}

/// The F1 decal sheet (1024x512): side pod, engine cover, numbers, end plates.
pub fn decal(
    name: &str,
    no: u32,
    team: &str,
    colors: [&str; 3],
    cheat: bool,
    // an edge around the lettering, for colours of the player's own
    outline: bool,
) -> Image {
    let mut g = Canvas::new(1024, 512);
    let ink = |c: &str| {
        if luminance(c) > 0.22 {
            "#111316"
        } else {
            "#ffffff"
        }
    };
    g.text_align(TextAlign::Center);
    g.text_baseline(TextBaseline::Middle);
    let mut t = |s: &str, x: f64, y: f64, w: f64, px: f64, c: &str, weight: u16| {
        g.font(weight, px, false);
        if outline && !cheat {
            g.stroke_style(if c == "#ffffff" { "#111316" } else { "#ffffff" });
            g.line_width(px * 0.14);
            g.round_joins();
            g.stroke_text(s, x, y, Some(w));
        }
        g.fill_style(c);
        g.fill_text(s, x, y, Some(w));
    };
    if cheat {
        t("ㅇㅇㅇㅇ", 256.0, 90.0, 480.0, 150.0, "#111", 900);
        t("9999", 256.0, 205.0, 400.0, 70.0, "#b00", 900);
        t("ㅇㅇㅇㅇ", 768.0, 128.0, 440.0, 130.0, "#111", 900);
        t("ㅇ", 128.0, 384.0, 240.0, 230.0, "#111", 900);
        t("ㅇㅇ", 384.0, 384.0, 230.0, 150.0, "#111", 900);
        return g.into_image();
    }
    let no = no.to_string();
    let (c0, c1) = (colors[0], colors[1]);
    t(team, 256.0, 74.0, 470.0, 92.0, ink(c1), 900);
    t(
        "미리내 · 번개배터리",
        256.0,
        168.0,
        420.0,
        40.0,
        ink(c1),
        700,
    );
    t(&no, 800.0, 128.0, 250.0, 210.0, ink(c0), 900);
    t(&no, 128.0, 330.0, 230.0, 200.0, ink(c0), 900);
    t(name, 128.0, 452.0, 220.0, 40.0, ink(c0), 800);
    t("별빛", 384.0, 350.0, 220.0, 96.0, ink(c0), 900);
    t(&no, 384.0, 450.0, 200.0, 80.0, ink(c0), 900);
    g.into_image()
}

/// Safety 4x4 (`gt`, `suv`), recovery truck (`tow`) and hook truck (`hook`).
pub fn build_road(kind: &str, q: f64) -> Model {
    match kind {
        "tow" => build_tow(q),
        "hook" => build_hook(q),
        "van" => build_van(q),
        "bus" => build_bus(q),
        "truck" => build_truck(q),
        _ => build_4x4(kind == "gt", q),
    }
}

/// A cylinder along one of the axes (`'x'`, `'y'`, `'z'`), painted.
pub(crate) fn cyl(top: f64, bottom: f64, h: f64, n: usize, axis: char, at: [f64; 3], z: u8) -> Geo {
    let mut g = cylinder(top, bottom, h, n);
    if axis == 'x' {
        g.rotate_z(PI / 2.0);
    }
    if axis == 'z' {
        g.rotate_x(PI / 2.0);
    }
    g.translate(at[0], at[1], at[2]);
    zone(g, z)
}

/// Push the sides out (`amount > 0`) or in around the wheels at `zs`.
fn flare(p: &mut DVec3, zs: [f64; 2], r: f64, min_x: f64, amount: f64, ring: f64, width: f64) {
    for z in zs {
        let d = (p.z - z).hypot(p.y - r);
        if p.x.abs() > min_x {
            p.x += crate::geom::sign(p.x) * amount * (-((d - ring).powi(2)) / width).exp();
        }
    }
}

fn build_tow(q: f64) -> Model {
    let mut g = Kit::default();
    let mut d = Kit::default();
    let n = |v: f64| seg(v, q);
    let r = 0.46;
    let well = |p: &mut DVec3, _: f64| {
        if p.x.abs() > 0.8 && (p.z + 2.9).hypot(p.y - r) < 0.56 && p.y < 0.98 {
            p.x *= 0.74;
        }
    };
    g.add(zloft_with(
        &[
            [-4.12, 0.0, 1.06, 0.52, 1.46, 5.0, 6.0, 0.5],
            [-4.02, 0.0, 1.15, 0.46, 1.6, 7.0, 7.0, 0.5],
            [-3.4, 0.0, 1.17, 0.46, 1.64, 8.0, 8.0, 0.5],
            [-2.2, 0.0, 1.17, 0.46, 1.64, 8.0, 8.0, 0.5],
            [-1.98, 0.0, 1.13, 0.52, 1.6, 7.0, 7.0, 0.5],
        ],
        n(40.0),
        n(56.0),
        P1,
        &Loft {
            modify: Some(&well),
            ..Loft::default()
        },
    ));
    g.add(zloft(
        &[
            [-4.03, 0.0, 1.06, 1.5, 1.62, 6.0, 6.0, 0.4],
            [-3.86, 0.0, 1.09, 1.5, 2.22, 7.0, 7.0, 0.4],
            [-3.62, 0.0, 1.09, 1.5, 2.5, 7.0, 7.0, 0.4],
            [-2.1, 0.0, 1.09, 1.5, 2.52, 7.0, 7.0, 0.4],
            [-2.02, 0.0, 1.06, 1.5, 2.46, 6.0, 6.0, 0.4],
        ],
        n(30.0),
        n(40.0),
        GLASS,
    ));
    g.add(zloft(
        &[
            [-3.74, 0.0, 1.05, 2.46, 2.54, 6.0, 6.0, 0.5],
            [-3.45, 0.0, 1.12, 2.42, 2.66, 6.0, 6.0, 0.5],
            [-2.15, 0.0, 1.12, 2.42, 2.68, 6.0, 6.0, 0.5],
            [-1.97, 0.0, 1.08, 2.42, 2.6, 6.0, 6.0, 0.5],
        ],
        n(16.0),
        n(36.0),
        P1,
    ));
    g.add(bx([2.18, 1.02, 0.08], [0.0, 2.02, -2.0], P1));
    g.both(tube(
        &[[1.08, 1.56, -4.0], [1.1, 2.1, -3.84], [1.08, 2.5, -3.6]],
        0.05,
        n(12.0),
        8,
        P1,
        0.8,
    ));
    g.both(tube(
        &[[1.12, 1.58, -2.72], [1.11, 2.46, -2.72]],
        0.055,
        4,
        8,
        P1,
        0.8,
    ));
    g.both(bx([0.05, 0.95, 0.5], [1.095, 2.02, -2.24], P1));
    g.add(bx([1.66, 0.5, 0.06], [0.0, 1.08, -4.12], BLACK));
    for k in 0..4 {
        g.add(bx(
            [1.6, 0.035, 0.05],
            [0.0, 0.92 + f64::from(k) * 0.11, -4.15],
            CHROME,
        ));
    }
    g.add(bx([2.36, 0.34, 0.26], [0.0, 0.55, -4.08], P3));
    g.add(bx([1.5, 0.16, 0.05], [0.0, 0.55, -4.22], BLACK));
    for s in [-1.0, 1.0] {
        g.add(bx([0.34, 0.2, 0.06], [s * 0.9, 0.92, -4.1], HEAD));
        g.add(bx([0.1, 0.2, 0.06], [s * 1.1, 0.92, -4.06], STRIPE));
        g.add(bx([0.14, 0.56, 0.24], [s * 1.42, 1.98, -3.72], BLACK));
        g.add(bx([0.3, 0.04, 0.05], [s * 1.24, 2.2, -3.74], BLACK));
        g.add(bx([0.05, 0.06, 0.2], [s * 1.185, 1.3, -2.45], CHROME));
        g.add(bx([0.36, 0.06, 0.5], [s * 1.08, 0.5, -2.12], BLACK));
        g.add(bx([0.34, 0.14, 0.06], [s * 0.92, 0.74, 4.02], LIGHT));
    }
    g.add(bx([1.86, 0.07, 0.36], [0.0, 2.72, -2.75], BLACK));
    for s in [-1.0, 1.0] {
        g.add(bx([0.62, 0.15, 0.3], [s * 0.58, 2.82, -2.75], STRIPE));
    }
    g.add(bx([0.4, 0.1, 0.28], [0.0, 2.8, -2.75], HEAD));
    g.both(bx([0.14, 0.3, 6.1], [0.42, 0.72, 1.0], BLACK));
    for z in [-1.4, 0.2, 1.4, 2.6, 3.9] {
        g.add(bx([0.8, 0.16, 0.1], [0.0, 0.72, z], BLACK));
    }
    g.both(cyl(
        0.27,
        0.27,
        1.05,
        n(24.0),
        'z',
        [0.86, 0.66, -0.72],
        METAL,
    ));
    g.both(bx([0.5, 0.46, 0.9], [0.9, 0.62, 0.45], P2));
    g.both(bx([0.46, 0.05, 1.1], [0.93, 0.985, 1.95], BLACK));
    g.both(bx([0.46, 0.4, 0.04], [0.93, 0.62, 2.62], BLACK));
    g.add(bx([1.9, 0.1, 0.1], [0.0, 0.48, 4.0], P3));
    g.add(cyl(
        0.15,
        0.15,
        0.7,
        n(20.0),
        'x',
        [0.0, 1.42, -1.62],
        METAL,
    ));
    g.both(bx([0.05, 0.42, 0.4], [0.4, 1.36, -1.62], BLACK));
    g.add(bx([1.2, 0.08, 0.5], [0.0, 1.12, -1.62], BLACK));
    g.both(tube(
        &[[0.98, 0.5, -1.86], [0.98, 2.2, -1.86], [0.98, 2.36, -1.8]],
        0.05,
        n(8.0),
        n(10.0),
        CHROME,
        1.0,
    ));
    let len = T1T - T0T;
    let zc = (T1T + T0T) / 2.0;
    d.add(bx([2.36, 0.06, len], [0.0, 0.06, zc], METAL));
    d.both(bx([0.07, 0.16, len], [1.18, 0.12, zc], P1));
    d.both(bx([0.12, 0.14, len - 0.6], [0.56, -0.04, zc - 0.2], BLACK));
    for k in 0..14 {
        d.add(bx(
            [2.2, 0.012, 0.05],
            [0.0, 0.096, T0T + 0.3 + f64::from(k) * (len - 0.5) / 14.0],
            BLACK,
        ));
    }
    for k in 0..6 {
        d.add(bx(
            [0.3, 0.012, 0.22],
            [
                if k % 2 == 1 { 0.9 } else { -0.9 },
                0.097,
                T1T - 0.2 - f64::from(k / 2) * 0.36,
            ],
            if k % 2 == 1 { P2 } else { P1 },
        ));
    }
    d.add(bx([2.36, 0.62, 0.07], [0.0, 0.4, T0T + 0.06], P1));
    for k in 0..7 {
        d.add(bx_rot(
            [0.13, 0.56, 0.012],
            [-1.0 + f64::from(k) * 0.333, 0.4, T0T + 0.1],
            P2,
            [0.0, 0.0, -0.35],
        ));
    }
    d.both(bx([0.1, 0.06, 0.12], [1.18, 0.08, T1T - 0.1], LIGHT));
    Model {
        arch: Some([0.0; 3]),
        body: g.merged(),
        bed: Some(d.merged()),
        bed_at: [0.0, 0.95, 3.0],
        wf: wheel(r, 0.3, q * 0.8, None),
        wr: wheel(r, 0.46, q * 0.8, None),
        eye: [-0.55, 2.14, -3.0],
        helm: steering(),
        wheel_at: [-0.55, 1.72, -3.42],
        ..Model::default()
    }
}

/// A wheel for cars seen from some way off: a tyre and a flat rim.
pub fn plain_wheel(r: f64, w: f64, n: usize) -> Geo {
    let mut g = Kit::default();
    g.add(cyl(r, r, w, n, 'x', [0.0; 3], RUB));
    g.add(cyl(
        r * 0.66,
        r * 0.66,
        0.02,
        n,
        'x',
        [w / 2.0, 0.0, 0.0],
        METAL,
    ));
    g.add(cyl(
        r * 0.2,
        r * 0.2,
        0.03,
        6,
        'x',
        [w / 2.0 + 0.01, 0.0, 0.0],
        BLACK,
    ));
    g.merged()
}

/// Lamps, plate and bumper shared by the city's vans and lorries.
fn nose(g: &mut Kit, hw: f64, z: f64, y: f64) {
    g.add(bx([hw * 1.96, 0.26, 0.16], [0.0, y - 0.4, z + 0.02], BLACK));
    g.add(bx([hw * 1.1, 0.2, 0.05], [0.0, y, z - 0.01], BLACK));
    g.add(bx([0.5, 0.12, 0.03], [0.0, y - 0.38, z - 0.08], WHITE));
    g.both(bx([0.34, 0.2, 0.08], [hw * 0.76, y, z + 0.02], HEAD));
    g.both(bx([0.1, 0.16, 0.08], [hw * 0.96, y, z + 0.05], STRIPE));
}

fn build_van(q: f64) -> Model {
    let mut g = Kit::default();
    let n = |v: f64| seg(v, q);
    let (r, zf, zr) = (0.35, -1.58, 1.62);
    g.add(zloft(
        &[
            [-2.62, 0.0, 0.84, 0.42, 0.86, 5.0, 6.0, 0.5],
            [-2.54, 0.0, 0.92, 0.32, 1.0, 5.0, 7.0, 0.5],
            [-1.9, 0.0, 0.97, 0.28, 1.14, 5.0, 7.0, 0.55],
            [-1.6, 0.0, 0.98, 0.28, 1.22, 6.0, 7.0, 0.55],
            [2.48, 0.0, 0.98, 0.28, 1.24, 6.0, 7.0, 0.55],
            [2.6, 0.0, 0.94, 0.34, 1.2, 6.0, 7.0, 0.55],
        ],
        n(50.0),
        n(52.0),
        P1,
    ));
    g.add(zloft(
        &[
            [-1.98, 0.0, 0.82, 1.08, 1.16, 4.0, 4.0, 0.4],
            [-1.5, 0.0, 0.9, 1.1, 1.66, 5.0, 4.0, 0.35],
            [-1.12, 0.0, 0.92, 1.1, 1.9, 5.0, 4.0, 0.35],
            [2.44, 0.0, 0.92, 1.1, 1.92, 5.0, 4.0, 0.35],
            [2.58, 0.0, 0.89, 1.1, 1.8, 5.0, 4.0, 0.35],
        ],
        n(40.0),
        n(44.0),
        GLASS,
    ));
    g.add(zloft(
        &[
            [-1.22, 0.0, 0.84, 1.84, 1.9, 5.0, 4.0, 0.5],
            [-0.8, 0.0, 0.9, 1.84, 1.99, 5.0, 4.0, 0.5],
            [2.3, 0.0, 0.9, 1.84, 2.0, 5.0, 4.0, 0.5],
            [2.56, 0.0, 0.86, 1.82, 1.94, 5.0, 4.0, 0.5],
        ],
        n(16.0),
        n(36.0),
        P1,
    ));
    for z in [-0.42, 0.98, 2.42] {
        g.both(bx([0.07, 0.8, 0.13], [0.9, 1.5, z], P1));
    }
    g.both(tube(
        &[[0.88, 1.16, -1.95], [0.9, 1.62, -1.5], [0.86, 1.9, -1.14]],
        0.04,
        n(10.0),
        8,
        P1,
        0.8,
    ));
    g.both(bx([0.14, 0.2, 0.1], [1.06, 1.24, -1.5], BLACK));
    g.both(bx([0.02, 0.04, 0.2], [0.985, 1.0, -0.62], CHROME));
    g.both(bx([0.02, 0.035, 2.6], [0.985, 1.05, 1.0], BLACK));
    g.both(bx([0.1, 0.44, 0.06], [0.86, 0.98, 2.58], LIGHT));
    g.add(bx([1.8, 0.22, 0.12], [0.0, 0.42, 2.6], BLACK));
    g.add(bx([0.5, 0.12, 0.03], [0.0, 0.78, 2.61], WHITE));
    nose(&mut g, 0.92, -2.58, 0.76);
    g.add(bx([1.6, 0.2, 4.6], [0.0, 0.32, 0.0], BLACK));
    Model {
        arch: Some([zf, zr, r + 0.05]),
        body: g.merged(),
        wf: wheel(r, 0.22, q * 0.8, None),
        wr: wheel(r, 0.22, q * 0.8, None),
        eye: [-0.42, 1.5, -0.92],
        helm: steering(),
        wheel_at: [-0.42, 1.2, -1.36],
        ..Model::default()
    }
}

fn build_bus(q: f64) -> Model {
    let mut g = Kit::default();
    let n = |v: f64| seg(v, q);
    let (r, zf, zr) = (0.47, -2.75, 2.55);
    let ring = |z: f64, w: f64, y0: f64, y1: f64| [z, 0.0, w, y0, y1, 9.0, 9.0, 0.5];
    g.add(zloft(
        &[
            ring(-5.45, 1.12, 0.42, 1.18),
            ring(-5.36, 1.21, 0.34, 1.24),
            ring(-5.0, 1.25, 0.32, 1.26),
            ring(5.2, 1.25, 0.32, 1.26),
            ring(5.45, 1.2, 0.38, 1.24),
        ],
        n(60.0),
        n(44.0),
        P1,
    ));
    g.add(zloft(
        &[
            ring(-5.42, 1.1, 1.1, 1.3),
            ring(-5.38, 1.18, 1.1, 2.62),
            ring(-5.0, 1.215, 1.1, 2.7),
            ring(5.1, 1.215, 1.1, 2.7),
            ring(5.4, 1.16, 1.1, 2.6),
        ],
        n(20.0),
        n(40.0),
        GLASS,
    ));
    g.add(zloft(
        &[
            ring(-5.44, 1.1, 2.52, 2.86),
            ring(-5.2, 1.22, 2.5, 2.98),
            ring(-4.6, 1.24, 2.5, 3.02),
            ring(5.1, 1.24, 2.5, 3.02),
            ring(5.44, 1.16, 2.5, 2.92),
        ],
        n(20.0),
        n(40.0),
        P1,
    ));
    // roof unit, window pillars, colour band
    g.add(bx([1.7, 0.22, 2.6], [0.0, 3.08, 0.6], WHITE));
    for k in 0..7 {
        let z = -3.3 + f64::from(k) * 1.36;
        g.both(bx([0.05, 1.32, 0.1], [1.21, 1.9, z], BLACK));
    }
    g.both(bx([0.02, 0.2, 10.1], [1.25, 1.06, 0.05], P2));
    // doors on the kerb side
    for z in [-4.35, 0.18] {
        g.add(bx([0.03, 2.14, 1.16], [1.245, 1.52, z], BLACK));
        for s in [-0.28, 0.28] {
            g.add(bx([0.03, 1.8, 0.46], [1.26, 1.58, z + s], GLASS));
        }
    }
    // destination board
    g.add(bx([1.9, 0.26, 0.05], [0.0, 2.7, -5.44], BLACK));
    g.add(bx([1.5, 0.13, 0.03], [0.0, 2.7, -5.47], STRIPE));
    g.both(bx([0.1, 0.42, 0.18], [1.36, 2.2, -5.3], BLACK));
    g.both(bx([0.24, 0.05, 0.05], [1.28, 2.44, -5.32], BLACK));
    g.both(bx([0.14, 0.6, 0.06], [1.06, 0.98, 5.44], LIGHT));
    g.add(bx([2.1, 0.5, 0.05], [0.0, 0.82, 5.45], BLACK));
    g.add(bx([0.6, 0.14, 0.03], [0.0, 1.2, 5.47], WHITE));
    nose(&mut g, 1.2, -5.42, 0.82);
    g.add(bx([2.1, 0.3, 9.8], [0.0, 0.4, 0.0], BLACK));
    Model {
        arch: Some([zf, zr, r + 0.07]),
        body: g.merged(),
        wf: wheel(r, 0.29, q * 0.8, None),
        wr: wheel(r, 0.4, q * 0.8, None),
        eye: [-0.78, 1.95, -4.5],
        helm: steering(),
        wheel_at: [-0.78, 1.5, -4.95],
        ..Model::default()
    }
}

fn build_truck(q: f64) -> Model {
    let mut g = Kit::default();
    let n = |v: f64| seg(v, q);
    let (r, zf, zr) = (0.42, -2.05, 1.85);
    let ring = |z: f64, w: f64, y0: f64, y1: f64| [z, 0.0, w, y0, y1, 6.0, 7.0, 0.5];
    g.add(zloft(
        &[
            ring(-3.56, 0.92, 0.52, 1.36),
            ring(-3.46, 1.0, 0.44, 1.46),
            ring(-2.6, 1.03, 0.44, 1.5),
            ring(-1.56, 1.03, 0.44, 1.5),
        ],
        n(36.0),
        n(44.0),
        P1,
    ));
    g.add(zloft(
        &[
            ring(-3.5, 0.92, 1.36, 1.5),
            ring(-3.3, 0.97, 1.36, 2.12),
            ring(-3.05, 0.98, 1.36, 2.34),
            ring(-1.62, 0.98, 1.36, 2.36),
        ],
        n(20.0),
        n(36.0),
        GLASS,
    ));
    g.add(zloft(
        &[
            ring(-3.14, 0.94, 2.26, 2.34),
            ring(-2.8, 0.99, 2.24, 2.46),
            ring(-1.58, 0.99, 2.24, 2.48),
        ],
        n(12.0),
        n(32.0),
        P1,
    ));
    g.both(bx([0.06, 1.0, 0.5], [0.97, 1.86, -1.82], P1));
    g.both(bx([0.1, 0.4, 0.2], [1.2, 1.82, -3.1], BLACK));
    // box body
    g.add(bx([2.2, 2.14, 5.0], [0.0, 1.98, 1.06], WHITE));
    g.both(bx([0.02, 0.46, 4.9], [1.11, 1.5, 1.06], P2));
    g.add(bx([2.24, 0.1, 5.04], [0.0, 0.92, 1.06], METAL));
    for z in [-1.44, 3.56] {
        g.both(bx([0.08, 2.14, 0.06], [1.08, 1.98, z], METAL));
        g.add(bx([2.22, 0.08, 0.06], [0.0, 3.03, z], METAL));
    }
    g.add(bx([0.03, 2.0, 0.03], [0.0, 1.98, 3.58], BLACK));
    g.both(bx([0.04, 1.9, 0.04], [0.42, 1.98, 3.59], CHROME));
    g.add(bx([1.5, 0.56, 0.4], [0.0, 2.72, -1.6], METAL));
    g.both(bx([0.3, 0.14, 0.06], [0.86, 0.72, 3.56], LIGHT));
    g.add(bx([2.0, 0.12, 0.1], [0.0, 0.56, 3.54], METAL));
    g.add(bx([0.5, 0.12, 0.03], [0.0, 0.74, 3.6], WHITE));
    nose(&mut g, 1.0, -3.52, 0.86);
    g.add(bx([0.9, 0.26, 6.4], [0.0, 0.66, 0.0], BLACK));
    g.both(bx([0.3, 0.36, 1.1], [0.86, 0.66, 0.0], METAL));
    Model {
        arch: Some([zf, zr, r + 0.07]),
        body: g.merged(),
        wf: wheel(r, 0.27, q * 0.8, None),
        wr: wheel(r, 0.4, q * 0.8, None),
        eye: [-0.5, 2.0, -2.3],
        helm: steering(),
        wheel_at: [-0.5, 1.55, -2.78],
        ..Model::default()
    }
}

fn build_hook(q: f64) -> Model {
    let mut g = Kit::default();
    let n = |v: f64| seg(v, q);
    let (r, zf, zr) = (0.45, -1.72, 1.68);
    let arch = |p: &mut DVec3, _: f64| {
        for z in [zf, zr] {
            let d = (p.z - z).hypot(p.y - r);
            if p.x.abs() > 0.7 && d < 0.78 {
                p.x += crate::geom::sign(p.x) * 0.05 * (-((d - 0.56_f64).powi(2)) / 0.008).exp();
            }
        }
    };
    let shaped = Loft {
        modify: Some(&arch),
        ..Loft::default()
    };
    g.add(zloft_with(
        &[
            [-3.0, 0.0, 0.9, 0.5, 1.06, 5.0, 6.0, 0.5],
            [-2.9, 0.0, 1.0, 0.42, 1.24, 6.0, 7.0, 0.55],
            [-2.4, 0.0, 1.04, 0.38, 1.32, 6.0, 7.0, 0.6],
            [-1.6, 0.0, 1.05, 0.36, 1.36, 6.0, 7.0, 0.62],
            [-1.2, 0.0, 1.05, 0.36, 1.4, 6.0, 7.0, 0.62],
            [0.2, 0.0, 1.05, 0.36, 1.4, 6.0, 7.0, 0.62],
            [0.34, 0.0, 1.03, 0.38, 1.36, 6.0, 7.0, 0.6],
        ],
        n(80.0),
        n(64.0),
        P1,
        &shaped,
    ));
    g.add(zloft(
        &[
            [-1.42, 0.0, 0.86, 1.3, 1.38, 4.0, 4.0, 0.4],
            [-1.1, 0.0, 0.92, 1.3, 1.78, 4.5, 4.0, 0.35],
            [-0.72, 0.0, 0.93, 1.3, 2.08, 5.0, 4.0, 0.35],
            [0.1, 0.0, 0.92, 1.3, 2.12, 5.0, 4.0, 0.35],
            [0.26, 0.0, 0.9, 1.3, 2.06, 5.0, 4.0, 0.35],
            [0.31, 0.0, 0.88, 1.3, 1.5, 5.0, 4.0, 0.35],
        ],
        n(40.0),
        n(44.0),
        GLASS,
    ));
    g.add(zloft(
        &[
            [-0.86, 0.0, 0.86, 2.02, 2.08, 5.0, 4.0, 0.5],
            [-0.6, 0.0, 0.9, 2.02, 2.14, 5.0, 4.0, 0.5],
            [0.14, 0.0, 0.9, 2.02, 2.17, 5.0, 4.0, 0.5],
            [0.3, 0.0, 0.86, 2.0, 2.1, 5.0, 4.0, 0.5],
        ],
        n(16.0),
        n(36.0),
        P1,
    ));
    g.both(tube(
        &[[0.9, 1.36, -1.36], [0.94, 1.76, -1.08], [0.9, 2.08, -0.72]],
        0.042,
        n(12.0),
        8,
        P1,
        0.8,
    ));
    g.both(tube(
        &[[0.985, 1.38, -0.34], [0.94, 2.09, -0.34]],
        0.05,
        4,
        8,
        P1,
        0.8,
    ));
    g.both(bx([0.06, 0.74, 0.4], [0.93, 1.72, 0.14], P1));
    g.add(bx([1.84, 0.76, 0.07], [0.0, 1.72, 0.31], P1));
    g.add(bx([1.3, 0.42, 0.02], [0.0, 1.78, 0.35], GLASS));
    // bed: tool boxes, wheel covers, chequer band
    g.add(bx([2.0, 0.1, 2.7], [0.0, 1.02, 1.72], METAL));
    g.both(zloft_with(
        &[
            [0.42, 0.86, 0.2, 0.5, 1.3, 7.0, 7.0, 0.5],
            [0.5, 0.86, 0.235, 0.46, 1.36, 8.0, 8.0, 0.5],
            [2.96, 0.86, 0.235, 0.52, 1.36, 8.0, 8.0, 0.5],
            [3.04, 0.86, 0.2, 0.56, 1.3, 7.0, 7.0, 0.5],
        ],
        n(30.0),
        n(30.0),
        P1,
        &shaped,
    ));
    for s in [-1.0, 1.0] {
        for z in [0.72, 2.55] {
            g.add(bx([0.02, 0.5, 0.5], [s * 1.1, 0.98, z], P3));
            g.add(bx([0.03, 0.05, 0.16], [s * 1.112, 1.0, z], CHROME));
        }
        for k in 0..6 {
            g.add(bx(
                [0.02, 0.085, 0.16],
                [s * 1.1, 1.26, 0.62 + f64::from(k) * 0.42],
                if k % 2 == 1 { P2 } else { STRIPE },
            ));
        }
        g.add(bx([0.1, 0.22, 0.06], [s * 0.98, 1.12, 3.05], LIGHT));
        g.add(bx([0.06, 0.3, 0.22], [s * 1.2, 1.66, -0.98], BLACK));
        g.add(bx([0.2, 0.035, 0.05], [s * 1.1, 1.56, -0.98], BLACK));
        g.add(bx([0.36, 0.06, 1.5], [s * 1.02, 0.42, -0.4], BLACK));
        g.add(bx([0.3, 0.18, 0.06], [s * 0.74, 0.98, -2.98], HEAD));
        g.add(bx([0.12, 0.18, 0.06], [s * 0.96, 0.98, -2.94], STRIPE));
    }
    // front: grille, push bar, winch
    g.add(bx([1.06, 0.34, 0.05], [0.0, 1.0, -2.99], BLACK));
    for k in 0..3 {
        g.add(bx(
            [1.0, 0.03, 0.04],
            [0.0, 0.9 + f64::from(k) * 0.1, -3.02],
            CHROME,
        ));
    }
    g.add(bx([2.12, 0.3, 0.3], [0.0, 0.58, -2.98], BLACK));
    g.both(tube(
        &[[0.42, 0.5, -3.14], [0.42, 1.16, -3.16], [0.4, 1.22, -3.1]],
        0.045,
        n(8.0),
        8,
        METAL,
        1.0,
    ));
    g.add(bx([0.9, 0.07, 0.07], [0.0, 1.17, -3.15], METAL));
    g.add(cyl(0.1, 0.1, 0.5, n(18.0), 'x', [0.0, 0.66, -3.06], METAL));
    g.both(bx([0.05, 0.26, 0.26], [0.28, 0.66, -3.06], P3));
    g.add(bx([0.3, 0.12, 0.05], [0.0, 0.62, -3.18], CHROME));
    // boom crane
    g.add(bx([0.9, 0.5, 0.7], [0.0, 1.3, 0.86], P2));
    g.add(cyl(
        0.17,
        0.17,
        0.74,
        n(22.0),
        'x',
        [0.0, 1.62, 0.74],
        METAL,
    ));
    g.both(bx([0.05, 0.5, 0.5], [0.4, 1.58, 0.76], P3));
    for (w, z0, y0, z1, y1, z) in [
        (0.3, 0.8, 1.5, 2.3, 1.94, P1),
        (0.21, 2.0, 1.86, 2.95, 2.13, METAL),
    ] {
        let l = f64::hypot(z1 - z0, y1 - y0);
        let a = -f64::atan2(y1 - y0, z1 - z0);
        g.add(bx_rot(
            [w, w * 1.1, l],
            [0.0, (y0 + y1) / 2.0, (z0 + z1) / 2.0],
            z,
            [a, 0.0, 0.0],
        ));
    }
    g.both(tube(
        &[[0.2, 1.18, 1.3], [0.17, 1.72, 2.0]],
        0.05,
        4,
        n(10.0),
        CHROME,
        1.0,
    ));
    g.both(tube(
        &[[0.62, 1.05, 2.9], [0.2, 1.96, 2.45]],
        0.045,
        4,
        n(10.0),
        P3,
        1.0,
    ));
    g.add(cyl(0.13, 0.13, 0.1, n(20.0), 'x', [0.0, 2.06, 2.95], METAL));
    g.both(bx([0.03, 0.32, 0.3], [0.08, 2.06, 2.93], P2));
    g.add(bx([1.9, 0.14, 0.16], [0.0, 0.56, 3.02], BLACK));
    g.add(bx([0.5, 0.12, 0.12], [0.0, 0.5, 3.1], CHROME));
    // beacons, work lamps
    g.add(bx([1.5, 0.06, 0.3], [0.0, 2.2, -0.3], BLACK));
    for s in [-1.0, 1.0] {
        g.add(bx([0.52, 0.13, 0.26], [s * 0.46, 2.28, -0.3], STRIPE));
    }
    g.add(bx([0.36, 0.09, 0.24], [0.0, 2.27, -0.3], HEAD));
    g.both(bx([0.2, 0.14, 0.08], [0.6, 2.22, 0.28], HEAD));
    g.add(bx([1.7, 0.3, 4.6], [0.0, 0.42, 0.2], BLACK));
    Model {
        arch: Some([zf, zr, r + 0.07]),
        body: g.merged(),
        wf: wheel(r, 0.33, q * 0.85, None),
        wr: wheel(r, 0.36, q * 0.85, None),
        eye: [-0.42, 1.82, -0.42],
        helm: steering(),
        wheel_at: [-0.42, 1.44, -0.9],
        ..Model::default()
    }
}

fn build_4x4(gt: bool, q: f64) -> Model {
    let mut g = Kit::default();
    let n = |v: f64| seg(v, q);
    let (r, width, zf, zr) = if gt {
        (0.345, 0.27, -1.38, 1.27)
    } else {
        (0.39, 0.26, -1.42, 1.38)
    };
    if gt {
        let arch = |p: &mut DVec3, _: f64| flare(p, [zf, zr], r, 0.6, 0.028, 0.4, 0.006);
        g.add(zloft_with(
            &[
                [-2.3, 0.0, 0.7, 0.22, 0.5, 3.0, 4.0, 0.5],
                [-2.22, 0.0, 0.84, 0.17, 0.58, 3.4, 5.0, 0.5],
                [-1.9, 0.0, 0.93, 0.14, 0.68, 3.4, 6.0, 0.55],
                [-1.4, 0.0, 0.97, 0.13, 0.76, 3.4, 6.0, 0.6],
                [-0.8, 0.0, 0.95, 0.12, 0.82, 3.8, 6.0, 0.62],
                [0.0, 0.0, 0.94, 0.12, 0.86, 4.0, 6.0, 0.62],
                [0.8, 0.0, 0.97, 0.12, 0.9, 3.8, 6.0, 0.64],
                [1.3, 0.0, 0.99, 0.13, 0.93, 3.4, 6.0, 0.64],
                [1.9, 0.0, 0.95, 0.18, 0.9, 3.4, 6.0, 0.62],
                [2.22, 0.0, 0.88, 0.24, 0.84, 3.6, 5.0, 0.6],
                [2.3, 0.0, 0.8, 0.3, 0.78, 3.6, 5.0, 0.6],
            ],
            n(96.0),
            n(72.0),
            P1,
            &Loft {
                modify: Some(&arch),
                ..Loft::default()
            },
        ));
        g.add(zloft(
            &[
                [-0.98, 0.0, 0.62, 0.72, 0.8, 3.0, 3.0, 0.4],
                [-0.6, 0.0, 0.7, 0.72, 1.02, 3.0, 3.0, 0.35],
                [-0.15, 0.0, 0.72, 0.72, 1.23, 3.0, 3.0, 0.3],
                [0.35, 0.0, 0.71, 0.72, 1.275, 3.0, 3.0, 0.3],
                [0.9, 0.0, 0.68, 0.72, 1.2, 3.0, 3.0, 0.3],
                [1.5, 0.0, 0.62, 0.75, 1.02, 3.0, 3.0, 0.35],
                [1.95, 0.0, 0.56, 0.8, 0.9, 3.0, 3.0, 0.4],
            ],
            n(50.0),
            n(44.0),
            GLASS,
        ));
        g.both(tube(
            &[
                [0.6, 0.8, -0.95],
                [0.665, 1.08, -0.45],
                [0.62, 1.25, 0.1],
                [0.61, 1.25, 0.5],
                [0.63, 1.1, 1.15],
                [0.58, 0.9, 1.85],
            ],
            0.028,
            n(30.0),
            7,
            P1,
            0.7,
        ));
        g.add(zloft(
            &[
                [-0.2, 0.0, 0.56, 1.2, 1.262, 2.4, 2.0, 0.5],
                [0.2, 0.0, 0.58, 1.22, 1.29, 2.4, 2.0, 0.5],
                [0.62, 0.0, 0.56, 1.2, 1.275, 2.4, 2.0, 0.5],
            ],
            n(12.0),
            n(24.0),
            P1,
        ));
        g.both(tube(
            &[[0.705, 0.84, 0.28], [0.66, 1.24, 0.22]],
            0.03,
            4,
            6,
            BLACK,
            0.6,
        ));
        for s in [-1.0, 1.0] {
            g.add(bx_rot(
                [0.34, 0.035, 0.06],
                [s * 0.62, 0.6, -2.205],
                HEAD,
                [0.0, -s * 0.42, s * 0.08],
            ));
            g.add(bx_rot(
                [0.4, 0.085, 0.05],
                [s * 0.62, 0.585, -2.18],
                BLACK,
                [0.0, -s * 0.42, s * 0.08],
            ));
        }
        g.add(bx([1.5, 0.05, 0.03], [0.0, 0.76, 2.29], LIGHT));
        g.add(bx([1.2, 0.16, 0.06], [0.0, 0.32, -2.28], BLACK));
        g.add(bx([1.5, 0.1, 0.12], [0.0, 0.2, 2.24], CARBON));
        g.add(wing(
            &[
                [-0.86, 1.95, 1.18, 0.3, 7.0],
                [0.0, 1.95, 1.2, 0.3, 7.0],
                [0.86, 1.95, 1.18, 0.3, 7.0],
            ],
            0.1,
            n(10.0),
            CARBON,
            0.09,
        ));
        g.both(bx([0.02, 0.3, 0.12], [0.5, 1.05, 2.05], CARBON));
        g.both(bx([0.05, 0.1, 0.16], [0.98, 0.92, -0.52], P1));
        g.both(tube(
            &[[0.45, 0.3, 2.2], [0.45, 0.3, 2.34]],
            0.05,
            2,
            12,
            CHROME,
            1.0,
        ));
        g.add(bx([0.9, 0.1, 0.16], [0.0, 1.33, 0.3], HEAD));
        for s in [-1.0, 1.0] {
            g.add(bx([0.16, 0.11, 0.17], [s * 0.3, 1.335, 0.3], STRIPE));
        }
    } else {
        let arch = |p: &mut DVec3, _: f64| flare(p, [zf, zr], r, 0.6, 0.05, 0.46, 0.004);
        g.add(zloft_with(
            &[
                [-2.36, 0.0, 0.86, 0.46, 0.92, 5.0, 6.0, 0.5],
                [-2.25, 0.0, 0.95, 0.42, 1.06, 6.0, 6.0, 0.55],
                [-1.3, 0.0, 0.98, 0.4, 1.12, 6.0, 6.0, 0.6],
                [-0.7, 0.0, 0.98, 0.38, 1.14, 6.0, 6.0, 0.6],
                [0.5, 0.0, 0.98, 0.38, 1.14, 6.0, 6.0, 0.6],
                [2.2, 0.0, 0.97, 0.42, 1.12, 6.0, 6.0, 0.6],
                [2.36, 0.0, 0.92, 0.46, 1.06, 6.0, 6.0, 0.6],
            ],
            n(70.0),
            n(60.0),
            P1,
            &Loft {
                modify: Some(&arch),
                ..Loft::default()
            },
        ));
        g.add(zloft(
            &[
                [-1.0, 0.0, 0.8, 1.05, 1.12, 5.0, 5.0, 0.4],
                [-0.55, 0.0, 0.82, 1.05, 1.72, 5.0, 5.0, 0.3],
                [-0.2, 0.0, 0.82, 1.05, 1.83, 5.0, 5.0, 0.3],
                [1.4, 0.0, 0.82, 1.05, 1.83, 5.0, 5.0, 0.3],
                [2.0, 0.0, 0.8, 1.05, 1.76, 5.0, 5.0, 0.3],
                [2.2, 0.0, 0.8, 1.05, 1.12, 5.0, 5.0, 0.4],
            ],
            n(30.0),
            n(40.0),
            GLASS,
        ));
        g.add(bx([1.58, 0.05, 1.9], [0.0, 1.85, 0.7], P1));
        for z in [-0.5, 0.42, 1.3] {
            let back = if z < 0.0 { 0.42 } else { 0.0 };
            let fwd = if z < 0.0 { 0.3 } else { 0.0 };
            g.both(tube(
                &[[0.83, 1.1, z - back], [0.8, 1.83, z + fwd]],
                0.045,
                4,
                6,
                P1,
                0.6,
            ));
        }
        g.add(bx([1.5, 0.07, 0.07], [0.0, 1.94, 0.0], BLACK));
        g.add(bx([1.5, 0.07, 0.07], [0.0, 1.94, 1.2], BLACK));
        g.add(bx([1.1, 0.11, 0.2], [0.0, 1.98, 0.1], STRIPE));
        for s in [-1.0, 1.0] {
            g.add(bx([0.32, 0.16, 0.05], [s * 0.7, 0.88, -2.33], HEAD));
            g.add(bx([0.12, 0.3, 0.05], [s * 0.84, 0.86, 2.36], LIGHT));
            g.add(bx([0.2, 0.16, 0.1], [s * 1.05, 1.24, -0.62], BLACK));
        }
        g.add(bx([1.86, 0.2, 0.16], [0.0, 0.5, -2.38], BLACK));
        g.add(bx([1.86, 0.2, 0.16], [0.0, 0.5, 2.38], BLACK));
        g.both(bx([0.12, 0.07, 1.7], [0.98, 0.42, 0.0], BLACK));
        g.add(cyl(0.36, 0.36, 0.22, 22, 'z', [0.0, 0.98, 2.46], RUB));
    }
    g.add(bx([1.3, 0.3, 3.6], [0.0, 0.32, 0.0], BLACK));
    Model {
        arch: Some([zf, zr, r + 0.055]),
        body: g.merged(),
        wf: wheel(r, width, q * 0.8, None),
        wr: wheel(r, width + if gt { 0.05 } else { 0.0 }, q * 0.8, None),
        eye: if gt {
            [-0.36, 1.1, 0.18]
        } else {
            [-0.38, 1.55, 0.12]
        },
        helm: steering(),
        wheel_at: if gt {
            [-0.36, 0.86, -0.28]
        } else {
            [-0.38, 1.22, -0.32]
        },
        ..Model::default()
    }
}

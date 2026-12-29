//! Road and hypercar bodies (`roadcars.js`): lofted shells plus a projected
//! drawing atlas for glass, lamps and panel lines.

use std::f64::consts::PI;

use f1_core::vehicles::VehicleDef;

use crate::carmodel::{
    bx, bx_rot, luminance, mirror, plate, seg, steering, tube, wheel, wing, zloft, zloft_with,
    zone, zone_id::*, Axis, Kit, Model, Parts, Rim,
};
use crate::designs::DESIGNS;
use crate::geom::{circle, cylinder, merge, torus, v3, DVec3, Geo, Loft};
use crate::offcars::mud_wheel;
use crate::paint::{Canvas, Image, TextAlign, TextBaseline};

/// Loft stations of one road car. `body` and `gh` (greenhouse) rows are
/// `[z, cx, half width, y bottom, y top, top exp, bottom exp, widest height]`.
#[derive(Debug)]
pub struct Design {
    pub col: [&'static str; 3],
    pub z: [f64; 2],
    pub eye: [f64; 3],
    pub rim: Rim,
    /// Brake caliper colour.
    pub cal: &'static str,
    /// Tyre widths front and rear.
    pub ty: [f64; 2],
    pub lm: bool,
    pub plain: bool,
    pub body: &'static [[f64; 8]],
    pub gh: &'static [[f64; 8]],
    pub fen: f64,
    pub dip: f64,
    /// Side window outline `[z, y]`.
    pub win: &'static [[f64; 2]],
    pub ws: [f64; 4],
    pub rg: Option<[f64; 4]>,
    pub doors: &'static [[f64; 2]],
    pub face: &'static str,
    pub rear: &'static str,
    pub spoiler: &'static str,
    pub hood: u8,
    /// Exhausts `[x, y, radius]`.
    pub ex: &'static [[f64; 3]],
    pub scoop: Option<[f64; 2]>,
    /// Roof sensor `[z, y]`.
    pub pod: Option<[f64; 2]>,
    pub deck: bool,
    pub slat: bool,
    pub louver: bool,
}

pub fn design(id: &str) -> Option<&'static Design> {
    DESIGNS.iter().find(|d| d.0 == id).map(|d| &d.1)
}

fn g2(a: f64, s: f64) -> f64 {
    (-(a * a) / (s * s)).exp()
}

/// The body, wheels, interior and extras of the design `id`.
pub fn build_design(id: &str, d: &VehicleDef, q: f64) -> Model {
    let ds = design(id).expect("known design");
    let mut g = Kit::default();
    let n = |v: f64| seg(v, q);
    let (zf, zr, r, hx) = (-d.a, d.b, d.rw, d.tf / 2.0);
    let _ = hx;
    let modify = |p: &mut DVec3, _l: f64| {
        let s = crate::geom::sign(p.x);
        let x = p.x.abs();
        for (z, k) in [(zf, 1.0), (zr, 1.12)] {
            let dz = p.z - z;
            let dy = p.y - r;
            let rad = dz.hypot(dy);
            if x > 0.55 {
                p.x += s * 0.03 * g2(rad - r - 0.07, 0.1) * if ds.lm { 0.3 } else { 1.0 };
            }
            if p.y > 0.4 {
                p.y += ds.fen * k * g2(dz, 0.5) * g2(x - 0.74, 0.2);
            }
        }
        if p.z < -0.7 && p.y > 0.4 {
            p.y -= ds.dip * g2(x, 0.42) * ((-0.7 - p.z) * 2.0).min(1.0);
        }
        if let Some([z, y]) = ds.scoop {
            if p.y > 0.35 && p.y < 0.8 && x > 0.7 {
                let t = g2(p.z - z + 0.55, 0.42) * g2(p.y - y, 0.13);
                p.x -= s * 0.1 * t;
            }
        }
        if ds.lm && p.y > 0.3 {
            let inside = if p.z > -1.2 && p.z < 1.0 { 1.0 } else { 0.0 };
            p.y -= 0.13 * g2(x - 0.62, 0.13) * inside * g2(p.z + 0.1, 0.9);
        }
    };
    let shaped = Loft {
        modify: Some(&modify),
        ..Loft::default()
    };
    g.add(zloft_with(ds.body, n(120.0), n(92.0), P1, &shaped));
    g.add(zloft(ds.gh, n(64.0), n(60.0), P1));
    // wheel arch lips, inner housings, calipers
    for (z, _w, t) in [(zf, ds.ty[0], d.tf), (zr, ds.ty[1], d.tr)] {
        let ar = r + 0.034;
        let pts: Vec<[f64; 3]> = (0..=12)
            .map(|i| {
                let a = -0.25 + f64::from(i) / 12.0 * 3.64;
                [0.9, r - 0.012 + a.sin() * ar, z + a.cos() * ar]
            })
            .collect();
        let mut tris: Vec<DVec3> = Vec::new();
        for i in 0..pts.len() - 1 {
            let a = v3(0.5, pts[i][1], pts[i][2]);
            let b = v3(0.9, pts[i][1], pts[i][2]);
            let c = v3(0.5, pts[i + 1][1], pts[i + 1][2]);
            let e = v3(0.9, pts[i + 1][1], pts[i + 1][2]);
            tris.extend([a, b, c, b, e, c]);
        }
        for f in 0..2 {
            let mut o = crate::geom::flat(&tris);
            if f == 1 {
                crate::geom::flip(&mut o);
            }
            let mut h = Geo::from_positions(o);
            h.compute_vertex_normals();
            g.both(zone(h, BLACK));
        }
        let mut disc = circle(ar + 0.02, 24);
        disc.rotate_y(PI / 2.0).translate(0.505, r - 0.012, z);
        g.both(zone(disc, BLACK));
        let mut c = torus(ds.rim.rim * 0.7, 0.042, n(8.0), n(10.0), 1.1);
        c.rotate_y(PI / 2.0);
        c.scale(1.4, 1.0, 1.0);
        c.rotate_x(if z < 0.0 { -0.5 } else { 2.6 });
        c.translate(t / 2.0 - 0.015, r, z);
        g.both(zone(c, HEL));
    }
    let (z0, e) = (ds.z[0], ds.z[1]);
    g.add(if ds.lm {
        bx([1.0, 0.14, 3.2], [0.0, 0.17, 0.1], BLACK)
    } else {
        bx([1.0, 0.3, e - z0 - 0.5], [0.0, 0.3, 0.0], BLACK)
    });
    // splitter, side skirts, diffuser
    let mut splitter = plate(
        &[
            [-0.86, z0 + 0.22],
            [-0.7, z0 - 0.03],
            [-0.3, z0 - 0.06],
            [0.3, z0 - 0.06],
            [0.7, z0 - 0.03],
            [0.86, z0 + 0.22],
            [0.8, z0 + 0.5],
            [-0.8, z0 + 0.5],
        ],
        0.018,
        CARBON,
        Axis::Y,
    );
    splitter.translate(
        0.0,
        if ds.lm {
            0.06
        } else if ds.plain {
            0.175
        } else {
            0.135
        },
        if ds.plain { 0.12 } else { 0.07 },
    );
    g.add(splitter);
    g.both(bx(
        [0.06, 0.07, zr - zf - 2.0 * r - 0.1],
        [
            0.885 * (ds.body[4][2] / 0.95),
            if ds.lm { 0.065 } else { 0.155 },
            (zf + zr) / 2.0,
        ],
        CARBON,
    ));
    g.add(bx_rot(
        [1.36, 0.05, 0.34],
        [0.0, if ds.lm { 0.18 } else { 0.235 }, e - 0.24],
        CARBON,
        [-0.28, 0.0, 0.0],
    ));
    if !ds.plain {
        for x in [-0.5, -0.3, -0.1, 0.1, 0.3, 0.5] {
            g.add(bx_rot(
                [0.012, 0.11, 0.34],
                [x, if ds.lm { 0.14 } else { 0.22 }, e - 0.24],
                CARBON,
                [-0.2, 0.0, 0.0],
            ));
        }
    }
    // exhausts, mirrors
    for &[x, y, rr] in ds.ex {
        g.add(tube(
            &[[x, y, e - 0.2], [x, y, e + 0.012]],
            rr,
            2,
            n(20.0),
            CHROME,
            1.0,
        ));
        let mut c = circle(rr * 0.86, n(20.0));
        c.translate(x, y, e + 0.0135);
        g.add(zone(c, BLACK));
    }
    let mz = if ds.lm { -1.28 } else { ds.win[0][0] + 0.24 };
    let my = if ds.lm { 0.84 } else { ds.win[0][1] + 0.04 };
    let mw = if ds.lm { 0.62 } else { ds.body[4][2] };
    {
        let (z, y, w) = (mz, my, mw);
        g.both(zloft_with(
            &[
                [z - 0.1, w + 0.1, 0.02, y, y + 0.05, 2.6, 2.6, 0.5],
                [
                    z - 0.06,
                    w + 0.1,
                    0.095,
                    y - 0.035,
                    y + 0.085,
                    3.0,
                    3.0,
                    0.5,
                ],
                [z + 0.05, w + 0.1, 0.1, y - 0.035, y + 0.09, 3.4, 3.4, 0.5],
            ],
            n(7.0),
            n(20.0),
            P2,
            &Loft {
                cap_b: false,
                ..Loft::default()
            },
        ));
        g.both(bx(
            [0.17, 0.095, 0.004],
            [w + 0.1, y + 0.025, z + 0.05],
            CHROME,
        ));
        let stalk = if ds.lm {
            [[w + 0.1, y - 0.2, z + 0.02], [w + 0.1, y - 0.03, z]]
        } else {
            [[w - 0.1, y - 0.02, z + 0.02], [w + 0.03, y, z]]
        };
        g.both(tube(&stalk, 0.014, 3, 6, BLACK, 0.7));
    }
    if let Some([z, y]) = ds.pod {
        // roof sensor
        g.add(zloft(
            &[
                [z - 0.2, 0.0, 0.05, y - 0.03, y + 0.005, 2.6, 3.0, 0.5],
                [z - 0.1, 0.0, 0.12, y - 0.03, y + 0.045, 2.6, 3.0, 0.5],
                [z + 0.12, 0.0, 0.13, y - 0.04, y + 0.05, 2.6, 3.0, 0.5],
                [z + 0.3, 0.0, 0.06, y - 0.05, y + 0.01, 2.6, 3.0, 0.5],
            ],
            n(14.0),
            n(24.0),
            P2,
        ));
    }
    spoiler(&mut g, ds, (zf, zr, r), q);
    let inner = interior(ds, n);
    let wt = |w: f64, front: bool| {
        if ds.spoiler == "rally" {
            mud_wheel(r, w, q, Some(&ds.rim))
        } else {
            let _ = front;
            wheel(r, w, q, Some(&ds.rim))
        }
    };
    let hi = ds.body[9][4]
        + if matches!(ds.spoiler, "swan" | "race" | "twin") {
            0.2
        } else {
            0.06
        };
    let parts = Parts {
        mir_l: [
            -mw - 0.3,
            -mw + 0.005,
            my - 0.12,
            my + 0.14,
            mz - 0.16,
            mz + 0.1,
        ],
        mir_r: [
            mw - 0.005,
            mw + 0.3,
            my - 0.12,
            my + 0.14,
            mz - 0.16,
            mz + 0.1,
        ],
        wing: if matches!(ds.spoiler, "lip" | "none") {
            None
        } else {
            Some([-1.1, 1.1, hi, 2.0, e - 0.66, e + 0.4])
        },
    };
    let winglet = (ds.spoiler == "fins").then(|| {
        let a = plate(
            &[[0.0, -0.62], [0.98, 0.22], [1.02, 0.5], [0.0, 0.52]],
            0.026,
            P1,
            Axis::Y,
        );
        let mut b = plate(
            &[[0.9, 0.16], [1.0, 0.24], [1.05, 0.53], [0.96, 0.53]],
            0.034,
            P3,
            Axis::Y,
        );
        b.translate(0.0, 0.004, 0.0);
        let c = plate(
            &[[0.02, 0.54], [0.96, 0.53], [0.94, 0.64], [0.02, 0.68]],
            0.016,
            CARBON,
            Axis::Y,
        );
        merge([a, b, c])
    });
    let [ex, ey, ez] = ds.eye;
    Model {
        winglet,
        parts: Some(parts),
        inner: Some(inner),
        lm: ds.lm,
        arch: Some([zf, zr, r + 0.034]),
        body: g.merged(),
        wf: wt(ds.ty[0], true),
        wr: wt(ds.ty[1], false),
        eye: ds.eye,
        helm: steering(),
        cab: Some([ds.ws[0] + 0.16, ds.rg.map_or(1.0, |v| v[0] + 0.2), 0.7]),
        wheel_at: [ex, ey - 0.3, ez - 0.4],
        hp: Some([0.0; 3]),
        ..Model::default()
    }
}

/// Dashboard, seats and pillars for the cockpit view.
fn interior(ds: &Design, n: impl Fn(f64) -> usize) -> Geo {
    let mut i = Kit::default();
    let [ex, ey, ez] = ds.eye;
    let bz = ds.ws[0] + 0.3;
    i.add(zloft(
        &[
            [bz - 0.22, 0.0, 0.6, ey - 0.46, ey - 0.215, 3.0, 3.0, 0.5],
            [ez - 0.66, 0.0, 0.68, ey - 0.55, ey - 0.175, 3.0, 3.0, 0.5],
            [ez - 0.56, 0.0, 0.69, ey - 0.6, ey - 0.21, 3.0, 3.0, 0.5],
        ],
        n(8.0),
        n(34.0),
        BLACK,
    ));
    i.add(zloft(
        &[
            [ez - 0.64, ex, 0.16, ey - 0.24, ey - 0.135, 3.0, 2.0, 0.4],
            [ez - 0.52, ex, 0.17, ey - 0.25, ey - 0.125, 3.0, 2.0, 0.4],
        ],
        3,
        n(20.0),
        BLACK,
    ));
    i.add(bx(
        [0.24, 0.075, 0.01],
        [ex, ey - 0.185, ez - 0.515],
        SCREEN,
    ));
    i.add(bx([0.3, 0.13, 0.02], [0.0, ey - 0.27, ez - 0.53], SCREEN));
    let seats: &[f64] = if ds.lm { &[0.0] } else { &[-1.0, 1.0] };
    for &s in seats {
        let x = if ds.lm { ex } else { s * 0.37 };
        i.add(zloft(
            &[
                [ez + 0.06, x, 0.2, ey - 0.92, ey - 0.72, 3.0, 3.0, 0.5],
                [ez + 0.2, x, 0.23, ey - 0.9, ey - 0.3, 3.0, 3.0, 0.5],
                [ez + 0.3, x, 0.2, ey - 0.7, ey + 0.06, 3.0, 3.0, 0.5],
            ],
            6,
            n(18.0),
            BLACK,
        ));
    }
    if !ds.lm {
        for s in [-1.0, 1.0] {
            i.add(bx(
                [0.06, 0.34, 1.5],
                [s * 0.73, ey - 0.36, ez - 0.1],
                BLACK,
            ));
            i.add(bx([0.04, 0.03, 1.3], [s * 0.7, ey - 0.19, ez - 0.1], P2));
        }
    }
    for s in [-1.0, 1.0] {
        i.add(tube(
            &[
                [s * 0.57, ey - 0.16, ds.ws[0] + 0.24],
                [s * 0.575, ey + 0.1, ez - 0.32],
                [s * 0.52, ey + 0.19, ez + 0.05],
            ],
            0.026,
            8,
            6,
            BLACK,
            1.0,
        ));
    }
    i.add(bx([1.1, 0.02, 0.9], [0.0, ey + 0.235, ez + 0.3], BLACK));
    i.add(bx([1.3, 0.02, 2.2], [0.0, 0.3, ez], BLACK));
    i.add(bx([0.2, 0.055, 0.03], [0.0, ey + 0.15, ez - 0.3], CHROME));
    i.merged()
}

fn spoiler(g: &mut Kit, ds: &Design, (zf, zr, r): (f64, f64, f64), q: f64) {
    let n = |v: f64| seg(v, q);
    let e = ds.z[1];
    let y9 = ds.body[9][4];
    let zplate = |pts: &[[f64; 2]], th: f64, z: u8, x: f64| {
        let mut p = plate(pts, th, z, Axis::X);
        p.translate(x, 0.0, 0.0);
        p
    };
    match ds.spoiler {
        "duck" => g.add(wing(
            &[
                [-0.72, e - 0.24, y9 + 0.015, 0.24, 15.0],
                [0.0, e - 0.22, y9 + 0.045, 0.24, 17.0],
                [0.72, e - 0.24, y9 + 0.015, 0.24, 15.0],
            ],
            0.08,
            n(16.0),
            CARBON,
            -0.02,
        )),
        "lip" => g.add(wing(
            &[
                [-0.7, e - 0.2, y9 + 0.02, 0.14, 14.0],
                [0.0, e - 0.17, y9 + 0.035, 0.14, 16.0],
                [0.7, e - 0.2, y9 + 0.02, 0.14, 14.0],
            ],
            0.1,
            n(14.0),
            CARBON,
            -0.02,
        )),
        "active" => {
            g.add(wing(
                &[
                    [-0.62, e - 0.3, y9 + 0.12, 0.24, 9.0],
                    [0.62, e - 0.3, y9 + 0.12, 0.24, 9.0],
                ],
                0.1,
                n(8.0),
                CARBON,
                0.09,
            ));
            g.both(bx([0.05, 0.16, 0.1], [0.3, y9 + 0.05, e - 0.2], BLACK));
        }
        "fins" => {
            let fin = |p: &[[f64; 2]], t: f64, z: u8| {
                let mut s = plate(p, t, z, Axis::X);
                s.translate(0.0, -0.84, 0.0)
                    .rotate_z(-0.34)
                    .translate(0.76, 0.84, 0.0);
                s
            };
            g.both(fin(
                &[
                    [e - 0.82, 0.8],
                    [e - 0.2, 0.78],
                    [e + 0.07, 1.2],
                    [e - 0.17, 1.215],
                ],
                0.018,
                P1,
            ));
            g.both(fin(
                &[
                    [e - 0.115, 0.92],
                    [e - 0.06, 0.92],
                    [e + 0.1, 1.19],
                    [e + 0.045, 1.2],
                ],
                0.024,
                P3,
            ));
            g.add(wing(
                &[
                    [-0.66, e - 0.16, y9 + 0.02, 0.16, 16.0],
                    [0.0, e - 0.13, y9 + 0.04, 0.16, 18.0],
                    [0.66, e - 0.16, y9 + 0.02, 0.16, 16.0],
                ],
                0.1,
                n(14.0),
                CARBON,
                -0.02,
            ));
        }
        "rally" => {
            // two-element rear wing, roof scoop, lamp pod, mud flaps, skid plate
            g.add(wing(
                &[
                    [-0.84, e - 0.42, 1.66, 0.34, 8.0],
                    [0.0, e - 0.44, 1.69, 0.36, 10.0],
                    [0.84, e - 0.42, 1.66, 0.34, 8.0],
                ],
                0.09,
                n(18.0),
                P1,
                0.09,
            ));
            g.add(wing(
                &[
                    [-0.84, e - 0.14, 1.51, 0.24, 16.0],
                    [0.84, e - 0.14, 1.51, 0.24, 16.0],
                ],
                0.09,
                n(8.0),
                P3,
                0.09,
            ));
            g.both(zplate(
                &[
                    [e - 0.46, 1.36],
                    [e + 0.06, 1.40],
                    [e + 0.1, 1.72],
                    [e - 0.16, 1.77],
                    [e - 0.46, 1.68],
                ],
                0.014,
                P2,
                0.845,
            ));
            g.both(tube(
                &[
                    [0.36, 1.36, e - 0.78],
                    [0.37, 1.5, e - 0.56],
                    [0.37, 1.65, e - 0.32],
                ],
                0.022,
                6,
                7,
                CARBON,
                2.6,
            ));
            g.add(zloft(
                &[
                    [-0.16, 0.0, 0.15, 1.50, 1.54, 4.0, 3.0, 0.5],
                    [-0.14, 0.0, 0.18, 1.49, 1.63, 4.0, 3.0, 0.5],
                    [0.22, 0.0, 0.16, 1.5, 1.6, 4.0, 3.0, 0.5],
                    [0.5, 0.0, 0.09, 1.5, 1.545, 4.0, 3.0, 0.5],
                ],
                n(10.0),
                n(20.0),
                P2,
            ));
            g.add(bx([0.29, 0.085, 0.012], [0.0, 1.565, -0.166], BLACK));
            let z0 = ds.z[0];
            g.add(zloft(
                &[
                    [z0 - 0.1, 0.0, 0.54, 0.80, 0.90, 5.0, 4.0, 0.5],
                    [z0 - 0.06, 0.0, 0.6, 0.74, 0.98, 5.0, 4.0, 0.5],
                    [z0 + 0.34, 0.0, 0.5, 0.8, 0.99, 4.0, 4.0, 0.5],
                ],
                n(8.0),
                n(30.0),
                P2,
            ));
            for x in [-0.42, -0.14, 0.14, 0.42] {
                let mut a = cylinder(0.108, 0.108, 0.06, n(22.0));
                a.rotate_x(PI / 2.0).translate(x, 0.86, z0 - 0.1);
                g.add(zone(a, BLACK));
                let mut b = cylinder(0.094, 0.094, 0.014, n(22.0));
                b.rotate_x(PI / 2.0).translate(x, 0.86, z0 - 0.135);
                g.add(zone(b, HEAD));
            }
            for z in [zf, zr] {
                g.both(bx_rot(
                    [0.27, 0.36, 0.012],
                    [0.80, 0.27, z + r + 0.09],
                    P3,
                    [-0.1, 0.0, 0.0],
                ));
            }
            g.add(bx_rot(
                [1.3, 0.03, 0.72],
                [0.0, 0.22, z0 + 0.3],
                METAL,
                [0.16, 0.0, 0.0],
            ));
            g.both(bx([0.07, 0.11, 1.62], [0.90, 0.27, 0.0], CARBON));
            g.both(tube(
                &[
                    [0.56, 0.4, -0.45],
                    [0.62, 1.18, -0.36],
                    [0.57, 1.46, 0.0],
                    [0.57, 1.46, 0.62],
                    [0.56, 0.9, 1.35],
                ],
                0.022,
                n(22.0),
                7,
                METAL,
                1.0,
            ));
            g.add(tube(
                &[[0.3, 1.5, 1.0], [0.33, 1.95, 1.2]],
                0.006,
                3,
                5,
                BLACK,
                1.0,
            ));
        }
        "swan" => {
            g.add(wing(
                &[
                    [-0.88, e - 0.34, 1.31, 0.3, 8.0],
                    [0.0, e - 0.36, 1.33, 0.32, 9.0],
                    [0.88, e - 0.34, 1.31, 0.3, 8.0],
                ],
                0.11,
                n(18.0),
                CARBON,
                0.09,
            ));
            g.add(wing(
                &[
                    [-0.88, e - 0.06, 1.345, 0.15, 26.0],
                    [0.88, e - 0.06, 1.345, 0.15, 26.0],
                ],
                0.1,
                n(8.0),
                P3,
                0.09,
            ));
            g.both(zplate(
                &[
                    [e - 0.42, 1.2],
                    [e + 0.1, 1.24],
                    [e + 0.12, 1.46],
                    [e - 0.2, 1.44],
                    [e - 0.42, 1.36],
                ],
                0.01,
                CARBON,
                0.885,
            ));
            g.both(tube(
                &[
                    [0.42, 0.9, e - 0.62],
                    [0.42, 1.2, e - 0.55],
                    [0.42, 1.42, e - 0.38],
                    [0.42, 1.36, e - 0.22],
                ],
                0.018,
                n(14.0),
                7,
                CARBON,
                2.6,
            ));
        }
        "twin" => {
            g.add(wing(
                &[
                    [-0.96, e - 0.3, 1.06, 0.3, 5.0],
                    [-0.4, e - 0.4, 1.09, 0.34, 7.0],
                    [0.0, e - 0.43, 1.1, 0.35, 8.0],
                    [0.4, e - 0.4, 1.09, 0.34, 7.0],
                    [0.96, e - 0.3, 1.06, 0.3, 5.0],
                ],
                0.1,
                n(26.0),
                CARBON,
                0.09,
            ));
            g.add(wing(
                &[
                    [-0.96, e - 0.02, 1.12, 0.13, 24.0],
                    [0.0, e - 0.1, 1.15, 0.14, 26.0],
                    [0.96, e - 0.02, 1.12, 0.13, 24.0],
                ],
                0.1,
                n(14.0),
                P3,
                0.09,
            ));
            g.both(zplate(
                &[
                    [e - 0.42, 0.9],
                    [e - 0.3, 0.84],
                    [e + 0.13, 0.98],
                    [e + 0.15, 1.2],
                    [e - 0.34, 1.13],
                ],
                0.012,
                P2,
                0.965,
            ));
            g.both(tube(
                &[
                    [0.34, 0.72, e - 0.62],
                    [0.36, 0.92, e - 0.5],
                    [0.37, 1.07, e - 0.3],
                ],
                0.02,
                n(12.0),
                8,
                CARBON,
                3.2,
            ));
            g.add(zplate(
                &[
                    [0.3, 1.07],
                    [0.7, 1.13],
                    [1.5, 1.12],
                    [2.3, 1.04],
                    [2.36, 0.78],
                    [1.4, 0.86],
                ],
                0.01,
                P1,
                0.005,
            ));
            let mut p = plate(
                &[[-2.2, 0.3], [-1.95, 0.42], [-1.9, 0.24], [-2.16, 0.16]],
                0.012,
                P3,
                Axis::X,
            );
            p.translate(0.99, 0.0, 0.06);
            g.both(p);
        }
        "race" => {
            g.add(wing(
                &[
                    [-0.92, e - 0.34, 0.985, 0.32, 6.0],
                    [0.0, e - 0.36, 0.995, 0.33, 7.0],
                    [0.92, e - 0.34, 0.985, 0.32, 6.0],
                ],
                0.1,
                n(18.0),
                CARBON,
                0.09,
            ));
            g.add(wing(
                &[
                    [-0.92, e - 0.05, 1.02, 0.14, 24.0],
                    [0.92, e - 0.05, 1.02, 0.14, 24.0],
                ],
                0.1,
                n(8.0),
                P2,
                0.09,
            ));
            g.both(zplate(
                &[
                    [e - 0.5, 0.52],
                    [e + 0.1, 0.55],
                    [e + 0.1, 1.09],
                    [e - 0.5, 1.06],
                ],
                0.012,
                P2,
                0.93,
            ));
            g.both(tube(
                &[
                    [0.2, 0.55, e - 0.5],
                    [0.2, 0.8, e - 0.42],
                    [0.2, 1.08, e - 0.32],
                    [0.2, 1.02, e - 0.2],
                ],
                0.016,
                n(12.0),
                7,
                CARBON,
                3.0,
            ));
            g.add(zplate(
                &[
                    [0.5, 0.98],
                    [0.9, 1.05],
                    [e - 0.4, 1.0],
                    [e - 0.36, 0.56],
                    [1.4, 0.7],
                ],
                0.01,
                P1,
                0.005,
            ));
        }
        _ => {}
    }
    let _ = mirror;
}

// ---------------------------------------------------------------- atlas

const GL: &str = "#07090b";
const RED: &str = "#ff0000";
const LW: &str = "#00ff00";
const LR: &str = "#0000ff";
const SEAM: &str = "rgba(4,5,6,.82)";
const DK: &str = "#0b0c0e";
const TAIL: &str = "#ff4436";

type P = [f64; 2];

#[derive(Clone, Copy)]
enum View {
    Side,
    Front,
    Rear,
    Top,
}

/// Colour canvas `a` and mask canvas `m` (R glass, G white lamp, B red lamp).
struct Draw {
    a: Canvas,
    m: Canvas,
    k: f64,
    /// An own paint's colours: lettering in them is kept readable.
    own: Option<[String; 3]>,
}

fn path(c: &mut Canvas, p: &[P], close: bool, smooth: bool) {
    c.begin_path();
    if smooth {
        let n = p.len();
        c.move_to((p[n - 1][0] + p[0][0]) / 2.0, (p[n - 1][1] + p[0][1]) / 2.0);
        for i in 0..n {
            let q = p[(i + 1) % n];
            c.quadratic_curve_to(
                p[i][0],
                p[i][1],
                (p[i][0] + q[0]) / 2.0,
                (p[i][1] + q[1]) / 2.0,
            );
        }
    } else {
        for (i, q) in p.iter().enumerate() {
            if i == 0 {
                c.move_to(q[0], q[1]);
            } else {
                c.line_to(q[0], q[1]);
            }
        }
    }
    if close {
        c.close_path();
    }
}

/// Mirror a polygon across the centre line.
fn sx(p: &[P], s: f64) -> Vec<P> {
    p.iter().map(|&[x, y]| [x * s, y]).collect()
}

const SIDES: [f64; 2] = [-1.0, 1.0];

impl Draw {
    fn view(&mut self, v: View, f: impl FnOnce(&mut Draw)) {
        let k = self.k;
        for c in [&mut self.a, &mut self.m] {
            c.save();
            let (clip, t) = match v {
                View::Side => (
                    [0.0, 0.0, 2048.0, 638.0],
                    [400.0, 0.0, 0.0, -400.0, 1024.0, 630.0],
                ),
                View::Front => (
                    [0.0, 642.0, 806.0, 512.0],
                    [360.0, 0.0, 0.0, -360.0, 400.0, 1152.0],
                ),
                View::Rear => (
                    [812.0, 642.0, 820.0, 512.0],
                    [-360.0, 0.0, 0.0, -360.0, 1224.0, 1152.0],
                ),
                View::Top => (
                    [0.0, 1160.0, 2048.0, 888.0],
                    [400.0, 0.0, 0.0, 400.0, 1024.0, 1600.0],
                ),
            };
            c.begin_path();
            c.rect(clip[0] * k, clip[1] * k, clip[2] * k, clip[3] * k);
            c.clip();
            c.set_transform(t.map(|v| v * k));
        }
        f(self);
        self.a.restore();
        self.m.restore();
    }

    /// Fill a polygon with a colour and a mask value.
    fn fill(&mut self, p: &[P], col: &str, mask: Option<&str>, smooth: bool) {
        path(&mut self.a, p, true, smooth);
        self.a.fill_style(col);
        self.a.fill();
        path(&mut self.m, p, true, smooth);
        self.m.fill_style(mask.unwrap_or("#000"));
        self.m.fill();
    }

    fn line(&mut self, p: &[P], w: f64, col: &str, mask: Option<&str>, close: bool) {
        self.line_smooth(p, w, col, mask, close, false);
    }

    fn line_smooth(
        &mut self,
        p: &[P],
        w: f64,
        col: &str,
        mask: Option<&str>,
        close: bool,
        smooth: bool,
    ) {
        for (c, col) in [(&mut self.a, Some(col)), (&mut self.m, mask)] {
            let Some(col) = col else { continue };
            path(c, p, close, smooth);
            c.stroke_style(col);
            c.line_width(w);
            c.round_joins();
            c.stroke();
        }
    }

    /// A honeycomb intake grille.
    fn mesh(&mut self, p: &[P], st: f64, smooth: bool) {
        self.fill(p, "#08090a", Some("#200000"), smooth);
        let a = &mut self.a;
        a.save();
        path(a, p, true, smooth);
        a.clip();
        a.stroke_style("rgba(70,74,78,.75)");
        a.line_width(0.005);
        let lo = |k: usize| p.iter().map(|q| q[k]).fold(f64::INFINITY, f64::min);
        let hi = |k: usize| p.iter().map(|q| q[k]).fold(f64::NEG_INFINITY, f64::max);
        let (x0, x1, y0, y1) = (lo(0), hi(0), lo(1), hi(1));
        let mut y = y0;
        while y < y1 + st {
            let o = crate::geom::js_round((y - y0) / (st * 0.866)) % 2.0 * st / 2.0;
            let mut x = x0 - st;
            while x < x1 + st {
                a.begin_path();
                for i in 0..6 {
                    let b = f64::from(i) / 6.0 * 6.283 + 0.5236;
                    let px = x + o + b.cos() * st * 0.47;
                    let py = y + b.sin() * st * 0.47;
                    if i == 0 {
                        a.move_to(px, py);
                    } else {
                        a.line_to(px, py);
                    }
                }
                a.close_path();
                a.stroke();
                x += st;
            }
            y += st * 0.866;
        }
        a.restore();
        self.line_smooth(p, 0.008, "#1a1c1f", None, true, smooth);
    }

    /// Text in view units, upright in a y-up view. Colour canvas only.
    fn text(&mut self, s: &str, x: f64, y: f64, h: f64, col: &str, w: Option<f64>) {
        let a = &mut self.a;
        a.save();
        a.translate(x, y);
        a.scale(1.0, -1.0);
        a.scale(0.01, 0.01);
        a.font(800, h * 100.0, false);
        a.text_align(TextAlign::Center);
        a.text_baseline(TextBaseline::Middle);
        let mut col = col;
        if let Some(own) = self.own.as_ref().filter(|c| c.iter().any(|c| c == col)) {
            // over the body colour; the edge also covers patterns behind it
            let ground = luminance(&own[0]);
            if (luminance(col) - ground).abs() < 0.2 {
                col = if ground > 0.2 { "#121417" } else { "#f2f2ef" };
            }
            a.stroke_style(if luminance(col) > 0.2 {
                "#121417"
            } else {
                "#f2f2ef"
            });
            a.line_width(h * 16.0);
            a.round_joins();
            a.stroke_text(s, 0.0, 0.0, w.map(|w| w * 100.0));
        }
        a.fill_style(col);
        a.fill_text(s, 0.0, 0.0, w.map(|w| w * 100.0));
        a.restore();
    }

    fn disc(&mut self, x: f64, y: f64, r: f64, col: &str, mask: &str) {
        for (c, col) in [(&mut self.a, col), (&mut self.m, mask)] {
            c.begin_path();
            c.arc(x, y, r, 0.0, 7.0);
            c.fill_style(col);
            c.fill();
        }
    }

    fn ring(&mut self, x: f64, y: f64, r: f64, w: f64, col: &str, mask: &str) {
        for (c, col) in [(&mut self.a, col), (&mut self.m, mask)] {
            c.begin_path();
            c.arc(x, y, r, 0.0, 7.0);
            c.stroke_style(col);
            c.line_width(w);
            c.stroke();
        }
    }

    /// A mirrored headlamp with its running light strips.
    fn lamp(&mut self, p: &[P], drl: &[(&[P], f64)]) {
        for s in SIDES {
            let q = sx(p, s);
            self.fill(&q, "#0a0c0e", Some("#d00000"), false);
            self.line(&q, 0.006, "#26292c", None, true);
            for (l, w) in drl {
                self.line(&sx(l, s), *w, "#f4f6f8", Some(LW), false);
            }
        }
    }

    /// Mirrored projector lenses.
    fn dot(&mut self, x: f64, y: f64, r: f64) {
        for s in SIDES {
            self.disc(s * x, y, r, "#dfe6ea", LW);
            let a = &mut self.a;
            a.begin_path();
            a.arc(s * x, y, r * 1.5, 0.0, 7.0);
            a.stroke_style("#33383c");
            a.line_width(0.006);
            a.stroke();
        }
    }
}

/// The drawing atlas of a design: `[colour (sRGB), mask (linear)]`, square.
/// Top third is the side view, middle front and rear, bottom the top view.
pub fn draw_atlas(
    id: &str,
    name: &str,
    colors: [&str; 3],
    size: u32,
    no: u32,
    own: bool,
) -> [Image; 2] {
    let ds = design(id).expect("known design");
    let k = f64::from(size) / 2048.0;
    let mut d = Draw {
        a: Canvas::new(size, size),
        m: Canvas::new(size, size),
        k,
        own: own.then(|| colors.map(str::to_string)),
    };
    d.m.fill_style("#000");
    d.m.fill_rect(0.0, 0.0, f64::from(size), f64::from(size));
    let ink = if luminance(colors[0]) > 0.2 {
        "#121417"
    } else {
        "#f2f2ef"
    };
    let no = if no == 0 { 17 } else { no }.to_string();
    d.view(View::Side, |d| side(d, ds, id, name, colors, &no));
    d.view(View::Front, |d| front(d, ds, name, colors));
    d.view(View::Rear, |d| rear(d, ds, name, colors, ink));
    d.view(View::Top, |d| top(d, ds, id, colors, &no));
    let mut a = d.a.into_image();
    let mut m = d.m.into_image();
    a.srgb = true;
    m.srgb = false;
    [a, m]
}

fn side(d: &mut Draw, ds: &Design, id: &str, name: &str, colors: [&str; 3], no: &str) {
    let w_car = ds.body[4][2];
    let _ = w_car;
    let bot = if ds.lm { 0.1 } else { 0.24 };
    let [f0, f1] = ds.z;
    let h = ds.body[2][4];
    if ds.lm || id == "stella" {
        let y = if ds.lm { 0.3 } else { 0.24 };
        d.fill(
            &[
                [f0, y - 0.1],
                [f1, y - 0.1],
                [f1, y + 0.02],
                [0.4, y + 0.1],
                [-1.0, y + 0.03],
                [f0, y + 0.02],
            ],
            colors[1],
            None,
            false,
        );
    } else {
        d.fill(
            &[[f0, 0.1], [f1, 0.1], [f1, bot + 0.02], [f0, bot - 0.01]],
            DK,
            None,
            false,
        );
    }
    let w = ds.win;
    let n = w.len() as f64;
    let c = w
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
    let frame: Vec<P> = w
        .iter()
        .map(|&[x, y]| [c[0] + (x - c[0]) * 1.045, c[1] + (y - c[1]) * 1.13])
        .collect();
    d.fill(&frame, "#0a0b0d", Some("#600000"), false);
    d.fill(w, GL, Some(RED), false);
    d.line(w, 0.009, if ds.lm { "#111" } else { "#2b2f33" }, None, true);
    for (i, &[x0, x1]) in ds.doors.iter().enumerate() {
        let yt = |z: f64| {
            let mut y = ds.win[0][1];
            for p in w.windows(2) {
                if (p[0][0] <= z) != (p[1][0] <= z) {
                    y = y.max(p[0][1] + (p[1][1] - p[0][1]) * (z - p[0][0]) / (p[1][0] - p[0][0]));
                }
            }
            y
        };
        let top = ds.win[0][1] - 0.02;
        d.line(
            &[
                [x0, top],
                [x0 - 0.015, 0.62 * h + 0.1],
                [x0 + 0.03, bot + 0.07],
                [x0 + 0.09, bot + 0.04],
                [x1 - 0.13, bot + 0.04],
                [x1 - 0.05, bot + 0.1],
                [x1, 0.62],
                [x1 - 0.01, top + 0.02],
                [x1 - 0.05, yt(x1 - 0.05) - 0.02],
            ],
            0.0075,
            SEAM,
            None,
            false,
        );
        let hy = top - 0.075;
        if !ds.lm {
            d.fill(
                &[
                    [x1 - 0.2, hy - 0.012],
                    [x1 - 0.06, hy - 0.008],
                    [x1 - 0.06, hy + 0.012],
                    [x1 - 0.2, hy + 0.008],
                ],
                "#0d0f11",
                Some("#500000"),
                false,
            );
        }
        if i > 0 || ds.doors.len() > 1 {
            d.line(
                &[
                    [x1 - if i > 0 { 0.55 } else { 0.0 }, top + 0.02],
                    [x1 - if i > 0 { 0.5 } else { 0.0 }, top + 0.36],
                ],
                0.035,
                "#0b0c0e",
                None,
                false,
            );
        }
    }
    if let Some([z, y]) = ds.scoop {
        d.mesh(
            &[
                [z - 0.3, y + 0.02],
                [z + 0.02, y + 0.19],
                [z + 0.1, y + 0.13],
                [z + 0.06, y - 0.2],
                [z - 0.12, y - 0.17],
            ],
            0.034,
            false,
        );
    }
    let d0 = -(ds.z[0] + 0.95 + 0.55);
    if ds.face == "line" || id == "silver" {
        d.fill(
            &[
                [-d0, 0.62],
                [-d0 + 0.2, 0.63],
                [-d0 + 0.19, 0.655],
                [-d0, 0.65],
            ],
            "#111",
            Some("#300000"),
            false,
        );
    }
    d.line(
        &[
            [f0 + 0.2, h - 0.1],
            [-1.0, h - 0.06],
            [0.0, h - 0.03],
            [1.1, h + 0.02],
            [f1 - 0.15, h - 0.02],
        ],
        0.004,
        "rgba(255,255,255,.10)",
        None,
        false,
    );
    if ds.lm {
        for _ in SIDES {
            d.a.save();
            d.a.translate(1.18, 0.33);
            d.text(no, 0.0, 0.0, 0.3, colors[2], None);
            d.a.restore();
        }
        d.text(name, -0.42, 0.33, 0.12, colors[2], Some(1.0));
    }
    d.line(
        &[
            [f1 - 0.5, 0.5],
            [f1 - 0.36, 0.5],
            [f1 - 0.36, 0.62],
            [f1 - 0.5, 0.62],
        ],
        0.004,
        if id == "volt" { SEAM } else { "rgba(0,0,0,0)" },
        None,
        true,
    );
    if id == "rally" {
        d.fill(
            &[
                [f0, 0.2],
                [-1.2, 0.56],
                [0.3, 0.74],
                [f1, 1.02],
                [f1, 0.86],
                [0.5, 0.56],
                [-1.0, 0.40],
                [f0, 0.1],
            ],
            colors[1],
            None,
            false,
        );
        d.fill(
            &[
                [-1.2, 0.38],
                [0.5, 0.53],
                [f1, 0.83],
                [f1, 0.74],
                [0.6, 0.46],
                [-1.0, 0.32],
            ],
            colors[2],
            None,
            false,
        );
        let plate = [[-0.44, 0.46], [0.26, 0.46], [0.26, 0.98], [-0.44, 0.98]];
        d.fill(&plate, "#f6f6f3", None, false);
        d.line(&plate, 0.014, "#15181b", None, true);
        d.text("8", -0.09, 0.71, 0.44, "#15181b", Some(0.56));
    }
    if id == "sky" {
        d.fill(
            &[
                [f0, 0.1],
                [f1, 0.1],
                [f1, 0.3],
                [0.6, 0.24],
                [-1.0, 0.19],
                [f0, 0.2],
            ],
            "#0d0e10",
            None,
            false,
        );
        d.line(
            &[[-0.98, 0.3], [-0.2, 0.335], [0.62, 0.45], [0.98, 0.66]],
            0.02,
            colors[2],
            None,
            false,
        );
    }
    if id == "hk731" {
        d.fill(
            &[
                [-2.0, 0.3],
                [-0.9, 0.36],
                [0.35, 0.5],
                [0.35, 0.45],
                [-0.9, 0.3],
                [-2.0, 0.26],
            ],
            colors[2],
            None,
            false,
        );
        d.fill(
            &[
                [f0, 0.1],
                [f1, 0.1],
                [f1, 0.3],
                [0.7, 0.26],
                [-1.0, 0.2],
                [f0, 0.2],
            ],
            "#0d0e10",
            None,
            false,
        );
        d.text("731", -0.36, 0.555, 0.165, colors[1], Some(0.6));
        d.text("현규현규", 1.72, 0.62, 0.1, colors[1], Some(0.6));
    }
    d.a.stroke_style(SEAM);
    d.a.line_width(0.006);
    for z in [f0 + 0.34, f1 - 0.3] {
        d.a.begin_path();
        d.a.move_to(z, bot);
        d.a.line_to(z + if z < 0.0 { 0.06 } else { -0.05 }, h - 0.06);
        d.a.stroke();
    }
}

fn front(d: &mut Draw, ds: &Design, name: &str, colors: [&str; 3]) {
    let h = ds.body[2][4];
    let face = ds.face;
    let white = |d: &mut Draw, p: &[P], w: f64| d.line(p, w, "#f4f6f8", Some(LW), false);
    match face {
        "oval" => {
            d.lamp(
                &[
                    [0.5, 0.66],
                    [0.68, 0.73],
                    [0.86, 0.71],
                    [0.89, 0.64],
                    [0.74, 0.58],
                    [0.54, 0.6],
                ],
                &[(&[[0.56, 0.625], [0.7, 0.605], [0.85, 0.65]], 0.018)],
            );
            d.dot(0.66, 0.665, 0.03);
            d.dot(0.78, 0.665, 0.026);
            d.mesh(
                &[
                    [-0.44, 0.56],
                    [-0.3, 0.64],
                    [0.3, 0.64],
                    [0.44, 0.56],
                    [0.4, 0.34],
                    [-0.4, 0.34],
                ],
                0.04,
                true,
            );
            let mut x = -0.28;
            while x < 0.3 {
                d.line(&[[x, 0.36], [x, 0.62]], 0.012, "#6f767b", None, false);
                x += 0.14;
            }
            for s in SIDES {
                let p = sx(&[[0.5, 0.5], [0.84, 0.5], [0.86, 0.3], [0.56, 0.26]], s);
                d.mesh(&p, 0.035, false);
            }
            d.line(&[[-0.8, 0.22], [0.8, 0.22]], 0.02, DK, None, false);
        }
        "slot" => {
            d.lamp(
                &[[0.42, 0.72], [0.86, 0.76], [0.88, 0.66], [0.5, 0.63]],
                &[
                    (&[[0.47, 0.7], [0.63, 0.715]], 0.016),
                    (&[[0.67, 0.72], [0.84, 0.735]], 0.016),
                ],
            );
            d.mesh(
                &[[-0.36, 0.7], [0.36, 0.7], [0.4, 0.6], [-0.4, 0.6]],
                0.03,
                false,
            );
            d.mesh(
                &[[-0.42, 0.5], [0.42, 0.5], [0.5, 0.27], [-0.5, 0.27]],
                0.042,
                false,
            );
            for s in SIDES {
                let p = sx(&[[0.58, 0.52], [0.86, 0.54], [0.85, 0.3], [0.64, 0.28]], s);
                d.mesh(&p, 0.035, false);
            }
            d.line(&[[-0.5, 0.39], [0.5, 0.39]], 0.016, "#1d2023", None, false);
        }
        "blade" => {
            d.lamp(
                &[[0.56, 0.56], [0.88, 0.68], [0.92, 0.62], [0.7, 0.5]],
                &[(&[[0.61, 0.55], [0.76, 0.59], [0.88, 0.65]], 0.013)],
            );
            d.mesh(
                &[[-0.62, 0.32], [0.62, 0.32], [0.52, 0.17], [-0.52, 0.17]],
                0.036,
                true,
            );
            for s in SIDES {
                let p = sx(&[[0.7, 0.42], [0.88, 0.44], [0.88, 0.24], [0.74, 0.22]], s);
                d.mesh(&p, 0.034, false);
            }
            for s in SIDES {
                let p = sx(&[[0.5, 0.18], [0.58, 0.4]], s);
                d.line(&p, 0.022, colors[0], None, false);
            }
        }
        "arrow" => {
            d.lamp(
                &[[0.44, 0.43], [0.9, 0.55], [0.95, 0.48], [0.62, 0.38]],
                &[
                    (&[[0.52, 0.42], [0.7, 0.45], [0.82, 0.42]], 0.014),
                    (&[[0.7, 0.45], [0.9, 0.52]], 0.014),
                ],
            );
            for s in SIDES {
                let p = sx(&[[0.36, 0.32], [0.86, 0.36], [0.92, 0.16], [0.46, 0.13]], s);
                d.mesh(&p, 0.036, false);
            }
            d.mesh(
                &[[-0.3, 0.26], [0.3, 0.26], [0.24, 0.14], [-0.24, 0.14]],
                0.032,
                false,
            );
            for s in SIDES {
                let p = sx(&[[0.36, 0.33], [0.52, 0.13]], s);
                d.line(&p, 0.03, colors[1], None, false);
            }
        }
        "quad" => {
            d.lamp(
                &[
                    [0.56, 0.74],
                    [0.72, 0.8],
                    [0.86, 0.76],
                    [0.88, 0.64],
                    [0.76, 0.58],
                    [0.6, 0.62],
                ],
                &[
                    (&[[0.62, 0.66], [0.62, 0.73]], 0.014),
                    (&[[0.84, 0.66], [0.84, 0.73]], 0.014),
                ],
            );
            d.dot(0.68, 0.7, 0.024);
            d.dot(0.77, 0.7, 0.024);
            d.mesh(
                &[[-0.66, 0.42], [0.66, 0.42], [0.72, 0.2], [-0.72, 0.2]],
                0.036,
                false,
            );
            for s in SIDES {
                let p = sx(&[[0.3, 0.2], [0.34, 0.42]], s);
                d.line(&p, 0.016, "#26292c", None, false);
            }
            d.line(
                &[[-0.86, 0.47], [0.86, 0.47]],
                0.012,
                colors[2],
                None,
                false,
            );
        }
        "prism" => {
            for s in SIDES {
                for i in 0..3 {
                    let i = f64::from(i);
                    let p = sx(
                        &[
                            [0.6 + i * 0.11, 0.5 + i * 0.015],
                            [0.67 + i * 0.11, 0.36 + i * 0.01],
                        ],
                        s,
                    );
                    white(d, &p, 0.022);
                }
                let p = sx(&[[0.52, 0.3], [0.9, 0.32], [0.92, 0.2], [0.54, 0.18]], s);
                d.fill(&p, "#0a0b0c", Some("#300000"), false);
            }
            d.mesh(
                &[[-0.34, 0.2], [0.34, 0.2], [0.3, 0.1], [-0.3, 0.1]],
                0.03,
                false,
            );
            d.text(name, 0.0, 0.3, 0.1, colors[2], Some(0.7));
        }
        "claw" => {
            for s in SIDES {
                let p = sx(
                    &[
                        [0.4, 0.4],
                        [0.6, 0.52],
                        [0.93, 0.62],
                        [0.95, 0.52],
                        [0.7, 0.4],
                    ],
                    s,
                );
                d.fill(&p, "#0a0c0e", Some("#d00000"), false);
                for i in 0..4 {
                    let i = f64::from(i);
                    let p = sx(
                        &[
                            [0.5 + i * 0.115, 0.425 + i * 0.03],
                            [0.545 + i * 0.115, 0.475 + i * 0.032],
                        ],
                        s,
                    );
                    white(d, &p, 0.02);
                }
                let p = sx(&[[0.46, 0.32], [0.9, 0.4], [0.93, 0.17], [0.52, 0.13]], s);
                d.mesh(&p, 0.034, false);
            }
            d.mesh(
                &[[-0.3, 0.24], [0.3, 0.24], [0.36, 0.12], [-0.36, 0.12]],
                0.03,
                true,
            );
            d.line(
                &[[-0.36, 0.27], [0.0, 0.3], [0.36, 0.27]],
                0.012,
                colors[2],
                None,
                false,
            );
            d.text("731", 0.0, 0.4, 0.09, colors[1], Some(0.5));
        }
        "line" => {
            white(d, &[[-0.86, 0.84], [0.86, 0.84]], 0.014);
            d.lamp(&[[0.6, 0.72], [0.88, 0.73], [0.87, 0.6], [0.64, 0.59]], &[]);
            for s in SIDES {
                for i in 0..4 {
                    let i = f64::from(i);
                    for (c, col) in [(&mut d.a, "#e6ecef"), (&mut d.m, LW)] {
                        c.fill_style(col);
                        let x = if s > 0.0 {
                            0.645 + i * 0.055
                        } else {
                            -0.645 - i * 0.055 - 0.036
                        };
                        c.fill_rect(x, 0.635, 0.036, 0.05);
                    }
                }
            }
            d.mesh(
                &[[-0.6, 0.46], [0.6, 0.46], [0.52, 0.28], [-0.52, 0.28]],
                0.036,
                false,
            );
            for s in SIDES {
                let p = sx(&[[0.7, 0.5], [0.86, 0.5], [0.84, 0.3], [0.74, 0.3]], s);
                d.fill(&p, DK, Some("#300000"), false);
            }
        }
        "steps" => {
            d.lamp(
                &[
                    [0.44, 0.585],
                    [0.6, 0.675],
                    [0.87, 0.72],
                    [0.9, 0.63],
                    [0.66, 0.545],
                    [0.46, 0.525],
                ],
                &[
                    (&[[0.5, 0.572], [0.6, 0.59]], 0.021),
                    (&[[0.635, 0.612], [0.735, 0.632]], 0.021),
                    (&[[0.77, 0.655], [0.86, 0.672]], 0.021),
                ],
            );
            d.line(&[[-0.42, 0.55], [0.42, 0.55]], 0.007, SEAM, None, false);
            d.mesh(
                &[[-0.52, 0.36], [0.52, 0.36], [0.58, 0.24], [-0.58, 0.24]],
                0.034,
                true,
            );
            for s in SIDES {
                let p = sx(&[[0.7, 0.43], [0.8, 0.46], [0.83, 0.25], [0.75, 0.23]], s);
                d.fill(&p, DK, Some("#300000"), false);
            }
            d.line(&[[-0.62, 0.2], [0.62, 0.2]], 0.014, colors[2], None, false);
        }
        "halo" => {
            for s in SIDES {
                let p = sx(
                    &[
                        [0.42, 0.43],
                        [0.62, 0.55],
                        [0.9, 0.6],
                        [0.94, 0.5],
                        [0.72, 0.38],
                    ],
                    s,
                );
                d.fill(&p, "#0a0c0e", Some("#d00000"), false);
                for (x, y, r) in [(0.6, 0.47, 0.04), (0.735, 0.5, 0.05), (0.875, 0.535, 0.034)] {
                    d.ring(s * x, y, r, 0.013, "#f4f6f8", LW);
                }
                let p = sx(&[[0.5, 0.31], [0.92, 0.37], [0.94, 0.18], [0.58, 0.13]], s);
                d.mesh(&p, 0.034, false);
            }
            d.mesh(
                &[[-0.36, 0.25], [0.36, 0.25], [0.42, 0.12], [-0.42, 0.12]],
                0.03,
                true,
            );
            d.fill(
                &[
                    [-0.02, 0.46],
                    [0.05, 0.46],
                    [0.012, 0.41],
                    [0.045, 0.41],
                    [-0.035, 0.33],
                    [-0.005, 0.39],
                    [-0.045, 0.39],
                ],
                colors[2],
                None,
                false,
            );
        }
        _ => {}
    }
    if !ds.lm && face != "claw" && face != "halo" {
        d.a.begin_path();
        d.a.arc(0.0, h - 0.1, 0.034, 0.0, 7.0);
        d.a.fill_style("#d6d9da");
        d.a.fill();
        d.text("한", 0.0, h - 0.1, 0.045, "#15171a", None);
    }
}

fn rear(d: &mut Draw, ds: &Design, name: &str, colors: [&str; 3], ink: &str) {
    let face = ds.rear;
    let y = ds.body[9][4];
    let red = |d: &mut Draw, p: &[P], w: f64| d.line(p, w, TAIL, Some(LR), false);
    d.fill(
        &[[-0.9, 0.1], [0.9, 0.1], [0.86, 0.38], [-0.86, 0.38]],
        "#0c0d0f",
        Some("#200000"),
        false,
    );
    match face {
        "bar" => {
            for s in SIDES {
                let p = sx(
                    &[
                        [0.36, y - 0.09],
                        [0.86, y - 0.07],
                        [0.84, y - 0.17],
                        [0.4, y - 0.16],
                    ],
                    s,
                );
                d.fill(&p, "#3a0607", Some("#700000"), false);
            }
            for s in SIDES {
                red(d, &sx(&[[0.4, y - 0.105], [0.84, y - 0.09]], s), 0.014);
                red(d, &sx(&[[0.44, y - 0.145], [0.82, y - 0.145]], s), 0.01);
            }
        }
        "corner" => {
            for s in SIDES {
                let p = sx(
                    &[
                        [0.46, y - 0.08],
                        [0.86, y - 0.06],
                        [0.85, y - 0.22],
                        [0.52, y - 0.2],
                    ],
                    s,
                );
                d.fill(&p, "#33070a", Some("#700000"), false);
                let p = sx(
                    &[
                        [0.5, y - 0.17],
                        [0.6, y - 0.11],
                        [0.83, y - 0.1],
                        [0.82, y - 0.19],
                    ],
                    s,
                );
                red(d, &p, 0.016);
            }
        }
        "round" => {
            for s in SIDES {
                for x in [0.6, 0.78] {
                    for (c, o, i) in [(&mut d.a, TAIL, "#2a0507"), (&mut d.m, LR, "#600000")] {
                        for (r, col) in [(0.062, o), (0.042, i)] {
                            c.begin_path();
                            c.arc(s * x, y - 0.13, r, 0.0, 7.0);
                            c.fill_style(col);
                            c.fill();
                        }
                    }
                }
            }
        }
        "hex" => {
            d.mesh(
                &[
                    [-0.86, y - 0.05],
                    [0.86, y - 0.05],
                    [0.8, y - 0.3],
                    [-0.8, y - 0.3],
                ],
                0.045,
                false,
            );
            for s in SIDES {
                for i in 0..3 {
                    let i = f64::from(i);
                    let p = sx(
                        &[
                            [0.5 + i * 0.13, y - 0.16],
                            [0.56 + i * 0.13, y - 0.09],
                            [0.61 + i * 0.13, y - 0.16],
                        ],
                        s,
                    );
                    red(d, &p, 0.014);
                }
            }
        }
        "comb" => {
            d.fill(
                &[
                    [-0.84, y - 0.055],
                    [0.84, y - 0.055],
                    [0.82, y - 0.2],
                    [-0.82, y - 0.2],
                ],
                "#1a0607",
                Some("#600000"),
                false,
            );
            for s in SIDES {
                for i in 0..6 {
                    let i = f64::from(i);
                    let p = sx(
                        &[[0.37 + i * 0.085, y - 0.08], [0.355 + i * 0.085, y - 0.175]],
                        s,
                    );
                    red(d, &p, 0.022);
                }
            }
            d.line(&[[-0.62, 0.3], [0.62, 0.3]], 0.014, colors[2], None, false);
        }
        "line" => {
            red(d, &[[-0.8, y - 0.08], [0.8, y - 0.08]], 0.018);
            for s in SIDES {
                let p = sx(
                    &[
                        [0.44, y - 0.2],
                        [0.76, y - 0.18],
                        [0.74, y - 0.3],
                        [0.48, y - 0.31],
                    ],
                    s,
                );
                d.mesh(&p, 0.03, false);
            }
        }
        "pillar" => {
            for s in SIDES {
                for i in 0..2 {
                    let i = f64::from(i);
                    let p = sx(&[[0.74 + i * 0.09, 0.56], [0.72 + i * 0.09, 0.3]], s);
                    red(d, &p, 0.022);
                }
            }
            d.mesh(
                &[[-0.6, 0.5], [0.6, 0.5], [0.56, 0.22], [-0.56, 0.22]],
                0.04,
                false,
            );
            d.text(name, 0.0, 0.4, 0.1, colors[2], Some(0.7));
        }
        "halo" => {
            d.fill(
                &[
                    [-0.7, y - 0.1],
                    [0.7, y - 0.1],
                    [0.78, y - 0.24],
                    [0.6, y - 0.42],
                    [-0.6, y - 0.42],
                    [-0.78, y - 0.24],
                ],
                "#0b0c0e",
                Some("#200000"),
                false,
            );
            for (x, r) in [(-0.43, 0.125), (0.0, 0.152), (0.43, 0.125)] {
                d.ring(x, 0.57, r, 0.016, TAIL, LR);
            }
            for s in SIDES {
                let p = sx(&[[0.6, 0.57], [0.74, 0.6], [0.86, 0.68]], s);
                red(d, &p, 0.016);
            }
        }
        "fang" => {
            d.mesh(
                &[
                    [-0.84, y - 0.05],
                    [0.84, y - 0.05],
                    [0.7, y - 0.34],
                    [-0.7, y - 0.34],
                ],
                0.042,
                false,
            );
            for s in SIDES {
                for i in 0..4 {
                    let i = f64::from(i);
                    let p = sx(
                        &[
                            [0.4 + i * 0.12, y - 0.09],
                            [0.45 + i * 0.12, y - 0.15 + i * 0.008],
                        ],
                        s,
                    );
                    red(d, &p, 0.018);
                }
            }
            d.line(
                &[[-0.24, y - 0.1], [0.24, y - 0.1]],
                0.01,
                "#a01a16",
                Some(LR),
                false,
            );
        }
        "wide" => {
            red(d, &[[-0.84, y - 0.1], [0.84, y - 0.1]], 0.02);
            d.line(
                &[[-0.84, y - 0.16], [0.84, y - 0.16]],
                0.008,
                "#a01a16",
                Some(LR),
                false,
            );
        }
        _ => {}
    }
    if !matches!(face, "hex" | "pillar" | "fang") {
        d.line(
            &[
                [-0.7, y - 0.01],
                [-0.66, y - 0.36],
                [0.66, y - 0.36],
                [0.7, y - 0.01],
            ],
            0.006,
            SEAM,
            None,
            false,
        );
    }
    // number plate
    if ds.lm || face == "fang" || face == "halo" {
        if face == "fang" {
            d.text("731", 0.0, y - 0.23, 0.12, colors[2], Some(0.6));
        }
    } else {
        d.fill(
            &[
                [-0.26, y - 0.34],
                [0.26, y - 0.34],
                [0.26, y - 0.23],
                [-0.26, y - 0.23],
            ],
            "#e9ebe9",
            None,
            false,
        );
        d.text("ㅇㅇ 2026", 0.0, y - 0.285, 0.075, "#15171a", Some(0.46));
    }
    if !ds.lm {
        let badge = name.split(' ').skip(1).collect::<Vec<_>>().join(" ");
        d.text(&badge, 0.5, y - 0.24, 0.05, ink, Some(0.4));
    }
}

fn top(d: &mut Draw, ds: &Design, id: &str, colors: [&str; 3], no: &str) {
    let f0 = ds.z[0];
    let f1 = ds.z[1];
    let [w0, w1, wa, wb] = ds.ws;
    let ws = [
        [w0 + 0.03, 0.0],
        [w0 + 0.07, wa * 0.6],
        [w0 + 0.2, wa],
        [w1, wb],
        [w1 - 0.04, wb * 0.5],
        [w1 - 0.05, 0.0],
        [w1 - 0.04, -wb * 0.5],
        [w1, -wb],
        [w0 + 0.2, -wa],
        [w0 + 0.07, -wa * 0.6],
    ];
    let frame: Vec<P> = ws
        .iter()
        .map(|&[x, y]| {
            [
                x + if x < (w0 + w1) / 2.0 { -0.035 } else { 0.03 },
                y * 1.06,
            ]
        })
        .collect();
    d.fill(&frame, "#0a0b0d", Some("#600000"), false);
    d.fill(&ws, GL, Some(RED), false);
    for s in SIDES {
        d.line(
            &[[w0 + 0.1, s * 0.1 - 0.05], [w0 + 0.17, s * 0.5]],
            0.009,
            "#1c1f22",
            None,
            false,
        );
    }
    if let Some([r0, r1, ra, rb]) = ds.rg {
        let r = [[r0, -ra], [r1, -rb], [r1 + 0.03, 0.0], [r1, rb], [r0, ra]];
        let frame: Vec<P> = r
            .iter()
            .map(|&[x, y]| [x + if x > r0 { 0.03 } else { -0.03 }, y * 1.07])
            .collect();
        d.fill(&frame, "#0a0b0d", Some("#600000"), false);
        d.fill(&r, GL, Some(RED), false);
        if ds.slat {
            for i in 1..5 {
                let x = r0 + (r1 - r0) * f64::from(i) / 5.0;
                d.line(
                    &[[x, -ra * 0.9], [x + 0.05, 0.0], [x, ra * 0.9]],
                    0.035,
                    colors[0],
                    None,
                    false,
                );
            }
        }
        if ds.louver {
            for i in 1..6 {
                let x = r1 - 0.02 + f64::from(i) * 0.075;
                d.line(&[[x, -0.36], [x, 0.36]], 0.03, "#0b0c0e", None, false);
            }
        }
    }
    let hb = w0 - 0.04;
    let hf = f0 + 0.22;
    for (p, w) in [
        ([[hb, -0.7], [hb - 0.03, 0.0], [hb, 0.7]], 0.008),
        ([[hb, 0.7], [(hb + hf) / 2.0, 0.67], [hf, 0.5]], 0.007),
        ([[hb, -0.7], [(hb + hf) / 2.0, -0.67], [hf, -0.5]], 0.007),
        ([[hf, -0.5], [hf - 0.05, 0.0], [hf, 0.5]], 0.007),
    ] {
        d.line(&p, w, SEAM, None, false);
    }
    if ds.hood == 1 {
        for s in SIDES {
            d.mesh(
                &[
                    [hb - 0.5, s * 0.28],
                    [hb - 0.22, s * 0.3],
                    [hb - 0.24, s * 0.42],
                    [hb - 0.46, s * 0.4],
                ],
                0.028,
                false,
            );
        }
    }
    if ds.hood == 2 {
        for s in SIDES {
            d.mesh(
                &[
                    [hf + 0.3, s * 0.12],
                    [hf + 0.62, s * 0.14],
                    [hf + 0.6, s * 0.4],
                    [hf + 0.34, s * 0.38],
                ],
                0.03,
                false,
            );
        }
    }
    if ds.deck {
        let rg = ds.rg.expect("deck designs have a rear window");
        let (x0, x1) = (rg[1] + 0.06, f1 - 0.16);
        d.line(&[[x0, -0.62], [x1, -0.66]], 0.006, SEAM, None, false);
        d.line(&[[x0, 0.62], [x1, 0.66]], 0.006, SEAM, None, false);
        for s in SIDES {
            d.mesh(
                &[
                    [x0, s * 0.36],
                    [x1 - 0.15, s * 0.34],
                    [x1 - 0.15, s * 0.54],
                    [x0, s * 0.52],
                ],
                0.032,
                false,
            );
        }
    } else if let Some(rg) = ds.rg {
        d.line(
            &[
                [rg[1] + 0.05, -0.62],
                [rg[1] + 0.02, 0.0],
                [rg[1] + 0.05, 0.62],
            ],
            0.006,
            SEAM,
            None,
            false,
        );
    }
    if ds.lm {
        d.fill(
            &[
                [f0 + 0.1, -0.98],
                [f0 + 0.8, -0.98],
                [f0 + 0.5, -0.5],
                [f0 + 0.1, -0.4],
            ],
            colors[1],
            None,
            false,
        );
        d.fill(
            &[
                [f0 + 0.1, 0.98],
                [f0 + 0.8, 0.98],
                [f0 + 0.5, 0.5],
                [f0 + 0.1, 0.4],
            ],
            colors[1],
            None,
            false,
        );
        for s in SIDES {
            for i in 0..5 {
                let x = -1.85 + f64::from(i) * 0.09;
                d.line(
                    &[[x, s * 0.66], [x, s * 0.84]],
                    0.022,
                    "#08090a",
                    None,
                    false,
                );
            }
        }
        d.a.save();
        d.a.translate(f0 + 0.62, 0.0);
        d.a.rotate(PI / 2.0);
        d.a.scale(1.0, -1.0);
        d.text(no, 0.0, 0.0, 0.36, colors[2], None);
        d.a.restore();
    }
    if id == "stella" {
        for s in SIDES {
            for i in 0..4 {
                let x = -1.72 + f64::from(i) * 0.1;
                d.line(
                    &[[x, s * 0.7], [x, s * 0.84]],
                    0.024,
                    "#0b0c0e",
                    None,
                    false,
                );
            }
        }
    }
    let r0 = ds.ws[1] + 0.06;
    let r1 = ds.rg.map_or(1.0, |r| r[0]) - 0.08;
    if id == "sky" {
        for s in SIDES {
            d.line(
                &[[f0 + 0.3, s * 0.16], [w0 - 0.1, s * 0.3]],
                0.022,
                colors[2],
                None,
                false,
            );
        }
    }
    if id == "volt" {
        d.fill(
            &[[r0, -0.5], [r1, -0.48], [r1, 0.48], [r0, 0.5]],
            "#0b0d10",
            Some("#e00000"),
            false,
        );
    }
    if id == "alpen" || id == "stella" {
        d.fill(
            &[[r0, -0.46], [r1, -0.44], [r1, 0.44], [r0, 0.46]],
            "#141619",
            Some("#300000"),
            false,
        );
    }
}

//! three.js primitives that `f1_gen::geom` does not have (open cylinders,
//! partial spheres, capsules, rings, icosahedra, tubes) and small helpers.

use std::f64::consts::{PI, TAU};

use f1_gen::geom::{self, unit, v3, Curve, DVec3, Geo};
use glam::{DMat3, DMat4, DQuat, EulerRot};

/// Indexed or plain geometry from its parts.
pub fn build(pos: Vec<f32>, nrm: Vec<f32>, uv: Vec<f32>, index: Option<Vec<u32>>) -> Geo {
    let mut g = Geo::from_positions(pos);
    if !nrm.is_empty() {
        g.set("normal", 3, nrm);
    }
    if !uv.is_empty() {
        g.set("uv", 2, uv);
    }
    g.index = index;
    g
}

pub fn push3(out: &mut Vec<f32>, v: DVec3) {
    out.extend([v.x as f32, v.y as f32, v.z as f32]);
}

/// `applyMatrix4`.
pub fn apply(mut g: Geo, m: &DMat4) -> Geo {
    g.transform(DMat3::from_mat4(*m), m.w_axis.truncate());
    g
}

pub fn moved(mut g: Geo, x: f64, y: f64, z: f64) -> Geo {
    g.translate(x, y, z);
    g
}

/// `box(w, h, d, x, y, z)` of `scenery.js`.
pub fn bx(w: f64, h: f64, d: f64, x: f64, y: f64, z: f64) -> Geo {
    moved(geom::box_geo(w, h, d), x, y, z)
}

/// `paint(g, c)`: constant vertex color.
pub fn painted(mut g: Geo, c: [f32; 3]) -> Geo {
    let n = g.count();
    g.set("color", 3, c.repeat(n));
    g
}

/// `Object3D` matrix with position, XYZ Euler rotation and scale.
pub fn trs(p: DVec3, r: DQuat, s: DVec3) -> DMat4 {
    DMat4::from_scale_rotation_translation(s, r, p)
}

pub fn yaw(a: f64) -> DQuat {
    DQuat::from_rotation_y(a)
}

/// `Euler(x, y, z)` in three.js's default XYZ order.
pub fn euler(x: f64, y: f64, z: f64) -> DQuat {
    DQuat::from_euler(EulerRot::XYZ, x, y, z)
}

/// `CylinderGeometry(top, bottom, height, radial, height_segments, open)`.
pub fn cylinder_ex(
    top: f64,
    bottom: f64,
    height: f64,
    radial: usize,
    hseg: usize,
    open: bool,
) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    let half = height / 2.0;
    let slope = (bottom - top) / height;
    let row = radial as u32 + 1;
    for y in 0..=hseg {
        let v = y as f64 / hseg as f64;
        let radius = v * (bottom - top) + top;
        for x in 0..=radial {
            let u = x as f64 / radial as f64;
            let (s, c) = (u * TAU).sin_cos();
            push3(&mut pos, v3(radius * s, -v * height + half, radius * c));
            push3(&mut nrm, unit(v3(s, slope, c)));
            uv.extend([u as f32, (1.0 - v) as f32]);
        }
    }
    for x in 0..radial as u32 {
        for y in 0..hseg as u32 {
            let a = y * row + x;
            let (b, c, d) = (a + row, a + row + 1, a + 1);
            if top > 0.0 || y != 0 {
                index.extend([a, b, d]);
            }
            if bottom > 0.0 || y != hseg as u32 - 1 {
                index.extend([b, c, d]);
            }
        }
    }
    if !open {
        for (is_top, radius) in [(true, top), (false, bottom)] {
            if radius <= 0.0 {
                continue;
            }
            let s = if is_top { 1.0 } else { -1.0 };
            let centers = (pos.len() / 3) as u32;
            for _ in 0..radial {
                push3(&mut pos, v3(0.0, half * s, 0.0));
                push3(&mut nrm, v3(0.0, s, 0.0));
                uv.extend([0.5, 0.5]);
            }
            let rim = (pos.len() / 3) as u32;
            for x in 0..=radial {
                let (sn, cs) = (x as f64 / radial as f64 * TAU).sin_cos();
                push3(&mut pos, v3(radius * sn, half * s, radius * cs));
                push3(&mut nrm, v3(0.0, s, 0.0));
                uv.extend([(cs * 0.5 + 0.5) as f32, (sn * 0.5 * s + 0.5) as f32]);
            }
            for x in 0..radial as u32 {
                let (c, i) = (centers + x, rim + x);
                if is_top {
                    index.extend([i, i + 1, c]);
                } else {
                    index.extend([i + 1, i, c]);
                }
            }
        }
    }
    build(pos, nrm, uv, Some(index))
}

/// `SphereGeometry` with a polar range (`thetaStart = 0`).
pub fn sphere_cap(radius: f64, width: usize, height: usize, phi_len: f64, theta_len: f64) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    let theta_end = theta_len.min(PI);
    for iy in 0..=height {
        let v = iy as f64 / height as f64;
        let offset = if iy == 0 {
            0.5 / width as f64
        } else if iy == height && theta_end == PI {
            -0.5 / width as f64
        } else {
            0.0
        };
        for ix in 0..=width {
            let u = ix as f64 / width as f64;
            let (phi, theta) = (u * phi_len, v * theta_len);
            let p = v3(
                -radius * phi.cos() * theta.sin(),
                radius * theta.cos(),
                radius * phi.sin() * theta.sin(),
            );
            push3(&mut pos, p);
            push3(&mut nrm, unit(p));
            uv.extend([(u + offset) as f32, (1.0 - v) as f32]);
        }
    }
    let row = width as u32 + 1;
    for iy in 0..height as u32 {
        for ix in 0..width as u32 {
            let a = iy * row + ix + 1;
            let b = iy * row + ix;
            let c = (iy + 1) * row + ix;
            let d = (iy + 1) * row + ix + 1;
            if iy != 0 {
                index.extend([a, b, d]);
            }
            if iy != height as u32 - 1 || theta_end < PI {
                index.extend([b, c, d]);
            }
        }
    }
    build(pos, nrm, uv, Some(index))
}

/// `CapsuleGeometry(radius, height, capSegments, radialSegments)` (r180).
pub fn capsule(radius: f64, height: f64, cap: usize, radial: usize) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    let half = height / 2.0;
    let arc = PI / 2.0 * radius;
    let total = 2.0 * arc + height;
    let rows = cap * 2 + 1;
    let row = radial as u32 + 1;
    for iy in 0..=rows {
        let (y, r, ny, len);
        if iy <= cap {
            let p = iy as f64 / cap as f64;
            let a = p * PI / 2.0;
            (y, r, ny) = (
                -half - radius * a.cos(),
                radius * a.sin(),
                -radius * a.cos(),
            );
            len = p * arc;
        } else if iy <= cap + 1 {
            (y, r, ny) = (half, radius, 0.0);
            len = arc + height;
        } else {
            let p = (iy - cap - 1) as f64 / cap as f64;
            let a = p * PI / 2.0;
            (y, r, ny) = (half + radius * a.sin(), radius * a.cos(), radius * a.sin());
            len = arc + height + p * arc;
        }
        let v = (len / total).clamp(0.0, 1.0);
        let offset = if iy == 0 {
            0.5 / radial as f64
        } else if iy == rows {
            -0.5 / radial as f64
        } else {
            0.0
        };
        for ix in 0..=radial {
            let u = ix as f64 / radial as f64;
            let (s, c) = (u * TAU).sin_cos();
            push3(&mut pos, v3(-r * c, y, r * s));
            push3(&mut nrm, unit(v3(-r * c, ny, r * s)));
            uv.extend([(u + offset) as f32, v as f32]);
        }
        if iy > 0 {
            let prev = (iy as u32 - 1) * row;
            for ix in 0..radial as u32 {
                let (i1, i2) = (prev + ix, prev + ix + 1);
                let (i3, i4) = (iy as u32 * row + ix, iy as u32 * row + ix + 1);
                index.extend([i1, i2, i3, i2, i4, i3]);
            }
        }
    }
    build(pos, nrm, uv, Some(index))
}

/// `RingGeometry(inner, outer, theta_segments, 1, theta_start, theta_len)`.
pub fn ring(inner: f64, outer: f64, seg: usize, start: f64, len: f64) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    for j in 0..2 {
        let radius = if j == 0 { inner } else { outer };
        for i in 0..=seg {
            let a = start + i as f64 / seg as f64 * len;
            let (x, y) = (radius * a.cos(), radius * a.sin());
            push3(&mut pos, v3(x, y, 0.0));
            nrm.extend([0.0, 0.0, 1.0]);
            uv.extend([
                ((x / outer + 1.0) / 2.0) as f32,
                ((y / outer + 1.0) / 2.0) as f32,
            ]);
        }
    }
    let n = seg as u32 + 1;
    for i in 0..seg as u32 {
        let (a, b, c, d) = (i, i + n, i + n + 1, i + 1);
        index.extend([a, b, d, b, c, d]);
    }
    build(pos, nrm, uv, Some(index))
}

/// Non-indexed icosahedron faces split `detail + 1` times per edge, on the
/// sphere (`PolyhedronGeometry` positions).
pub fn icosahedron_points(radius: f64, detail: usize) -> Vec<DVec3> {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    #[rustfmt::skip]
    let verts: [[f64; 3]; 12] = [
        [-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0],
        [0.0, -1.0, t], [0.0, 1.0, t], [0.0, -1.0, -t], [0.0, 1.0, -t],
        [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0],
    ];
    #[rustfmt::skip]
    let faces: [[usize; 3]; 20] = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
        [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
        [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    let cols = detail + 1;
    let mut out = Vec::new();
    for f in faces {
        let [a, b, c] = f.map(|i| DVec3::from(verts[i]));
        let v: Vec<Vec<DVec3>> = (0..=cols)
            .map(|i| {
                let k = i as f64 / cols as f64;
                let (aj, bj) = (a.lerp(c, k), b.lerp(c, k));
                let rows = cols - i;
                (0..=rows)
                    .map(|j| {
                        if j == 0 && i == cols {
                            aj
                        } else {
                            aj.lerp(bj, j as f64 / rows as f64)
                        }
                    })
                    .collect()
            })
            .collect();
        for i in 0..cols {
            for j in 0..2 * (cols - i) - 1 {
                let k = j / 2;
                let tri = if j % 2 == 0 {
                    [v[i][k + 1], v[i + 1][k], v[i][k]]
                } else {
                    [v[i][k + 1], v[i + 1][k + 1], v[i + 1][k]]
                };
                out.extend(tri.map(|p| p.normalize() * radius));
            }
        }
    }
    out
}

/// `TubeGeometry(CatmullRomCurve3(points), tubular, radius, radial)`.
pub fn tube_geometry(points: &[[f64; 3]], tubular: usize, radius: f64, radial: usize) -> Geo {
    let curve = Curve::new(points);
    let tangents = curve.tangents(tubular);
    // computeFrenetFrames
    let t0 = tangents[0];
    let mut min = f64::MAX;
    let mut pick = DVec3::X;
    if t0.x.abs() <= min {
        min = t0.x.abs();
        pick = DVec3::X;
    }
    if t0.y.abs() <= min {
        min = t0.y.abs();
        pick = DVec3::Y;
    }
    if t0.z.abs() <= min {
        pick = DVec3::Z;
    }
    let mut n = t0.cross(unit(t0.cross(pick)));
    let mut frames = vec![(n, t0.cross(n))];
    for i in 1..=tubular {
        let axis = tangents[i - 1].cross(tangents[i]);
        if axis.length() > f64::EPSILON {
            let angle = tangents[i - 1].dot(tangents[i]).clamp(-1.0, 1.0).acos();
            n = DQuat::from_axis_angle(axis.normalize(), angle) * n;
        }
        frames.push((n, tangents[i].cross(n)));
    }
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    for (i, (n, b)) in frames.iter().enumerate() {
        let p = curve.point_at(i as f64 / tubular as f64);
        for j in 0..=radial {
            let v = j as f64 / radial as f64 * TAU;
            let normal = unit(*n * -v.cos() + *b * v.sin());
            push3(&mut nrm, normal);
            push3(&mut pos, p + normal * radius);
            uv.extend([i as f32 / tubular as f32, j as f32 / radial as f32]);
        }
    }
    let row = radial as u32 + 1;
    for j in 1..=tubular as u32 {
        for i in 1..=radial as u32 {
            let a = row * (j - 1) + i - 1;
            let b = row * j + i - 1;
            let c = row * j + i;
            let d = row * (j - 1) + i;
            index.extend([a, b, d, b, c, d]);
        }
    }
    build(pos, nrm, uv, Some(index))
}

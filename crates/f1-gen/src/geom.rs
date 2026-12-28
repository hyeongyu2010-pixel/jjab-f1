//! CPU geometry: the parts of three.js r180 the original game calls, plus the
//! game's own builders (spline lofts, tubes, airfoils, surface nets).
//!
//! Vertex order, UVs and normals follow three.js. Attributes are stored as
//! `f32`, like `Float32Array`, and arithmetic is done in `f64`.

use std::f64::consts::{PI, TAU};

pub use glam::{DMat3, DMat4, DQuat, DVec2, DVec3};

/// One named vertex attribute (`position`, `normal`, `uv`, `aZ`, ...).
#[derive(Clone, Debug, PartialEq)]
pub struct Attr {
    pub name: &'static str,
    pub size: usize,
    pub data: Vec<f32>,
}

/// A `THREE.BufferGeometry`: attributes and an optional triangle index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geo {
    pub attrs: Vec<Attr>,
    pub index: Option<Vec<u32>>,
}

/// Vertex streams laid out for upload (`f1-render`'s `Vertex` / `Extra` / `Skin`).
#[derive(Clone, Debug, Default)]
pub struct Streams {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Linear RGBA.
    pub colors: Vec<[f32; 4]>,
    /// `(aZ, aO, aD, 0)`. Empty when the mesh has no zone attribute.
    pub extra: Vec<[f32; 4]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

/// `Math.sign`: zero stays zero.
pub fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Signed power used by the superellipse cross sections.
pub fn spow(c: f64, e: f64) -> f64 {
    sign(c) * c.abs().powf(e)
}

/// `Math.round` (halves go toward +infinity).
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

pub fn v3(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

/// `Vector3.normalize`: the zero vector stays zero.
pub fn unit(v: DVec3) -> DVec3 {
    v.normalize_or_zero()
}

impl Geo {
    /// Non-indexed or indexed geometry with only positions.
    pub fn from_positions(data: Vec<f32>) -> Geo {
        let mut g = Geo::default();
        g.set("position", 3, data);
        g
    }

    pub fn attr(&self, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|a| a.name == name)
    }

    pub fn attr_mut(&mut self, name: &str) -> Option<&mut Attr> {
        self.attrs.iter_mut().find(|a| a.name == name)
    }

    pub fn set(&mut self, name: &'static str, size: usize, data: Vec<f32>) {
        match self.attr_mut(name) {
            Some(a) => {
                a.size = size;
                a.data = data;
            }
            None => self.attrs.push(Attr { name, size, data }),
        }
    }

    /// Keep only the listed attributes.
    pub fn retain(&mut self, names: &[&str]) {
        self.attrs.retain(|a| names.contains(&a.name));
    }

    /// Set a constant scalar attribute.
    pub fn fill(&mut self, name: &'static str, v: f32) {
        let n = self.count();
        self.set(name, 1, vec![v; n]);
    }

    pub fn count(&self) -> usize {
        self.attr("position").map_or(0, |a| a.data.len() / 3)
    }

    pub fn index_count(&self) -> usize {
        self.index.as_ref().map_or(0, Vec::len)
    }

    pub fn positions(&self) -> &[f32] {
        self.attr("position").map_or(&[], |a| &a.data)
    }

    pub fn pos(&self, i: usize) -> DVec3 {
        read3(self.positions(), i)
    }

    pub fn normal(&self, i: usize) -> DVec3 {
        read3(&self.attr("normal").expect("normal attribute").data, i)
    }

    /// Vertex indices of every triangle.
    pub fn triangles(&self) -> Vec<[u32; 3]> {
        match &self.index {
            Some(i) => i.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect(),
            None => (0..self.count() as u32 / 3)
                .map(|t| [t * 3, t * 3 + 1, t * 3 + 2])
                .collect(),
        }
    }

    pub fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in self.positions().chunks_exact(3) {
            for k in 0..3 {
                lo[k] = lo[k].min(f64::from(p[k]));
                hi[k] = hi[k].max(f64::from(p[k]));
            }
        }
        (lo, hi)
    }

    /// Expand the index; a non-indexed geometry is returned unchanged.
    pub fn to_non_indexed(&self) -> Geo {
        let Some(index) = &self.index else {
            return self.clone();
        };
        let attrs = self
            .attrs
            .iter()
            .map(|a| {
                let mut data = Vec::with_capacity(index.len() * a.size);
                for &i in index {
                    let at = i as usize * a.size;
                    data.extend_from_slice(&a.data[at..at + a.size]);
                }
                Attr {
                    name: a.name,
                    size: a.size,
                    data,
                }
            })
            .collect();
        Geo { attrs, index: None }
    }

    /// `applyMatrix4` for an affine transform `p' = m p + t`.
    pub fn transform(&mut self, m: DMat3, t: DVec3) -> &mut Geo {
        let normal_matrix = m.inverse().transpose();
        for a in &mut self.attrs {
            if a.name == "position" {
                for p in a.data.chunks_exact_mut(3) {
                    write3(p, m * read3(p, 0) + t);
                }
            } else if a.name == "normal" {
                for p in a.data.chunks_exact_mut(3) {
                    write3(p, unit(normal_matrix * read3(p, 0)));
                }
            }
        }
        self
    }

    pub fn translate(&mut self, x: f64, y: f64, z: f64) -> &mut Geo {
        self.transform(DMat3::IDENTITY, v3(x, y, z))
    }

    pub fn rotate_x(&mut self, a: f64) -> &mut Geo {
        self.transform(DMat3::from_rotation_x(a), DVec3::ZERO)
    }

    pub fn rotate_y(&mut self, a: f64) -> &mut Geo {
        self.transform(DMat3::from_rotation_y(a), DVec3::ZERO)
    }

    pub fn rotate_z(&mut self, a: f64) -> &mut Geo {
        self.transform(DMat3::from_rotation_z(a), DVec3::ZERO)
    }

    pub fn scale(&mut self, x: f64, y: f64, z: f64) -> &mut Geo {
        self.transform(DMat3::from_diagonal(v3(x, y, z)), DVec3::ZERO)
    }

    /// `computeVertexNormals`: area weighted over the index, flat without one.
    pub fn compute_vertex_normals(&mut self) {
        let mut n = vec![0f32; self.count() * 3];
        let indexed = self.index.is_some();
        for t in self.triangles() {
            let [a, b, c] = t.map(|i| self.pos(i as usize));
            let f = (c - b).cross(a - b);
            for i in t {
                let at = i as usize * 3;
                let sum = if indexed {
                    read3(&n, i as usize) + f
                } else {
                    f
                };
                write3(&mut n[at..at + 3], sum);
            }
        }
        for p in n.chunks_exact_mut(3) {
            write3(p, unit(read3(p, 0)));
        }
        self.set("normal", 3, n);
    }

    /// Append another geometry that has the same attributes.
    pub fn append(&mut self, other: &Geo) {
        if self.attrs.is_empty() {
            *self = other.clone();
            return;
        }
        assert_eq!(
            self.index.is_some(),
            other.index.is_some(),
            "mixed indexed and non-indexed geometry"
        );
        assert_eq!(self.attrs.len(), other.attrs.len(), "attribute sets differ");
        let base = self.count() as u32;
        if let (Some(i), Some(j)) = (&mut self.index, &other.index) {
            i.extend(j.iter().map(|v| v + base));
        }
        for a in &mut self.attrs {
            let b = other.attr(a.name).expect("attribute sets differ");
            a.data.extend_from_slice(&b.data);
        }
    }

    pub fn streams(&self) -> Streams {
        let n = self.count();
        let get = |name: &str, i: usize, k: usize, d: f32| {
            self.attr(name).map_or(d, |a| {
                if k < a.size {
                    a.data[i * a.size + k]
                } else {
                    d
                }
            })
        };
        let has_z = self.attr("aZ").is_some();
        let skinned = self.attr("skinIndex").is_some();
        let mut s = Streams::default();
        for i in 0..n {
            s.positions
                .push([0, 1, 2].map(|k| get("position", i, k, 0.0)));
            s.normals
                .push([0, 1, 2].map(|k| get("normal", i, k, f32::from(u8::from(k == 1)))));
            s.uvs.push([0, 1].map(|k| get("uv", i, k, 0.0)));
            s.colors.push([0, 1, 2, 3].map(|k| get("color", i, k, 1.0)));
            if has_z {
                s.extra.push([
                    get("aZ", i, 0, 0.0),
                    get("aO", i, 0, 1.0),
                    get("aD", i, 0, 0.0),
                    0.0,
                ]);
            }
            if skinned {
                s.joints
                    .push([0, 1, 2, 3].map(|k| get("skinIndex", i, k, 0.0) as u16));
                s.weights
                    .push([0, 1, 2, 3].map(|k| get("skinWeight", i, k, 0.0)));
            }
        }
        s.indices = match &self.index {
            Some(i) => i.clone(),
            None => (0..n as u32).collect(),
        };
        s
    }
}

pub fn read3(a: &[f32], i: usize) -> DVec3 {
    v3(
        f64::from(a[i * 3]),
        f64::from(a[i * 3 + 1]),
        f64::from(a[i * 3 + 2]),
    )
}

pub fn write3(out: &mut [f32], v: DVec3) {
    out[0] = v.x as f32;
    out[1] = v.y as f32;
    out[2] = v.z as f32;
}

pub fn flat(points: &[DVec3]) -> Vec<f32> {
    points
        .iter()
        .flat_map(|p| [p.x as f32, p.y as f32, p.z as f32])
        .collect()
}

/// `mergeGeometries`.
pub fn merge(list: impl IntoIterator<Item = Geo>) -> Geo {
    let mut out = Geo::default();
    for g in list {
        out.append(&g);
    }
    out
}

/// `toCreasedNormals`: smooth normals across edges flatter than `crease`
/// radians, hard edges otherwise. The result is non-indexed.
pub fn creased(geo: &Geo, crease: f64) -> Geo {
    let mut g = geo.to_non_indexed();
    let dot = crease.cos();
    let mul = (1.0 + 1e-10) * 1e2;
    let key = |p: DVec3| ((p.x * mul) as i64, (p.y * mul) as i64, (p.z * mul) as i64);
    let tris = g.count() / 3;
    let face = |g: &Geo, t: usize| {
        let [a, b, c] = [0, 1, 2].map(|k| g.pos(t * 3 + k));
        unit((c - b).cross(a - b))
    };
    let mut map = std::collections::HashMap::<(i64, i64, i64), Vec<DVec3>>::new();
    for t in 0..tris {
        let n = face(&g, t);
        for k in 0..3 {
            map.entry(key(g.pos(t * 3 + k))).or_default().push(n);
        }
    }
    let mut normals = vec![0f32; g.count() * 3];
    for t in 0..tris {
        let n = face(&g, t);
        for k in 0..3 {
            let i = t * 3 + k;
            let sum: DVec3 = map[&key(g.pos(i))]
                .iter()
                .filter(|o| n.dot(**o) > dot)
                .sum();
            write3(&mut normals[i * 3..i * 3 + 3], unit(sum));
        }
    }
    g.set("normal", 3, normals);
    g
}

fn indexed(pos: Vec<f32>, nrm: Vec<f32>, uv: Vec<f32>, index: Vec<u32>) -> Geo {
    let mut g = Geo::from_positions(pos);
    g.set("normal", 3, nrm);
    g.set("uv", 2, uv);
    g.index = Some(index);
    g
}

fn push3(out: &mut Vec<f32>, v: DVec3) {
    out.extend([v.x as f32, v.y as f32, v.z as f32]);
}

/// `BoxGeometry(w, h, d)`.
pub fn box_geo(w: f64, h: f64, d: f64) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    // (u, v, w) axes, directions, extents
    let planes: [([usize; 3], f64, f64, f64, f64, f64); 6] = [
        ([2, 1, 0], -1.0, -1.0, d, h, w),
        ([2, 1, 0], 1.0, -1.0, d, h, -w),
        ([0, 2, 1], 1.0, 1.0, w, d, h),
        ([0, 2, 1], 1.0, -1.0, w, d, -h),
        ([0, 1, 2], 1.0, -1.0, w, h, d),
        ([0, 1, 2], -1.0, -1.0, w, h, -d),
    ];
    for (axes, udir, vdir, pw, ph, depth) in planes {
        let base = (pos.len() / 3) as u32;
        for iy in 0..2 {
            let y = f64::from(iy) * ph - ph / 2.0;
            for ix in 0..2 {
                let x = f64::from(ix) * pw - pw / 2.0;
                let mut p = DVec3::ZERO;
                p[axes[0]] = x * udir;
                p[axes[1]] = y * vdir;
                p[axes[2]] = depth / 2.0;
                push3(&mut pos, p);
                let mut n = DVec3::ZERO;
                n[axes[2]] = if depth > 0.0 { 1.0 } else { -1.0 };
                push3(&mut nrm, n);
                uv.extend([ix as f32, 1.0 - iy as f32]);
            }
        }
        index.extend([0, 2, 1, 2, 3, 1].map(|i| base + i));
    }
    indexed(pos, nrm, uv, index)
}

/// `CylinderGeometry(top, bottom, height, radial)` with closed ends.
pub fn cylinder(top: f64, bottom: f64, height: f64, radial: usize) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    let half = height / 2.0;
    let slope = (bottom - top) / height;
    let row = radial as u32 + 1;
    for y in 0..2 {
        let v = f64::from(y);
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
        let (a, b, c, d) = (x, x + row, x + row + 1, x + 1);
        if top > 0.0 {
            index.extend([a, b, d]);
        }
        if bottom > 0.0 {
            index.extend([b, c, d]);
        }
    }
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
            let theta = x as f64 / radial as f64 * TAU;
            let (sn, cs) = theta.sin_cos();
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
    indexed(pos, nrm, uv, index)
}

/// `LatheGeometry(points, segments)`: revolve `(x, y)` around the Y axis.
pub fn lathe(points: &[[f64; 2]], segments: usize) -> Geo {
    let n = points.len();
    let mut init = Vec::with_capacity(n);
    let mut prev = DVec2::ZERO;
    for j in 0..n {
        if j == n - 1 {
            init.push(prev);
            continue;
        }
        let dx = points[j + 1][0] - points[j][0];
        let dy = points[j + 1][1] - points[j][1];
        let cur = DVec2::new(dy, -dx);
        if j == 0 {
            init.push(cur.normalize_or_zero());
        } else {
            init.push((cur + prev).normalize_or_zero());
        }
        prev = cur;
    }
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    for i in 0..=segments {
        let (s, c) = (i as f64 / segments as f64 * TAU).sin_cos();
        for (j, p) in points.iter().enumerate() {
            push3(&mut pos, v3(p[0] * s, p[1], p[0] * c));
            uv.extend([
                i as f32 / segments as f32,
                (j as f64 / (n - 1) as f64) as f32,
            ]);
            push3(&mut nrm, v3(init[j].x * s, init[j].y, init[j].x * c));
        }
    }
    for i in 0..segments {
        for j in 0..n - 1 {
            let a = (j + i * n) as u32;
            let (b, c, d) = (a + n as u32, a + n as u32 + 1, a + 1);
            index.extend([a, b, d, c, d, b]);
        }
    }
    indexed(pos, nrm, uv, index)
}

/// `CircleGeometry(radius, segments)` in the XY plane.
pub fn circle(radius: f64, segments: usize) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) =
        (vec![0f32; 3], vec![0.0, 0.0, 1.0], vec![0.5, 0.5], vec![]);
    for s in 0..=segments {
        let (sn, c) = (s as f64 / segments as f64 * TAU).sin_cos();
        push3(&mut pos, v3(radius * c, radius * sn, 0.0));
        nrm.extend([0.0, 0.0, 1.0]);
        uv.extend([((c + 1.0) / 2.0) as f32, ((sn + 1.0) / 2.0) as f32]);
    }
    for i in 1..=segments as u32 {
        index.extend([i, i + 1, 0]);
    }
    indexed(pos, nrm, uv, index)
}

/// `TorusGeometry(radius, tube, radial, tubular, arc)`.
pub fn torus(radius: f64, tube: f64, radial: usize, tubular: usize, arc: f64) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    for j in 0..=radial {
        for i in 0..=tubular {
            let u = i as f64 / tubular as f64 * arc;
            let v = j as f64 / radial as f64 * TAU;
            let p = v3(
                (radius + tube * v.cos()) * u.cos(),
                (radius + tube * v.cos()) * u.sin(),
                tube * v.sin(),
            );
            push3(&mut pos, p);
            push3(
                &mut nrm,
                unit(p - v3(radius * u.cos(), radius * u.sin(), 0.0)),
            );
            uv.extend([i as f32 / tubular as f32, j as f32 / radial as f32]);
        }
    }
    let row = tubular as u32 + 1;
    for j in 1..=radial as u32 {
        for i in 1..=tubular as u32 {
            let a = row * j + i - 1;
            let b = row * (j - 1) + i - 1;
            let c = row * (j - 1) + i;
            let d = row * j + i;
            index.extend([a, b, d, b, c, d]);
        }
    }
    indexed(pos, nrm, uv, index)
}

/// `SphereGeometry(radius, width, height)`.
pub fn sphere(radius: f64, width: usize, height: usize) -> Geo {
    let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
    for iy in 0..=height {
        let v = iy as f64 / height as f64;
        let offset = if iy == 0 {
            0.5 / width as f64
        } else if iy == height {
            -0.5 / width as f64
        } else {
            0.0
        };
        for ix in 0..=width {
            let u = ix as f64 / width as f64;
            let p = v3(
                -radius * (u * TAU).cos() * (v * PI).sin(),
                radius * (v * PI).cos(),
                radius * (u * TAU).sin() * (v * PI).sin(),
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
            if iy != height as u32 - 1 {
                index.extend([b, c, d]);
            }
        }
    }
    indexed(pos, nrm, uv, index)
}

/// `PlaneGeometry(w, h)` in the XY plane.
pub fn plane(width: f64, height: f64) -> Geo {
    let (mut pos, mut nrm, mut uv) = (vec![], vec![], vec![]);
    for iy in 0..2 {
        for ix in 0..2 {
            let x = f64::from(ix) * width - width / 2.0;
            let y = f64::from(iy) * height - height / 2.0;
            push3(&mut pos, v3(x, -y, 0.0));
            nrm.extend([0.0, 0.0, 1.0]);
            uv.extend([ix as f32, 1.0 - iy as f32]);
        }
    }
    indexed(pos, nrm, uv, vec![0, 2, 1, 2, 3, 1])
}

/// Bevel settings of `ExtrudeGeometry` with one step and one bevel segment.
#[derive(Clone, Copy, Debug)]
pub struct Bevel {
    pub thickness: f64,
    pub size: f64,
}

/// `ExtrudeGeometry` of a polygon without holes along +Z. Non-indexed, with
/// three.js world UVs and flat normals.
pub fn extrude(points: &[[f64; 2]], depth: f64, bevel: Option<Bevel>) -> Geo {
    let mut pts: Vec<DVec2> = Vec::with_capacity(points.len());
    for p in points {
        let p = DVec2::from(*p);
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    if signed_area(&pts) >= 0.0 {
        pts.reverse();
    }
    merge_overlapping(&mut pts);
    let n = pts.len();
    let movements: Vec<DVec2> = (0..n)
        .map(|i| bevel_vec(pts[i], pts[(i + n - 1) % n], pts[(i + 1) % n]))
        .collect();
    let segments = usize::from(bevel.is_some());
    let mut layers: Vec<DVec3> = Vec::new();
    let ring = |layers: &mut Vec<DVec3>, grow: f64, z: f64| {
        for i in 0..n {
            let p = pts[i] + movements[i] * grow;
            layers.push(v3(p.x, p.y, z));
        }
    };
    let (thickness, size) = bevel.map_or((0.0, 0.0), |b| (b.thickness, b.size));
    let mut contour = pts.clone();
    if segments > 0 {
        ring(&mut layers, 0.0, -thickness);
        contour = (0..n).map(|i| pts[i] + movements[i] * 0.0).collect();
    }
    // end point duplicates are dropped by triangulateShape
    if contour.len() > 2 && contour.first() == contour.last() {
        contour.pop();
    }
    let faces = earcut(&contour);
    ring(&mut layers, size, 0.0);
    ring(&mut layers, size, depth);
    if segments > 0 {
        ring(&mut layers, 0.0, depth + thickness);
    }

    let (mut pos, mut uv) = (vec![], vec![]);
    let top = 1 + segments * 2;
    let mut lid = |tri: [usize; 3]| {
        for i in tri {
            push3(&mut pos, layers[i]);
            uv.extend([layers[i].x as f32, layers[i].y as f32]);
        }
    };
    for f in &faces {
        lid([f[2], f[1], f[0]]);
    }
    for f in &faces {
        lid([f[0] + n * top, f[1] + n * top, f[2] + n * top]);
    }
    for i in (0..n).rev() {
        let j = i;
        let k = if i == 0 { n - 1 } else { i - 1 };
        for s in 0..top {
            let a = layers[j + n * s];
            let b = layers[k + n * s];
            let c = layers[k + n * (s + 1)];
            let d = layers[j + n * (s + 1)];
            for p in [a, b, d, b, c, d] {
                push3(&mut pos, p);
            }
            let along_x = (a.y - b.y).abs() < (a.x - b.x).abs();
            let w = |p: DVec3| [if along_x { p.x } else { p.y } as f32, (1.0 - p.z) as f32];
            for p in [a, b, d, b, c, d] {
                uv.extend(w(p));
            }
        }
    }
    let mut g = Geo::from_positions(pos);
    g.set("uv", 2, uv);
    g.compute_vertex_normals();
    g
}

fn signed_area(p: &[DVec2]) -> f64 {
    let n = p.len();
    let mut a = 0.0;
    let mut i = n - 1;
    for j in 0..n {
        a += p[i].x * p[j].y - p[j].x * p[i].y;
        i = j;
    }
    a * 0.5
}

fn merge_overlapping(points: &mut Vec<DVec2>) {
    let mut prev = points[0];
    let mut i = 1;
    while i <= points.len() {
        let at = i % points.len();
        let cur = points[at];
        let s = cur.abs().max_element().max(prev.abs().max_element());
        if (cur - prev).length_squared() <= 1e-20 * s * s {
            points.remove(at);
            continue;
        }
        prev = cur;
        i += 1;
    }
}

fn bevel_vec(pt: DVec2, prev: DVec2, next: DVec2) -> DVec2 {
    let p = pt - prev;
    let n = next - pt;
    let cross = p.x * n.y - p.y * n.x;
    let (t, shrink);
    if cross.abs() > f64::EPSILON {
        let pl = p.length();
        let nl = n.length();
        let ps = DVec2::new(prev.x - p.y / pl, prev.y + p.x / pl);
        let ns = DVec2::new(next.x - n.y / nl, next.y + n.x / nl);
        let sf = ((ns.x - ps.x) * n.y - (ns.y - ps.y) * n.x) / cross;
        let v = ps + p * sf - pt;
        if v.length_squared() <= 2.0 {
            return v;
        }
        t = v;
        shrink = (v.length_squared() / 2.0).sqrt();
    } else {
        let e = f64::EPSILON;
        let same = if p.x > e {
            n.x > e
        } else if p.x < -e {
            n.x < -e
        } else {
            sign(p.y) == sign(n.y)
        };
        if same {
            t = DVec2::new(-p.y, p.x);
            shrink = p.length_squared().sqrt();
        } else {
            t = p;
            shrink = (p.length_squared() / 2.0).sqrt();
        }
    }
    t / shrink
}

#[derive(Clone, Copy)]
struct Node {
    i: usize,
    p: DVec2,
    prev: usize,
    next: usize,
}

struct Ring(Vec<Node>);

impl Ring {
    fn area(&self, a: usize, b: usize, c: usize) -> f64 {
        area(self.0[a].p, self.0[b].p, self.0[c].p)
    }
    fn remove(&mut self, n: usize) {
        let Node { prev, next, .. } = self.0[n];
        self.0[next].prev = prev;
        self.0[prev].next = next;
    }
    fn filter(&mut self, start: usize, end: Option<usize>) -> usize {
        let mut end = end.unwrap_or(start);
        let mut p = start;
        loop {
            let mut again = false;
            let n = self.0[p];
            if n.p == self.0[n.next].p || self.area(n.prev, p, n.next) == 0.0 {
                self.remove(p);
                p = n.prev;
                end = n.prev;
                if p == self.0[p].next {
                    break;
                }
                again = true;
            } else {
                p = n.next;
            }
            if !again && p == end {
                break;
            }
        }
        end
    }
    fn is_ear(&self, ear: usize) -> bool {
        let e = self.0[ear];
        let (a, b, c) = (self.0[e.prev].p, e.p, self.0[e.next].p);
        if area(a, b, c) >= 0.0 {
            return false;
        }
        let lo = a.min(b).min(c);
        let hi = a.max(b).max(c);
        let mut p = self.0[e.next].next;
        while p != e.prev {
            let n = self.0[p];
            if n.p.x >= lo.x
                && n.p.x <= hi.x
                && n.p.y >= lo.y
                && n.p.y <= hi.y
                && n.p != a
                && in_triangle(a, b, c, n.p)
                && self.area(n.prev, p, n.next) >= 0.0
            {
                return false;
            }
            p = n.next;
        }
        true
    }
    fn clip(&mut self, start: usize, out: &mut Vec<[usize; 3]>, pass: u8) {
        let mut ear = start;
        let mut stop = ear;
        while self.0[ear].prev != self.0[ear].next {
            let Node { prev, next, i, .. } = self.0[ear];
            if self.is_ear(ear) {
                out.push([self.0[prev].i, i, self.0[next].i]);
                self.remove(ear);
                ear = self.0[next].next;
                stop = ear;
                continue;
            }
            ear = next;
            if ear == stop {
                match pass {
                    0 => {
                        let f = self.filter(ear, None);
                        self.clip(f, out, 1);
                    }
                    1 => {
                        let f = self.filter(ear, None);
                        let c = self.cure(f, out);
                        self.clip(c, out, 2);
                    }
                    _ => self.split(ear, out),
                }
                break;
            }
        }
    }
    fn cure(&mut self, mut start: usize, out: &mut Vec<[usize; 3]>) -> usize {
        let mut p = start;
        loop {
            let a = self.0[p].prev;
            let next = self.0[p].next;
            let b = self.0[next].next;
            if self.0[a].p != self.0[b].p
                && self.intersects(a, p, next, b)
                && self.locally_inside(a, b)
                && self.locally_inside(b, a)
            {
                out.push([self.0[a].i, self.0[p].i, self.0[b].i]);
                self.remove(p);
                self.remove(next);
                p = b;
                start = b;
            }
            p = self.0[p].next;
            if p == start {
                break;
            }
        }
        self.filter(p, None)
    }
    fn split(&mut self, start: usize, out: &mut Vec<[usize; 3]>) {
        let mut a = start;
        loop {
            let mut b = self.0[self.0[a].next].next;
            while b != self.0[a].prev {
                if self.0[a].i != self.0[b].i && self.valid_diagonal(a, b) {
                    let c = self.split_polygon(a, b);
                    let an = self.0[a].next;
                    let cn = self.0[c].next;
                    let a = self.filter(a, Some(an));
                    let c = self.filter(c, Some(cn));
                    self.clip(a, out, 0);
                    self.clip(c, out, 0);
                    return;
                }
                b = self.0[b].next;
            }
            a = self.0[a].next;
            if a == start {
                break;
            }
        }
    }
    fn valid_diagonal(&self, a: usize, b: usize) -> bool {
        let (na, nb) = (self.0[a], self.0[b]);
        self.0[na.next].i != nb.i
            && self.0[na.prev].i != nb.i
            && !self.intersects_polygon(a, b)
            && (self.locally_inside(a, b)
                && self.locally_inside(b, a)
                && self.middle_inside(a, b)
                && (self.area(na.prev, a, nb.prev) != 0.0 || self.area(a, nb.prev, b) != 0.0)
                || na.p == nb.p
                    && self.area(na.prev, a, na.next) > 0.0
                    && self.area(nb.prev, b, nb.next) > 0.0)
    }
    fn intersects(&self, p1: usize, q1: usize, p2: usize, q2: usize) -> bool {
        let [p1, q1, p2, q2] = [p1, q1, p2, q2].map(|i| self.0[i].p);
        let o1 = sign(area(p1, q1, p2));
        let o2 = sign(area(p1, q1, q2));
        let o3 = sign(area(p2, q2, p1));
        let o4 = sign(area(p2, q2, q1));
        let on = |p: DVec2, q: DVec2, r: DVec2| {
            q.x <= p.x.max(r.x) && q.x >= p.x.min(r.x) && q.y <= p.y.max(r.y) && q.y >= p.y.min(r.y)
        };
        (o1 != o2 && o3 != o4)
            || (o1 == 0.0 && on(p1, p2, q1))
            || (o2 == 0.0 && on(p1, q2, q1))
            || (o3 == 0.0 && on(p2, p1, q2))
            || (o4 == 0.0 && on(p2, q1, q2))
    }
    fn intersects_polygon(&self, a: usize, b: usize) -> bool {
        let (ai, bi) = (self.0[a].i, self.0[b].i);
        let mut p = a;
        loop {
            let n = self.0[p];
            let ni = self.0[n.next].i;
            if n.i != ai && ni != ai && n.i != bi && ni != bi && self.intersects(p, n.next, a, b) {
                return true;
            }
            p = n.next;
            if p == a {
                return false;
            }
        }
    }
    fn locally_inside(&self, a: usize, b: usize) -> bool {
        let n = self.0[a];
        if self.area(n.prev, a, n.next) < 0.0 {
            self.area(a, b, n.next) >= 0.0 && self.area(a, n.prev, b) >= 0.0
        } else {
            self.area(a, b, n.prev) < 0.0 || self.area(a, n.next, b) < 0.0
        }
    }
    fn middle_inside(&self, a: usize, b: usize) -> bool {
        let m = (self.0[a].p + self.0[b].p) / 2.0;
        let mut p = a;
        let mut inside = false;
        loop {
            let c = self.0[p].p;
            let n = self.0[self.0[p].next].p;
            if (c.y > m.y) != (n.y > m.y)
                && n.y != c.y
                && m.x < (n.x - c.x) * (m.y - c.y) / (n.y - c.y) + c.x
            {
                inside = !inside;
            }
            p = self.0[p].next;
            if p == a {
                return inside;
            }
        }
    }
    fn split_polygon(&mut self, a: usize, b: usize) -> usize {
        let a2 = self.0.len();
        let b2 = a2 + 1;
        let an = self.0[a].next;
        let bp = self.0[b].prev;
        let mut na2 = self.0[a];
        let mut nb2 = self.0[b];
        self.0[a].next = b;
        self.0[b].prev = a;
        na2.next = an;
        na2.prev = b2;
        nb2.next = a2;
        nb2.prev = bp;
        self.0.push(na2);
        self.0.push(nb2);
        self.0[an].prev = a2;
        self.0[bp].next = b2;
        b2
    }
}

fn area(p: DVec2, q: DVec2, r: DVec2) -> f64 {
    (q.y - p.y) * (r.x - q.x) - (q.x - p.x) * (r.y - q.y)
}

fn in_triangle(a: DVec2, b: DVec2, c: DVec2, p: DVec2) -> bool {
    (c.x - p.x) * (a.y - p.y) >= (a.x - p.x) * (c.y - p.y)
        && (a.x - p.x) * (b.y - p.y) >= (b.x - p.x) * (a.y - p.y)
        && (b.x - p.x) * (c.y - p.y) >= (c.x - p.x) * (b.y - p.y)
}

/// Earcut triangulation of a simple polygon (the mapbox algorithm three.js
/// ships, without holes or the z-order index used for large inputs).
pub fn earcut(points: &[DVec2]) -> Vec<[usize; 3]> {
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let mut sum = 0.0;
    let mut j = n - 1;
    for i in 0..n {
        sum += (points[j].x - points[i].x) * (points[i].y + points[j].y);
        j = i;
    }
    let mut order: Vec<usize> = (0..n).collect();
    if sum <= 0.0 {
        order.reverse();
    }
    if points[order[0]] == points[order[n - 1]] {
        order.pop();
    }
    let m = order.len();
    let mut ring = Ring(
        order
            .iter()
            .enumerate()
            .map(|(k, &i)| Node {
                i,
                p: points[i],
                prev: (k + m - 1) % m,
                next: (k + 1) % m,
            })
            .collect(),
    );
    let mut out = Vec::new();
    ring.clip(m - 1, &mut out, 0);
    out
}

/// `CatmullRomCurve3` (open, centripetal) with arc-length parameterisation.
pub struct Curve {
    points: Vec<DVec3>,
    lengths: Vec<f64>,
}

impl Curve {
    pub fn new(points: &[[f64; 3]]) -> Curve {
        let mut c = Curve {
            points: points.iter().map(|p| DVec3::from(*p)).collect(),
            lengths: Vec::new(),
        };
        let mut last = c.point(0.0);
        let mut sum = 0.0;
        c.lengths.push(0.0);
        for i in 1..=200 {
            let p = c.point(f64::from(i) / 200.0);
            sum += p.distance(last);
            c.lengths.push(sum);
            last = p;
        }
        c
    }

    pub fn point(&self, t: f64) -> DVec3 {
        let pts = &self.points;
        let l = pts.len();
        let p = (l - 1) as f64 * t;
        let mut i = p.floor() as usize;
        let mut w = p - i as f64;
        if w == 0.0 && i == l - 1 {
            i = l - 2;
            w = 1.0;
        }
        let p1 = pts[i % l];
        let p2 = pts[(i + 1) % l];
        let p0 = if i > 0 {
            pts[(i - 1) % l]
        } else {
            pts[0] - pts[1] + pts[0]
        };
        let p3 = if i + 2 < l {
            pts[i + 2]
        } else {
            pts[l - 1] - pts[l - 2] + pts[l - 1]
        };
        // three.js r180 extrapolates both missing neighbours into one shared
        // vector, so on a two-point curve `p0` ends up equal to `p3`.
        let p0 = if i == 0 && i + 2 >= l { p3 } else { p0 };
        let knot = |a: DVec3, b: DVec3| a.distance_squared(b).powf(0.25);
        let mut dt1 = knot(p1, p2);
        if dt1 < 1e-4 {
            dt1 = 1.0;
        }
        let mut dt0 = knot(p0, p1);
        if dt0 < 1e-4 {
            dt0 = dt1;
        }
        let mut dt2 = knot(p2, p3);
        if dt2 < 1e-4 {
            dt2 = dt1;
        }
        let t1 = ((p1 - p0) / dt0 - (p2 - p0) / (dt0 + dt1) + (p2 - p1) / dt1) * dt1;
        let t2 = ((p2 - p1) / dt1 - (p3 - p1) / (dt1 + dt2) + (p3 - p2) / dt2) * dt1;
        let c2 = -3.0 * p1 + 3.0 * p2 - 2.0 * t1 - t2;
        let c3 = 2.0 * p1 - 2.0 * p2 + t1 + t2;
        p1 + t1 * w + c2 * (w * w) + c3 * (w * w * w)
    }

    fn u_to_t(&self, u: f64) -> f64 {
        let a = &self.lengths;
        let il = a.len();
        let target = u * a[il - 1];
        let (mut low, mut high) = (0isize, il as isize - 1);
        while low <= high {
            let i = low + (high - low) / 2;
            let c = a[i as usize] - target;
            if c < 0.0 {
                low = i + 1;
            } else if c > 0.0 {
                high = i - 1;
            } else {
                high = i;
                break;
            }
        }
        let i = high.max(0) as usize;
        if a[i] == target {
            return i as f64 / (il - 1) as f64;
        }
        (i as f64 + (target - a[i]) / (a[i + 1] - a[i])) / (il - 1) as f64
    }

    pub fn point_at(&self, u: f64) -> DVec3 {
        self.point(self.u_to_t(u))
    }

    pub fn tangent_at(&self, u: f64) -> DVec3 {
        let t = self.u_to_t(u);
        let a = self.point((t - 0.0001).max(0.0));
        let b = self.point((t + 0.0001).min(1.0));
        unit(b - a)
    }

    /// Tangents of `computeFrenetFrames(segments, false)`.
    pub fn tangents(&self, segments: usize) -> Vec<DVec3> {
        (0..=segments)
            .map(|i| self.tangent_at(i as f64 / segments as f64))
            .collect()
    }
}

/// Catmull-Rom interpolation through station rows, `t` in `0..=1`.
pub fn samp<const N: usize>(s: &[[f64; N]], t: f64) -> [f64; N] {
    let n = s.len() - 1;
    let x = (n as f64 - 1e-6).min((t * n as f64).max(0.0));
    let i = x.floor() as usize;
    let f = x - i as f64;
    let a = s[i.saturating_sub(1)];
    let (b, c) = (s[i], s[i + 1]);
    let d = s[n.min(i + 2)];
    std::array::from_fn(|k| {
        let (p0, p1, p2, p3) = (a[k], b[k], c[k], d[k]);
        0.5 * (2.0 * p1
            + (p2 - p0) * f
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f * f
            + (3.0 * p1 - p0 - 3.0 * p2 + p3) * f * f * f)
    })
}

/// Reverse the winding of a triangle soup of positions.
pub fn flip(o: &mut [f32]) {
    for t in o.chunks_exact_mut(9) {
        for k in 0..3 {
            t.swap(3 + k, 6 + k);
        }
    }
}

/// Triangulate a `[u][v]` point grid into a position-only soup. Closed rings
/// are turned so that they face outward.
pub fn grid(p: &[Vec<DVec3>], close_v: bool, cap_a: bool, cap_b: bool) -> Geo {
    let (nu, nv) = (p.len(), p[0].len());
    let mut o: Vec<f32> = Vec::new();
    let tri = |o: &mut Vec<f32>, a: DVec3, b: DVec3, c: DVec3| {
        push3(o, a);
        push3(o, b);
        push3(o, c);
    };
    for u in 0..nu - 1 {
        for v in 0..if close_v { nv } else { nv - 1 } {
            let w = (v + 1) % nv;
            let (a, b, c, d) = (p[u][v], p[u][w], p[u + 1][v], p[u + 1][w]);
            tri(&mut o, a, b, c);
            tri(&mut o, b, d, c);
        }
    }
    let cap = |o: &mut Vec<f32>, r: &[DVec3], forward: bool| {
        let c = r.iter().copied().sum::<DVec3>() / r.len() as f64;
        for v in 0..r.len() {
            let w = (v + 1) % r.len();
            if forward {
                tri(o, c, r[v], r[w]);
            } else {
                tri(o, c, r[w], r[v]);
            }
        }
    };
    if cap_a {
        cap(&mut o, &p[0], false);
    }
    if cap_b {
        cap(&mut o, &p[nu - 1], true);
    }
    if close_v {
        let c = (p[nu >> 1][0] + p[nu >> 1][nv >> 1]) * 0.5;
        let mut vol = 0.0;
        for t in o.chunks_exact(9) {
            let [x, y, z] = [0, 1, 2].map(|k| read3(t, k) - c);
            vol += x.dot(y.cross(z));
        }
        if vol < 0.0 {
            flip(&mut o);
        }
    }
    Geo::from_positions(o)
}

/// Superellipse loft options.
pub struct Loft<'a> {
    /// Deforms each ring point; the second argument is the station position.
    pub modify: Option<&'a dyn Fn(&mut DVec3, f64)>,
    pub cap_a: bool,
    pub cap_b: bool,
    pub crease: f64,
}

impl Default for Loft<'_> {
    fn default() -> Self {
        Loft {
            modify: None,
            cap_a: true,
            cap_b: true,
            crease: 0.62,
        }
    }
}

/// Loft along Z through stations
/// `[z, cx, half width, y bottom, y top, top exp, bottom exp, widest height]`
/// with `m` rings of `n` points.
pub fn loft(s: &[[f64; 8]], m: usize, n: usize, o: &Loft<'_>) -> Geo {
    let p: Vec<Vec<DVec3>> = (0..m)
        .map(|i| {
            let [l, cx, w, yb, yt, top, bottom, wy] = samp(s, i as f64 / (m - 1) as f64);
            let ym = yb + (yt - yb) * wy;
            (0..n)
                .map(|k| {
                    let a = k as f64 / n as f64 * 6.28318;
                    let (sn, c) = a.sin_cos();
                    let e = if sn > 0.0 { 2.0 / top } else { 2.0 / bottom };
                    let h = if sn > 0.0 { yt - ym } else { ym - yb };
                    let mut q = v3(cx + w * spow(c, e), ym + h * spow(sn, e), l);
                    if let Some(f) = o.modify {
                        f(&mut q, l);
                    }
                    q
                })
                .collect()
        })
        .collect();
    creased(&grid(&p, true, o.cap_a, o.cap_b), o.crease)
}

/// A tube along a spline. `radius` is a function of the curve parameter and
/// `squash` scales the second axis.
pub fn tube(
    points: &[[f64; 3]],
    radius: impl Fn(f64) -> f64,
    seg: usize,
    rad: usize,
    squash: f64,
) -> Geo {
    let curve = Curve::new(points);
    let tangents = curve.tangents(seg);
    let rings: Vec<Vec<DVec3>> = (0..=seg)
        .map(|i| {
            let u = i as f64 / seg as f64;
            let p = curve.point_at(u);
            let t = tangents[i];
            let up = if t.y.abs() > 0.92 { DVec3::Z } else { DVec3::Y };
            let side = unit(t.cross(up));
            let top = unit(side.cross(t));
            let r = radius(u);
            (0..rad)
                .map(|k| {
                    let (sn, c) = (-(k as f64) / rad as f64 * 6.283).sin_cos();
                    p + side * (c * r) + top * (sn * r * squash)
                })
                .collect()
        })
        .collect();
    creased(&grid(&rings, true, true, true), 0.8)
}

/// Extruded airfoil. Stations are `[x, leading edge z, y, chord, angle deg]`.
pub fn wing(st: &[[f64; 5]], thickness: f64, m: usize, camber: f64) -> Geo {
    const K: usize = 9;
    let mut foil = Vec::new();
    for i in 0..=K {
        foil.push((i as f64 / K as f64, 1.0));
    }
    for i in (1..K).rev() {
        foil.push((i as f64 / K as f64, -1.0));
    }
    let p: Vec<Vec<DVec3>> = (0..m)
        .map(|i| {
            let [x, l, y, c, an] = samp(st, i as f64 / (m - 1) as f64);
            let (sn, cs) = (an * PI / 180.0).sin_cos();
            foil.iter()
                .map(|&(t, s)| {
                    let th = 5.0
                        * thickness
                        * (0.2969 * t.sqrt() - 0.126 * t - 0.3516 * t * t + 0.2843 * t.powi(3)
                            - 0.1036 * t.powi(4));
                    let cy = -camber * 4.0 * t * (1.0 - t);
                    let u = t * c;
                    let w = (cy + s * th) * c;
                    v3(x, y + u * sn + w * cs, l + u * cs - w * sn)
                })
                .collect()
        })
        .collect();
    creased(&grid(&p, true, true, true), 0.7)
}

/// Surface nets over `bounds` (`[min, max]`) with cell size `h`. Negative
/// values of `sdf` are inside. Returns indexed geometry with gradient normals.
pub fn surface_nets(sdf: impl Fn(f64, f64, f64) -> f64, bounds: [f64; 6], h: f64) -> Geo {
    let b = bounds;
    let nx = ((b[3] - b[0]) / h).ceil() as usize + 1;
    let ny = ((b[4] - b[1]) / h).ceil() as usize + 1;
    let nz = ((b[5] - b[2]) / h).ceil() as usize + 1;
    let at = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    let x_at = |i: f64| b[0] + i * h;
    let y_at = |j: f64| b[1] + j * h;
    let z_at = |k: f64| b[2] + k * h;
    let mut f = vec![1f32; nx * ny * nz];
    const CS: usize = 4;
    for k in (0..nz).step_by(CS) {
        for j in (0..ny).step_by(CS) {
            for i in (0..nx).step_by(CS) {
                let v = sdf(
                    x_at(i as f64 + 1.5),
                    y_at(j as f64 + 1.5),
                    z_at(k as f64 + 1.5),
                );
                let far = v.abs() > h * 6.0;
                for c in k..nz.min(k + CS) {
                    for bb in j..ny.min(j + CS) {
                        for a in i..nx.min(i + CS) {
                            f[at(a, bb, c)] = if far {
                                v
                            } else {
                                sdf(x_at(a as f64), y_at(bb as f64), z_at(c as f64))
                            } as f32;
                        }
                    }
                }
            }
        }
    }
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut id = vec![-1i64; nx * ny * nz];
    let mut points: Vec<DVec3> = Vec::new();
    for k in 0..nz - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let v: [f64; 8] = std::array::from_fn(|q| {
                    f64::from(f[at(i + (q & 1), j + (q >> 1 & 1), k + (q >> 2))])
                });
                let inside = v.iter().filter(|x| **x < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let (mut sum, mut c) = (DVec3::ZERO, 0.0);
                for (p, q) in EDGES {
                    if (v[p] < 0.0) == (v[q] < 0.0) {
                        continue;
                    }
                    let t = v[p] / (v[p] - v[q]);
                    let corner =
                        |n: usize| v3((n & 1) as f64, (n >> 1 & 1) as f64, (n >> 2) as f64);
                    sum += corner(p) + (corner(q) - corner(p)) * t;
                    c += 1.0;
                }
                id[at(i, j, k)] = points.len() as i64;
                let m = sum / c;
                points.push(v3(
                    x_at(i as f64 + m.x),
                    y_at(j as f64 + m.y),
                    z_at(k as f64 + m.z),
                ));
            }
        }
    }
    let mut index = Vec::new();
    let mut quad = |a: i64, b1: i64, c: i64, d: i64, s: bool| {
        if a < 0 || b1 < 0 || c < 0 || d < 0 {
            return;
        }
        let order = if s {
            [a, b1, c, b1, d, c]
        } else {
            [a, c, b1, b1, c, d]
        };
        index.extend(order.map(|v| v as u32));
    };
    for k in 1..nz - 1 {
        for j in 1..ny - 1 {
            for i in 1..nx - 1 {
                let s = f[at(i, j, k)] < 0.0;
                if s != (f[at(i + 1, j, k)] < 0.0) {
                    quad(
                        id[at(i, j - 1, k - 1)],
                        id[at(i, j, k - 1)],
                        id[at(i, j - 1, k)],
                        id[at(i, j, k)],
                        s,
                    );
                }
                if s != (f[at(i, j + 1, k)] < 0.0) {
                    quad(
                        id[at(i - 1, j, k - 1)],
                        id[at(i, j, k - 1)],
                        id[at(i - 1, j, k)],
                        id[at(i, j, k)],
                        !s,
                    );
                }
                if s != (f[at(i, j, k + 1)] < 0.0) {
                    quad(
                        id[at(i - 1, j - 1, k)],
                        id[at(i, j - 1, k)],
                        id[at(i - 1, j, k)],
                        id[at(i, j, k)],
                        s,
                    );
                }
            }
        }
    }
    const E: f64 = 0.0009;
    let normals: Vec<DVec3> = points
        .iter()
        .map(|p| {
            unit(v3(
                sdf(p.x + E, p.y, p.z) - sdf(p.x - E, p.y, p.z),
                sdf(p.x, p.y + E, p.z) - sdf(p.x, p.y - E, p.z),
                sdf(p.x, p.y, p.z + E) - sdf(p.x, p.y, p.z - E),
            ))
        })
        .collect();
    let mut g = Geo::from_positions(flat(&points));
    g.set("normal", 3, flat(&normals));
    g.index = Some(index);
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_counts_match_three() {
        let b = box_geo(1.0, 2.0, 3.0);
        assert_eq!((b.count(), b.index_count()), (24, 36));
        assert_eq!(b.bounds(), ([-0.5, -1.0, -1.5], [0.5, 1.0, 1.5]));
        let c = cylinder(1.0, 1.0, 2.0, 8);
        assert_eq!((c.count(), c.index_count()), (52, 96));
        let s = sphere(1.0, 8, 6);
        assert_eq!((s.count(), s.index_count()), (63, 240));
        assert_eq!(b.to_non_indexed().count(), 36);
    }
}

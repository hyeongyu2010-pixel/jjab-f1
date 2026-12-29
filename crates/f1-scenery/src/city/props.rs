//! 가로등, 가로수, 야자수, 컨테이너, 벤치.

use std::collections::BTreeMap;

use f1_core::city::plan::{COLS, PROMENADE};
use f1_core::city::strip::StripKind;
use f1_core::city::{heading, warp, Zone, CURB};
use f1_core::jsmath::{atan2, cos, sin, Lcg};
use f1_gen::geom::{merge, v3, Geo};
use f1_gen::paint::Canvas;
use glam::{DMat4, DVec3};

use super::facade::cuboid;
use super::ground::LAWN;
use super::{Layer, Site};
use crate::builder::*;
use crate::canvas::{self, finish};
use crate::prims::{self, bx, cylinder_ex, moved, painted};
use crate::trees::{tree_geo, Kind};
use crate::types::*;

/// 소품 묶음의 크기. 묶음마다 거리로 단계를 바꾼다.
const CELL: f64 = 150.0;

#[derive(Default)]
pub(super) struct Set {
    cells: BTreeMap<(i32, i32), Vec<Instance>>,
}

impl Set {
    pub(super) fn add(&mut self, p: DVec3, yaw: f64, scale: f64, param: [f32; 4]) {
        let key = |v: f64| (v / CELL).floor() as i32;
        self.cells
            .entry((key(p.z), key(p.x)))
            .or_default()
            .push(Instance {
                transform: prims::trs(p, prims::yaw(yaw), DVec3::splat(scale)),
                color: [1.0; 4],
                param,
            });
    }

    fn stretch(&mut self, p: DVec3, yaw: f64, scale: DVec3) {
        self.add(p, yaw, 1.0, [0.0; 4]);
        let key = |v: f64| (v / CELL).floor() as i32;
        if let Some(i) = self
            .cells
            .get_mut(&(key(p.z), key(p.x)))
            .and_then(|l| l.last_mut())
        {
            i.transform = prims::trs(p, prims::yaw(yaw), scale);
        }
    }

    pub(super) fn flush(
        self,
        b: &mut Builder,
        label: &'static str,
        lods: &[Lod],
        shadow: (bool, bool),
    ) {
        for list in self.cells.into_values() {
            b.group(label, lods.to_vec(), list, shadow);
        }
    }
}

pub(super) fn part(c: &str, g: Geo) -> Geo {
    painted(g.to_non_indexed(), hex(c))
}

/// 가로등: 뿌리가 원점, 팔은 -z로 뻗는다.
fn lamp() -> [Geo; 2] {
    let near = merge([
        part(
            "#6d7377",
            moved(cylinder_ex(0.06, 0.11, 8.6, 8, 1, true), 0.0, 4.3, 0.0),
        ),
        part("#5d6266", bx(0.36, 0.5, 0.36, 0.0, 0.25, 0.0)),
        part("#6d7377", bx(0.08, 0.08, 2.4, 0.0, 8.55, -1.1)),
        part("#40464a", bx(0.34, 0.12, 0.9, 0.0, 8.5, -2.3)),
        part("#fff1cf", bx(0.24, 0.03, 0.7, 0.0, 8.43, -2.3)),
    ]);
    let far = merge([
        part(
            "#6d7377",
            moved(cylinder_ex(0.07, 0.11, 8.6, 3, 1, true), 0.0, 4.3, 0.0),
        ),
        part("#50565a", bx(0.2, 0.12, 2.8, 0.0, 8.52, -1.35)),
    ]);
    [near, far]
}

fn frond() -> Texture {
    let mut g = Canvas::new(256, 512);
    let mut rng = Lcg(77);
    g.round_caps();
    g.stroke_style("rgb(96,104,52)");
    g.line_width(7.0);
    g.begin_path();
    g.move_to(128.0, 510.0);
    g.line_to(128.0, 14.0);
    g.stroke();
    for i in 0..96 {
        let t = f64::from(i) / 95.0;
        let y = 480.0 - t * 460.0;
        let l = 122.0 * (std::f64::consts::PI * (0.12 + t * 0.84)).sin().max(0.12);
        for sg in [-1.0, 1.0] {
            let v = 74.0 + rng.next_f64() * 60.0;
            g.stroke_style(&format!(
                "rgb({},{},{})",
                (v * 0.62) as i64,
                (v * 0.95) as i64,
                (v * 0.42) as i64
            ));
            g.line_width(4.0 + rng.next_f64() * 2.0);
            g.begin_path();
            g.move_to(128.0, y);
            g.line_to(128.0 + sg * l, y - 26.0 - rng.next_f64() * 16.0);
            g.stroke();
        }
    }
    finish("frond", g, false, 4)
}

/// 야자수. `aF`는 나무 셰이더의 규칙을 따른다.
fn palm(near: bool) -> Geo {
    let (mut pos, mut nrm, mut uv, mut f) = (vec![], vec![], vec![], vec![]);
    let h = 8.4;
    let trunk = merge((0..if near { 4 } else { 1 }).map(|k| {
        let n = if near { 4.0 } else { 1.0 };
        let y = f64::from(k) / n;
        let r = |t: f64| 0.24 - 0.1 * t;
        moved(
            cylinder_ex(
                r(y + 1.0 / n),
                r(y),
                h / n,
                if near { 8 } else { 4 },
                1,
                true,
            ),
            0.0,
            h * (y + 0.5 / n),
            0.0,
        )
    }))
    .to_non_indexed();
    pos.extend_from_slice(trunk.positions());
    // 위로 갈수록 휜다
    for p in pos.chunks_mut(3) {
        let t = p[1] / h as f32;
        p[0] += 0.4 * t * t;
    }
    nrm.extend_from_slice(&trunk.attr("normal").expect("normal").data);
    uv.resize(trunk.count() * 2, 0.0);
    f.resize(trunk.count(), 0.0);
    let (n, seg) = if near { (17, 5) } else { (8, 2) };
    let top = v3(0.4, h, 0.0);
    for k in 0..n {
        let a = f64::from(k) * 2.399;
        let lift = 0.95 - 1.25 * f64::from(k) / f64::from(n);
        let len = 3.1;
        let wide = if near { 0.62 } else { 0.9 };
        let (sa, ca) = (sin(a), cos(a));
        let at = |t: f64| {
            let out = len * t * (1.0 - 0.18 * t);
            top + v3(ca * out, lift * len * t * 0.62 - 1.9 * t * t, sa * out)
        };
        let across = v3(-sa, 0.0, ca) * wide;
        for s in 0..seg {
            let (t0, t1) = (
                f64::from(s) / f64::from(seg),
                f64::from(s + 1) / f64::from(seg),
            );
            let (p0, p1) = (at(t0), at(t1));
            let quad = [
                (p0 - across, [0.0, t0]),
                (p0 + across, [1.0, t0]),
                (p1 + across, [1.0, t1]),
                (p0 - across, [0.0, t0]),
                (p1 + across, [1.0, t1]),
                (p1 - across, [0.0, t1]),
            ];
            for (p, q) in quad {
                prims::push3(&mut pos, p);
                let m = (p - top).normalize_or(DVec3::Y) * 0.5 + DVec3::Y * 0.8;
                prims::push3(&mut nrm, m.normalize());
                uv.extend(q.map(|v| v as f32));
                f.push((0.78 + 0.22 * t0) as f32);
            }
        }
    }
    let mut g = prims::build(pos, nrm, uv, None);
    g.set("aF", 1, f);
    g
}

fn bench() -> Geo {
    merge([
        part("#8a623c", bx(1.8, 0.07, 0.42, 0.0, 0.44, 0.0)),
        part("#8a623c", bx(1.8, 0.36, 0.06, 0.0, 0.72, 0.22)),
        part("#474c4f", bx(0.07, 0.44, 0.4, -0.7, 0.22, 0.0)),
        part("#474c4f", bx(0.07, 0.44, 0.4, 0.7, 0.22, 0.0)),
    ])
}

struct Sets {
    lamps: Set,
    trees: Set,
    palms: Set,
    benches: Set,
}

pub(super) fn props(b: &mut Builder, s: &Site) {
    let mut o = Sets {
        lamps: Set::default(),
        trees: Set::default(),
        palms: Set::default(),
        benches: Set::default(),
    };
    let mut rng = Lcg(0x5eed);
    let dens = b.q.trees.min(1.0);
    for k in &s.city.blocks {
        let green = matches!(
            k.zone,
            Zone::Tower | Zone::Shops | Zone::Plaza | Zone::Flats | Zone::Park | Zone::Dome
        );
        // 보도를 따라: (안으로 들어간 거리, 간격)
        let sides = [
            (true, k.v0, 1.0, k.u0, k.u1),
            (true, k.v1, -1.0, k.u0, k.u1),
            (false, k.u0, 1.0, k.v0, k.v1),
            (false, k.u1, -1.0, k.v0, k.v1),
        ];
        for (along_u, edge, into, a, e) in sides {
            if k.zone == Zone::Waterfront && (!along_u || into < 0.0) {
                continue;
            }
            let put = |inset: f64, t: f64| {
                if along_u {
                    [t, edge + into * inset]
                } else {
                    [edge + into * inset, t]
                }
            };
            let n = ((e - a - 24.0) / 32.0).round().max(1.0) as usize;
            for i in 0..=n {
                let t = a + 12.0 + (e - a - 24.0) * i as f64 / n as f64;
                let [u, v] = put(0.75, t);
                // 팔이 차도를 향한다
                let face = heading(u, v)
                    + if along_u {
                        if into > 0.0 {
                            0.0
                        } else {
                            std::f64::consts::PI
                        }
                    } else if into > 0.0 {
                        -std::f64::consts::FRAC_PI_2
                    } else {
                        std::f64::consts::FRAC_PI_2
                    };
                stand(s, &mut o.lamps, u, v, -face, 1.0, [0.0; 4], 0.25);
            }
            if !green {
                continue;
            }
            let n = ((e - a - 30.0) / 11.0).max(0.0) as usize;
            for i in 0..=n {
                let r = rng.next_f64();
                let size = 0.62 + 0.24 * rng.next_f64();
                if r > dens || i % 3 == 2 && k.zone == Zone::Shops {
                    continue;
                }
                let t = a + 17.0 + (e - a - 34.0) * i as f64 / n.max(1) as f64;
                let [u, v] = put(1.35, t);
                stand(
                    s,
                    &mut o.trees,
                    u,
                    v,
                    r * 40.0,
                    size,
                    tree_param(u, v, r),
                    1.2,
                );
            }
        }
        inside(s, &mut o, &mut rng, k, dens);
    }
    // 고가도로의 가로등
    for t in s.city.strips.iter().filter(|t| t.kind == StripKind::Deck) {
        let (mut next, mut left) = (12.0, true);
        for i in 0..t.len() {
            if t.s[i] < next {
                continue;
            }
            next += 30.0;
            left = !left;
            let d = (t.half + 0.2) * if left { 1.0 } else { -1.0 };
            let (p, c) = (t.side(i, d), t.p[i]);
            let yaw = atan2(p[0] - c[0], p[2] - c[2]);
            o.lamps.add(v3(p[0], p[1], p[2]), yaw, 1.0, [0.0; 4]);
        }
    }
    // 해안 야자수 두 줄
    let (u0, u1) = (COLS[0].at + 20.0, COLS[COLS.len() - 1].at - 20.0);
    let mut u = u0;
    while u < u1 {
        for v in [386.0, 441.0, 460.0] {
            let r = rng.next_f64();
            let (u, size) = (u + r * 3.0, 0.9 + 0.35 * rng.next_f64());
            stand(
                s,
                &mut o.palms,
                u,
                v,
                r * 40.0,
                size,
                tree_param(u, v, r),
                1.5,
            );
        }
        if rng.next_f64() < 0.6 {
            stand(s, &mut o.benches, u + 7.0, 457.5, 0.0, 1.0, [0.0; 4], 1.0);
        }
        u += 15.0;
    }
    // 잔디밭의 나무
    for _ in 0..(900.0 * dens) as usize {
        let (r, q) = (rng.next_f64(), rng.next_f64());
        let u = u0 + (u1 - u0) * rng.next_f64();
        let v = LAWN[0] + 4.0 + (LAWN[1] - LAWN[0] - 8.0) * r;
        if (u / 80.0 - (u / 80.0).round()).abs() * 80.0 < 9.0 || u > 1080.0 {
            continue;
        }
        stand(
            s,
            &mut o.trees,
            u,
            v,
            q * 40.0,
            0.6 + 0.35 * q,
            tree_param(u, v, q),
            1.5,
        );
    }
    super::landmarks::woods(
        s,
        dens,
        |set, p, size, q| set.add(p, q * 40.0, size, tree_param(p.x, p.z, q)),
        &mut o.trees,
    );
    stand_all(b, o);
    containers(b, s, &mut rng);
    if s.race.is_none() {
        signals(b);
    }
}

/// 신호등의 기둥과 꺼진 등. 켜진 등은 `f1-view`가 그린다.
fn signals(b: &mut Builder) {
    let steel = "#5b6165";
    let pole = merge([
        part(
            steel,
            moved(cylinder_ex(0.09, 0.14, 6.1, 8, 1, true), 0.0, 3.05, 0.0),
        ),
        part("#4d5357", bx(0.44, 0.4, 0.44, 0.0, 0.2, 0.0)),
    ]);
    let arm = part(steel, bx(1.0, 0.12, 0.12, 0.5, 0.0, 0.0));
    let mut head = vec![part("#17191b", bx(1.56, 0.46, 0.2, 0.0, 0.0, 0.0))];
    for (k, c) in ["#3a0d0b", "#3a2a0b", "#0b2a1e", "#0b2a1e"]
        .iter()
        .enumerate()
    {
        let x = -0.54 + 0.36 * k as f64;
        head.push(part(c, bx(0.27, 0.27, 0.03, x, 0.0, 0.105)));
        head.push(part("#0d0e0f", bx(0.31, 0.03, 0.2, x, 0.17, 0.18)));
    }
    let head = merge(head);
    let (mut poles, mut arms, mut heads) = (Set::default(), Set::default(), Set::default());
    for h in &f1_core::city::roads::roads().heads {
        let [fx, fz] = h.face;
        let yaw = fx.atan2(fz);
        let p = v3(h.p[0], h.p[1], h.p[2]);
        let top = v3(h.pole[0], h.p[1] + 0.3, h.pole[2]);
        poles.add(v3(h.pole[0], h.pole[1], h.pole[2]), yaw, 1.0, [0.0; 4]);
        heads.add(p, yaw, 1.0, [0.0; 4]);
        let d = p + v3(0.0, 0.3, 0.0) - top;
        arms.stretch(top, (-d.z).atan2(d.x), v3(d.length(), 1.0, 1.0));
    }
    let material = b.shared.vc;
    for (label, set, g) in [
        ("signal pole", poles, pole),
        ("signal arm", arms, arm),
        ("signal head", heads, head),
    ] {
        let lod = Lod {
            mesh: mesh_of(&g),
            material,
            distance: 420.0,
        };
        set.flush(b, label, &[lod], CAST);
    }
}

fn tree_param(u: f64, v: f64, h: f64) -> [f32; 4] {
    [h as f32, u as f32, v as f32, 0.0]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stand(
    s: &Site,
    set: &mut Set,
    u: f64,
    v: f64,
    yaw: f64,
    size: f64,
    param: [f32; 4],
    pad: f64,
) {
    let [x, z] = warp(u, v);
    if !s.free(x, z, pad) || s.city.strips_at(x, z, 1.5).next().is_some() {
        return;
    }
    let y = s.street_y(x, z)[0] + CURB;
    set.add(v3(x, y, z), yaw, size, param);
}

/// 공원과 광장, 아파트 단지 안쪽의 나무.
fn inside(s: &Site, o: &mut Sets, rng: &mut Lcg, k: &f1_core::city::Block, dens: f64) {
    let area = (k.u1 - k.u0) * (k.v1 - k.v0);
    let n = match k.zone {
        Zone::Park => area / 190.0,
        Zone::Flats => area / 420.0,
        Zone::Dome => area / 700.0,
        Zone::Plaza => area / 520.0,
        _ => 0.0,
    };
    for _ in 0..(n * dens) as usize {
        let (a, c, r, q) = (
            rng.next_f64(),
            rng.next_f64(),
            rng.next_f64(),
            rng.next_f64(),
        );
        let u = k.u0 + 9.0 + (k.u1 - k.u0 - 18.0) * a;
        let v = k.v0 + 9.0 + (k.v1 - k.v0 - 18.0) * c;
        let [x, z] = warp(u, v);
        let built = s.city.buildings.iter().any(|b| {
            let (dx, dz) = (x - b.c[0], z - b.c[1]);
            let (sa, ca) = (sin(b.ang), cos(b.ang));
            (dx * ca + dz * sa).abs() < b.half[0] + 2.2
                && (dz * ca - dx * sa).abs() < b.half[1] + 2.2
        });
        // 공원 가운데는 트인 잔디밭이다
        let (cu, cv) = ((k.u0 + k.u1) * 0.5, (k.v0 + k.v1) * 0.5);
        let open = k.zone == Zone::Park
            && ((u - cu) / (k.u1 - k.u0)).powi(2) + ((v - cv) / (k.v1 - k.v0)).powi(2) < 0.055;
        if built || open {
            continue;
        }
        stand(
            s,
            &mut o.trees,
            u,
            v,
            r * 40.0,
            0.75 + 0.5 * q,
            tree_param(u, v, r),
            1.5,
        );
    }
}

/// 머리가 뿌리에서 도로 쪽으로 나간 거리.
const ARM: f64 = 2.3;

/// 등이 바닥을 비추는 지도.
fn lights(lamps: &Set) -> crate::Lights {
    const CELL: f64 = 3.0;
    const REACH: f64 = 26.0;
    const HEAD: f64 = 8.4;
    let heads: Vec<DVec3> = lamps
        .cells
        .values()
        .flatten()
        .map(|i| i.transform.transform_point3(v3(0.0, 0.0, -ARM)))
        .collect();
    let (lo, hi) = heads
        .iter()
        .fold((DVec3::MAX, DVec3::MIN), |(a, b), &p| (a.min(p), b.max(p)));
    let (x0, z0) = (lo.x - REACH - CELL, lo.z - REACH - CELL);
    let size = [hi.x - x0, hi.z - z0].map(|v| ((v + REACH + CELL) / CELL).ceil() as usize);
    // 고가도로와 그 밑이 겹치면 더 밝은 쪽의 높이를 쓴다
    let mut sum = vec![[0.0f32; 3]; size[0] * size[1]];
    for p in &heads {
        let (cx, cz) = ((p.x - x0) / CELL, (p.z - z0) / CELL);
        let r = REACH / CELL;
        for j in (cz - r).ceil() as usize..=(cz + r) as usize {
            for i in (cx - r).ceil() as usize..=(cx + r) as usize {
                let (dx, dz) = (i as f64 + 0.5 - cx, j as f64 + 0.5 - cz);
                let d2 = (dx * dx + dz * dz) * CELL * CELL;
                let edge = (1.0 - d2 / (REACH * REACH)).max(0.0);
                // 갓이 옆으로 퍼뜨려서 점광원보다 완만하다
                let e = (edge * HEAD * HEAD / (HEAD * HEAD + d2)) as f32;
                let q = &mut sum[j * size[0] + i];
                let y = p.y as f32;
                if q[2] > 0.0 && (q[1] / q[2] - y).abs() > 4.0 {
                    if e > q[2] {
                        *q = [e, y * e, e];
                    }
                    continue;
                }
                *q = [q[0] + e, q[1] + y * e, q[2] + e];
            }
        }
    }
    let heights = [lo.y as f32 - 1.0, hi.y as f32 + 1.0];
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let texels = sum
        .iter()
        .map(|q| {
            if q[2] <= 0.0 {
                return [0; 4];
            }
            let l = [1.0, 0.80, 0.56].map(|c: f32| byte((c * q[0] / 1.6).sqrt()));
            let y = (q[1] / q[2] - heights[0]) / (heights[1] - heights[0]);
            [l[0], l[1], l[2], byte(y)]
        })
        .collect();
    crate::Lights {
        size: size.map(|v| v as u32),
        rect: [
            x0,
            z0,
            x0 + size[0] as f64 * CELL,
            z0 + size[1] as f64 * CELL,
        ]
        .map(|v| v as f32),
        heights,
        texels,
    }
}

fn stand_all(b: &mut Builder, o: Sets) {
    let vc = b.shared.vc;
    let lod = |g: &Geo, material: MaterialId, distance: f64| Lod {
        mesh: mesh_of(g),
        material,
        distance: distance as f32,
    };
    let far = b.q.far;
    let [near, simple] = lamp();
    let lods = [lod(&near, vc, 150.0), lod(&simple, vc, 700.0 * far)];
    b.lights = Some(lights(&o.lamps));
    let bulb = b.mat(Material {
        shader: Shader::Glow,
        color: [1.0, 0.86, 0.62, 1.0],
        user: super::glow(0.0, 7.0),
        ..Default::default()
    });
    let lens = [
        lod(&bx(0.26, 0.04, 0.72, 0.0, 8.42, -ARM), bulb, 150.0),
        lod(&bx(0.5, 0.2, 0.9, 0.0, 8.42, -ARM), bulb, 900.0 * far),
    ];
    let mut glow = Set::default();
    glow.cells.clone_from(&o.lamps.cells);
    glow.flush(b, "lamps", &lens, NONE);
    o.lamps.flush(b, "lamps", &lods, CAST);
    o.benches
        .flush(b, "benches", &[lod(&bench(), vc, 260.0 * far)], CAST);
    let leaf = |b: &mut Builder, tex: Texture| {
        let tex = b.tex(tex);
        b.mat(Material {
            shader: Shader::Leaf,
            textures: [Some(tex), None, None, None],
            roughness: 0.86,
            blend: Blend::Mask,
            alpha_cutoff: 0.42,
            double_sided: true,
            ..Default::default()
        })
    };
    let near_at = b.q.tree_near + 70.0;
    let m = leaf(b, canvas::leaves("leaf_broad", false));
    let lods = [
        lod(&tree_geo(Kind::Broad, true), m, near_at),
        lod(&tree_geo(Kind::Broad, false), m, 1200.0 * far),
    ];
    o.trees.flush(b, "trees", &lods, BOTH);
    let m = leaf(b, frond());
    let lods = [
        lod(&palm(true), m, near_at),
        lod(&palm(false), m, 1500.0 * far),
    ];
    o.palms.flush(b, "palms", &lods, BOTH);
}

const BOXES: [&str; 6] = [
    "#a33a2a", "#2a5a86", "#3b7a52", "#c07a26", "#8b8f91", "#b9b3a4",
];

/// 항구의 컨테이너 더미와 크레인.
fn containers(b: &mut Builder, s: &Site, rng: &mut Lcg) {
    let mut l = Layer::default();
    for k in s.city.blocks.iter().filter(|k| k.zone == Zone::Harbour) {
        let mut v = k.v0 + 14.0;
        while v < k.v1 - 12.0 {
            let mut u = k.u0 + 14.0;
            while u < k.u1 - 14.0 {
                let [x, z] = warp(u, v);
                let clear = s.city.buildings.iter().all(|q| {
                    f1_core::jsmath::hypot(x - q.c[0], z - q.c[1])
                        > f1_core::jsmath::hypot(q.half[0], q.half[1]) + 8.0
                }) && s.free(x, z, 8.0)
                    && s.city.strips_at(x, z, 8.0).next().is_none();
                let n = (rng.next_f64() * 4.6) as usize;
                if clear {
                    let y = s.street_y(x, z)[0] + CURB - 0.05;
                    for i in 0..n {
                        let c = hex(BOXES[(rng.next_f64() * 6.0) as usize % 6]);
                        let y = y + i as f64 * 2.62;
                        cuboid(
                            l.at(x, z),
                            [x, z],
                            heading(u, v),
                            [6.05, 1.22],
                            y,
                            y + 2.59,
                            c,
                        );
                    }
                }
                u += 13.4;
            }
            v += if (v / 2.9) as i64 % 4 == 3 { 9.0 } else { 2.9 };
        }
    }
    let m = b.shared.vc;
    l.flush(b, "containers", m, BOTH);
    // 부두 크레인
    let crane = merge([
        part("#c8502a", bx(1.4, 38.0, 1.4, -9.0, 19.0, -8.0)),
        part("#c8502a", bx(1.4, 38.0, 1.4, 9.0, 19.0, -8.0)),
        part("#c8502a", bx(1.4, 38.0, 1.4, -9.0, 19.0, 8.0)),
        part("#c8502a", bx(1.4, 38.0, 1.4, 9.0, 19.0, 8.0)),
        part("#c8502a", bx(19.0, 1.6, 1.4, 0.0, 14.0, -8.0)),
        part("#c8502a", bx(19.0, 1.6, 1.4, 0.0, 14.0, 8.0)),
        part("#d9d6cf", bx(3.0, 2.4, 78.0, 0.0, 38.5, 16.0)),
        part("#c8502a", bx(1.2, 22.0, 1.2, 0.0, 50.0, -4.0)),
        part("#e8e6e0", bx(5.0, 4.0, 6.0, 0.0, 35.0, 6.0)),
    ]);
    let mut list = Vec::new();
    for u in [1110.0, 1230.0, 1350.0] {
        let v = PROMENADE - 18.0;
        let [x, z] = warp(u, v);
        let y = s.street_y(x, z)[0];
        list.push(Instance::new(DMat4::from_rotation_translation(
            prims::yaw(-heading(u, v)),
            v3(x, y, z),
        )));
    }
    b.instanced("cranes", &crane, m, list, CAST);
}

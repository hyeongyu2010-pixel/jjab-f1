//! `pit`, `boardSign`, `props` and `paints`: pit building, pit wall stands,
//! leaderboard screen, start gantry, brake boards, marshal posts, billboard
//! bridges and painted ads.

use std::f64::consts::PI;

use f1_core::jsmath;
use f1_core::people::TEAMS;
use f1_core::track::{hash, surf};
use f1_gen::geom::{self, merge, v3, Geo};
use glam::DMat4;

use crate::builder::*;
use crate::canvas::{self, NB};
use crate::prims::{self, apply, bx, moved, painted};
use crate::strip::row_v;
use crate::types::*;

/// A box with a constant vertex color.
fn cbox(color: &str, w: f64, h: f64, d: f64, x: f64, y: f64, z: f64) -> Geo {
    painted(bx(w, h, d, x, y, z).to_non_indexed(), hex(color))
}

fn map_uv(g: &mut Geo, f: impl Fn(f64, f64) -> (f64, f64)) {
    let uv = &mut g.attr_mut("uv").expect("uv").data;
    for p in uv.chunks_mut(2) {
        let (u, v) = f(f64::from(p[0]), f64::from(p[1]));
        p[0] = u as f32;
        p[1] = v as f32;
    }
}

pub fn pit(b: &mut Builder) {
    let t = b.t;
    let pb = &b.g.pit_b;
    let sg = pb.side;
    let edge = if sg > 0.0 { &t.bl } else { &t.br };
    const BAY: f64 = 12.0;
    let cnt = ((pb.s1 - pb.s0) / BAY).floor() as usize;
    let x = |v: f64| -sg * v;
    let lit_c = hex("#fff6e6");
    let lit = b.mat(Material {
        emissive: lit_c.map(|c| c * 2.2),
        ..Default::default()
    });
    let (vc, glass) = (b.shared.vc, b.shared.glass);
    let (w, h1) = (pb.dep, 4.6);
    let mut signs = Vec::new();
    for k in 0..cnt {
        let i = b.at_s(pb.s0 + (k as f64 + 0.5) * BAY);
        let team = &TEAMS[k % TEAMS.len()];
        let m = b.frame(i, sg, f64::from(edge[i]) + pb.off, 0.0).matrix();
        #[rustfmt::skip]
        let parts = [
            cbox("#3c3f42", w, 0.06, BAY, x(w / 2.0), 0.03, 0.0),
            cbox("#d7d8d6", 0.3, h1, BAY, x(w - 0.15), h1 / 2.0, 0.0),
            cbox("#e3e3e0", w, h1, 0.25, x(w / 2.0), h1 / 2.0, -BAY / 2.0),
            cbox("#d3d4d2", w, 0.35, BAY, x(w / 2.0), h1 + 0.1, 0.0),
            cbox(team.c[0], 0.5, 1.0, BAY, x(0.2), h1 - 0.35, 0.0),
            cbox(team.c[1], 0.52, 0.14, BAY, x(0.2), h1 - 0.92, 0.0),
            cbox("#24272a", 0.35, h1, 0.7, x(0.1), h1 / 2.0, -BAY / 2.0),
            cbox(team.c[0], w * 0.5, 1.1, 0.7, x(w * 0.55), 0.55, BAY / 2.0 - 0.8),
            cbox("#1f2224", 1.1, 1.0, 1.6, x(w - 1.2), 0.5, -2.0),
            cbox(team.c[2], 1.1, 1.0, 1.6, x(w - 1.2), 0.5, 1.6),
            cbox("#0d1215", 0.12, 1.6, 3.2, x(w - 0.4), 2.4, 0.0),
            cbox("#c9cac8", w + 2.2, 0.3, BAY, x(w / 2.0 - 0.8), 9.2, 0.0),
            cbox("#8f9396", w - 2.4, 0.25, BAY, x(w / 2.0 + 1.0), h1 + 0.3, 0.0),
            cbox("#aab0b3", 0.12, 1.05, BAY, x(0.5), 9.85, 0.0),
            cbox("#aab0b3", 0.14, 1.1, BAY, x(0.6), h1 + 0.85, 0.0),
        ];
        let body = merge(parts.map(|g| apply(g, &m)));
        b.add("pitbuilding", &body, vc, BOTH);
        let pane = bx(0.1, 3.6, BAY - 0.3, x(2.6), h1 + 2.5, 0.0);
        b.add("pitglass", &apply(pane, &m), glass, NONE);
        let lamps = merge(
            [-3.0, 3.0].map(|z| apply(bx(w * 0.7, 0.06, 0.22, x(w * 0.5), h1 - 0.12, z), &m)),
        );
        b.add("pitlights", &lamps, lit, NONE);
        signs.push((m, k % TEAMS.len()));
    }
    // Team name boards.
    let atlas = b.tex(canvas::team_signs());
    let sm = b.mapped(atlas, 0.6, false);
    let boards: Vec<Geo> = signs
        .iter()
        .map(|&(m, j)| {
            let mut g = geom::plane(8.0, 1.0);
            map_uv(&mut g, |u, v| {
                (u, 1.0 - (j as f64 + 1.0 - v) * 128.0 / 1408.0)
            });
            g.rotate_y(if sg > 0.0 { PI / 2.0 } else { -PI / 2.0 });
            g.translate(x(-0.08), 4.25, 0.0);
            apply(g, &m)
        })
        .collect();
    b.add_merged("pitsigns", boards, sm, NONE);
    // Pit wall gantries.
    let p = t.pit;
    let wall = if sg > 0.0 { &t.wl } else { &t.wr };
    let mut stands = Vec::new();
    for k in 0..cnt {
        let i = b.at_s(pb.s0 + (k as f64 + 0.5) * BAY);
        let m = b
            .frame(i, sg, f64::from(wall[i]) + p.off0 + 1.1, 0.0)
            .matrix();
        let team = &TEAMS[k % TEAMS.len()];
        let mut parts = vec![
            cbox("#33373a", 1.5, 0.12, 4.0, 0.0, 0.5, 0.0),
            cbox("#14181b", 0.12, 1.0, 3.6, sg * 0.55, 1.5, 0.0),
            cbox(team.c[0], 1.9, 0.1, 4.4, 0.0, 3.0, 0.0),
        ];
        for [px, pz] in [[-0.6, 1.9], [-0.6, -1.9], [0.6, 1.9], [0.6, -1.9]] {
            parts.push(cbox("#777", 0.08, 2.6, 0.08, px, 1.7, pz));
        }
        for z in [-1.2, 0.0, 1.2] {
            parts.push(cbox("#1c1f22", 0.36, 0.5, 0.36, -sg * 0.1, 0.8, z));
        }
        stands.push(merge(parts.into_iter().map(|g| apply(g, &m))));
    }
    b.add_merged("pitgantries", stands, vc, BOTH);
}

/// The trackside screen showing the leaderboard. Returns its texture.
fn board_sign(b: &mut Builder) -> TextureId {
    let t = b.t;
    let sg = -t.pit.side;
    let edge = if sg > 0.0 { &t.bl } else { &t.br };
    let frame = |b: &Builder, s: f64| {
        let i = b.at_s(s);
        b.frame(i, sg, f64::from(edge[i]) + 7.5, 0.0)
    };
    let s0 = [168.0, 210.0, 250.0, 130.0, 300.0, 350.0, 90.0, 420.0]
        .into_iter()
        .find(|&s| {
            let p = frame(b, s).p;
            !b.g.near_stand(t, p.x, p.z)
        })
        .unwrap_or(168.0);
    let m = frame(b, s0).matrix();
    let mut parts = vec![
        cbox("#15181c", 12.4, 7.9, 0.5, 0.0, 8.2, -0.3),
        cbox("#3a4046", 12.7, 0.18, 0.7, 0.0, 12.2, -0.28),
        cbox("#3a4046", 12.7, 0.18, 0.7, 0.0, 4.2, -0.28),
    ];
    for px in [-4.4, 4.4] {
        parts.push(cbox("#8d959b", 0.34, 6.4, 0.34, px, 1.1, -0.5));
        let mut brace = cbox("#8d959b", 0.2, 7.2, 0.2, px, 2.6, -2.0);
        brace.rotate_x(0.24);
        parts.push(brace);
    }
    let vc = b.shared.vc;
    b.add_at("screenframe", &merge(parts), vc, m, CAST);
    let tex = b.tex(canvas::leaderboard(t.meta.name, &[]));
    let screen = b.mat(Material {
        color: [0.0, 0.0, 0.0, 1.0],
        emissive: [1.1; 3],
        emissive_map: Some(tex),
        roughness: 0.35,
        ..Default::default()
    });
    let at = m * DMat4::from_translation(v3(0.0, 8.2, -0.03));
    b.add_at("screen", &geom::plane(12.0, 7.5), screen, at, NONE);
    tex
}

/// Start gantry with its five light materials.
fn gantry(b: &mut Builder) -> Vec<MaterialId> {
    let t = b.t;
    let i = b.at_s(4.0);
    let a = f64::from(t.wl[i]) + 2.2;
    let w = f64::from(t.wr[i]) + 2.2;
    let m = b.frame(i, 1.0, 0.0, 0.0).matrix();
    const STEEL: &str = "#c9ccce";
    let mut parts = Vec::new();
    for x in [-a, w] {
        for [u, v] in [[-0.3, -0.3], [0.3, -0.3], [-0.3, 0.3], [0.3, 0.3]] {
            parts.push(cbox(STEEL, 0.1, 7.6, 0.1, x + u, 3.8, v));
        }
        let mut y = 0.6;
        while y < 7.4 {
            parts.push(cbox(STEEL, 0.6, 0.06, 0.06, x, y, -0.3));
            parts.push(cbox(STEEL, 0.06, 0.06, 0.6, x - 0.3, y, 0.0));
            y += 0.9;
        }
    }
    let (len, mid) = (a + w + 0.7, (w - a) / 2.0);
    for (y, z) in [(7.5, -0.35), (7.5, 0.35), (6.5, -0.35)] {
        parts.push(cbox(STEEL, len, 0.1, 0.1, mid, y, z));
    }
    parts.push(cbox("#16181b", len, 1.3, 0.16, mid, 7.1, 0.5));
    parts.push(cbox("#0d0e10", 4.4, 1.15, 0.4, 0.0, 5.75, 0.3));
    let vc = b.shared.vc;
    b.add_at("gantry", &merge(parts), vc, m, CAST);

    let off = hex("#1a0504");
    let lamps = (0..5)
        .map(|k| {
            let lamp = b.mat(Material {
                color: v4(off, 1.0),
                roughness: 0.3,
                ..Default::default()
            });
            let discs = merge(
                [5.5, 6.0]
                    .map(|y| moved(geom::circle(0.19, 20), (f64::from(k) - 2.0) * 0.82, y, 0.51)),
            );
            b.add_at("startlight", &discs, lamp, m, NONE);
            lamp
        })
        .collect();

    let tex = b.tex(canvas::banner(t.meta.name));
    let banner = b.mapped(tex, 0.6, false);
    let at = m * DMat4::from_translation(v3(mid, 7.1, 0.6));
    b.add_at("banner", &geom::plane(a + w, 1.2), banner, at, NONE);
    lamps
}

fn brake_boards(b: &mut Builder, prof: &[f32]) {
    let t = b.t;
    let n = t.n;
    let tex = b.tex(canvas::brake_boards());
    let mat = b.mapped(tex, 0.6, true);
    let v = |i: usize| f64::from(prof[i % n]);
    let ahead = jsmath::round(60.0 / t.ds) as usize;
    let mut last: i64 = -999;
    for i in 0..n {
        let d = v(i) - v(i + ahead);
        if !(d > 14.0 && (i as i64 - last) as f64 * t.ds > 260.0 && v(i) >= v(i + 3)) {
            continue;
        }
        last = i as i64;
        let mut q = i;
        while v(q + 1) < v(q) {
            q += 1;
        }
        let sg = if t.k[q % n] > 0.0 { -1.0 } else { 1.0 };
        let w = if sg > 0.0 { &t.wl } else { &t.wr };
        let boards: Vec<Geo> = [50.0, 100.0, 150.0]
            .into_iter()
            .enumerate()
            .map(|(k, metres)| {
                let j = t.idx(q as i64 - jsmath::round((metres + 12.0) / t.ds) as i64);
                let m = b.frame(j, sg, f64::from(w[j]) + 3.4, 0.0).matrix();
                let mut g = geom::plane(0.9, 1.35);
                map_uv(&mut g, |u, v| ((k as f64 + u) / 3.0, v));
                g.translate(0.0, 1.15, 0.0);
                apply(g, &m)
            })
            .collect();
        b.add_merged("brakeboards", boards, mat, CAST);
    }
}

fn marshal_posts(b: &mut Builder) {
    let t = b.t;
    let n = t.n;
    let vc = b.shared.vc;
    let step = (jsmath::round(230.0 / t.ds) as usize).max(1);
    for i in (40..n).step_by(step) {
        let sg = if hash(i as f64) > 0.5 { 1.0 } else { -1.0 };
        let edge = f64::from(if sg > 0.0 { t.bl[i] } else { t.br[i] });
        if b.g.ap[usize::from(sg <= 0.0)][i] < 3.0
            || t.s_signed(i).abs() < 280.0
            || b.g
                .stands
                .iter()
                .any(|q| q.sg == sg && (i + n - q.i0) % n < q.m + 6)
        {
            continue;
        }
        let m = b.frame(i, sg, edge + 2.0, 0.0).matrix();
        let mut parts = vec![
            cbox("#75797c", 2.0, 0.3, 2.4, 0.0, 0.9, 0.0),
            cbox("#e8641b", 2.0, 1.1, 0.1, 0.0, 1.6, -1.2),
            cbox("#e8641b", 2.0, 1.1, 0.1, 0.0, 1.6, 1.2),
            cbox("#e8641b", 0.1, 1.1, 2.4, sg, 1.6, 0.0),
            cbox("#ececea", 2.3, 0.12, 2.7, 0.0, 3.2, 0.0),
        ];
        for [x, z] in [[-0.9, -1.1], [0.9, -1.1], [-0.9, 1.1], [0.9, 1.1]] {
            parts.push(cbox("#8c9194", 0.08, 3.2, 0.08, x, 1.6, z));
        }
        b.add("marshalpost", &apply(merge(parts), &m), vc, BOTH);
    }
}

/// Advertising bridges over the track.
fn billboard_bridges(b: &mut Builder) {
    let t = b.t;
    if t.meta.wall.is_some() {
        return;
    }
    let vc = b.shared.vc;
    let ads = b.tex_id("ads");
    let print = b.mapped(ads, 0.55, false);
    let back = jsmath::round(150.0 / t.ds) as i64;
    let spots = t.corners.iter().enumerate().filter(|(k, _)| k % 5 == 2);
    for (_, c) in spots.take(3) {
        let i = t.idx(c.i as i64 - back);
        if f64::from(t.k[i]).abs() > 0.004 {
            continue;
        }
        let m = b.frame(i, 1.0, 0.0, 0.0).matrix();
        let a = f64::from(t.bl[i]) + 0.8;
        let w = f64::from(t.br[i]) + 0.8;
        if a + w > 60.0 {
            continue;
        }
        let mid = (w - a) / 2.0;
        let body = merge([
            cbox("#d9dad8", a + w + 1.0, 1.7, 1.6, mid, 7.0, 0.0),
            cbox("#b8bab9", 1.0, 8.0, 1.6, -a, 3.6, 0.0),
            cbox("#b8bab9", 1.0, 8.0, 1.6, w, 3.6, 0.0),
        ]);
        b.add_at("billboard", &body, vc, m, BOTH);
        let row = (hash(i as f64) * NB as f64).floor() as usize;
        let repeats = jsmath::max(1.0, jsmath::round((a + w) / 11.0));
        let mut g = geom::plane(a + w, 1.5);
        map_uv(&mut g, |u, v| (u * repeats / 2.0, row_v(row, v)));
        let at = m * DMat4::from_translation(v3(mid, 7.0, 0.83));
        b.add_at("billboard", &g, print, at, NONE);
    }
}

/// Start lights and the leaderboard screen.
pub struct Props {
    pub lamps: Vec<MaterialId>,
    pub board: TextureId,
}

pub fn props(b: &mut Builder, prof: &[f32]) -> Props {
    let board = board_sign(b);
    let lamps = gantry(b);
    brake_boards(b, prof);
    marshal_posts(b);
    billboard_bridges(b);
    Props { lamps, board }
}

/// Painted ads on the run-off before corners.
pub fn paints(b: &mut Builder) {
    let t = b.t;
    if t.meta.wall.is_some() {
        return;
    }
    let steps = |m: f64| jsmath::round(m / t.ds) as i64;
    let mut mat = None;
    let mut c = 0;
    for k in &t.corners {
        if c > 11 {
            break;
        }
        let i0 = t.idx(k.i as i64 - steps(62.0));
        let sg = if t.k[k.i] > 0.0 { -1.0 } else { 1.0 };
        let m = steps(26.0) as usize;
        let w = if sg > 0.0 { &t.wl } else { &t.wr };
        let edge = if sg > 0.0 { &t.bl } else { &t.br };
        let side = if sg > 0.0 { &t.tl } else { &t.tr };
        let room = |i: usize| f64::from(edge[i]) - f64::from(w[i]);
        if room(i0) < 13.0
            || room(t.idx((i0 + m) as i64)) < 13.0
            || f64::from(t.k[i0]).abs() > 0.006
            || side[i0] == surf::GRAVEL
        {
            continue;
        }
        let q = c % 4;
        c += 1;
        const R: usize = 6;
        let (mut pos, mut nrm, mut uv, mut index) = (vec![], vec![], vec![], vec![]);
        for r in 0..=m {
            for j in 0..=R {
                let i = t.idx((i0 + r) as i64);
                let lat = sg * (f64::from(w[i]) + 4.0 + j as f64 / R as f64 * 8.0);
                let o = t.at(i as f64, lat);
                prims::push3(&mut pos, v3(o.x, o.y + 0.025, o.z));
                prims::push3(&mut nrm, v3(o.nx, o.ny, o.nz));
                let u = r as f64 / m as f64;
                let y = j as f64 / R as f64;
                let u = if sg > 0.0 { 1.0 - u } else { u };
                uv.extend([
                    (((q % 2) as f64 + u) / 2.0) as f32,
                    (1.0 - ((q >> 1) as f64 + 1.0 - y) / 2.0) as f32,
                ]);
                if r < m && j < R {
                    let a = (r * (R + 1) + j) as u32;
                    let r1 = R as u32 + 1;
                    index.extend([a, a + 1, a + r1, a + 1, a + r1 + 1, a + r1]);
                }
            }
        }
        let mat = *mat.get_or_insert_with(|| {
            let tex = b.tex(canvas::paint());
            b.mat(Material {
                textures: [Some(tex), None, None, None],
                roughness: 0.8,
                blend: Blend::Alpha,
                double_sided: true,
                depth_bias: 3,
                order: 3,
                ..Default::default()
            })
        });
        let g = prims::build(pos, nrm, uv, Some(index));
        b.add("paint", &g, mat, RECEIVE);
    }
}

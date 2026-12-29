//! `barriers`: walls, armco, advertising, tyre stacks, catch fences, posts,
//! the pit wall and the bridges.

use std::f64::consts::PI;

use f1_core::city::strip::StripKind;
use f1_core::city::Spot;
use f1_core::jsmath;
use f1_core::track::{hash, surf, Track};
use f1_gen::geom::{merge, DVec3, Geo};

use crate::builder::*;
use crate::canvas::{self, NB};
use crate::prims::{self, bx};
use crate::strip::Sweep;
use crate::types::*;

/// Instances beside the barrier at `(sample, side)`.
fn line(b: &Builder, list: &[(usize, f64)], off: f64) -> Vec<Instance> {
    let t = b.t;
    list.iter()
        .map(|&(i, sg)| {
            let edge = f64::from(if sg > 0.0 { t.bl[i] } else { t.br[i] });
            let d = sg * (edge + off);
            let hb = t.at(i as f64, sg * edge).y;
            let (px, pz) = (f64::from(t.px[i]), f64::from(t.pz[i]));
            let (tx, tz) = (f64::from(t.tx[i]), f64::from(t.tz[i]));
            let yaw = jsmath::atan2(tx, tz) + if sg > 0.0 { 0.0 } else { PI };
            Instance::new(prims::trs(
                DVec3::new(px + tz * d, hb, pz - tx * d),
                prims::yaw(yaw),
                DVec3::ONE,
            ))
        })
        .collect()
}

fn leaning(mut g: Geo, angle: f64, x: f64, y: f64) -> Geo {
    g.rotate_z(angle);
    g.translate(x, y, 0.0);
    g
}

fn on_deck(t: &Track, i: usize) -> bool {
    let Some(city) = &t.city else {
        return false;
    };
    let (x, y, z) = (f64::from(t.px[i]), f64::from(t.py[i]), f64::from(t.pz[i]));
    let deck = matches!(city.ground(x, z, y).spot, Spot::Strip(k)
        if city.strips[k].kind == StripKind::Deck);
    deck && y - city.street_level(x, z).h > 1.0
}

/// `(first, count)` runs of barrier, leaving out an open gate.
pub(crate) fn spans(t: &Track, sg: f64, step: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for a in (0..t.n).step_by(step) {
        let end = (a + step).min(t.n);
        let mut from = a;
        while from < end {
            if t.open_at(sg > 0.0, from) {
                from += 1;
                continue;
            }
            let to = (from + 1..end)
                .find(|&i| t.open_at(sg > 0.0, i))
                .unwrap_or(end);
            // A short last run of a lap stays; only scraps beside a gate go.
            if to - from > 2 || (from == a && to == end) {
                out.push((from, to - from));
            }
            from = to;
        }
    }
    out
}

pub fn barriers(b: &mut Builder) {
    let t = b.t;
    let g = b.g;
    let n = t.n;
    let ads = b.tex_id("ads");
    let ad = b.mat(Material {
        shader: Shader::Ad,
        textures: [Some(ads), None, None, None],
        roughness: 0.55,
        double_sided: true,
        ..Default::default()
    });
    let flat_color = |b: &mut Builder, color: &str, roughness: f64, metalness: f64| {
        let c = hex(color);
        b.mat(Material {
            color: [c[0], c[1], c[2], 1.0],
            roughness: roughness as f32,
            metalness: metalness as f32,
            double_sided: true,
            ..Default::default()
        })
    };
    let wall_m = flat_color(b, "#c9c8c3", 0.85, 0.0);
    let arm = flat_color(b, "#9aa0a5", 0.4, 0.7);
    let fence_tex = b.tex(canvas::fence());
    let fence = b.mat(Material {
        color: [1.0, 1.0, 1.0, 0.85],
        textures: [Some(fence_tex), None, None, None],
        roughness: 0.5,
        metalness: 0.4,
        blend: Blend::Alpha,
        double_sided: true,
        depth_write: false,
        ..Default::default()
    });
    let tyre_tex = b.tex(canvas::tyres());
    let tyre = b.mapped(tyre_tex, 0.88, false);

    const WALL: [[f64; 2]; 4] = [[0.0, -0.2], [0.0, 1.0], [0.28, 1.0], [0.28, -0.2]];
    #[rustfmt::skip]
    const ARMCO: [[f64; 2]; 13] = [
        [0.06, 0.14], [0.0, 0.2], [0.05, 0.27], [0.0, 0.34], [0.06, 0.4], [0.06, 0.46], [0.0, 0.52],
        [0.05, 0.59], [0.0, 0.66], [0.06, 0.72], [0.06, 0.78], [0.0, 0.84], [0.06, 0.92],
    ];
    const CH: usize = 40;
    let (mut posts, mut fposts, mut backs) = (Vec::new(), Vec::new(), Vec::new());
    for sg in [1.0, -1.0] {
        for (a, m) in spans(t, sg, CH) {
            let i = (a + (m >> 1)) % n;
            let s = t.s_signed(i);
            let main = s.abs() < 300.0;
            let street = t.meta.base < 6.0;
            let bridge = t.cross.iter().any(|c| {
                let d = i.abs_diff(c.up);
                d.min(n - d) as f64 * t.ds < 60.0
            });
            if main && sg == t.pit.side && s > t.pit.a && s < t.pit.b {
                continue;
            }
            // The city's elevated road has its own open railing.
            if (0..=m).step_by(4).all(|q| on_deck(t, (a + q) % n)) {
                continue;
            }
            let stand = g
                .stands
                .iter()
                .any(|q| q.sg == sg && (i + n - q.i0) % n < q.m + 20);
            let side = if sg > 0.0 { &t.tl } else { &t.tr };
            let out = side[i] >= surf::GRAVEL && !main;
            let wall = main || street || stand || bridge;
            let span = (a, m, sg);
            let every2 = Sweep {
                step: 2,
                ..Sweep::default()
            };
            if wall {
                let o = Sweep {
                    flat: true,
                    ..every2
                };
                b.strip("wall", span, &WALL, wall_m, true, o);
            } else {
                b.strip("armco", span, &ARMCO, arm, true, every2);
            }
            // One brand per 240 m or so; a second tier outside corners.
            let sec = (a / 120) as f64;
            let row = (hash(sec * 3.7 + sg * 11.0 + n as f64) * NB as f64).floor() as usize;
            let show = main || hash(sec * 1.9 + sg * 5.0) > 0.42;
            if show {
                let o = Sweep {
                    us: 1.0 / 15.6,
                    row: Some(row),
                    ..every2
                };
                b.strip("ad", span, &[[-0.03, 0.05], [-0.05, 0.98]], ad, false, o);
            }
            if show && out && !main && g.ap[usize::from(sg <= 0.0)][i] > 3.0 {
                let o = Sweep {
                    us: 1.0 / 19.5,
                    row: Some((row + 3) % NB),
                    ..every2
                };
                b.strip("ad", span, &[[1.25, 1.05], [1.55, 2.35]], ad, true, o);
                backs.extend((0..m).step_by(3).map(|q| ((a + q) % n, sg)));
            }
            if out && !street && hash(a as f64 + sg * 3.0) > -0.1 {
                let edge = if sg > 0.0 { &t.bl } else { &t.br };
                let inner = |i: usize| f64::from(edge[i]) - 0.72;
                let o = Sweep {
                    us: 0.62,
                    flat: true,
                    off: Some(&inner),
                    ..every2
                };
                b.strip(
                    "tyres",
                    span,
                    &[[0.0, 0.0], [0.0, 1.02], [0.66, 1.02]],
                    tyre,
                    true,
                    o,
                );
            }
            if main || street || stand {
                let o = Sweep { us: 1.6, ..every2 };
                b.strip(
                    "fence",
                    span,
                    &[[0.16, 0.95], [0.16, 3.3], [-0.35, 4.1]],
                    fence,
                    false,
                    o,
                );
                fposts.extend((0..m).step_by(2).map(|q| ((a + q) % n, sg)));
            }
            if !wall {
                posts.extend((0..m).step_by(2).map(|q| ((a + q) % n, sg)));
            }
        }
    }

    let metal = b.shared.metal;
    let post = bx(0.1, 1.1, 0.14, 0.0, 0.4, 0.0);
    let list = line(b, &posts, 0.14);
    b.instanced("posts", &post, metal, list, CAST);
    let back = merge([
        bx(0.08, 2.4, 0.08, 0.0, 1.15, 0.0),
        leaning(bx(0.06, 2.5, 0.06, 0.0, 0.0, 0.0), 0.42, 0.45, 1.05),
    ]);
    let list = line(b, &backs, 1.68);
    b.instanced("adframes", &back, metal, list, CAST);
    let fpost = merge([
        bx(0.09, 3.4, 0.09, 0.0, 1.7, 0.0),
        leaning(bx(0.07, 0.95, 0.07, 0.0, 0.0, 0.0), 0.72, 0.0, 3.65),
    ]);
    let list = line(b, &fposts, 0.2);
    b.instanced("fenceposts", &fpost, metal, list, CAST);

    // Pit wall.
    let p = t.pit;
    let w = if p.side > 0.0 { &t.wl } else { &t.wr };
    let a = b.at_s(p.a);
    let m = jsmath::round((p.b - p.a) / t.ds) as usize;
    let span = (a, m, p.side);
    let at = |i: usize| f64::from(w[i]) + p.off0 - 0.14;
    let o = Sweep {
        flat: true,
        off: Some(&at),
        ..Sweep::default()
    };
    b.strip(
        "pitwall",
        span,
        &[[0.0, 0.0], [0.0, 1.12], [0.28, 1.12], [0.28, 0.0]],
        wall_m,
        true,
        o,
    );
    let inner = |i: usize| at(i) - 0.02;
    let o = Sweep {
        us: 1.0 / 15.6,
        row: Some(6),
        off: Some(&inner),
        ..Sweep::default()
    };
    b.strip("pitwall", span, &[[0.0, 0.1], [0.0, 1.02]], ad, false, o);
    let outer = |i: usize| at(i) + 0.1;
    let o = Sweep {
        us: 1.6,
        off: Some(&outer),
        ..Sweep::default()
    };
    b.strip("pitwall", span, &[[0.0, 1.1], [0.0, 2.6]], fence, false, o);

    bridges(b);
}

/// Decks and piers where the track crosses itself.
fn bridges(b: &mut Builder) {
    let t = b.t;
    let conc = b.shared.conc;
    let steps = |m: f64| jsmath::round(m / t.ds) as i64;
    for c in &t.cross {
        let up = c.up as i64;
        let a = t.idx(up - steps(26.0));
        let m = steps(52.0) as usize;
        for sg in [1.0, -1.0] {
            let prof = [
                [0.36, 0.2],
                [0.36, -1.5],
                [-(f64::from(t.wl[c.up]) + 2.0), -1.5],
            ];
            let o = Sweep {
                flat: true,
                ..Sweep::default()
            };
            b.strip("bridge", (a, m, sg), &prof, conc, true, o);
        }
        for e in [-1, 1] {
            for sg in [1.0, -1.0] {
                let i = t.idx(up + e * steps(21.0));
                let o = t.at(i as f64, sg * 4.0);
                let yaw = jsmath::atan2(f64::from(t.tx[i]), f64::from(t.tz[i]));
                let m = prims::trs(
                    DVec3::new(o.x, o.y - c.gap / 2.0 - 1.5, o.z),
                    prims::yaw(yaw),
                    DVec3::ONE,
                );
                b.add_at(
                    "bridge",
                    &bx(6.0, c.gap + 1.0, 1.4, 0.0, 0.0, 0.0),
                    conc,
                    m,
                    BOTH,
                );
            }
        }
    }
}
